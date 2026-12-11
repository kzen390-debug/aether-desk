import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AgentConfig,
  AuditLogEntry,
  AutoConfigReport,
  BrowserAction,
  BrowserInstanceInfo,
  BrowserProfile,
  ChatMessage,
  Conversation,
  CredentialMetadata,
  McpServerConfig,
  McpToolSpec,
  Project,
  ProviderConfig,
  ProviderHealth,
  SessionSharingMode,
  SystemStatus,
  ThinkingMode,
  UpdateInfo,
} from './types';

export const isTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function subscribeAetherEvents(
  handler: (event: { type: string; payload: any }) => void
): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  return listen<{ type: string; payload: any }>('aether-event', (e) => handler(e.payload));
}

export const api = {
  getSystemStatus: () => invoke<SystemStatus>('get_system_status'),
  listProjects: () => invoke<Project[]>('list_projects'),
  createProject: (name: string, description: string) =>
    invoke<Project>('create_project', { name, description }),
  listConversations: (projectId: string) =>
    invoke<Conversation[]>('list_conversations', { projectId }),
  createConversation: (projectId: string, title: string) =>
    invoke<Conversation>('create_conversation', { projectId, title }),
  listMessages: (conversationId: string) =>
    invoke<ChatMessage[]>('list_messages', { conversationId }),

  listAgents: () => invoke<AgentConfig[]>('list_agents'),
  saveAgent: (agent: AgentConfig, createDedicatedProfile: boolean) =>
    invoke<AgentConfig>('save_agent', { agent, createDedicatedProfile }),
  deleteAgent: (agentId: string) => invoke<void>('delete_agent', { agentId }),

  runAgentPrompt: (params: {
    conversationId: string;
    projectId: string;
    prompt: string;
    targetAgentId: string | null;
    thinkingMode: ThinkingMode;
    useBrowser: boolean;
    delegateAll: boolean;
  }) => invoke<ChatMessage>('run_agent_prompt', params),

  listBrowserProfiles: () => invoke<BrowserProfile[]>('list_browser_profiles'),
  createBrowserProfile: (
    name: string,
    purpose: string,
    sharingMode: SessionSharingMode,
    authorizedAgentIds: string[]
  ) =>
    invoke<BrowserProfile>('create_browser_profile', {
      name,
      purpose,
      sharingMode,
      authorizedAgentIds,
    }),
  listBrowserInstances: () => invoke<BrowserInstanceInfo[]>('list_browser_instances'),
  launchBrowser: (profileId: string, agentId: string | null, url: string | null) =>
    invoke<BrowserInstanceInfo>('launch_browser', { profileId, agentId, url }),
  navigateBrowser: (instanceId: string, url: string) =>
    invoke<BrowserInstanceInfo>('navigate_browser', { instanceId, url }),
  captureBrowserFrame: (instanceId: string) =>
    invoke<BrowserInstanceInfo>('capture_browser_frame', { instanceId }),
  browserAction: (instanceId: string, action: BrowserAction) =>
    invoke<BrowserInstanceInfo>('browser_action', { instanceId, action }),
  closeBrowser: (instanceId: string) => invoke<void>('close_browser', { instanceId }),

  listProviders: () => invoke<ProviderConfig[]>('list_providers'),
  saveProvider: (provider: ProviderConfig) => invoke<ProviderConfig>('save_provider', { provider }),
  saveProviderApiKey: (providerId: string, apiKey: string) =>
    invoke<void>('save_provider_api_key', { providerId, apiKey }),
  testProvider: (providerId: string) => invoke<ProviderHealth>('test_provider', { providerId }),
  autoConfigureAgents: (preferredProviderId: string | null) =>
    invoke<AutoConfigReport>('auto_configure_agents', { preferredProviderId }),

  listMcpServers: () => invoke<McpServerConfig[]>('list_mcp_servers'),
  saveMcpServer: (server: McpServerConfig) => invoke<McpServerConfig>('save_mcp_server', { server }),
  deleteMcpServer: (serverId: string) => invoke<void>('delete_mcp_server', { serverId }),
  testMcpServer: (serverId: string) => invoke<McpServerConfig>('test_mcp_server', { serverId }),
  listBuiltinMcpTools: () => invoke<McpToolSpec[]>('list_builtin_mcp_tools'),

  listCredentials: () => invoke<CredentialMetadata[]>('list_credentials'),
  saveCredential: (params: {
    label: string;
    domain: string;
    username: string;
    secretPassword: string;
    profileId: string | null;
    authorizedAgentIds: string[];
  }) => invoke<CredentialMetadata>('save_credential', params),
  listAuditLogs: () => invoke<AuditLogEntry[]>('list_audit_logs'),

  checkForUpdates: () => invoke<UpdateInfo>('check_for_updates'),
  downloadAndInstallUpdate: (downloadUrl: string, assetName: string) =>
    invoke<string>('download_and_install_update', { downloadUrl, assetName }),
};
