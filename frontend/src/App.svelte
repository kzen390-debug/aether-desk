<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { api, isTauri, subscribeAetherEvents } from './lib/api';
  import type {
    AgentConfig,
    AuditLogEntry,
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
  } from './lib/types';

  type Page =
    | 'command'
    | 'chat'
    | 'agents'
    | 'providers'
    | 'mcp'
    | 'profiles'
    | 'settings';

  let activePage: Page = 'command';
  let dockTab: 'orchestration' | 'mcp' | 'sessions' | 'logs' = 'orchestration';

  let status: SystemStatus | null = null;
  let projects: Project[] = [];
  let activeProjectId = 'proj-default';
  let conversations: Conversation[] = [];
  let activeConversationId = 'conv-welcome';
  let messages: ChatMessage[] = [];

  let agents: AgentConfig[] = [];
  let profiles: BrowserProfile[] = [];
  let instances: BrowserInstanceInfo[] = [];
  let providers: ProviderConfig[] = [];
  let mcpServers: McpServerConfig[] = [];
  let mcpTools: McpToolSpec[] = [];
  let credentials: CredentialMetadata[] = [];
  let auditLogs: AuditLogEntry[] = [];

  let liveLogs: Array<{ time: string; agent: string; message: string }> = [];
  let urlInputs: Record<string, string> = {};

  let promptText = '';
  let selectedAgentId = 'agent-main';
  let thinkingMode: ThinkingMode = 'balanced';
  let useBrowser = true;
  let delegateAll = false;
  let isRunning = false;

  let editingAgent: AgentConfig | null = null;
  let createDedicatedProfile = true;

  let apiKeyInputs: Record<string, string> = {};
  let providerHealthMap: Record<string, ProviderHealth> = {};

  let newProfileName = '';
  let newProfilePurpose = '';
  let newProfileSharing: SessionSharingMode = 'isolated';

  let credLabel = '';
  let credDomain = '';
  let credUsername = '';
  let credPassword = '';

  let updateInfo: UpdateInfo | null = null;
  let checkingUpdate = false;
  let updatingNow = false;
  let updateProgress = 0;
  let updateStage = '';
  let toastMessage = '';

  let unlisten: (() => void) | null = null;

  function showToast(msg: string) {
    toastMessage = msg;
    setTimeout(() => {
      if (toastMessage === msg) toastMessage = '';
    }, 4500);
  }

  async function refreshAll() {
    if (!isTauri()) return;
    try {
      const [st, projs, ags, profs, insts, provs, mcps, tools, creds, audits] = await Promise.all([
        api.getSystemStatus(),
        api.listProjects(),
        api.listAgents(),
        api.listBrowserProfiles(),
        api.listBrowserInstances(),
        api.listProviders(),
        api.listMcpServers(),
        api.listBuiltinMcpTools(),
        api.listCredentials(),
        api.listAuditLogs(),
      ]);
      status = st;
      projects = projs;
      if (projs.length > 0 && !projs.some((p) => p.id === activeProjectId)) {
        activeProjectId = projs[0].id;
      }
      agents = ags;
      profiles = profs;
      instances = insts;
      providers = provs;
      mcpServers = mcps;
      mcpTools = tools;
      credentials = creds;
      auditLogs = audits;

      for (const a of agents) {
        if (!urlInputs[a.id]) {
          urlInputs[a.id] = a.current_url || 'https://www.google.com';
        }
      }

      const convs = await api.listConversations(activeProjectId);
      conversations = convs;
      if (convs.length > 0) {
        if (!convs.some((c) => c.id === activeConversationId)) {
          activeConversationId = convs[0].id;
        }
        messages = await api.listMessages(activeConversationId);
      }
    } catch (e) {
      showToast(`Load error: ${e}`);
    }
  }

  onMount(async () => {
    await refreshAll();
    unlisten = await subscribeAetherEvents((ev) => {
      if (ev.type === 'AgentStatusChanged') {
        agents = agents.map((a) =>
          a.id === ev.payload.agent_id
            ? {
                ...a,
                status: ev.payload.status,
                current_task: ev.payload.current_task,
                current_action: ev.payload.current_action,
              }
            : a
        );
      } else if (ev.type === 'AgentLog') {
        liveLogs = [
          {
            time: new Date(ev.payload.timestamp).toLocaleTimeString(),
            agent: ev.payload.agent_name,
            message: ev.payload.message,
          },
          ...liveLogs.slice(0, 49),
        ];
      } else if (ev.type === 'BrowserUpdated') {
        const inst: BrowserInstanceInfo = ev.payload.instance;
        const exists = instances.some((i) => i.instance_id === inst.instance_id);
        instances = exists
          ? instances.map((i) => (i.instance_id === inst.instance_id ? inst : i))
          : [...instances, inst];
      } else if (ev.type === 'BrowserClosed') {
        instances = instances.filter((i) => i.instance_id !== ev.payload.instance_id);
      } else if (ev.type === 'ChatMessageAdded') {
        const msg: ChatMessage = ev.payload.message;
        if (msg.conversation_id === activeConversationId && !messages.some((m) => m.id === msg.id)) {
          messages = [...messages, msg];
        }
      } else if (ev.type === 'UpdateProgress') {
        updateProgress = Math.round(ev.payload.percent || 0);
        updateStage = ev.payload.stage || '';
      }
    });

    if (isTauri()) {
      api
        .checkForUpdates()
        .then((info) => (updateInfo = info))
        .catch(() => {});
    }
  });

  onDestroy(() => {
    if (unlisten) unlisten();
  });

  function getAgentBrowser(agent: AgentConfig): BrowserInstanceInfo | undefined {
    return instances.find((i) => i.profile_id === agent.browser_profile_id);
  }

  function getProfileName(profileId: string): string {
    return profiles.find((p) => p.id === profileId)?.name || profileId;
  }

  async function handleLaunchAgentBrowser(agent: AgentConfig) {
    try {
      const targetUrl = urlInputs[agent.id] || agent.current_url || 'https://www.google.com';
      await api.launchBrowser(agent.browser_profile_id, agent.id, targetUrl);
      showToast(`Launched ${agent.name}'s persistent browser`);
      instances = await api.listBrowserInstances();
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function handleNavigateAgentBrowser(agent: AgentConfig) {
    const inst = getAgentBrowser(agent);
    const targetUrl = urlInputs[agent.id] || 'https://www.google.com';
    if (!inst) {
      await handleLaunchAgentBrowser(agent);
      return;
    }
    try {
      await api.navigateBrowser(inst.instance_id, targetUrl);
      showToast(`Navigated ${agent.name} to ${targetUrl}`);
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function handleCloseBrowser(instanceId: string) {
    try {
      await api.closeBrowser(instanceId);
      instances = await api.listBrowserInstances();
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function handleRunPrompt(runAll = false) {
    if (!promptText.trim() || isRunning) return;
    isRunning = true;
    const text = promptText.trim();
    promptText = '';
    try {
      await api.runAgentPrompt({
        conversationId: activeConversationId,
        projectId: activeProjectId,
        prompt: text,
        targetAgentId: runAll ? null : selectedAgentId,
        thinkingMode: runAll ? 'maximum' : thinkingMode,
        useBrowser,
        delegateAll: runAll || delegateAll,
      });
      messages = await api.listMessages(activeConversationId);
      auditLogs = await api.listAuditLogs();
      if (activePage === 'command') {
        showToast(runAll ? 'All agents completed execution' : 'Agent completed response');
      }
    } catch (e) {
      showToast(`Execution error: ${e}`);
    } finally {
      isRunning = false;
    }
  }

  function openNewAgentForm() {
    createDedicatedProfile = true;
    editingAgent = {
      id: '',
      name: '',
      role: 'Specialist',
      description: 'Custom agent with its own persistent browser and model configuration',
      accent_color: '#38bdf8',
      system_prompt: 'You are a helpful specialist agent inside Aether Desk.',
      provider_id: providers[0]?.id || 'prov-openrouter',
      model_id: providers[0]?.default_model || 'anthropic/claude-3.7-sonnet',
      temperature: 0.3,
      thinking_mode: 'balanced',
      permission_level: 'browser_interaction',
      browser_profile_id: '',
      session_sharing_mode: 'isolated',
      allowed_domains: [],
      blocked_domains: [],
      allowed_mcp_tools: ['browser.*', 'memory.search'],
      max_execution_secs: 180,
      status: 'idle',
      current_task: null,
      current_url: 'https://www.google.com',
      current_action: null,
      is_builtin: false,
      created_at: new Date().toISOString(),
    };
  }

  function openEditAgent(a: AgentConfig) {
    createDedicatedProfile = false;
    editingAgent = { ...a };
  }

  async function saveEditingAgent() {
    if (!editingAgent || !editingAgent.name.trim()) return;
    try {
      await api.saveAgent(editingAgent, createDedicatedProfile);
      editingAgent = null;
      await refreshAll();
      showToast('Agent saved with its own browser & model configuration');
    } catch (e) {
      showToast(`Save failed: ${e}`);
    }
  }

  async function handleSaveApiKey(providerId: string) {
    const key = (apiKeyInputs[providerId] || '').trim();
    if (!key) return;
    try {
      await api.saveProviderApiKey(providerId, key);
      apiKeyInputs[providerId] = '';
      await refreshAll();
      showToast('API key encrypted in OS Credential Vault');
    } catch (e) {
      showToast(`Key save error: ${e}`);
    }
  }

  async function handleTestProvider(providerId: string) {
    try {
      const res = await api.testProvider(providerId);
      providerHealthMap = { ...providerHealthMap, [providerId]: res };
      await refreshAll();
      showToast(res.message);
    } catch (e) {
      showToast(`Test error: ${e}`);
    }
  }

  async function handleCreateProfile() {
    if (!newProfileName.trim()) return;
    try {
      await api.createBrowserProfile(
        newProfileName.trim(),
        newProfilePurpose.trim() || 'Persistent browser workspace',
        newProfileSharing,
        []
      );
      newProfileName = '';
      newProfilePurpose = '';
      await refreshAll();
      showToast('Persistent browser profile created');
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function handleSaveCredential() {
    if (!credLabel.trim() || !credDomain.trim() || !credPassword.trim()) return;
    try {
      await api.saveCredential({
        label: credLabel.trim(),
        domain: credDomain.trim(),
        username: credUsername.trim(),
        secretPassword: credPassword,
        profileId: null,
        authorizedAgentIds: [],
      });
      credLabel = '';
      credDomain = '';
      credUsername = '';
      credPassword = '';
      await refreshAll();
      showToast('Credential encrypted in OS Keychain (never exposed to agents)');
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function handleCheckUpdates() {
    checkingUpdate = true;
    try {
      updateInfo = await api.checkForUpdates();
      showToast(
        updateInfo.update_available
          ? `Update v${updateInfo.latest_version} is available!`
          : `Aether Desk v${updateInfo.current_version} is up to date.`
      );
    } catch (e) {
      showToast(`Update check failed: ${e}`);
    } finally {
      checkingUpdate = false;
    }
  }

  async function handleInstallUpdate() {
    if (!updateInfo?.download_url || !updateInfo?.asset_name) return;
    updatingNow = true;
    updateProgress = 0;
    try {
      await api.downloadAndInstallUpdate(updateInfo.download_url, updateInfo.asset_name);
      showToast('Installer launched! Follow the prompt to complete the update.');
    } catch (e) {
      showToast(`Update failed: ${e}`);
    } finally {
      updatingNow = false;
    }
  }

  $: gridAgents = agents.filter((a) => a.id !== 'agent-main').slice(0, 4);
  $: runningCount = agents.filter((a) => a.status === 'running' || a.status === 'thinking').length;
</script>

<div class="app-shell">
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-orb">Æ</div>
      <div>
        <div class="brand-title">Aether Desk</div>
        <div class="brand-sub">v{status?.app_version || '1.0.0'} • Rust Native</div>
      </div>
    </div>

    <nav class="nav-list">
      <button class="nav-item" class:active={activePage === 'command'} on:click={() => (activePage = 'command')}>
        <span>Command Center</span>
        <span class="badge purple">{instances.length}</span>
      </button>
      <button class="nav-item" class:active={activePage === 'chat'} on:click={() => (activePage = 'chat')}>
        <span>AI Chat</span>
        <span class="badge">{messages.length}</span>
      </button>
      <button class="nav-item" class:active={activePage === 'agents'} on:click={() => (activePage = 'agents')}>
        <span>Agents</span>
        <span class="badge">{agents.length}</span>
      </button>
      <button class="nav-item" class:active={activePage === 'providers'} on:click={() => (activePage = 'providers')}>
        <span>AI Providers</span>
        <span class="badge">{providers.filter((p) => p.has_api_key || p.is_local).length}</span>
      </button>
      <button class="nav-item" class:active={activePage === 'mcp'} on:click={() => (activePage = 'mcp')}>
        <span>MCP Gateway</span>
        <span class="badge green">Live</span>
      </button>
      <button class="nav-item" class:active={activePage === 'profiles'} on:click={() => (activePage = 'profiles')}>
        <span>Profiles & Vault</span>
        <span class="badge">{profiles.length}</span>
      </button>
      <button class="nav-item" class:active={activePage === 'settings'} on:click={() => (activePage = 'settings')}>
        <span>Settings & Updates</span>
        {#if updateInfo?.update_available}
          <span class="badge orange">New</span>
        {/if}
      </button>
    </nav>

    <div class="sidebar-section">
      <div class="section-label">
        <span>Active Agents</span>
        <span style="color: #4ade80;">{runningCount} running</span>
      </div>
      {#each agents.slice(0, 5) as agent}
        <div class="agent-mini-row">
          <span
            class="dot"
            class:pulse={agent.status === 'running' || agent.status === 'thinking'}
            style="background: {agent.accent_color};"
          ></span>
          <div style="min-width: 0; flex: 1;">
            <div style="font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;">
              {agent.name}
            </div>
            <div style="font-size: 11px; color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;">
              {agent.current_action || agent.status}
            </div>
          </div>
        </div>
      {/each}
    </div>
  </aside>

  <div class="main-col">
    <header class="topbar">
      <div class="topbar-left">
        <select bind:value={activeProjectId} on:change={refreshAll} style="min-width: 190px; font-weight: 600;">
          {#each projects as p}
            <option value={p.id}>{p.name}</option>
          {/each}
        </select>
        <span class="badge {status?.detected_browser ? 'green' : 'orange'}">
          {status?.detected_browser ? 'Chromium Ready' : 'No Chromium Detected'}
        </span>
        <span class="badge purple">MCP :7337</span>
      </div>

      <div class="topbar-right">
        {#if updateInfo?.update_available}
          <button class="btn-secondary" on:click={() => (activePage = 'settings')}>
            Update v{updateInfo.latest_version} Ready
          </button>
        {/if}
        <button class="btn-secondary" on:click={openNewAgentForm}>+ New Agent</button>
        <button class="btn-primary" disabled={isRunning} on:click={() => handleRunPrompt(true)}>
          {isRunning ? 'Running...' : 'Run All Agents ▶'}
        </button>
      </div>
    </header>

    {#if toastMessage}
      <div style="padding: 8px 20px; background: rgba(139,92,246,0.18); border-bottom: 1px solid rgba(139,92,246,0.35); font-size: 12.5px;">
        {toastMessage}
      </div>
    {/if}

    <main class="workspace-body">
      {#if activePage === 'command'}
        <div class="agent-strip">
          {#each gridAgents as agent}
            <button class="agent-pill" on:click={() => openEditAgent(agent)}>
              <span class="dot" style="background: {agent.accent_color}; width: 11px; height: 11px;"></span>
              <div style="min-width: 0; flex: 1;">
                <div style="font-weight: 700; display: flex; justify-content: space-between;">
                  <span>{agent.name}</span>
                  <span style="font-size: 10.5px; color: var(--text-muted);">{agent.model_id.split('/').pop()}</span>
                </div>
                <div style="font-size: 11.5px; color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;">
                  {agent.current_action || `Profile: ${getProfileName(agent.browser_profile_id)}`}
                </div>
              </div>
            </button>
          {/each}
        </div>

        <div class="browser-grid">
          {#each gridAgents as agent}
            {@const inst = getAgentBrowser(agent)}
            <div class="browser-card" style="border-color: {inst ? agent.accent_color + '66' : 'var(--border-subtle)'};">
              <div class="browser-card-header">
                <div style="display: flex; align-items: center; gap: 8px;">
                  <span class="dot" style="background: {agent.accent_color};"></span>
                  <strong>{agent.name}</strong>
                  <span class="badge">{agent.session_sharing_mode.replaceAll('_', ' ')}</span>
                </div>
                <div style="display: flex; gap: 6px;">
                  {#if inst}
                    <span class="badge green">CDP :{inst.debug_port}</span>
                    <button class="btn-secondary" style="padding: 3px 8px; font-size: 11px;" on:click={() => handleCloseBrowser(inst.instance_id)}>
                      Stop
                    </button>
                  {:else}
                    <button class="btn-secondary" style="padding: 3px 9px; font-size: 11px;" on:click={() => handleLaunchAgentBrowser(agent)}>
                      Launch Browser
                    </button>
                  {/if}
                </div>
              </div>

              <div class="browser-url-bar">
                <input
                  type="text"
                  bind:value={urlInputs[agent.id]}
                  placeholder="https://..."
                  on:keydown={(e) => e.key === 'Enter' && handleNavigateAgentBrowser(agent)}
                />
                <button class="btn-secondary" style="padding: 5px 10px;" on:click={() => handleNavigateAgentBrowser(agent)}>
                  Go
                </button>
              </div>

              <div class="browser-viewport">
                <div>
                  <div style="font-size: 12px; color: var(--text-muted); margin-bottom: 6px;">
                    Dedicated Persistent Profile: <strong style="color: var(--text-primary);">{getProfileName(agent.browser_profile_id)}</strong>
                  </div>
                  <div style="font-size: 12.5px; color: var(--text-secondary);">
                    {agent.description}
                  </div>
                </div>
                <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px;">
                  <span class="badge" style="border: 1px solid {agent.accent_color}55; color: #fff;">
                    {agent.name}: {agent.current_action || (inst ? 'Browser active' : 'Standing by')}
                  </span>
                  <span style="font-size: 11px; color: var(--text-muted);">
                    Model: {agent.model_id}
                  </span>
                </div>
              </div>
            </div>
          {/each}
        </div>

        <div class="dock-grid">
          <div class="panel-card">
            <div class="tab-row">
              <button class="tab-btn" class:active={dockTab === 'orchestration'} on:click={() => (dockTab = 'orchestration')}>
                Agent Orchestration
              </button>
              <button class="tab-btn" class:active={dockTab === 'mcp'} on:click={() => (dockTab = 'mcp')}>
                MCP & Tools ({mcpTools.length})
              </button>
              <button class="tab-btn" class:active={dockTab === 'sessions'} on:click={() => (dockTab = 'sessions')}>
                Cookies & Sessions
              </button>
              <button class="tab-btn" class:active={dockTab === 'logs'} on:click={() => (dockTab = 'logs')}>
                Live Logs ({liveLogs.length})
              </button>
            </div>

            {#if dockTab === 'orchestration'}
              <div style="display: flex; flex-direction: column; gap: 10px;">
                <textarea
                  rows="3"
                  bind:value={promptText}
                  placeholder="Task for your agents... e.g., Research the latest Rust desktop frameworks, compare them, and create a recommendation."
                  on:keydown={(e) => {
                    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) handleRunPrompt(false);
                  }}
                ></textarea>
                <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px;">
                  <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                    <select bind:value={selectedAgentId}>
                      {#each agents as a}
                        <option value={a.id}>{a.name} ({a.role})</option>
                      {/each}
                    </select>
                    <select bind:value={thinkingMode}>
                      <option value="instant">Instant</option>
                      <option value="balanced">Balanced</option>
                      <option value="deep">Deep</option>
                      <option value="maximum">Maximum (Multi-Agent)</option>
                    </select>
                    <label style="display: inline-flex; align-items: center; gap: 5px; font-size: 12px; color: var(--text-secondary);">
                      <input type="checkbox" bind:checked={useBrowser} /> Use Browser
                    </label>
                    <label style="display: inline-flex; align-items: center; gap: 5px; font-size: 12px; color: var(--text-secondary);">
                      <input type="checkbox" bind:checked={delegateAll} /> Parallel Team
                    </label>
                  </div>
                  <button class="btn-primary" disabled={isRunning} on:click={() => handleRunPrompt(false)}>
                    {isRunning ? 'Executing...' : 'Run ▶'}
                  </button>
                </div>
              </div>
            {:else if dockTab === 'mcp'}
              <div style="display: grid; grid-template-columns: repeat(2, 1fr); gap: 8px;">
                {#each mcpTools as tool}
                  <div style="padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: 8px;">
                    <div style="font-weight: 600; font-size: 12.5px;">{tool.name}</div>
                    <div style="font-size: 11.5px; color: var(--text-muted);">{tool.description}</div>
                  </div>
                {/each}
              </div>
            {:else if dockTab === 'sessions'}
              <div style="display: flex; flex-direction: column; gap: 8px;">
                {#each profiles as p}
                  <div style="display: flex; justify-content: space-between; align-items: center; padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: 8px;">
                    <div>
                      <strong>{p.name}</strong>
                      <div style="font-size: 11.5px; color: var(--text-muted);">{p.purpose}</div>
                    </div>
                    <span class="badge purple">{p.sharing_mode.replaceAll('_', ' ')}</span>
                  </div>
                {/each}
              </div>
            {:else}
              <div style="max-height: 150px; overflow-y: auto; display: flex; flex-direction: column; gap: 6px; font-family: monospace; font-size: 12px;">
                {#if liveLogs.length === 0}
                  <div style="color: var(--text-muted);">No live agent events yet. Launch a browser or run a task to see real-time Rust orchestration logs.</div>
                {:else}
                  {#each liveLogs as log}
                    <div><span style="color: var(--text-muted);">[{log.time}]</span> <strong style="color: var(--accent-cyan);">{log.agent}</strong>: {log.message}</div>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>

          <div class="panel-card" style="display: flex; flex-direction: column; justify-content: space-between;">
            <div>
              <div class="section-label"><span>Shared Resources</span></div>
              <div style="display: flex; flex-direction: column; gap: 8px; font-size: 12.5px;">
                <div style="display: flex; justify-content: space-between;"><span>✓ Persistent Profiles</span><strong>{profiles.length}</strong></div>
                <div style="display: flex; justify-content: space-between;"><span>✓ OS Credential Vault</span><span style="color: #4ade80;">Encrypted</span></div>
                <div style="display: flex; justify-content: space-between;"><span>✓ Built-in MCP Server</span><span style="color: #4ade80;">:7337</span></div>
                <div style="display: flex; justify-content: space-between;"><span>✓ Kilo & OpenCode</span><span style="color: #c4b5fd;">Ready</span></div>
                <div style="display: flex; justify-content: space-between;"><span>✓ Audit Entries</span><strong>{auditLogs.length}</strong></div>
              </div>
            </div>
            <button class="btn-secondary" style="margin-top: 12px; justify-content: center;" on:click={() => (activePage = 'profiles')}>
              Manage Sessions & Vault →
            </button>
          </div>
        </div>

      {:else if activePage === 'chat'}
        <div class="panel-card" style="flex: 1; display: flex; flex-direction: column; gap: 12px; min-height: 0;">
          <div style="display: flex; justify-content: space-between; align-items: center;">
            <div>
              <h2 style="font-size: 16px;">Conversation Workspace</h2>
              <div style="font-size: 12px; color: var(--text-muted);">ChatGPT-style main assistant backed by Rust multi-agent orchestration</div>
            </div>
            <select bind:value={selectedAgentId}>
              {#each agents as a}
                <option value={a.id}>{a.name} — {a.model_id}</option>
              {/each}
            </select>
          </div>

          <div class="chat-feed">
            {#if messages.length === 0}
              <div style="color: var(--text-muted); margin: auto; text-align: center; max-width: 440px;">
                Start a conversation with Aether Desk. Configure your BYOK key in <strong>AI Providers</strong> (or run <strong>Ollama</strong> locally), then delegate tasks across agents with their own persistent browsers.
              </div>
            {:else}
              {#each messages as m}
                <div class="chat-bubble {m.role === 'user' ? 'user' : 'assistant'}">
                  <div style="font-size: 11px; color: var(--text-muted); margin-bottom: 4px; font-weight: 600;">
                    {m.role === 'user' ? 'You' : m.agent_name || 'Main Assistant'}
                  </div>
                  <div>{m.content}</div>
                </div>
              {/each}
            {/if}
          </div>

          <div style="display: flex; gap: 8px;">
            <input
              type="text"
              style="flex: 1;"
              bind:value={promptText}
              placeholder="Ask Aether Desk..."
              on:keydown={(e) => e.key === 'Enter' && handleRunPrompt(false)}
            />
            <button class="btn-primary" disabled={isRunning} on:click={() => handleRunPrompt(false)}>
              {isRunning ? 'Thinking...' : 'Send ↑'}
            </button>
          </div>
        </div>

      {:else if activePage === 'agents'}
        <div style="display: flex; justify-content: space-between; align-items: center;">
          <div>
            <h2 style="font-size: 17px;">Agents Studio</h2>
            <div style="font-size: 12.5px; color: var(--text-secondary);">
              Each agent has its own persistent browser profile, AI provider & model, thinking mode, and permission level.
            </div>
          </div>
          <button class="btn-primary" on:click={openNewAgentForm}>+ Create Custom Agent</button>
        </div>

        <div class="cards-grid">
          {#each agents as agent}
            <div class="panel-card" style="display: flex; flex-direction: column; gap: 10px;">
              <div style="display: flex; justify-content: space-between; align-items: center;">
                <div style="display: flex; align-items: center; gap: 8px;">
                  <span class="dot" style="background: {agent.accent_color}; width: 10px; height: 10px;"></span>
                  <strong>{agent.name}</strong>
                </div>
                <span class="badge">{agent.role}</span>
              </div>
              <div style="font-size: 12.5px; color: var(--text-secondary);">{agent.description}</div>
              <div style="font-size: 12px; color: var(--text-muted); display: flex; flex-direction: column; gap: 3px;">
                <div>Model: <strong style="color: var(--text-primary);">{agent.model_id}</strong></div>
                <div>Browser Profile: <strong style="color: var(--text-primary);">{getProfileName(agent.browser_profile_id)}</strong></div>
                <div>Session Mode: <strong style="color: var(--text-primary);">{agent.session_sharing_mode.replaceAll('_', ' ')}</strong></div>
                <div>Permissions: <strong style="color: var(--text-primary);">{agent.permission_level.replaceAll('_', ' ')}</strong></div>
              </div>
              <div style="display: flex; gap: 8px; margin-top: auto;">
                <button class="btn-secondary" on:click={() => openEditAgent(agent)}>Configure</button>
                <button class="btn-secondary" on:click={() => handleLaunchAgentBrowser(agent)}>Open Browser</button>
              </div>
            </div>
          {/each}
        </div>

      {:else if activePage === 'providers'}
        <div>
          <h2 style="font-size: 17px;">AI Providers & Coding Agent Runtimes</h2>
          <div style="font-size: 12.5px; color: var(--text-secondary);">
            BYOK keys are stored in your OS Credential Vault (never plaintext in SQLite). Supports OpenRouter, OpenAI, Anthropic, Gemini, Ollama, Kilo Code, and OpenCode.
          </div>
        </div>

        <div class="cards-grid">
          {#each providers as p}
            <div class="panel-card" style="display: flex; flex-direction: column; gap: 10px;">
              <div style="display: flex; justify-content: space-between; align-items: center;">
                <strong>{p.name}</strong>
                <span class="badge {p.has_api_key || p.is_local ? 'green' : 'orange'}">
                  {p.is_agent_runtime ? 'Agent Runtime' : p.has_api_key ? 'Key Saved' : p.is_local ? 'Local' : 'Not Configured'}
                </span>
              </div>
              <div style="font-size: 12px; color: var(--text-muted);">
                Endpoint: <code>{p.base_url}</code><br />
                Default Model: <strong>{p.default_model}</strong>
              </div>
              {#if !p.is_local && !p.is_agent_runtime}
                <div style="display: flex; gap: 6px;">
                  <input
                    type="password"
                    style="flex: 1;"
                    bind:value={apiKeyInputs[p.id]}
                    placeholder="Paste API key..."
                  />
                  <button class="btn-secondary" on:click={() => handleSaveApiKey(p.id)}>Save</button>
                </div>
              {/if}
              <div style="display: flex; justify-content: space-between; align-items: center;">
                <button class="btn-secondary" on:click={() => handleTestProvider(p.id)}>Test & Discover Models</button>
                {#if providerHealthMap[p.id]}
                  <span style="font-size: 11.5px; color: {providerHealthMap[p.id].ok ? '#4ade80' : '#fdba74'};">
                    {providerHealthMap[p.id].ok ? 'Connected' : 'Check config'}
                  </span>
                {/if}
              </div>
            </div>
          {/each}
        </div>

      {:else if activePage === 'mcp'}
        <div class="panel-card">
          <h2 style="font-size: 17px; margin-bottom: 6px;">Built-in MCP Server & Gateway</h2>
          <p style="font-size: 12.5px; color: var(--text-secondary); margin-bottom: 12px;">
            Connect external coding agents (Kilo Code, OpenCode, Claude Desktop) to Aether Desk's persistent browsers and tools over local JSON-RPC:
            <code style="color: var(--accent-cyan);">{status?.mcp_server_url || 'http://127.0.0.1:7337/mcp'}</code>
          </p>
          <div class="cards-grid">
            {#each mcpTools as t}
              <div style="padding: 10px 12px; border: 1px solid var(--border-subtle); border-radius: 10px;">
                <div style="display: flex; justify-content: space-between;">
                  <strong>{t.name}</strong>
                  <span class="badge purple">{t.category}</span>
                </div>
                <div style="font-size: 12px; color: var(--text-secondary); margin-top: 4px;">{t.description}</div>
              </div>
            {/each}
          </div>
        </div>

      {:else if activePage === 'profiles'}
        <div class="dock-grid">
          <div class="panel-card" style="display: flex; flex-direction: column; gap: 12px;">
            <h2 style="font-size: 16px;">Persistent Browser Profiles</h2>
            <div class="form-grid">
              <div class="field">
                <label>Profile Name</label>
                <input bind:value={newProfileName} placeholder="e.g. Work Chrome" />
              </div>
              <div class="field">
                <label>Session Sharing Mode</label>
                <select bind:value={newProfileSharing}>
                  <option value="isolated">Isolated (Dedicated)</option>
                  <option value="shared_session">Mode A: Shared Session</option>
                  <option value="shared_auth_isolated_tabs">Mode B: Shared Auth, Isolated Tabs</option>
                  <option value="read_only">Mode C: Read-Only</option>
                </select>
              </div>
            </div>
            <div class="field">
              <label>Purpose</label>
              <input bind:value={newProfilePurpose} placeholder="What accounts or tasks use this profile?" />
            </div>
            <button class="btn-primary" style="align-self: flex-start;" on:click={handleCreateProfile}>+ Create Profile</button>

            {#each profiles as p}
              <div style="display: flex; justify-content: space-between; align-items: center; padding: 10px; border: 1px solid var(--border-subtle); border-radius: 10px;">
                <div>
                  <strong>{p.name}</strong>
                  <div style="font-size: 11.5px; color: var(--text-muted);">{p.purpose}</div>
                </div>
                <div style="display: flex; gap: 8px; align-items: center;">
                  <span class="badge purple">{p.sharing_mode.replaceAll('_', ' ')}</span>
                  <button class="btn-secondary" on:click={() => api.launchBrowser(p.id, null, 'https://www.google.com').then(refreshAll)}>
                    Launch
                  </button>
                </div>
              </div>
            {/each}
          </div>

          <div class="panel-card" style="display: flex; flex-direction: column; gap: 10px;">
            <h2 style="font-size: 16px;">OS Credential Vault</h2>
            <div style="font-size: 12px; color: var(--text-muted);">
              Passwords are encrypted in your OS Keychain. Agents never see raw passwords.
            </div>
            <input bind:value={credLabel} placeholder="Label (e.g. GitHub)" />
            <input bind:value={credDomain} placeholder="Domain (e.g. github.com)" />
            <input bind:value={credUsername} placeholder="Username / Email" />
            <input type="password" bind:value={credPassword} placeholder="Password" />
            <button class="btn-primary" on:click={handleSaveCredential}>Save to Vault</button>

            {#each credentials as c}
              <div style="padding: 8px; border: 1px solid var(--border-subtle); border-radius: 8px; font-size: 12px;">
                <strong>{c.label}</strong> ({c.domain})<br />
                <span style="color: var(--text-muted);">{c.username} • ••••••••</span>
              </div>
            {/each}
          </div>
        </div>

      {:else if activePage === 'settings'}
        <div class="panel-card" style="display: flex; flex-direction: column; gap: 14px;">
          <div style="display: flex; justify-content: space-between; align-items: center;">
            <div>
              <h2 style="font-size: 17px;">In-App Updater (GitHub Releases)</h2>
              <div style="font-size: 12.5px; color: var(--text-secondary);">
                Current Version: <strong>v{status?.app_version || '1.0.0'}</strong> • Updates never overwrite your persistent browser profiles or database.
              </div>
            </div>
            <button class="btn-primary" disabled={checkingUpdate} on:click={handleCheckUpdates}>
              {checkingUpdate ? 'Checking...' : 'Check for Updates'}
            </button>
          </div>

          {#if updateInfo}
            <div style="padding: 12px; border: 1px solid var(--border-subtle); border-radius: 10px; display: flex; flex-direction: column; gap: 8px;">
              <div style="display: flex; justify-content: space-between; align-items: center;">
                <strong>{updateInfo.release_name}</strong>
                <span class="badge {updateInfo.update_available ? 'orange' : 'green'}">
                  {updateInfo.update_available ? `v${updateInfo.latest_version} Available` : 'Up to Date'}
                </span>
              </div>
              <div style="font-size: 12.5px; color: var(--text-secondary); white-space: pre-wrap;">{updateInfo.release_notes}</div>
              {#if updateInfo.update_available && updateInfo.download_url}
                {#if updatingNow}
                  <div class="progress-bar"><div class="progress-fill" style="width: {updateProgress}%;"></div></div>
                  <div style="font-size: 12px; color: var(--text-muted);">{updateStage} ({updateProgress}%)</div>
                {:else}
                  <button class="btn-primary" style="align-self: flex-start;" on:click={handleInstallUpdate}>
                    Download & Install v{updateInfo.latest_version}
                  </button>
                {/if}
              {/if}
            </div>
          {/if}
        </div>

        <div class="panel-card" style="display: flex; flex-direction: column; gap: 10px;">
          <h2 style="font-size: 16px;">Security Audit Log</h2>
          <div style="max-height: 280px; overflow-y: auto; display: flex; flex-direction: column; gap: 6px;">
            {#each auditLogs as log}
              <div style="display: flex; justify-content: space-between; padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: 8px; font-size: 12px;">
                <div>
                  <strong>{log.action}</strong> <span style="color: var(--text-muted);">({log.actor_id} → {log.resource})</span>
                  <div style="color: var(--text-secondary);">{log.details}</div>
                </div>
                <span class="badge {log.decision === 'allowed' ? 'green' : 'orange'}">{log.decision}</span>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    </main>
  </div>
</div>

{#if editingAgent}
  <div
    style="position: fixed; inset: 0; background: rgba(0,0,0,0.68); display: flex; align-items: center; justify-content: center; z-index: 50; padding: 20px;"
  >
    <div class="panel-card" style="width: 100%; max-width: 600px; display: flex; flex-direction: column; gap: 12px;">
      <h2 style="font-size: 16px;">{editingAgent.id ? `Configure ${editingAgent.name}` : 'Create Custom Agent'}</h2>
      <div class="form-grid">
        <div class="field">
          <label>Agent Name</label>
          <input bind:value={editingAgent.name} placeholder="e.g. Shopper Agent" />
        </div>
        <div class="field">
          <label>Role</label>
          <input bind:value={editingAgent.role} placeholder="e.g. Price Comparison" />
        </div>
        <div class="field">
          <label>AI Provider</label>
          <select bind:value={editingAgent.provider_id}>
            {#each providers as p}
              <option value={p.id}>{p.name}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label>Model ID</label>
          <input bind:value={editingAgent.model_id} placeholder="e.g. anthropic/claude-3.7-sonnet" />
        </div>
        <div class="field">
          <label>Permission Level</label>
          <select bind:value={editingAgent.permission_level}>
            <option value="conversation_only">Level 0: Conversation Only</option>
            <option value="read_only">Level 1: Read-Only Tools</option>
            <option value="browser_interaction">Level 2: Browser Interaction</option>
            <option value="workspace_write">Level 3: Workspace Files</option>
            <option value="sensitive_with_approval">Level 4: Sensitive (With Approval)</option>
          </select>
        </div>
        <div class="field">
          <label>Browser Session Mode</label>
          <select bind:value={editingAgent.session_sharing_mode}>
            <option value="isolated">Dedicated Isolated Browser</option>
            <option value="shared_session">Shared Authenticated Session</option>
            <option value="shared_auth_isolated_tabs">Shared Auth, Isolated Tabs</option>
            <option value="read_only">Read-Only Browser</option>
          </select>
        </div>
      </div>

      <div class="field">
        <label>Assigned Browser Profile</label>
        <select bind:value={editingAgent.browser_profile_id} disabled={createDedicatedProfile}>
          <option value="">-- Auto-create dedicated profile --</option>
          {#each profiles as prof}
            <option value={prof.id}>{prof.name}</option>
          {/each}
        </select>
        <label style="display: inline-flex; align-items: center; gap: 6px; margin-top: 4px;">
          <input type="checkbox" bind:checked={createDedicatedProfile} />
          Give this agent its own dedicated persistent Chromium profile
        </label>
      </div>

      <div class="field">
        <label>System Instructions</label>
        <textarea rows="3" bind:value={editingAgent.system_prompt}></textarea>
      </div>

      <div style="display: flex; justify-content: flex-end; gap: 8px;">
        <button class="btn-secondary" on:click={() => (editingAgent = null)}>Cancel</button>
        <button class="btn-primary" on:click={saveEditingAgent}>Save Agent</button>
      </div>
    </div>
  </div>
{/if}
