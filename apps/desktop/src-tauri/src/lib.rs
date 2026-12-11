use agent_orchestrator::AgentOrchestrator;
use ai_providers::{AutoConfigReport, ProviderHealth, ProviderManager};
use app_core::{
    app_data_root, new_id, AgentConfig, AgentTask, AuditLogEntry, BrowserHistoryEntry,
    BrowserInstanceInfo, BrowserProfile, ChatMessage, Conversation, CredentialMetadata, EventBus,
    McpServerConfig, McpToolSpec, Project, ProviderConfig, SessionSharingMode, ThinkingMode,
    UpdateInfo,
};
use browser_manager::{BrowserAction, BrowserManager};
use chrono::Utc;
use credential_vault::CredentialVault;
use database::Database;
use mcp_gateway::McpGateway;
use std::sync::Arc;
use tauri::{Emitter, State};
use update_manager::UpdateManager;

pub struct AppState {
    pub db: Arc<Database>,
    pub vault: Arc<CredentialVault>,
    pub browsers: Arc<BrowserManager>,
    pub providers: Arc<ProviderManager>,
    pub mcp: Arc<McpGateway>,
    pub orchestrator: Arc<AgentOrchestrator>,
    pub updater: Arc<UpdateManager>,
    pub events: EventBus,
}

#[derive(serde::Serialize)]
pub struct SystemStatus {
    pub app_version: String,
    pub data_dir: String,
    pub detected_browser: Option<String>,
    pub mcp_server_url: String,
    pub active_browsers: usize,
    pub total_agents: usize,
}

#[tauri::command]
fn get_system_status(state: State<'_, AppState>) -> Result<SystemStatus, String> {
    let active_browsers = state.browsers.list_instances().map(|v| v.len()).unwrap_or(0);
    let total_agents = state.db.list_agents().map(|v| v.len()).unwrap_or(0);
    Ok(SystemStatus {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: app_data_root().to_string_lossy().to_string(),
        detected_browser: state.browsers.detected_browser_path(),
        mcp_server_url: "http://127.0.0.1:7337/mcp".into(),
        active_browsers,
        total_agents,
    })
}

// --- Projects & Conversations ---
#[tauri::command]
fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    state.db.list_projects().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_project(
    state: State<'_, AppState>,
    name: String,
    description: String,
) -> Result<Project, String> {
    let proj = Project {
        id: new_id(),
        name,
        description,
        default_provider_id: Some("prov-kilo-gateway".into()),
        created_at: Utc::now(),
    };
    state.db.upsert_project(&proj).map_err(|e| e.to_string())?;
    Ok(proj)
}

#[tauri::command]
fn list_conversations(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<Conversation>, String> {
    state.db.list_conversations(&project_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_conversation(
    state: State<'_, AppState>,
    project_id: String,
    title: String,
) -> Result<Conversation, String> {
    let now = Utc::now();
    let conv = Conversation {
        id: new_id(),
        project_id,
        title,
        created_at: now,
        updated_at: now,
    };
    state.db.upsert_conversation(&conv).map_err(|e| e.to_string())?;
    Ok(conv)
}

#[tauri::command]
fn list_messages(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<Vec<ChatMessage>, String> {
    state.db.list_messages(&conversation_id).map_err(|e| e.to_string())
}

// --- Agents ---
#[tauri::command]
fn list_agents(state: State<'_, AppState>) -> Result<Vec<AgentConfig>, String> {
    state.orchestrator.list_agents_with_status().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_agent(
    state: State<'_, AppState>,
    mut agent: AgentConfig,
    create_dedicated_profile: bool,
) -> Result<AgentConfig, String> {
    if agent.id.trim().is_empty() {
        agent.id = format!("agent-{}", &new_id()[..8]);
        agent.created_at = Utc::now();
    }
    if create_dedicated_profile || agent.browser_profile_id.trim().is_empty() {
        let profile_id = format!("profile-{}", &agent.id);
        let dir = app_data_root().join("browsers").join("profiles").join(&profile_id);
        let _ = std::fs::create_dir_all(&dir);
        let profile = BrowserProfile {
            id: profile_id.clone(),
            name: format!("{} Browser", agent.name),
            purpose: format!("Dedicated persistent Chromium profile for {}", agent.name),
            data_dir: dir.to_string_lossy().to_string(),
            user_agent: None,
            proxy_url: None,
            sharing_mode: agent.session_sharing_mode,
            authorized_agent_ids: vec![agent.id.clone()],
            is_incognito: false,
            created_at: Utc::now(),
        };
        state
            .db
            .upsert_browser_profile(&profile)
            .map_err(|e| e.to_string())?;
        agent.browser_profile_id = profile_id;
    }
    state.db.upsert_agent(&agent).map_err(|e| e.to_string())?;
    Ok(agent)
}

#[tauri::command]
fn delete_agent(state: State<'_, AppState>, agent_id: String) -> Result<(), String> {
    state.db.delete_agent(&agent_id).map_err(|e| e.to_string())
}

// --- Multi-Agent Orchestration ---
#[tauri::command]
async fn run_agent_prompt(
    state: State<'_, AppState>,
    conversation_id: String,
    project_id: String,
    prompt: String,
    target_agent_id: Option<String>,
    thinking_mode: ThinkingMode,
    use_browser: bool,
    delegate_all: bool,
) -> Result<ChatMessage, String> {
    state
        .orchestrator
        .run_prompt(
            &conversation_id,
            &project_id,
            &prompt,
            target_agent_id,
            thinking_mode,
            use_browser,
            delegate_all,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_tasks(state: State<'_, AppState>) -> Result<Vec<AgentTask>, String> {
    state.db.list_tasks(50).map_err(|e| e.to_string())
}

// --- Embedded In-App Browsers & Profiles ---
#[tauri::command]
fn list_browser_profiles(state: State<'_, AppState>) -> Result<Vec<BrowserProfile>, String> {
    state.db.list_browser_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_browser_profile(
    state: State<'_, AppState>,
    name: String,
    purpose: String,
    sharing_mode: SessionSharingMode,
    authorized_agent_ids: Vec<String>,
) -> Result<BrowserProfile, String> {
    let id = format!("profile-{}", &new_id()[..8]);
    let dir = app_data_root().join("browsers").join("profiles").join(&id);
    let _ = std::fs::create_dir_all(&dir);
    let profile = BrowserProfile {
        id,
        name,
        purpose,
        data_dir: dir.to_string_lossy().to_string(),
        user_agent: None,
        proxy_url: None,
        sharing_mode,
        authorized_agent_ids,
        is_incognito: false,
        created_at: Utc::now(),
    };
    state
        .db
        .upsert_browser_profile(&profile)
        .map_err(|e| e.to_string())?;
    Ok(profile)
}

#[tauri::command]
fn list_browser_instances(state: State<'_, AppState>) -> Result<Vec<BrowserInstanceInfo>, String> {
    state.browsers.list_instances().map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_browser(
    state: State<'_, AppState>,
    profile_id: String,
    agent_id: Option<String>,
    url: Option<String>,
) -> Result<BrowserInstanceInfo, String> {
    state
        .browsers
        .launch_browser(&profile_id, agent_id, url)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn navigate_browser(
    state: State<'_, AppState>,
    instance_id: String,
    url: String,
) -> Result<BrowserInstanceInfo, String> {
    state
        .browsers
        .navigate(&instance_id, &url)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn capture_browser_frame(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<BrowserInstanceInfo, String> {
    state
        .browsers
        .capture_frame(&instance_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn browser_action(
    state: State<'_, AppState>,
    instance_id: String,
    action: BrowserAction,
) -> Result<BrowserInstanceInfo, String> {
    state
        .browsers
        .perform_action(&instance_id, action)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn close_browser(state: State<'_, AppState>, instance_id: String) -> Result<(), String> {
    state
        .browsers
        .close_instance(&instance_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn search_browser_history(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<BrowserHistoryEntry>, String> {
    state
        .db
        .search_browser_history(&query, 50)
        .map_err(|e| e.to_string())
}

// --- AI Providers, Gateways & Auto-Configure ---
#[tauri::command]
fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>, String> {
    state.db.list_providers().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_provider(state: State<'_, AppState>, mut provider: ProviderConfig) -> Result<ProviderConfig, String> {
    if provider.id.trim().is_empty() {
        provider.id = format!("prov-{}", &new_id()[..8]);
        provider.created_at = Utc::now();
    }
    state.db.upsert_provider(&provider).map_err(|e| e.to_string())?;
    Ok(provider)
}

#[tauri::command]
fn save_provider_api_key(
    state: State<'_, AppState>,
    provider_id: String,
    api_key: String,
) -> Result<(), String> {
    state
        .providers
        .save_api_key(&provider_id, &api_key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_provider(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<ProviderHealth, String> {
    state
        .providers
        .test_and_discover(&provider_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn auto_configure_agents(
    state: State<'_, AppState>,
    preferred_provider_id: Option<String>,
) -> Result<AutoConfigReport, String> {
    state
        .providers
        .auto_configure_agents(preferred_provider_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

// --- MCP Gateway ---
#[tauri::command]
fn list_mcp_servers(state: State<'_, AppState>) -> Result<Vec<McpServerConfig>, String> {
    state
        .db
        .list_mcp_servers()
        .map(|v| v.into_iter().filter(|s| s.transport != "deleted").collect())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_mcp_server(
    state: State<'_, AppState>,
    mut server: McpServerConfig,
) -> Result<McpServerConfig, String> {
    if server.id.trim().is_empty() {
        server.id = format!("mcp-{}", &new_id()[..8]);
    }
    state.db.upsert_mcp_server(&server).map_err(|e| e.to_string())?;
    Ok(server)
}

#[tauri::command]
fn list_builtin_mcp_tools(state: State<'_, AppState>) -> Vec<McpToolSpec> {
    state.mcp.builtin_tools()
}

#[tauri::command]
fn delete_mcp_server(state: State<'_, AppState>, server_id: String) -> Result<(), String> {
    let servers = state.db.list_mcp_servers().map_err(|e| e.to_string())?;
    if let Some(mut srv) = servers.into_iter().find(|s| s.id == server_id) {
        srv.transport = "deleted".into();
        srv.enabled = false;
        state.db.upsert_mcp_server(&srv).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn test_mcp_server(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<McpServerConfig, String> {
    let servers = state.db.list_mcp_servers().map_err(|e| e.to_string())?;
    let mut server = servers
        .into_iter()
        .find(|s| s.id == server_id)
        .ok_or_else(|| format!("MCP server '{}' not found", server_id))?;

    match server.transport.as_str() {
        "builtin" => {
            server.status = "running".into();
            server.tools_count = state.mcp.builtin_tools().len();
        }
        "http" | "sse" => {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default();
            let payload = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/list",
                "params": {}
            });
            match client.post(&server.endpoint_or_command).json(&payload).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let body: serde_json::Value = resp.json().await.unwrap_or_default();
                    server.tools_count = body["result"]["tools"].as_array().map(|a| a.len()).unwrap_or(0);
                    server.status = "connected".into();
                }
                Ok(resp) => {
                    server.status = format!("http-{}", resp.status().as_u16());
                    server.tools_count = 0;
                }
                Err(_) => {
                    server.status = "unreachable".into();
                    server.tools_count = 0;
                }
            }
        }
        "stdio" => {
            let bin = server.endpoint_or_command.clone();
            let exists = tokio::task::spawn_blocking(move || {
                std::process::Command::new(&bin)
                    .arg("--version")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
            })
            .await
            .unwrap_or(false);
            server.status = if exists { "ready".into() } else { "cli-not-found".into() };
        }
        _ => {
            server.status = "configured".into();
        }
    }
    state.db.upsert_mcp_server(&server).map_err(|e| e.to_string())?;
    Ok(server)
}

// --- Credentials Vault & Audit ---
#[tauri::command]
fn list_credentials(state: State<'_, AppState>) -> Result<Vec<CredentialMetadata>, String> {
    state.db.list_credentials_metadata().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_credential(
    state: State<'_, AppState>,
    label: String,
    domain: String,
    username: String,
    secret_password: String,
    profile_id: Option<String>,
    authorized_agent_ids: Vec<String>,
) -> Result<CredentialMetadata, String> {
    let id = format!("cred-{}", &new_id()[..8]);
    state
        .vault
        .set_secret(&format!("site_cred:{}", id), &secret_password)
        .map_err(|e| e.to_string())?;
    let meta = CredentialMetadata {
        id,
        label,
        domain,
        username,
        profile_id,
        authorized_agent_ids,
        created_at: Utc::now(),
    };
    state
        .db
        .upsert_credential_metadata(&meta)
        .map_err(|e| e.to_string())?;
    let _ = state.db.record_audit(
        "user",
        "local-user",
        "vault.save_credential",
        &meta.domain,
        "allowed",
        "Encrypted site credential saved in OS vault (password redacted)",
    );
    Ok(meta)
}

#[tauri::command]
fn list_audit_logs(state: State<'_, AppState>) -> Result<Vec<AuditLogEntry>, String> {
    state.db.list_audit_logs(100).map_err(|e| e.to_string())
}

// --- Native In-App Updater ---
#[tauri::command]
async fn check_for_updates(state: State<'_, AppState>) -> Result<UpdateInfo, String> {
    state
        .updater
        .check_for_updates()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_and_install_update(
    state: State<'_, AppState>,
    download_url: String,
    asset_name: String,
) -> Result<String, String> {
    state
        .updater
        .download_and_install(&download_url, &asset_name)
        .await
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("aether_desk=info,mcp_gateway=info,browser_manager=info")
        .init();

    let data_dir = app_data_root();
    let db_path = data_dir.join("database").join("aether.db");
    let db = Arc::new(Database::open(&db_path).expect("Failed to open Aether Desk SQLite database"));
    let vault = Arc::new(CredentialVault::new());
    let events = EventBus::new(256);
    let browsers = Arc::new(BrowserManager::new(Arc::clone(&db), events.clone()));
    let providers = Arc::new(ProviderManager::new(Arc::clone(&db), Arc::clone(&vault)));
    let _ = providers.ensure_default_gateways();
    let mcp = Arc::new(McpGateway::new(
        Arc::clone(&db),
        Arc::clone(&browsers),
        events.clone(),
    ));
    let orchestrator = Arc::new(AgentOrchestrator::new(
        Arc::clone(&db),
        Arc::clone(&providers),
        Arc::clone(&browsers),
        Arc::clone(&mcp),
        events.clone(),
    ));
    let updater = Arc::new(UpdateManager::new(
        events.clone(),
        env!("CARGO_PKG_VERSION").to_string(),
    ));

    let state = AppState {
        db,
        vault,
        browsers,
        providers,
        mcp: Arc::clone(&mcp),
        orchestrator,
        updater,
        events: events.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(move |app| {
            let mcp_srv = Arc::clone(&mcp);
            tauri::async_runtime::spawn(async move {
                mcp_srv.spawn_local_server(7337);
            });

            let handle = app.handle().clone();
            let mut rx = events.subscribe();
            tauri::async_runtime::spawn(async move {
                while let Ok(ev) = rx.recv().await {
                    let _ = handle.emit("aether-event", ev);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_system_status,
            list_projects,
            create_project,
            list_conversations,
            create_conversation,
            list_messages,
            list_agents,
            save_agent,
            delete_agent,
            run_agent_prompt,
            list_tasks,
            list_browser_profiles,
            create_browser_profile,
            list_browser_instances,
            launch_browser,
            navigate_browser,
            capture_browser_frame,
            browser_action,
            close_browser,
            search_browser_history,
            list_providers,
            save_provider,
            save_provider_api_key,
            test_provider,
            auto_configure_agents,
            list_mcp_servers,
            save_mcp_server,
            delete_mcp_server,
            test_mcp_server,
            list_builtin_mcp_tools,
            list_credentials,
            save_credential,
            list_audit_logs,
            check_for_updates,
            download_and_install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aether Desk");
}
