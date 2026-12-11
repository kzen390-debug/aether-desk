use app_core::{
    new_id, AppError, AppEvent, AppResult, BrowserHistoryEntry, BrowserInstanceInfo,
    BrowserProfile, EventBus, SessionSharingMode,
};
use chrono::Utc;
use database::Database;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tokio::time::{timeout, Duration};
use tokio_tungstenite::{connect_async, tungstenite::Message};

pub const VIEWPORT_WIDTH: f64 = 1280.0;
pub const VIEWPORT_HEIGHT: f64 = 800.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserAction {
    Click { x_ratio: f64, y_ratio: f64 },
    TypeText { text: String },
    PressKey { key: String },
    Scroll { delta_y: f64 },
    Back,
    Forward,
    Reload,
}

struct RunningBrowser {
    info: BrowserInstanceInfo,
    child: Child,
}

/// Manages multiple independent persistent Chromium processes running in embedded
/// headless-new mode (`--headless=new`) with per-agent `--user-data-dir` and live
/// Chrome DevTools Protocol (CDP) viewport streaming & input forwarding.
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
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
        }
    }

    /// Auto-discovers an installed Chromium, Google Chrome, Brave, or Microsoft Edge binary.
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
            let program_files =
                std::env::var("PROGRAMFILES").unwrap_or_else(|_| "C:\\Program Files".into());
            let program_files_x86 = std::env::var("PROGRAMFILES(X86)")
                .unwrap_or_else(|_| "C:\\Program Files (x86)".into());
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

    /// Launches a dedicated persistent embedded Chromium instance (headless-new, never pops external windows).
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

        // Reuse running instance for this profile if alive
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
        cmd.arg("--headless=new")
            .arg(format!("--user-data-dir={}", profile.data_dir))
            .arg(format!("--remote-debugging-port={}", debug_port))
            .arg("--remote-allow-origins=*")
            .arg(format!("--window-size={},{}", VIEWPORT_WIDTH as u32, VIEWPORT_HEIGHT as u32))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-timer-throttling")
            .arg("--disable-renderer-backgrounding")
            .arg("--hide-scrollbars");

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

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
            .map_err(|e| AppError::Browser(format!("Failed to spawn embedded browser: {}", e)))?;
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
            &format!("Launched embedded in-app browser on CDP port {} -> {}", debug_port, initial_url),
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

    fn get_instance_meta(&self, instance_id: &str) -> AppResult<(u16, String, Option<String>)> {
        let guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
        let rb = guard
            .get(instance_id)
            .ok_or_else(|| AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))?;
        Ok((rb.info.debug_port, rb.info.profile_id.clone(), rb.info.agent_id.clone()))
    }

    async fn active_page_target(&self, port: u16) -> AppResult<(String, Option<String>, Option<String>)> {
        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
        for attempt in 0..8 {
            if let Ok(resp) = self.http.get(&endpoint).send().await {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(arr) = val.as_array() {
                        if let Some(target) = arr
                            .iter()
                            .find(|t| t["type"].as_str() == Some("page") && t["webSocketDebuggerUrl"].is_string())
                        {
                            let ws = target["webSocketDebuggerUrl"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string();
                            let url = target["url"].as_str().map(String::from);
                            let title = target["title"].as_str().map(String::from);
                            return Ok((ws, url, title));
                        }
                    }
                }
            }
            if attempt < 7 {
                tokio::time::sleep(Duration::from_millis(220)).await;
            }
        }
        Err(AppError::Browser(format!(
            "Embedded browser on port {} is still starting up",
            port
        )))
    }

    async fn send_cdp(&self, ws_url: &str, commands: Vec<(&str, Value)>) -> AppResult<Vec<Value>> {
        let (mut ws_stream, _) = timeout(Duration::from_secs(5), connect_async(ws_url))
            .await
            .map_err(|_| AppError::Browser("Timed out connecting to embedded browser CDP".into()))?
            .map_err(|e| AppError::Browser(format!("CDP WebSocket error: {}", e)))?;

        let mut responses = Vec::with_capacity(commands.len());
        for (idx, (method, params)) in commands.into_iter().enumerate() {
            let id = (idx as u64) + 1;
            let req = json!({
                "id": id,
                "method": method,
                "params": params,
            });
            ws_stream
                .send(Message::Text(req.to_string()))
                .await
                .map_err(|e| AppError::Browser(format!("CDP send failed: {}", e)))?;

            let resp_val = timeout(Duration::from_secs(8), async {
                while let Some(msg) = ws_stream.next().await {
                    if let Ok(Message::Text(txt)) = msg {
                        if let Ok(parsed) = serde_json::from_str::<Value>(&txt) {
                            if parsed["id"].as_u64() == Some(id) {
                                return Ok(parsed);
                            }
                        }
                    }
                }
                Err(AppError::Browser("CDP stream closed before response".into()))
            })
            .await
            .map_err(|_| AppError::Browser(format!("CDP command '{}' timed out", method)))??;

            responses.push(resp_val);
        }

        let _ = ws_stream.close(None).await;
        Ok(responses)
    }

    /// Captures a fresh live JPEG viewport frame and syncs the current URL & page title.
    pub async fn capture_frame(&self, instance_id: &str) -> AppResult<BrowserInstanceInfo> {
        let (port, _, _) = self.get_instance_meta(instance_id)?;
        let (ws_url, live_url, live_title) = self.active_page_target(port).await?;

        let responses = self
            .send_cdp(
                &ws_url,
                vec![(
                    "Page.captureScreenshot",
                    json!({
                        "format": "jpeg",
                        "quality": 70,
                        "fromSurface": true
                    }),
                )],
            )
            .await?;

        let screenshot_b64 = responses
            .first()
            .and_then(|r| r["result"]["data"].as_str())
            .map(String::from);

        let updated = {
            let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            let rb = guard
                .get_mut(instance_id)
                .ok_or_else(|| AppError::NotFound(format!("Browser instance '{}' not found", instance_id)))?;
            if let Some(u) = live_url.filter(|s| !s.is_empty() && s != "about:blank") {
                rb.info.current_url = u;
            }
            if let Some(t) = live_title.filter(|s| !s.is_empty()) {
                rb.info.page_title = t;
            }
            if screenshot_b64.is_some() {
                rb.info.last_screenshot_base64 = screenshot_b64;
            }
            rb.info.clone()
        };

        Ok(updated)
    }

    /// Navigates the active tab inside the embedded browser via CDP `Page.navigate` and captures a frame.
    pub async fn navigate(&self, instance_id: &str, url: &str) -> AppResult<BrowserInstanceInfo> {
        let (port, profile_id, agent_id) = self.get_instance_meta(instance_id)?;
        let trimmed = url.trim();
        let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else if trimmed.contains('.') && !trimmed.contains(' ') {
            format!("https://{}", trimmed)
        } else {
            format!(
                "https://www.google.com/search?q={}",
                trimmed.replace(' ', "+")
            )
        };

        let (ws_url, _, _) = self.active_page_target(port).await?;
        let _ = self
            .send_cdp(&ws_url, vec![("Page.navigate", json!({ "url": normalized }))])
            .await?;

        {
            let mut guard = self.instances.lock().map_err(|e| AppError::Browser(e.to_string()))?;
            if let Some(rb) = guard.get_mut(instance_id) {
                rb.info.current_url = normalized.clone();
            }
        }

        tokio::time::sleep(Duration::from_millis(650)).await;
        let updated = self.capture_frame(instance_id).await.unwrap_or_else(|_| {
            let guard = self.instances.lock().unwrap();
            guard.get(instance_id).unwrap().info.clone()
        });

        let _ = self.db.record_browser_history(&BrowserHistoryEntry {
            id: new_id(),
            profile_id,
            agent_id,
            project_id: None,
            url: updated.current_url.clone(),
            title: updated.page_title.clone(),
            visited_at: Utc::now(),
        });

        self.events.publish(AppEvent::BrowserUpdated {
            instance: updated.clone(),
        });
        Ok(updated)
    }

    /// Dispatches an interactive user or agent action into the embedded Chromium viewport.
    pub async fn perform_action(
        &self,
        instance_id: &str,
        action: BrowserAction,
    ) -> AppResult<BrowserInstanceInfo> {
        let (port, _, _) = self.get_instance_meta(instance_id)?;
        let (ws_url, _, _) = self.active_page_target(port).await?;

        match action {
            BrowserAction::Click { x_ratio, y_ratio } => {
                let x = (x_ratio.clamp(0.0, 1.0) * VIEWPORT_WIDTH).round();
                let y = (y_ratio.clamp(0.0, 1.0) * VIEWPORT_HEIGHT).round();
                self.send_cdp(
                    &ws_url,
                    vec![
                        ("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y })),
                        ("Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1 })),
                        ("Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1 })),
                    ],
                )
                .await?;
            }
            BrowserAction::TypeText { text } => {
                self.send_cdp(&ws_url, vec![("Input.insertText", json!({ "text": text }))])
                    .await?;
            }
            BrowserAction::PressKey { key } => {
                let (code, vk) = match key.as_str() {
                    "Enter" => ("Enter", 13),
                    "Backspace" => ("Backspace", 8),
                    "Tab" => ("Tab", 9),
                    "Escape" => ("Escape", 27),
                    "ArrowDown" => ("ArrowDown", 40),
                    "ArrowUp" => ("ArrowUp", 38),
                    _ => (key.as_str(), 0),
                };
                self.send_cdp(
                    &ws_url,
                    vec![
                        ("Input.dispatchKeyEvent", json!({ "type": "rawKeyDown", "key": key, "code": code, "windowsVirtualKeyCode": vk })),
                        ("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": key, "code": code, "windowsVirtualKeyCode": vk })),
                    ],
                )
                .await?;
            }
            BrowserAction::Scroll { delta_y } => {
                self.send_cdp(
                    &ws_url,
                    vec![(
                        "Input.dispatchMouseEvent",
                        json!({
                            "type": "mouseWheel",
                            "x": VIEWPORT_WIDTH / 2.0,
                            "y": VIEWPORT_HEIGHT / 2.0,
                            "deltaX": 0,
                            "deltaY": delta_y
                        }),
                    )],
                )
                .await?;
            }
            BrowserAction::Back => {
                let hist = self.send_cdp(&ws_url, vec![("Page.getNavigationHistory", json!({}))]).await?;
                if let Some(res) = hist.first().map(|v| &v["result"]) {
                    let idx = res["currentIndex"].as_i64().unwrap_or(0);
                    if idx > 0 {
                        if let Some(entry_id) = res["entries"][(idx - 1) as usize]["id"].as_i64() {
                            let _ = self.send_cdp(&ws_url, vec![("Page.navigateToHistoryEntry", json!({ "entryId": entry_id }))]).await;
                        }
                    }
                }
            }
            BrowserAction::Forward => {
                let hist = self.send_cdp(&ws_url, vec![("Page.getNavigationHistory", json!({}))]).await?;
                if let Some(res) = hist.first().map(|v| &v["result"]) {
                    let idx = res["currentIndex"].as_i64().unwrap_or(0) as usize;
                    if let Some(entries) = res["entries"].as_array() {
                        if idx + 1 < entries.len() {
                            if let Some(entry_id) = entries[idx + 1]["id"].as_i64() {
                                let _ = self.send_cdp(&ws_url, vec![("Page.navigateToHistoryEntry", json!({ "entryId": entry_id }))]).await;
                            }
                        }
                    }
                }
            }
            BrowserAction::Reload => {
                self.send_cdp(&ws_url, vec![("Page.reload", json!({}))]).await?;
            }
        }

        tokio::time::sleep(Duration::from_millis(320)).await;
        self.capture_frame(instance_id).await
    }

    /// Fetches live tab metadata from Chromium's CDP `/json/list` endpoint.
    pub async fn inspect_tabs(&self, instance_id: &str) -> AppResult<Value> {
        let (port, _, _) = self.get_instance_meta(instance_id)?;
        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
        let resp = self
            .http
            .get(&endpoint)
            .send()
            .await
            .map_err(|e| AppError::Browser(format!("CDP inspection failed: {}", e)))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| AppError::Browser(format!("Invalid CDP JSON: {}", e)))?;
        Ok(val)
    }
}
