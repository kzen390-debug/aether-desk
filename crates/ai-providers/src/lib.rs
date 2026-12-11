use app_core::{AppError, AppResult, ProviderConfig, ProviderKind};
use credential_vault::CredentialVault;
use database::Database;
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionResponse {
    pub content: String,
    pub model: String,
    pub provider_name: String,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderHealth {
    pub provider_id: String,
    pub ok: bool,
    pub message: String,
    pub discovered_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoConfigAssignment {
    pub agent_id: String,
    pub agent_name: String,
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoConfigReport {
    pub provider_id: String,
    pub provider_name: String,
    pub updated_agents: usize,
    pub discovered_models: Vec<String>,
    pub assignments: Vec<AutoConfigAssignment>,
}

pub struct ProviderManager {
    db: Arc<Database>,
    vault: Arc<CredentialVault>,
    http: reqwest::Client,
}

impl ProviderManager {
    pub fn new(db: Arc<Database>, vault: Arc<CredentialVault>) -> Self {
        Self {
            db,
            vault,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(90))
                .build()
                .unwrap_or_default(),
        }
    }

    /// Idempotently ensures Kilo Code Gateway and OpenCode Gateway (Zen) exist in SQLite
    /// even when upgrading from v1.0.0.
    pub fn ensure_default_gateways(&self) -> AppResult<()> {
        let existing = self.db.list_providers()?;
        let now = chrono::Utc::now();
        if !existing.iter().any(|p| p.id == "prov-kilo-gateway") {
            self.db.upsert_provider(&ProviderConfig {
                id: "prov-kilo-gateway".into(),
                name: "Kilo Code Gateway".into(),
                kind: ProviderKind::CustomOpenAi,
                base_url: "https://api.kilo.ai/api/gateway".into(),
                default_model: "kilo/auto-free".into(),
                available_models: vec![
                    "kilo/auto-free".into(),
                    "kilo/auto".into(),
                    "anthropic/claude-sonnet-4".into(),
                    "openai/gpt-4o".into(),
                    "google/gemini-2.5-pro".into(),
                    "deepseek/deepseek-r1".into(),
                ],
                enabled: true,
                is_local: false,
                is_agent_runtime: false,
                has_api_key: false,
                timeout_secs: 90,
                created_at: now,
            })?;
        }
        if !existing.iter().any(|p| p.id == "prov-opencode-gateway") {
            self.db.upsert_provider(&ProviderConfig {
                id: "prov-opencode-gateway".into(),
                name: "OpenCode Gateway (Zen)".into(),
                kind: ProviderKind::CustomOpenAi,
                base_url: "https://opencode.ai/zen/v1".into(),
                default_model: "gpt-5-nano".into(),
                available_models: vec![
                    "gpt-5-nano".into(),
                    "claude-sonnet-4".into(),
                    "gemini-2.5-pro".into(),
                    "qwen3-coder".into(),
                    "big-pickle".into(),
                ],
                enabled: true,
                is_local: false,
                is_agent_runtime: false,
                has_api_key: false,
                timeout_secs: 90,
                created_at: now,
            })?;
        }
        Ok(())
    }

    pub fn vault_key_for_provider(provider_id: &str) -> String {
        format!("provider_api_key:{}", provider_id)
    }

    pub fn save_api_key(&self, provider_id: &str, api_key: &str) -> AppResult<()> {
        let key_name = Self::vault_key_for_provider(provider_id);
        self.vault.set_secret(&key_name, api_key)?;

        let providers = self.db.list_providers()?;
        if let Some(mut prov) = providers.into_iter().find(|p| p.id == provider_id) {
            prov.has_api_key = !api_key.trim().is_empty();
            self.db.upsert_provider(&prov)?;
        }
        let _ = self.db.record_audit(
            "user",
            "local-user",
            "provider.save_api_key",
            provider_id,
            "allowed",
            "API key securely stored in OS credential vault",
        );
        Ok(())
    }

    /// Tests connectivity and discovers available models dynamically.
    pub async fn test_and_discover(&self, provider_id: &str) -> AppResult<ProviderHealth> {
        let providers = self.db.list_providers()?;
        let mut provider = providers
            .into_iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| AppError::NotFound(format!("Provider '{}' not found", provider_id)))?;

        match provider.kind {
            ProviderKind::KiloCode => {
                let output = Command::new("kilo").arg("--version").output();
                let ok = output.as_ref().map(|o| o.status.success()).unwrap_or(false);
                let msg = if ok {
                    let ver = String::from_utf8_lossy(&output.unwrap().stdout).trim().to_string();
                    format!("Kilo Code runtime detected ({})", ver)
                } else {
                    "Kilo Code CLI not found in PATH (use Kilo Code Gateway above for instant API access)".into()
                };
                return Ok(ProviderHealth {
                    provider_id: provider.id,
                    ok,
                    message: msg,
                    discovered_models: vec!["kilo-auto".into()],
                });
            }
            ProviderKind::OpenCode => {
                let health_url = format!("{}/global/health", provider.base_url.trim_end_matches('/'));
                if let Ok(resp) = self.http.get(&health_url).send().await {
                    if resp.status().is_success() {
                        return Ok(ProviderHealth {
                            provider_id: provider.id,
                            ok: true,
                            message: format!("OpenCode server connected at {}", provider.base_url),
                            discovered_models: vec!["opencode-default".into()],
                        });
                    }
                }
                let cli_ok = Command::new("opencode")
                    .arg("--version")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                return Ok(ProviderHealth {
                    provider_id: provider.id,
                    ok: cli_ok,
                    message: if cli_ok {
                        "OpenCode CLI detected and ready".into()
                    } else {
                        "OpenCode local server not running (use OpenCode Gateway (Zen) above for instant API access)".into()
                    },
                    discovered_models: vec!["opencode-default".into()],
                });
            }
            ProviderKind::Anthropic => {
                let key = self.vault.get_secret(&Self::vault_key_for_provider(&provider.id))?;
                if key.as_deref().unwrap_or("").is_empty() {
                    return Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: "Missing Anthropic API key".into(),
                        discovered_models: provider.available_models,
                    });
                }
                let url = format!("{}/models", provider.base_url.trim_end_matches('/'));
                let resp = self
                    .http
                    .get(&url)
                    .header("x-api-key", key.unwrap_or_default())
                    .header("anthropic-version", "2023-06-01")
                    .send()
                    .await;
                return match resp {
                    Ok(r) if r.status().is_success() => {
                        let body: serde_json::Value = r.json().await.unwrap_or_default();
                        let models: Vec<String> = body["data"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| m["id"].as_str().map(String::from))
                                    .take(25)
                                    .collect()
                            })
                            .unwrap_or_else(|| provider.available_models.clone());
                        if !models.is_empty() {
                            provider.available_models = models.clone();
                            let _ = self.db.upsert_provider(&provider);
                        }
                        Ok(ProviderHealth {
                            provider_id: provider.id,
                            ok: true,
                            message: format!("Connected ({} models discovered)", models.len()),
                            discovered_models: models,
                        })
                    }
                    Ok(r) => Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: format!("HTTP {} from Anthropic API", r.status()),
                        discovered_models: provider.available_models,
                    }),
                    Err(e) => Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: format!("Connection error: {}", e),
                        discovered_models: provider.available_models,
                    }),
                };
            }
            _ => {
                let key = self.vault.get_secret(&Self::vault_key_for_provider(&provider.id))?;
                if !provider.is_local && key.as_deref().unwrap_or("").is_empty() {
                    return Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: format!("Missing API key for {}", provider.name),
                        discovered_models: provider.available_models,
                    });
                }
                let url = format!("{}/models", provider.base_url.trim_end_matches('/'));
                let mut req = self.http.get(&url);
                if let Some(k) = key.filter(|s| !s.trim().is_empty()) {
                    req = req.bearer_auth(k);
                }
                match req.send().await {
                    Ok(r) if r.status().is_success() => {
                        let body: serde_json::Value = r.json().await.unwrap_or_default();
                        let models: Vec<String> = body["data"]
                            .as_array()
                            .or_else(|| body["models"].as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()).map(String::from))
                                    .take(60)
                                    .collect()
                            })
                            .unwrap_or_else(|| provider.available_models.clone());
                        if !models.is_empty() {
                            provider.available_models = models.clone();
                            let _ = self.db.upsert_provider(&provider);
                        }
                        Ok(ProviderHealth {
                            provider_id: provider.id,
                            ok: true,
                            message: format!("Connected ({} models discovered)", models.len()),
                            discovered_models: models,
                        })
                    }
                    Ok(r) => Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: format!("HTTP {} from {}", r.status(), provider.name),
                        discovered_models: provider.available_models,
                    }),
                    Err(e) => Ok(ProviderHealth {
                        provider_id: provider.id,
                        ok: false,
                        message: format!("Connection error: {}", e),
                        discovered_models: provider.available_models,
                    }),
                }
            }
        }
    }

    /// Automatically detects the best configured AI provider (or uses `preferred_provider_id`),
    /// discovers live models, and assigns optimal role-matched models to every agent with zero manual setup.
    pub async fn auto_configure_agents(
        &self,
        preferred_provider_id: Option<&str>,
    ) -> AppResult<AutoConfigReport> {
        let providers = self.db.list_providers()?;

        let target = if let Some(pid) = preferred_provider_id.filter(|s| !s.trim().is_empty()) {
            providers
                .iter()
                .find(|p| p.id == pid)
                .cloned()
                .ok_or_else(|| AppError::NotFound(format!("Provider '{}' not found", pid)))?
        } else {
            let priority = [
                "prov-kilo-gateway",
                "prov-opencode-gateway",
                "prov-openrouter",
                "prov-gemini",
                "prov-openai",
                "prov-anthropic",
            ];
            let mut chosen: Option<ProviderConfig> = None;
            for pid in priority {
                if let Some(p) = providers.iter().find(|p| p.id == pid && p.has_api_key) {
                    chosen = Some(p.clone());
                    break;
                }
            }
            if chosen.is_none() {
                chosen = providers
                    .iter()
                    .find(|p| !p.is_agent_runtime && !p.is_local && p.has_api_key)
                    .cloned();
            }
            if chosen.is_none() {
                chosen = providers
                    .iter()
                    .find(|p| p.id == "prov-ollama")
                    .cloned();
            }
            chosen.ok_or_else(|| {
                AppError::Provider(
                    "No configured provider found. Save an API key for Kilo Code Gateway, OpenCode Gateway, OpenRouter, Gemini, OpenAI, or Anthropic first.".into(),
                )
            })?
        };

        let health = self.test_and_discover(&target.id).await.ok();
        let mut models = health
            .as_ref()
            .filter(|h| h.ok && !h.discovered_models.is_empty())
            .map(|h| h.discovered_models.clone())
            .unwrap_or_else(|| target.available_models.clone());

        if models.is_empty() && !target.default_model.trim().is_empty() {
            models.push(target.default_model.clone());
        }
        let fallback_model = models
            .first()
            .cloned()
            .unwrap_or_else(|| target.default_model.clone());

        let pick_model = |hints: &[&str]| -> String {
            for hint in hints {
                if let Some(found) = models
                    .iter()
                    .find(|m| m.to_lowercase().contains(&hint.to_lowercase()))
                {
                    return found.clone();
                }
            }
            fallback_model.clone()
        };

        let mut agents = self.db.list_agents()?;
        let mut assignments = Vec::new();

        for agent in &mut agents {
            let role_l = format!("{} {}", agent.id, agent.role).to_lowercase();
            let chosen_model = if role_l.contains("coder") || role_l.contains("engineer") {
                pick_model(&["coder", "claude", "sonnet", "gpt-4o", "qwen", "deepseek", "auto"])
            } else if role_l.contains("analyst") || role_l.contains("research") {
                pick_model(&["pro", "r1", "sonnet", "claude", "gpt-4o", "gemini", "auto"])
            } else if role_l.contains("browser") || role_l.contains("planner") {
                pick_model(&["flash", "mini", "nano", "haiku", "auto-free", "gpt-4o", "auto"])
            } else {
                pick_model(&["auto-free", "sonnet", "gpt-4o", "gemini-2.5", "flash", "nano", "auto"])
            };

            agent.provider_id = target.id.clone();
            agent.model_id = chosen_model.clone();
            self.db.upsert_agent(agent)?;
            assignments.push(AutoConfigAssignment {
                agent_id: agent.id.clone(),
                agent_name: agent.name.clone(),
                provider_id: target.id.clone(),
                model_id: chosen_model,
            });
        }

        let _ = self.db.record_audit(
            "user",
            "local-user",
            "agents.auto_configure",
            &target.name,
            "allowed",
            &format!(
                "Auto-configured {} agents using {} ({} models available)",
                assignments.len(),
                target.name,
                models.len()
            ),
        );

        Ok(AutoConfigReport {
            provider_id: target.id,
            provider_name: target.name,
            updated_agents: assignments.len(),
            discovered_models: models,
            assignments,
        })
    }

    /// Sends a chat completion request to any configured BYOK provider or coding agent runtime.
    pub async fn complete(
        &self,
        provider_id: &str,
        model_override: Option<&str>,
        messages: Vec<CompletionMessage>,
        temperature: f32,
    ) -> AppResult<CompletionResponse> {
        let providers = self.db.list_providers()?;
        let provider = providers
            .into_iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| AppError::NotFound(format!("Provider '{}' not found", provider_id)))?;

        let model = model_override
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&provider.default_model)
            .to_string();

        match provider.kind {
            ProviderKind::KiloCode => self.run_kilo_code(&provider, &messages).await,
            ProviderKind::OpenCode => self.run_opencode(&provider, &messages).await,
            ProviderKind::Anthropic => self.call_anthropic(&provider, &model, messages, temperature).await,
            _ => self.call_openai_compat(&provider, &model, messages, temperature).await,
        }
    }

    async fn call_openai_compat(
        &self,
        provider: &ProviderConfig,
        model: &str,
        messages: Vec<CompletionMessage>,
        temperature: f32,
    ) -> AppResult<CompletionResponse> {
        let key = self.vault.get_secret(&Self::vault_key_for_provider(&provider.id))?;
        if !provider.is_local && key.as_deref().unwrap_or("").is_empty() {
            return Err(AppError::Provider(format!(
                "No API key configured for {}. Add your key in AI Providers.",
                provider.name
            )));
        }

        let url = format!("{}/chat/completions", provider.base_url.trim_end_matches('/'));
        let payload = serde_json::json!({
            "model": model,
            "messages": messages,
            "temperature": temperature,
        });

        let mut req = self.http.post(&url).json(&payload);
        if let Some(k) = key.filter(|s| !s.trim().is_empty()) {
            req = req.bearer_auth(k);
        }
        if provider.kind == ProviderKind::OpenRouter {
            req = req
                .header("HTTP-Referer", "https://github.com/kzen390-debug/aether-desk")
                .header("X-Title", "Aether Desk");
        }

        let resp = req
            .send()
            .await
            .map_err(|e| AppError::Provider(format!("Request to {} failed: {}", provider.name, e)))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AppError::Provider(format!(
                "{} returned {}: {}",
                provider.name, status, err_text
            )));
        }

        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Provider(format!("Invalid JSON from {}: {}", provider.name, e)))?;

        let content = body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();

        Ok(CompletionResponse {
            content,
            model: model.to_string(),
            provider_name: provider.name.clone(),
            prompt_tokens: body["usage"]["prompt_tokens"].as_u64(),
            completion_tokens: body["usage"]["completion_tokens"].as_u64(),
        })
    }

    async fn call_anthropic(
        &self,
        provider: &ProviderConfig,
        model: &str,
        messages: Vec<CompletionMessage>,
        temperature: f32,
    ) -> AppResult<CompletionResponse> {
        let key = self
            .vault
            .get_secret(&Self::vault_key_for_provider(&provider.id))?
            .ok_or_else(|| AppError::Provider("Anthropic API key not configured".into()))?;

        let mut system_prompt = String::new();
        let mut user_msgs = Vec::new();
        for m in messages {
            if m.role == "system" {
                system_prompt.push_str(&m.content);
                system_prompt.push('\n');
            } else {
                user_msgs.push(serde_json::json!({ "role": m.role, "content": m.content }));
            }
        }

        let url = format!("{}/messages", provider.base_url.trim_end_matches('/'));
        let payload = serde_json::json!({
            "model": model,
            "max_tokens": 4096,
            "temperature": temperature,
            "system": system_prompt.trim(),
            "messages": user_msgs,
        });

        let resp = self
            .http
            .post(&url)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::Provider(format!("Anthropic request failed: {}", e)))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AppError::Provider(format!(
                "Anthropic returned {}: {}",
                status, err_text
            )));
        }

        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Provider(format!("Invalid Anthropic JSON: {}", e)))?;
        let content = body["content"][0]["text"].as_str().unwrap_or("").to_string();

        Ok(CompletionResponse {
            content,
            model: model.to_string(),
            provider_name: provider.name.clone(),
            prompt_tokens: body["usage"]["input_tokens"].as_u64(),
            completion_tokens: body["usage"]["output_tokens"].as_u64(),
        })
    }

    async fn run_kilo_code(
        &self,
        provider: &ProviderConfig,
        messages: &[CompletionMessage],
    ) -> AppResult<CompletionResponse> {
        let prompt = messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default();

        let output = tokio::task::spawn_blocking(move || {
            Command::new("kilo").args(["run", "--non-interactive", &prompt]).output()
        })
        .await
        .map_err(|e| AppError::Provider(e.to_string()))?;

        match output {
            Ok(out) if out.status.success() => Ok(CompletionResponse {
                content: String::from_utf8_lossy(&out.stdout).to_string(),
                model: "kilo-auto".into(),
                provider_name: provider.name.clone(),
                prompt_tokens: None,
                completion_tokens: None,
            }),
            Ok(out) => Err(AppError::Provider(format!(
                "Kilo Code exited with {}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ))),
            Err(_) => Err(AppError::Provider(
                "Kilo Code CLI is not installed in PATH. Switch this agent to Kilo Code Gateway for instant API access.".into(),
            )),
        }
    }

    async fn run_opencode(
        &self,
        provider: &ProviderConfig,
        messages: &[CompletionMessage],
    ) -> AppResult<CompletionResponse> {
        let prompt = messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default();

        let output = tokio::task::spawn_blocking(move || {
            Command::new("opencode").args(["run", &prompt]).output()
        })
        .await
        .map_err(|e| AppError::Provider(e.to_string()))?;

        match output {
            Ok(out) if out.status.success() => Ok(CompletionResponse {
                content: String::from_utf8_lossy(&out.stdout).to_string(),
                model: "opencode-default".into(),
                provider_name: provider.name.clone(),
                prompt_tokens: None,
                completion_tokens: None,
            }),
            Ok(out) => Err(AppError::Provider(format!(
                "OpenCode exited with {}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ))),
            Err(_) => Err(AppError::Provider(
                "OpenCode CLI is not installed in PATH. Switch this agent to OpenCode Gateway (Zen) for instant API access.".into(),
            )),
        }
    }
}
