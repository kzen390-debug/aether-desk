use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Database error: {0}")]
    Database(String),
    #[error("Browser error: {0}")]
    Browser(String),
    #[error("Provider error: {0}")]
    Provider(String),
    #[error("Permission denied: {0}")]
    PermissionDenied(String),
    #[error("Credential vault error: {0}")]
    Vault(String),
    #[error("MCP error: {0}")]
    Mcp(String),
    #[error("Updater error: {0}")]
    Updater(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    ConversationOnly = 0,
    ReadOnly = 1,
    BrowserInteraction = 2,
    WorkspaceWrite = 3,
    SensitiveWithApproval = 4,
}

impl Default for PermissionLevel {
    fn default() -> Self {
        Self::BrowserInteraction
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    Instant,
    Balanced,
    Deep,
    Maximum,
}

impl Default for ThinkingMode {
    fn default() -> Self {
        Self::Balanced
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionSharingMode {
    Isolated,
    SharedSession,
    SharedAuthIsolatedTabs,
    ReadOnly,
}

impl Default for SessionSharingMode {
    fn default() -> Self {
        Self::Isolated
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Idle,
    Thinking,
    Running,
    Waiting,
    NeedsApproval,
    Paused,
    Completed,
    Failed,
}

impl Default for AgentStatus {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    pub role: String,
    pub description: String,
    pub accent_color: String,
    pub system_prompt: String,
    pub provider_id: String,
    pub model_id: String,
    pub temperature: f32,
    pub thinking_mode: ThinkingMode,
    pub permission_level: PermissionLevel,
    pub browser_profile_id: String,
    pub session_sharing_mode: SessionSharingMode,
    pub allowed_domains: Vec<String>,
    pub blocked_domains: Vec<String>,
    pub allowed_mcp_tools: Vec<String>,
    pub max_execution_secs: u64,
    pub status: AgentStatus,
    pub current_task: Option<String>,
    pub current_url: Option<String>,
    pub current_action: Option<String>,
    pub is_builtin: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserProfile {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub data_dir: String,
    pub user_agent: Option<String>,
    pub proxy_url: Option<String>,
    pub sharing_mode: SessionSharingMode,
    pub authorized_agent_ids: Vec<String>,
    pub is_incognito: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserInstanceInfo {
    pub instance_id: String,
    pub profile_id: String,
    pub agent_id: Option<String>,
    pub debug_port: u16,
    pub pid: Option<u32>,
    pub current_url: String,
    pub page_title: String,
    pub status: String,
    pub last_screenshot_base64: Option<String>,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserHistoryEntry {
    pub id: String,
    pub profile_id: String,
    pub agent_id: Option<String>,
    pub project_id: Option<String>,
    pub url: String,
    pub title: String,
    pub visited_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    Groq,
    DeepSeek,
    Mistral,
    Together,
    Fireworks,
    Cerebras,
    Ollama,
    LmStudio,
    CustomOpenAi,
    KiloCode,
    OpenCode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub default_model: String,
    pub available_models: Vec<String>,
    pub enabled: bool,
    pub is_local: bool,
    pub is_agent_runtime: bool,
    pub has_api_key: bool,
    pub timeout_secs: u64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: String,
    pub endpoint_or_command: String,
    pub args: Vec<String>,
    pub enabled: bool,
    pub status: String,
    pub tools_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolSpec {
    pub name: String,
    pub category: String,
    pub description: String,
    pub min_permission: PermissionLevel,
    pub requires_approval: bool,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_provider_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub content: String,
    pub plan_json: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Planning,
    Running,
    Waiting,
    Reviewing,
    Completed,
    Failed,
    Cancelled,
    Paused,
    NeedsApproval,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTask {
    pub id: String,
    pub parent_task_id: Option<String>,
    pub project_id: String,
    pub agent_id: String,
    pub title: String,
    pub description: String,
    pub status: TaskStatus,
    pub result: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialMetadata {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub username: String,
    pub profile_id: Option<String>,
    pub authorized_agent_ids: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: String,
    pub actor_type: String,
    pub actor_id: String,
    pub action: String,
    pub resource: String,
    pub decision: String,
    pub details: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_notes: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum AppEvent {
    AgentStatusChanged {
        agent_id: String,
        status: AgentStatus,
        current_task: Option<String>,
        current_action: Option<String>,
    },
    AgentLog {
        agent_id: String,
        agent_name: String,
        message: String,
        timestamp: DateTime<Utc>,
    },
    BrowserUpdated {
        instance: BrowserInstanceInfo,
    },
    BrowserClosed {
        instance_id: String,
        profile_id: String,
    },
    TaskUpdated {
        task: AgentTask,
    },
    ChatMessageAdded {
        message: ChatMessage,
    },
    McpToolInvoked {
        tool_name: String,
        agent_id: String,
        allowed: bool,
    },
    ApprovalRequested {
        approval_id: String,
        agent_id: String,
        action: String,
        reason: String,
    },
    UpdateProgress {
        downloaded_bytes: u64,
        total_bytes: u64,
        percent: f32,
        stage: String,
    },
}

#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<AppEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity);
        Self { sender }
    }

    pub fn publish(&self, event: AppEvent) {
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.sender.subscribe()
    }
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn app_data_root() -> std::path::PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("AetherDesk")
}
