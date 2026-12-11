export type PermissionLevel =
  | 'conversation_only'
  | 'read_only'
  | 'browser_interaction'
  | 'workspace_write'
  | 'sensitive_with_approval';

export type ThinkingMode = 'instant' | 'balanced' | 'deep' | 'maximum';

export type SessionSharingMode =
  | 'isolated'
  | 'shared_session'
  | 'shared_auth_isolated_tabs'
  | 'read_only';

export type AgentStatus =
  | 'idle'
  | 'thinking'
  | 'running'
  | 'waiting'
  | 'needs_approval'
  | 'paused'
  | 'completed'
  | 'failed';

export interface AgentConfig {
  id: string;
  name: string;
  role: string;
  description: string;
  accent_color: string;
  system_prompt: string;
  provider_id: string;
  model_id: string;
  temperature: number;
  thinking_mode: ThinkingMode;
  permission_level: PermissionLevel;
  browser_profile_id: string;
  session_sharing_mode: SessionSharingMode;
  allowed_domains: string[];
  blocked_domains: string[];
  allowed_mcp_tools: string[];
  max_execution_secs: number;
  status: AgentStatus;
  current_task: string | null;
  current_url: string | null;
  current_action: string | null;
  is_builtin: boolean;
  created_at: string;
}

export interface BrowserProfile {
  id: string;
  name: string;
  purpose: string;
  data_dir: string;
  user_agent: string | null;
  proxy_url: string | null;
  sharing_mode: SessionSharingMode;
  authorized_agent_ids: string[];
  is_incognito: boolean;
  created_at: string;
}

export interface BrowserInstanceInfo {
  instance_id: string;
  profile_id: string;
  agent_id: string | null;
  debug_port: number;
  pid: number | null;
  current_url: string;
  page_title: string;
  status: string;
  last_screenshot_base64: string | null;
  started_at: string;
}

export interface ProviderConfig {
  id: string;
  name: string;
  kind: string;
  base_url: string;
  default_model: string;
  available_models: string[];
  enabled: boolean;
  is_local: boolean;
  is_agent_runtime: boolean;
  has_api_key: boolean;
  timeout_secs: number;
  created_at: string;
}

export interface ProviderHealth {
  provider_id: string;
  ok: boolean;
  message: string;
  discovered_models: string[];
}

export interface McpServerConfig {
  id: string;
  name: string;
  transport: string;
  endpoint_or_command: string;
  args: string[];
  enabled: boolean;
  status: string;
  tools_count: number;
}

export interface McpToolSpec {
  name: string;
  category: string;
  description: string;
  min_permission: PermissionLevel;
  requires_approval: boolean;
}

export interface Project {
  id: string;
  name: string;
  description: string;
  default_provider_id: string | null;
  created_at: string;
}

export interface Conversation {
  id: string;
  project_id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

export interface ChatMessage {
  id: string;
  conversation_id: string;
  role: string;
  agent_id: string | null;
  agent_name: string | null;
  content: string;
  plan_json: string | null;
  created_at: string;
}

export interface CredentialMetadata {
  id: string;
  label: string;
  domain: string;
  username: string;
  profile_id: string | null;
  authorized_agent_ids: string[];
  created_at: string;
}

export interface AuditLogEntry {
  id: string;
  actor_type: string;
  actor_id: string;
  action: string;
  resource: string;
  decision: string;
  details: string;
  created_at: string;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_name: string;
  release_notes: string;
  html_url: string;
  download_url: string | null;
  asset_name: string | null;
  published_at: string | null;
}

export interface SystemStatus {
  app_version: string;
  data_dir: string;
  detected_browser: string | null;
  mcp_server_url: string;
  active_browsers: number;
  total_agents: number;
}
