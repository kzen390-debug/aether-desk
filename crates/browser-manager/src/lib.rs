use app_core::{
    new_id, AppError, AppEvent, AppResult, BrowserHistoryEntry, BrowserInstanceInfo,
    BrowserProfile, EventBus, SessionSharingMode,
};
use chrono::Utc;
use database::Database;
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

struct RunningBrowser {
    info: BrowserInstanceInfo,
    child: Child,
}

pub struct BrowserManager {
    db: Arc<Database>,
    events: EventBus,
    instances: Mutex<HashMap<String, RunningBrowser>>,
    http: reqwest::Client,
}

impl BrowserManager {
    pub fn new(db: Arc<Database>, events: EventBus) -> Self {
        Self {
            db,
            events,
            instances: Mutex::new(HashMap::new()),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
        }
    }

    pub fn find_chromium_binary() -> Option<PathBuf> {
        if let Ok(custom) = std::env::var("AETHER_CHROMIUM_PATH") {
            let p = PathBuf::from(custom);
            if p.exists() {
                return Some(p);
            }
        }

        #[cfg(target_os = "windows")]
        let candidates: Vec<PathBuf> = {
            let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
            let program_files = std::env::var("PROGRAMFILES").unwrap_or_else(|_| "C:\\Program Files".into());
            let program_files_x86 =
                std::env::var("PROGRAMFILES(X86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
            vec![
                PathBuf::from(format!("{}\\Google\\Chrome\\Application\\chrome.exe", program_files)),
                PathBuf::from(format!("{}\\Google\\Chrome\\Application\\chrome.exe", program_files_x86)),
                PathBuf::from(format!("{}\\Google\\Chrome\\Application\\chrome.exe", local_app)),
                PathBuf::from(format!("{}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe", program_files)),
                PathBuf::from(format!("{}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe", local_app)),
                PathBuf::from(format!("{}\\Microsoft\\Edge\\Application\\msedge.exe", program_files_x86)),
                PathBuf::from(format!("{}\\Microsoft\\Edge\\Application\\msedge.exe", program_files)),
                PathBuf::from(format!("{}\\Chromium\\Application\\chrome.exe", local_app)),
            ]
        };

        #[cfg(target_os = "macos")]
        let candidates: Vec<PathBuf> = vec![
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
            PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
            PathBuf::from("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
            PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        ];

        #[cfg(target_os = "linux")]
        let candidates: Vec<PathBuf> = vec![
            PathBuf::from("/usr/bin/google-chrome"),
            PathBuf::from("/usr/bin/google-chrome-stable"),
            PathBuf::from("/usr/bin/chromium"),
            PathBuf::from("/usr/bin/chromium-browser"),
            PathBuf::from("/usr/bin/brave-browser"),
            PathBuf::from("/usr/bin/microsoft-edge"),
            PathBuf::from("/snap/bin/chromium"),
        ];

        candidates.into_iter().find(|p| p.exists())
    }

    pub fn detected_browser_path(&self) -> Option<String> {
        Self::find_chromium_binary().map(|p| p.to_string_lossy().to_string())
    }

    fn allocate_free_port() -> AppResult<u16> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| AppError::Browser(format!("Failed to allocate debugging port: {}", e)))?;
        let port = listener
            .local_addr()
            .map_err(|e| AppError::Browser(e.to_string()))?
            .port();
        Ok(port)
    }

    pub fn launch_browser(
        &self,
        profile_id: &str,
        agent_id: Option<String>,
        start_url: Option<String>,
    ) -> AppResult<BrowserInstanceInfo> {
        let profiles = self.db.list_browser_profiles()?;
        let profile = profiles
            .into_iter()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| AppError::NotFound(format!("Browser profile '{}' not found", profile_id)))?;

        if let Some(ref aid) = agent_id {
            self.verify_agent_access(&profile, aid)?;
        }

        {
            let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            if let Some(existing) = guard.values_mut().find(|b| b.info.profile_id == profile_id) {
                if existing.child.try_wait().ok().flatten().is_none() {
                    return Ok(existing.info.clone());
                }
            }
        }

        let binary = Self::find_chromium_binary().ok_or_else(|| {
            AppError::Browser(
                "No Chrome, Chromium, Brave, or Edge installation found. Set AETHER_CHROMIUM_PATH or install Chrome/Edge."
                    .into(),
            )
        })?;

        std::fs::create_dir_all(&profile.data_dir)?;
        let debug_port = Self::allocate_free_port()?;
        let initial_url = start_url.unwrap_or_else(|| "https://www.google.com".into());

        let mut cmd = Command::new(&binary);
        cmd.arg(format!("--user-data-dir={}", profile.data_dir))
            .arg(format!("--remote-debugging-port={}", debug_port))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-timer-throttling")
            .arg("--new-window");

        if profile.is_incognito {
            cmd.arg("--incognito");
        }
        if let Some(ref ua) = profile.user_agent {
            if !ua.trim().is_empty() {
                cmd.arg(format!("--user-agent={}", ua));
            }
        }
        if let Some(ref proxy) = profile.proxy_url {
            if !proxy.trim().is_empty() {
                cmd.arg(format!("--proxy-server={}", proxy));
            }
        }
        cmd.arg(&initial_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd
            .spawn()
            .map_err(|e| AppError::Browser(format!("Failed to spawn browser: {}", e)))?;
        let pid = child.id();

        let info = BrowserInstanceInfo {
            instance_id: new_id(),
            profile_id: profile.id.clone(),
            agent_id: agent_id.clone(),
            debug_port,
            pid: Some(pid),
            current_url: initial_url.clone(),
            page_title: profile.name.clone(),
            status: "running".into(),
            last_screenshot_base64: None,
            started_at: Utc::now(),
        };

        {
            let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            guard.insert(
                info.instance_id.clone(),
                RunningBrowser {
                    info: info.clone(),
                    child,
                },
            );
        }

        let _ = self.db.record_browser_history(&BrowserHistoryEntry {
            id: new_id(),
            profile_id: profile.id.clone(),
            agent_id: agent_id.clone(),
            project_id: None,
            url: initial_url.clone(),
            title: profile.name.clone(),
            visited_at: Utc::now(),
        });

        let _ = self.db.record_audit(
            if agent_id.is_some() { "agent" } else { "user" },
            agent_id.as_deref().unwrap_or("local-user"),
            "browser.launch",
            &profile.id,
            "allowed",
            &format!("Launched persistent browser on CDP port {} -> {}", debug_port, initial_url),
        );

        self.events.publish(AppEvent::BrowserUpdated {
            instance: info.clone(),
        });
        Ok(info)
    }

    pub fn verify_agent_access(&self, profile: &BrowserProfile, agent_id: &str) -> AppResult<()> {
        if profile.authorized_agent_ids.is_empty()
            || profile.authorized_agent_ids.iter().any(|id| id == agent_id)
            || profile.sharing_mode == SessionSharingMode::SharedSession
        {
            return Ok(());
        }
        let _ = self.db.record_audit(
            "agent",
            agent_id,
            "browser.session_access",
            &profile.id,
            "denied",
            "Agent is not authorized to attach to this browser profile",
        );
        Err(AppError::PermissionDenied(format!(
            "Agent '{}' is not authorized to use browser profile '{}'",
            agent_id, profile.name
        )))
    }

    pub fn list_instances(&self) -> AppResult<Vec<BrowserInstanceInfo>> {
        let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
        let mut dead_ids = Vec::new();
        let mut active = Vec::new();

        for (id, rb) in guard.iter_mut() {
            if let Ok(Some(_exit)) = rb.child.try_wait() {
                dead_ids.push((id.clone(), rb.info.profile_id.clone()));
            } else {
                active.push(rb.info.clone());
            }
        }
        for (id, profile_id) in dead_ids {
            guard.remove(&id);
            self.events.publish(AppEvent::BrowserClosed {
                instance_id: id,
                profile_id,
            });
        }
        Ok(active)
    }

    pub fn close_instance(&self, instance_id: &str) -> AppResult<()> {
        let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
        if let Some(mut rb) = guard.remove(instance_id) {
            let _ = rb.child.kill();
            let _ = rb.child.wait();
            self.events.publish(AppEvent::BrowserClosed {
                instance_id: instance_id.to_string(),
                profile_id: rb.info.profile_id,
            });
            Ok(())
        } else {
            Err(AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))
        }
    }

    pub async fn navigate(&self, instance_id: &str, url: &str) -> AppResult<BrowserInstanceInfo> {
        let (port, profile_id, agent_id) = {
            let guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            let rb = guard
                .get(instance_id)
                .ok_or_else(|| AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))?;
            (rb.info.debug_port, rb.info.profile_id.clone(), rb.info.agent_id.clone())
        };

        let normalized = if url.starts_with("http://") || url.starts_with("https://") {
            url.to_string()
        } else {
            format!("https://{}", url)
        };

        let endpoint = format!("http://127.0.0.1:{}/json/new?{}", port, normalized);
        let _ = self.http.put(&endpoint).send().await;

        let updated = {
            let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            let rb = guard
                .get_mut(instance_id)
                .ok_or_else(|| AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))?;
            rb.info.current_url = normalized.clone();
            rb.info.clone()
        };

        let _ = self.db.record_browser_history(&BrowserHistoryEntry {
            id: new_id(),
            profile_id,
            agent_id,
            project_id: None,
            url: normalized,
            title: updated.page_title.clone(),
            visited_at: Utc::now(),
        });

        self.events.publish(AppEvent::BrowserUpdated {
            instance: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn inspect_tabs(&self, instance_id: &str) -> AppResult<serde_json::Value> {
        let port = {
            let guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            let rb = guard
                .get(instance_id)
                .ok_or_else(|| AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))?;
            rb.info.debug_port
        };

        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
        let resp = self
            .http
            .get(&endpoint)
            .send()
            .await
            .map_err(|e| AppError::Browser(format!("CDP inspection failed: {}", e)))?;
        let val: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Browser(format!("Invalid CDP JSON: {}", e)))?;
        Ok(val)
    }
}
