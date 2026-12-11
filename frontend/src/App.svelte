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

  type NavView = 'command' | 'chat' | 'agents' | 'providers' | 'mcp' | 'vault' | 'settings';
  type DockTab = 'orchestrate' | 'mcp' | 'sessions' | 'logs';

  let activeView: NavView = 'command';
  let dockTab: DockTab = 'orchestrate';
  let toast = '';

  let status: SystemStatus | null = null;
  let projects: Project[] = [];
  let activeProjectId = '';
  let conversations: Conversation[] = [];
  let activeConversationId = '';
  let messages: ChatMessage[] = [];

  let agents: AgentConfig[] = [];
  let profiles: BrowserProfile[] = [];
  let browserInstances: BrowserInstanceInfo[] = [];
  let providers: ProviderConfig[] = [];
  let providerHealth: Record<string, ProviderHealth> = {};
  let apiKeyInputs: Record<string, string> = {};
  let providerUrlInputs: Record<string, string> = {};

  let mcpServers: McpServerConfig[] = [];
  let builtinTools: McpToolSpec[] = [];
  let credentials: CredentialMetadata[] = [];
  let auditLogs: AuditLogEntry[] = [];

  let promptInput = '';
  let selectedAgentId = 'agent-main';
  let thinkingMode: ThinkingMode = 'balanced';
  let useBrowser = true;
  let delegateAll = true;
  let isRunningPrompt = false;

  let urlInputs: Record<string, string> = {};
  let typeInputs: Record<string, string> = {};
  let expandedInstanceId: string | null = null;

  let showAgentModal = false;
  let editingAgent: AgentConfig | null = null;
  let createDedicatedProfileOnSave = true;
  let customModelInput = '';

  let showProviderModal = false;
  let newProvName = '';
  let newProvUrl = 'https://api.example.com/v1';
  let newProvModel = 'gpt-4o-mini';

  let showMcpForm = false;
  let newMcpName = '';
  let newMcpTransport = 'http';
  let newMcpEndpoint = '';
  let newMcpArgs = '';

  let credLabel = '';
  let credDomain = '';
  let credUsername = '';
  let credPassword = '';
  let credProfileId = '';

  let newProfileName = '';
  let newProfilePurpose = '';
  let newProfileSharing: SessionSharingMode = 'isolated';

  let updateInfo: UpdateInfo | null = null;
  let checkingUpdate = false;
  let installingUpdate = false;
  let updateProgress = 0;

  let unlisten: (() => void) | null = null;
  let frameTimer: ReturnType<typeof setInterval> | null = null;

  function showToast(msg: string) {
    toast = msg;
  }

  $: commandAgents = agents.filter((a) => a.id !== 'agent-main').slice(0, 4);
  $: runningAgentsCount = agents.filter((a) => a.status === 'running' || a.status === 'planning').length;
  $: expandedInstance = browserInstances.find((b) => b.instance_id === expandedInstanceId) || null;

  $: sortedProviders = [...providers].sort((a, b) => {
    const rank = (id: string) => {
      if (id === 'prov-kilo-gateway') return 0;
      if (id === 'prov-opencode-gateway') return 1;
      if (id === 'prov-openrouter') return 2;
      if (id === 'prov-gemini') return 3;
      if (id === 'prov-openai') return 4;
      if (id === 'prov-anthropic') return 5;
      if (id === 'prov-ollama') return 6;
      return 10;
    };
    return rank(a.id) - rank(b.id);
  });

  function instanceForAgent(agent: AgentConfig): BrowserInstanceInfo | undefined {
    return browserInstances.find(
      (b) => b.profile_id === agent.browser_profile_id || b.agent_id === agent.id
    );
  }

  function providerModelsFor(providerId: string): string[] {
    const p = providers.find((x) => x.id === providerId);
    if (!p) return [];
    const set = new Set<string>(p.available_models || []);
    if (p.default_model) set.add(p.default_model);
    return Array.from(set);
  }

  function upsertInstanceInState(inst: BrowserInstanceInfo) {
    const idx = browserInstances.findIndex((b) => b.instance_id === inst.instance_id);
    if (idx >= 0) {
      browserInstances[idx] = inst;
      browserInstances = [...browserInstances];
    } else {
      browserInstances = [...browserInstances, inst];
    }
    if (inst.agent_id && inst.current_url) {
      urlInputs[inst.agent_id] = inst.current_url;
    }
  }

  async function refreshAll() {
    if (!isTauri()) return;
    try {
      const [st, projs, ags, profs, insts, provs, mcps, tools, creds, logs] = await Promise.all([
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
      agents = ags;
      profiles = profs;
      browserInstances = insts;
      providers = provs;
      mcpServers = mcps;
      builtinTools = tools;
      credentials = creds;
      auditLogs = logs;

      for (const p of provs) {
        if (!providerUrlInputs[p.id]) providerUrlInputs[p.id] = p.base_url;
      }
      for (const a of ags) {
        if (!urlInputs[a.id]) urlInputs[a.id] = a.current_url || 'https://www.google.com';
      }

      if (!activeProjectId && projs.length > 0) {
        activeProjectId = projs[0].id;
        await loadProjectConversations(activeProjectId);
      }
    } catch (e: any) {
      showToast(`Load error: ${e}`);
    }
  }

  async function loadProjectConversations(projectId: string) {
    conversations = await api.listConversations(projectId);
    if (conversations.length > 0) {
      activeConversationId = conversations[0].id;
      messages = await api.listMessages(activeConversationId);
    } else {
      const c = await api.createConversation(projectId, 'Workspace Session');
      conversations = [c];
      activeConversationId = c.id;
      messages = [];
    }
  }

  async function refreshActiveBrowserFrames() {
    if (!isTauri() || browserInstances.length === 0) return;
    if (activeView !== 'command' && !expandedInstanceId) return;
    for (const inst of [...browserInstances]) {
      try {
        const updated = await api.captureBrowserFrame(inst.instance_id);
        upsertInstanceInState(updated);
      } catch {
      }
    }
  }

  onMount(async () => {
    await refreshAll();
    unlisten = await subscribeAetherEvents((ev) => {
      if (ev.type === 'browser_updated' && ev.payload?.instance) {
        upsertInstanceInState(ev.payload.instance);
      } else if (ev.type === 'browser_closed' && ev.payload?.instance_id) {
        browserInstances = browserInstances.filter((b) => b.instance_id !== ev.payload.instance_id);
        if (expandedInstanceId === ev.payload.instance_id) expandedInstanceId = null;
      } else if (ev.type === 'agent_status_changed') {
        api.listAgents().then((a) => (agents = a)).catch(() => {});
      } else if (ev.type === 'update_progress') {
        updateProgress = ev.payload?.percent ?? 0;
      } else if (ev.type === 'audit_logged') {
        api.listAuditLogs().then((l) => (auditLogs = l)).catch(() => {});
      }
    });

    frameTimer = setInterval(refreshActiveBrowserFrames, 2500);
  });

  onDestroy(() => {
    if (unlisten) unlisten();
    if (frameTimer) clearInterval(frameTimer);
  });

  async function launchAgentBrowser(agent: AgentConfig) {
    try {
      const targetUrl = urlInputs[agent.id] || agent.current_url || 'https://www.google.com';
      showToast(`Launching embedded in-app browser for ${agent.name}...`);
      const inst = await api.launchBrowser(agent.browser_profile_id, agent.id, targetUrl);
      upsertInstanceInState(inst);
      setTimeout(async () => {
        try {
          const framed = await api.captureBrowserFrame(inst.instance_id);
          upsertInstanceInState(framed);
        } catch {}
      }, 900);
      showToast(`${agent.name} embedded browser active (persistent profile, no external window).`);
    } catch (e: any) {
      showToast(`Browser launch failed: ${e}`);
    }
  }

  async function navigateAgentBrowser(agent: AgentConfig) {
    const inst = instanceForAgent(agent);
    const url = urlInputs[agent.id] || 'https://www.google.com';
    if (!inst) {
      await launchAgentBrowser(agent);
      return;
    }
    try {
      const updated = await api.navigateBrowser(inst.instance_id, url);
      upsertInstanceInState(updated);
    } catch (e: any) {
      showToast(`Navigation failed: ${e}`);
    }
  }

  async function stopAgentBrowser(inst: BrowserInstanceInfo) {
    try {
      await api.closeBrowser(inst.instance_id);
      browserInstances = browserInstances.filter((b) => b.instance_id !== inst.instance_id);
      if (expandedInstanceId === inst.instance_id) expandedInstanceId = null;
    } catch (e: any) {
      showToast(`Stop failed: ${e}`);
    }
  }

  async function handleViewportClick(inst: BrowserInstanceInfo, event: MouseEvent) {
    const img = event.currentTarget as HTMLImageElement;
    const rect = img.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const x_ratio = (event.clientX - rect.left) / rect.width;
    const y_ratio = (event.clientY - rect.top) / rect.height;
    try {
      const updated = await api.browserAction(inst.instance_id, { kind: 'click', x_ratio, y_ratio });
      upsertInstanceInState(updated);
    } catch (e: any) {
      showToast(`Click error: ${e}`);
    }
  }

  async function handleViewportWheel(inst: BrowserInstanceInfo, event: WheelEvent) {
    event.preventDefault();
    try {
      const updated = await api.browserAction(inst.instance_id, {
        kind: 'scroll',
        delta_y: event.deltaY,
      });
      upsertInstanceInState(updated);
    } catch {}
  }

  async function sendBrowserKey(inst: BrowserInstanceInfo, key: string) {
    try {
      const updated = await api.browserAction(inst.instance_id, { kind: 'press_key', key });
      upsertInstanceInState(updated);
    } catch {}
  }

  async function sendBrowserText(inst: BrowserInstanceInfo, keyId: string, submitEnter = false) {
    const text = (typeInputs[keyId] || '').trim();
    if (!text) return;
    typeInputs[keyId] = '';
    try {
      let updated = await api.browserAction(inst.instance_id, { kind: 'type_text', text });
      if (submitEnter) {
        updated = await api.browserAction(inst.instance_id, { kind: 'press_key', key: 'Enter' });
      }
      upsertInstanceInState(updated);
    } catch (e: any) {
      showToast(`Type error: ${e}`);
    }
  }

  async function sendBrowserNavAction(inst: BrowserInstanceInfo, kind: 'back' | 'forward' | 'reload') {
    try {
      const updated = await api.browserAction(inst.instance_id, { kind });
      upsertInstanceInState(updated);
    } catch {}
  }

  async function launchAllCommandBrowsers() {
    for (const agent of commandAgents) {
      if (!instanceForAgent(agent)) {
        await launchAgentBrowser(agent);
      }
    }
  }

  async function sendPrompt() {
    const text = promptInput.trim();
    if (!text || !activeConversationId || !activeProjectId) return;
    isRunningPrompt = true;
    promptInput = '';
    try {
      await api.runAgentPrompt({
        conversationId: activeConversationId,
        projectId: activeProjectId,
        prompt: text,
        targetAgentId: selectedAgentId || null,
        thinkingMode,
        useBrowser,
        delegateAll,
      });
      messages = await api.listMessages(activeConversationId);
      agents = await api.listAgents();
      activeView = 'chat';
    } catch (e: any) {
      showToast(`Agent run failed: ${e}`);
    } finally {
      isRunningPrompt = false;
    }
  }

  function openNewAgentModal() {
    const defaultProv = sortedProviders.find((p) => p.has_api_key) || sortedProviders[0];
    editingAgent = {
      id: '',
      name: '',
      role: 'Specialist',
      description: 'Custom AI agent with its own persistent in-app browser and model.',
      accent_color: '#06b6d4',
      system_prompt: 'You are a helpful specialist agent inside Aether Desk.',
      provider_id: defaultProv?.id || 'prov-kilo-gateway',
      model_id: defaultProv?.default_model || 'kilo/auto-free',
      temperature: 0.3,
      thinking_mode: 'balanced',
      permission_level: 1,
      browser_profile_id: '',
      session_sharing_mode: 'isolated',
      allowed_domains: [],
      blocked_domains: [],
      allowed_mcp_tools: ['browser.*', 'memory.*'],
      max_execution_secs: 180,
      status: 'idle',
      current_task: 'Ready',
      current_url: 'https://www.google.com',
      current_action: null,
      is_builtin: false,
      created_at: new Date().toISOString(),
    };
    createDedicatedProfileOnSave = true;
    customModelInput = '';
    showAgentModal = true;
  }

  function openEditAgentModal(agent: AgentConfig) {
    editingAgent = { ...agent };
    createDedicatedProfileOnSave = false;
    const known = providerModelsFor(agent.provider_id);
    customModelInput = known.includes(agent.model_id) ? '' : agent.model_id;
    showAgentModal = true;
  }

  function handleAgentProviderChange() {
    if (!editingAgent) return;
    const models = providerModelsFor(editingAgent.provider_id);
    if (models.length > 0 && !models.includes(editingAgent.model_id)) {
      editingAgent.model_id = models[0];
    }
    customModelInput = '';
  }

  async function saveAgentModal() {
    if (!editingAgent || !editingAgent.name.trim()) {
      showToast('Please enter an agent name.');
      return;
    }
    if (customModelInput.trim()) {
      editingAgent.model_id = customModelInput.trim();
    }
    try {
      await api.saveAgent(editingAgent, createDedicatedProfileOnSave);
      showAgentModal = false;
      editingAgent = null;
      await refreshAll();
      showToast('Agent configuration saved.');
    } catch (e: any) {
      showToast(`Save agent failed: ${e}`);
    }
  }

  async function handleDeleteAgent(agentId: string) {
    try {
      await api.deleteAgent(agentId);
      await refreshAll();
      showToast('Agent deleted.');
    } catch (e: any) {
      showToast(`Delete failed: ${e}`);
    }
  }

  async function runAutoConfigureAgents(preferredProviderId: string | null = null) {
    try {
      showToast('Auto-configuring all agents from your active AI provider...');
      const report = await api.autoConfigureAgents(preferredProviderId);
      await refreshAll();
      showToast(
        `Auto-configured ${report.updated_agents} agents using ${report.provider_name} (${report.discovered_models.length} models discovered).`
      );
    } catch (e: any) {
      showToast(`Auto-configure failed: ${e}`);
    }
  }

  async function saveProviderKeyAndEndpoint(prov: ProviderConfig) {
    try {
      const updatedUrl = (providerUrlInputs[prov.id] || prov.base_url).trim();
      if (updatedUrl && updatedUrl !== prov.base_url) {
        await api.saveProvider({ ...prov, base_url: updatedUrl });
      }
      const key = (apiKeyInputs[prov.id] || '').trim();
      if (key) {
        await api.saveProviderApiKey(prov.id, key);
        apiKeyInputs[prov.id] = '';
      }
      providers = await api.listProviders();
      showToast(`Saved settings for ${prov.name} in OS Credential Vault.`);
    } catch (e: any) {
      showToast(`Save failed: ${e}`);
    }
  }

  async function handleTestProvider(prov: ProviderConfig) {
    try {
      const updatedUrl = (providerUrlInputs[prov.id] || prov.base_url).trim();
      if (updatedUrl && updatedUrl !== prov.base_url) {
        await api.saveProvider({ ...prov, base_url: updatedUrl });
      }
      const key = (apiKeyInputs[prov.id] || '').trim();
      if (key) {
        await api.saveProviderApiKey(prov.id, key);
        apiKeyInputs[prov.id] = '';
      }
      const h = await api.testProvider(prov.id);
      providerHealth[prov.id] = h;
      providerHealth = { ...providerHealth };
      providers = await api.listProviders();
      showToast(`${prov.name}: ${h.message}`);
    } catch (e: any) {
      showToast(`Test failed: ${e}`);
    }
  }

  async function createCustomProvider() {
    if (!newProvName.trim() || !newProvUrl.trim()) {
      showToast('Enter a provider name and OpenAI-compatible Base URL.');
      return;
    }
    try {
      await api.saveProvider({
        id: '',
        name: newProvName.trim(),
        kind: 'custom_open_ai',
        base_url: newProvUrl.trim(),
        default_model: newProvModel.trim() || 'gpt-4o-mini',
        available_models: [newProvModel.trim() || 'gpt-4o-mini'],
        enabled: true,
        is_local: newProvUrl.includes('127.0.0.1') || newProvUrl.includes('localhost'),
        is_agent_runtime: false,
        has_api_key: false,
        timeout_secs: 90,
        created_at: new Date().toISOString(),
      });
      newProvName = '';
      showProviderModal = false;
      await refreshAll();
      showToast('Custom provider added.');
    } catch (e: any) {
      showToast(`Add provider failed: ${e}`);
    }
  }

  async function addCustomMcpServer() {
    if (!newMcpName.trim() || !newMcpEndpoint.trim()) {
      showToast('Please enter a server name and URL or command.');
      return;
    }
    const args = newMcpArgs
      .trim()
      .split(/\s+/)
      .filter(Boolean);
    try {
      const saved = await api.saveMcpServer({
        id: '',
        name: newMcpName.trim(),
        transport: newMcpTransport,
        endpoint_or_command: newMcpEndpoint.trim(),
        args,
        enabled: true,
        status: 'configured',
        tools_count: 0,
      });
      newMcpName = '';
      newMcpEndpoint = '';
      newMcpArgs = '';
      showMcpForm = false;
      mcpServers = await api.listMcpServers();
      showToast(`Added MCP server "${saved.name}". Click Test to verify tools.`);
    } catch (e: any) {
      showToast(`Failed to add MCP server: ${e}`);
    }
  }

  async function toggleMcpServer(srv: McpServerConfig) {
    try {
      await api.saveMcpServer({ ...srv, enabled: !srv.enabled });
      mcpServers = await api.listMcpServers();
    } catch (e: any) {
      showToast(`Toggle failed: ${e}`);
    }
  }

  async function handleTestMcpServer(srv: McpServerConfig) {
    try {
      const res = await api.testMcpServer(srv.id);
      mcpServers = await api.listMcpServers();
      showToast(`${res.name}: ${res.status} (${res.tools_count} tools)`);
    } catch (e: any) {
      showToast(`MCP test failed: ${e}`);
    }
  }

  async function handleDeleteMcpServer(srv: McpServerConfig) {
    try {
      await api.deleteMcpServer(srv.id);
      mcpServers = await api.listMcpServers();
      showToast(`Removed MCP server "${srv.name}".`);
    } catch (e: any) {
      showToast(`Delete failed: ${e}`);
    }
  }

  async function handleCreateProfile() {
    if (!newProfileName.trim()) return;
    try {
      await api.createBrowserProfile(
        newProfileName.trim(),
        newProfilePurpose.trim() || 'Persistent browser profile',
        newProfileSharing,
        []
      );
      newProfileName = '';
      newProfilePurpose = '';
      profiles = await api.listBrowserProfiles();
      showToast('Persistent browser profile created.');
    } catch (e: any) {
      showToast(`Create profile failed: ${e}`);
    }
  }

  async function handleSaveCredential() {
    if (!credLabel.trim() || !credDomain.trim() || !credPassword.trim()) {
      showToast('Fill in Label, Domain, and Password.');
      return;
    }
    try {
      await api.saveCredential({
        label: credLabel.trim(),
        domain: credDomain.trim(),
        username: credUsername.trim(),
        secretPassword: credPassword,
        profileId: credProfileId || null,
        authorizedAgentIds: [],
      });
      credLabel = '';
      credDomain = '';
      credUsername = '';
      credPassword = '';
      credentials = await api.listCredentials();
      auditLogs = await api.listAuditLogs();
      showToast('Encrypted credential saved to OS Vault.');
    } catch (e: any) {
      showToast(`Vault error: ${e}`);
    }
  }

  async function handleCheckUpdates() {
    checkingUpdate = true;
    try {
      updateInfo = await api.checkForUpdates();
      showToast(
        updateInfo.update_available
          ? `Update available: v${updateInfo.latest_version}`
          : `You are on the latest version (v${updateInfo.current_version}).`
      );
    } catch (e: any) {
      showToast(`Update check failed: ${e}`);
    } finally {
      checkingUpdate = false;
    }
  }

  async function handleInstallUpdate() {
    if (!updateInfo?.download_url || !updateInfo?.asset_name) return;
    installingUpdate = true;
    updateProgress = 5;
    try {
      const msg = await api.downloadAndInstallUpdate(updateInfo.download_url, updateInfo.asset_name);
      showToast(msg);
    } catch (e: any) {
      showToast(`Install update failed: ${e}`);
    } finally {
      installingUpdate = false;
    }
  }
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-icon">Æ</div>
      <div>
        <div class="brand-title">Aether Desk</div>
        <div class="brand-sub">v{status?.app_version || '1.1.0'} · Rust Native</div>
      </div>
    </div>

    <nav class="nav">
      <button class="nav-item" class:active={activeView === 'command'} on:click={() => (activeView = 'command')}>
        <span>Command Center</span>
        <span class="nav-badge" class:live={browserInstances.length > 0}>{browserInstances.length}</span>
      </button>
      <button class="nav-item" class:active={activeView === 'chat'} on:click={() => (activeView = 'chat')}>
        <span>AI Chat</span>
        <span class="nav-badge">{messages.length}</span>
      </button>
      <button class="nav-item" class:active={activeView === 'agents'} on:click={() => (activeView = 'agents')}>
        <span>Agents</span>
        <span class="nav-badge">{agents.length}</span>
      </button>
      <button class="nav-item" class:active={activeView === 'providers'} on:click={() => (activeView = 'providers')}>
        <span>AI Providers</span>
        <span class="nav-badge">{providers.filter((p) => p.has_api_key).length}</span>
      </button>
      <button class="nav-item" class:active={activeView === 'mcp'} on:click={() => (activeView = 'mcp')}>
        <span>MCP Gateway</span>
        <span class="nav-badge live">Live</span>
      </button>
      <button class="nav-item" class:active={activeView === 'vault'} on:click={() => (activeView = 'vault')}>
        <span>Profiles & Vault</span>
        <span class="nav-badge">{profiles.length}</span>
      </button>
      <button class="nav-item" class:active={activeView === 'settings'} on:click={() => (activeView = 'settings')}>
        <span>Settings & Updates</span>
        {#if updateInfo?.update_available}
          <span class="nav-badge live">New</span>
        {/if}
      </button>
    </nav>

    <div class="sidebar-section">
      <div class="sidebar-section-header">
        <span>Active Agents</span>
        <span class="active-count">{runningAgentsCount} running</span>
      </div>
      {#each agents.slice(0, 5) as agent}
        <div class="agent-mini" on:click={() => openEditAgentModal(agent)} role="button" tabindex="0" on:keydown={() => {}}>
          <span class="dot" style="background:{agent.accent_color}"></span>
          <div style="min-width:0">
            <div class="agent-mini-name">{agent.name}</div>
            <div class="agent-mini-sub">{agent.model_id}</div>
          </div>
        </div>
      {/each}
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <div class="topbar-left">
        <select
          class="workspace-select"
          bind:value={activeProjectId}
          on:change={() => loadProjectConversations(activeProjectId)}
        >
          {#each projects as p}
            <option value={p.id}>{p.name}</option>
          {/each}
        </select>
        <span class="pill" class:green={!!status?.detected_browser}>
          {status?.detected_browser ? 'In-App Chromium Ready' : 'No Chromium Found'}
        </span>
        <span class="pill purple">MCP :7337</span>
      </div>

      <div class="topbar-right">
        <button class="btn" on:click={() => runAutoConfigureAgents(null)}>⚡ Auto-Config Models</button>
        <button class="btn" on:click={openNewAgentModal}>+ New Agent</button>
        <button class="btn btn-primary" on:click={launchAllCommandBrowsers}>Run All Browsers ▶</button>
      </div>
    </header>

    {#if toast}
      <div class="toast-banner">
        <span>{toast}</span>
        <button class="btn btn-sm" on:click={() => (toast = '')}>Dismiss</button>
      </div>
    {/if}

    <div class="view-scroll">
      {#if activeView === 'command'}
        <div class="agent-pills-row">
          {#each commandAgents as agent}
            {@const inst = instanceForAgent(agent)}
            <div
              class="agent-pill-card"
              on:click={() => (inst ? (expandedInstanceId = inst.instance_id) : launchAgentBrowser(agent))}
              role="button"
              tabindex="0"
              on:keydown={() => {}}
            >
              <span class="agent-ring" style="border-color:{agent.accent_color}; box-shadow: 0 0 10px {agent.accent_color}55"></span>
              <div class="agent-pill-info">
                <div class="agent-pill-name">{agent.name}</div>
                <div class="agent-pill-sub">
                  {inst ? `In-App Browser · ${inst.page_title}` : `${agent.model_id}`}
                </div>
              </div>
              <span class="pill" class:green={!!inst}>{inst ? 'Live' : 'Idle'}</span>
            </div>
          {/each}
        </div>

        <div class="browser-grid">
          {#each commandAgents as agent}
            {@const inst = instanceForAgent(agent)}
            <div class="browser-card" style="border-color: {inst ? agent.accent_color + '66' : 'var(--border-subtle)'}">
              <div class="browser-card-header">
                <div class="browser-card-title">
                  <span class="dot" style="background:{agent.accent_color}"></span>
                  <span>{agent.name}</span>
                  <span class="pill">{agent.session_sharing_mode.replace(/_/g, ' ')}</span>
                </div>
                <div class="row-nowrap">
                  {#if inst}
                    <button class="btn btn-sm" on:click={() => (expandedInstanceId = inst.instance_id)}>Expand</button>
                    <button class="btn btn-sm btn-danger" on:click={() => stopAgentBrowser(inst)}>Stop</button>
                  {:else}
                    <button class="btn btn-sm btn-primary" on:click={() => launchAgentBrowser(agent)}>Launch In-App</button>
                  {/if}
                </div>
              </div>

              <div class="browser-toolbar">
                {#if inst}
                  <button class="btn btn-icon" title="Back" on:click={() => sendBrowserNavAction(inst, 'back')}>←</button>
                  <button class="btn btn-icon" title="Forward" on:click={() => sendBrowserNavAction(inst, 'forward')}>→</button>
                  <button class="btn btn-icon" title="Reload" on:click={() => sendBrowserNavAction(inst, 'reload')}>↻</button>
                {/if}
                <input
                  class="url-input"
                  bind:value={urlInputs[agent.id]}
                  placeholder="Enter URL or search..."
                  on:keydown={(e) => e.key === 'Enter' && navigateAgentBrowser(agent)}
                />
                <button class="btn btn-sm" on:click={() => navigateAgentBrowser(agent)}>Go</button>
              </div>

              <div class="browser-viewport">
                {#if inst && inst.last_screenshot_base64}
                  <img
                    src={`data:image/jpeg;base64,${inst.last_screenshot_base64}`}
                    alt={`${agent.name} embedded browser`}
                    on:click={(e) => handleViewportClick(inst, e)}
                    on:wheel={(e) => handleViewportWheel(inst, e)}
                  />
                  <div class="browser-overlay-badge">
                    {agent.name} · In-App Persistent Browser
                  </div>
                {:else if inst}
                  <div class="browser-placeholder">
                    <span class="pill green">Embedded Chromium Starting...</span>
                    <div class="muted">Loading {inst.current_url} inside Aether Desk</div>
                    <button class="btn btn-sm" on:click={() => refreshActiveBrowserFrames()}>Refresh View</button>
                  </div>
                {:else}
                  <div class="browser-placeholder">
                    <div style="font-weight:600; color:var(--text-primary)">{agent.name} Dedicated Browser</div>
                    <div class="muted" style="max-width:340px">{agent.description}</div>
                    <button class="btn btn-primary btn-sm" on:click={() => launchAgentBrowser(agent)}>
                      Open Embedded Browser
                    </button>
                  </div>
                {/if}
              </div>

              {#if inst}
                <div class="browser-quick-type">
                  <input
                    class="url-input"
                    bind:value={typeInputs[agent.id]}
                    placeholder="Type into focused page input & press Enter..."
                    on:keydown={(e) => e.key === 'Enter' && sendBrowserText(inst, agent.id, true)}
                  />
                  <button class="btn btn-sm" on:click={() => sendBrowserText(inst, agent.id, true)}>Send</button>
                  <button class="btn btn-sm" on:click={() => sendBrowserKey(inst, 'Enter')}>↵</button>
                </div>
              {/if}

              <div class="browser-card-footer">
                <span class="muted">Model: <strong style="color:var(--text-primary)">{agent.model_id}</strong></span>
                <button class="btn btn-sm" on:click={() => openEditAgentModal(agent)}>Configure</button>
              </div>
            </div>
          {/each}
        </div>

        <div class="dock-grid">
          <div class="card">
            <div class="tabs">
              <button class="tab-btn" class:active={dockTab === 'orchestrate'} on:click={() => (dockTab = 'orchestrate')}>
                Agent Orchestration
              </button>
              <button class="tab-btn" class:active={dockTab === 'mcp'} on:click={() => (dockTab = 'mcp')}>
                MCP & Tools ({mcpServers.length})
              </button>
              <button class="tab-btn" class:active={dockTab === 'sessions'} on:click={() => (dockTab = 'sessions')}>
                Sessions ({profiles.length})
              </button>
              <button class="tab-btn" class:active={dockTab === 'logs'} on:click={() => (dockTab = 'logs')}>
                Audit Logs ({auditLogs.length})
              </button>
            </div>

            {#if dockTab === 'orchestrate'}
              <textarea
                class="textarea"
                bind:value={promptInput}
                placeholder="Assign a goal to your multi-agent team... e.g., Research the top 3 Rust UI frameworks, compare trade-offs, and build a recommendation."
                on:keydown={(e) => {
                  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) sendPrompt();
                }}
              ></textarea>
              <div class="row" style="justify-content:space-between">
                <div class="row">
                  <select class="select" style="width:auto" bind:value={selectedAgentId}>
                    {#each agents as a}
                      <option value={a.id}>{a.name} ({a.role})</option>
                    {/each}
                  </select>
                  <select class="select" style="width:auto" bind:value={thinkingMode}>
                    <option value="fast">Fast</option>
                    <option value="balanced">Balanced</option>
                    <option value="deep">Deep Thinking</option>
                  </select>
                  <label class="row-nowrap muted">
                    <input type="checkbox" bind:checked={useBrowser} /> Use Browser
                  </label>
                  <label class="row-nowrap muted">
                    <input type="checkbox" bind:checked={delegateAll} /> Parallel Team
                  </label>
                </div>
                <button class="btn btn-primary" disabled={isRunningPrompt} on:click={sendPrompt}>
                  {isRunningPrompt ? 'Running...' : 'Run ▶'}
                </button>
              </div>
            {:else if dockTab === 'mcp'}
              <div class="row" style="justify-content:space-between">
                <span class="muted">Built-in MCP Server listening on <code>http://127.0.0.1:7337/mcp</code></span>
                <button class="btn btn-sm btn-primary" on:click={() => { activeView = 'mcp'; showMcpForm = true; }}>
                  + Add Custom MCP
                </button>
              </div>
              {#each mcpServers as srv}
                <div class="resource-row">
                  <span><strong>{srv.name}</strong> · <span class="muted">{srv.transport} · {srv.endpoint_or_command}</span></span>
                  <span class="pill" class:green={srv.enabled}>{srv.status}</span>
                </div>
              {/each}
            {:else if dockTab === 'sessions'}
              {#each profiles as prof}
                <div class="resource-row">
                  <span><strong>{prof.name}</strong> · <span class="muted">{prof.sharing_mode}</span></span>
                  <span class="pill">{prof.authorized_agent_ids.length} agent(s)</span>
                </div>
              {/each}
            {:else}
              {#each auditLogs.slice(0, 8) as log}
                <div class="resource-row">
                  <span><strong>{log.action}</strong> ({log.resource}) — <span class="muted">{log.details}</span></span>
                  <span class="pill" class:green={log.decision === 'allowed'}>{log.decision}</span>
                </div>
              {/each}
            {/if}
          </div>

          <div class="card">
            <div class="card-title">Shared Resources</div>
            <div class="resource-row">
              <span>Persistent Profiles</span>
              <strong>{profiles.length}</strong>
            </div>
            <div class="resource-row">
              <span>OS Credential Vault</span>
              <span style="color:#4ade80">Encrypted</span>
            </div>
            <div class="resource-row">
              <span>Built-in MCP Server</span>
              <span class="pill purple">:7337</span>
            </div>
            <div class="resource-row">
              <span>Active Gateways</span>
              <strong>{providers.filter((p) => p.has_api_key).length}</strong>
            </div>
            <div class="resource-row">
              <span>Audit Entries</span>
              <strong>{auditLogs.length}</strong>
            </div>
            <button class="btn" style="margin-top:auto" on:click={() => (activeView = 'vault')}>
              Manage Sessions & Vault →
            </button>
          </div>
        </div>
      {/if}

      {#if activeView === 'chat'}
        <div class="section-header">
          <h2 class="section-title">Multi-Agent Chat Workspace</h2>
          <button class="btn btn-sm" on:click={() => loadProjectConversations(activeProjectId)}>Refresh</button>
        </div>
        <div class="card" style="flex:1; min-height:420px">
          <div class="chat-list">
            {#if messages.length === 0}
              <div class="muted">No messages yet. Ask your multi-agent team anything below!</div>
            {/if}
            {#each messages as msg}
              <div class="chat-bubble" class:user={msg.role === 'user'}>
                <div class="row" style="justify-content:space-between; margin-bottom:6px">
                  <strong>{msg.role === 'user' ? 'You' : msg.agent_name || 'Aether Agent'}</strong>
                  {#if msg.model_used}
                    <span class="pill purple">{msg.model_used}</span>
                  {/if}
                </div>
                <div>{msg.content}</div>
              </div>
            {/each}
          </div>
          <div class="row-nowrap" style="margin-top:10px">
            <input
              class="input"
              bind:value={promptInput}
              placeholder="Message your agent team..."
              on:keydown={(e) => e.key === 'Enter' && sendPrompt()}
            />
            <button class="btn btn-primary" disabled={isRunningPrompt} on:click={sendPrompt}>
              {isRunningPrompt ? 'Thinking...' : 'Send'}
            </button>
          </div>
        </div>
      {/if}

      {#if activeView === 'agents'}
        <div class="section-header">
          <div>
            <h2 class="section-title">AI Agents & Per-Agent Ownership</h2>
            <div class="muted">Every agent owns its own persistent in-app browser, provider, model, and permission tier.</div>
          </div>
          <div class="row">
            <button class="btn btn-success" on:click={() => runAutoConfigureAgents(null)}>
              ⚡ Auto-Configure All Agents
            </button>
            <button class="btn btn-primary" on:click={openNewAgentModal}>+ New Agent</button>
          </div>
        </div>

        <div class="cards-grid">
          {#each agents as agent}
            {@const prov = providers.find((p) => p.id === agent.provider_id)}
            <div class="card">
              <div class="card-header">
                <div class="row-nowrap" style="min-width:0">
                  <span class="dot" style="background:{agent.accent_color}"></span>
                  <div>
                    <div class="card-title">{agent.name}</div>
                    <div class="muted">{agent.role}</div>
                  </div>
                </div>
                <span class="pill">{agent.is_builtin ? 'Built-in' : 'Custom'}</span>
              </div>
              <div class="muted">{agent.description}</div>
              <div class="resource-row">
                <span class="muted">Provider</span>
                <strong>{prov?.name || agent.provider_id}</strong>
              </div>
              <div class="resource-row">
                <span class="muted">Model</span>
                <span class="model-chip">{agent.model_id}</span>
              </div>
              <div class="resource-row">
                <span class="muted">Browser Profile</span>
                <span class="muted">{agent.browser_profile_id} ({agent.session_sharing_mode})</span>
              </div>
              <div class="resource-row">
                <span class="muted">Permission Tier</span>
                <span class="pill amber">Level {agent.permission_level}</span>
              </div>
              <div class="row" style="margin-top:auto">
                <button class="btn btn-primary btn-sm" on:click={() => openEditAgentModal(agent)}>
                  Configure Model & Settings
                </button>
                <button class="btn btn-sm" on:click={() => { activeView = 'command'; launchAgentBrowser(agent); }}>
                  Open Browser
                </button>
                {#if !agent.is_builtin}
                  <button class="btn btn-sm btn-danger" on:click={() => handleDeleteAgent(agent.id)}>Delete</button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if activeView === 'providers'}
        <div class="section-header">
          <div>
            <h2 class="section-title">AI Providers & Gateways</h2>
            <div class="muted">
              Includes <strong>Kilo Code Gateway</strong>, <strong>OpenCode Gateway (Zen)</strong>, OpenRouter, OpenAI, Anthropic, Gemini, Ollama, and custom OpenAI-compatible gateways.
            </div>
          </div>
          <div class="row">
            <button class="btn btn-success" on:click={() => runAutoConfigureAgents(null)}>
              ⚡ Auto-Configure All Agents
            </button>
            <button class="btn btn-primary" on:click={() => (showProviderModal = true)}>
              + Add Custom Gateway
            </button>
          </div>
        </div>

        <div class="cards-grid">
          {#each sortedProviders as prov}
            <div class="card" style={prov.id.includes('gateway') ? 'border-color: rgba(139, 92, 246, 0.45)' : ''}>
              <div class="card-header">
                <div>
                  <div class="card-title">{prov.name}</div>
                  {#if prov.id === 'prov-kilo-gateway' || prov.id === 'prov-opencode-gateway'}
                    <span class="pill cyan" style="margin-top:4px; display:inline-block">Gateway Ready</span>
                  {/if}
                </div>
                <span class="pill" class:green={prov.has_api_key || prov.is_local} class:amber={!prov.has_api_key && !prov.is_local}>
                  {prov.is_agent_runtime ? 'Local CLI' : prov.has_api_key ? 'Key Saved' : prov.is_local ? 'Local' : 'Needs Key'}
                </span>
              </div>

              <div class="field">
                <label>Gateway / Base URL</label>
                <input class="input endpoint-text" bind:value={providerUrlInputs[prov.id]} />
              </div>

              {#if !prov.is_local && !prov.is_agent_runtime}
                <div class="row-nowrap">
                  <input
                    class="input"
                    type="password"
                    bind:value={apiKeyInputs[prov.id]}
                    placeholder={prov.has_api_key ? '•••••••• (Saved in OS Vault)' : 'Paste API key...'}
                  />
                  <button class="btn btn-sm" on:click={() => saveProviderKeyAndEndpoint(prov)}>Save</button>
                </div>
              {/if}

              <div class="row">
                <button class="btn btn-sm" on:click={() => handleTestProvider(prov)}>
                  Test & Discover Models
                </button>
                <button
                  class="btn btn-sm btn-primary"
                  on:click={() => runAutoConfigureAgents(prov.id)}
                  title="Automatically assign this provider's best models to all agents"
                >
                  Apply to All Agents
                </button>
              </div>

              {#if providerHealth[prov.id]}
                <div class="muted" style="color: {providerHealth[prov.id].ok ? '#4ade80' : '#fdba74'}">
                  {providerHealth[prov.id].message}
                </div>
              {/if}

              {#if prov.available_models.length > 0}
                <div class="model-chips">
                  {#each prov.available_models.slice(0, 10) as m}
                    <span class="model-chip">{m}</span>
                  {/each}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      {#if activeView === 'mcp'}
        <div class="section-header">
          <div>
            <h2 class="section-title">MCP Server & Custom MCP Client Manager</h2>
            <div class="muted">Connect your own HTTP, SSE, or Stdio MCP servers alongside Aether Desk's built-in MCP server on <code>http://127.0.0.1:7337/mcp</code>.</div>
          </div>
          <button class="btn btn-primary" on:click={() => (showMcpForm = !showMcpForm)}>
            {showMcpForm ? 'Cancel' : '+ Add Custom MCP Server'}
          </button>
        </div>

        {#if showMcpForm}
          <div class="card" style="border-color: var(--border-bright)">
            <div class="card-title">Add Your Own MCP Server</div>
            <div class="form-grid">
              <div class="field">
                <label>Server Name</label>
                <input class="input" bind:value={newMcpName} placeholder="e.g., My Composio MCP / Local Filesystem MCP" />
              </div>
              <div class="field">
                <label>Transport</label>
                <select class="select" bind:value={newMcpTransport}>
                  <option value="http">HTTP / Streamable HTTP</option>
                  <option value="sse">SSE Endpoint</option>
                  <option value="stdio">Stdio Local Command</option>
                </select>
              </div>
              <div class="field">
                <label>{newMcpTransport === 'stdio' ? 'Command Binary' : 'MCP Endpoint URL'}</label>
                <input
                  class="input"
                  bind:value={newMcpEndpoint}
                  placeholder={newMcpTransport === 'stdio' ? 'e.g., npx or uvx' : 'https://your-mcp-server.example/mcp'}
                />
              </div>
              <div class="field">
                <label>Optional Arguments (space-separated)</label>
                <input class="input" bind:value={newMcpArgs} placeholder="e.g., -y @modelcontextprotocol/server-filesystem ." />
              </div>
            </div>
            <div class="row">
              <button class="btn btn-primary" on:click={addCustomMcpServer}>Save MCP Server</button>
              <button class="btn" on:click={() => (showMcpForm = false)}>Cancel</button>
            </div>
          </div>
        {/if}

        <div class="cards-grid">
          {#each mcpServers as srv}
            <div class="card">
              <div class="card-header">
                <div class="card-title">{srv.name}</div>
                <span class="pill" class:green={srv.enabled && (srv.status === 'running' || srv.status === 'connected' || srv.status === 'ready')}>
                  {srv.status}
                </span>
              </div>
              <div class="endpoint-text">{srv.transport.toUpperCase()} · {srv.endpoint_or_command} {srv.args.join(' ')}</div>
              <div class="muted">Tools discovered: {srv.tools_count}</div>
              <div class="row" style="margin-top:auto">
                <button class="btn btn-sm" on:click={() => handleTestMcpServer(srv)}>Test Connection</button>
                {#if srv.transport !== 'builtin'}
                  <button class="btn btn-sm" on:click={() => toggleMcpServer(srv)}>
                    {srv.enabled ? 'Disable' : 'Enable'}
                  </button>
                  <button class="btn btn-sm btn-danger" on:click={() => handleDeleteMcpServer(srv)}>Delete</button>
                {/if}
              </div>
            </div>
          {/each}
        </div>

        <div class="card">
          <div class="card-title">Built-in Aether MCP Tools ({builtinTools.length})</div>
          <div class="cards-grid">
            {#each builtinTools as t}
              <div style="padding:8px; border:1px solid var(--border-subtle); border-radius:8px">
                <div class="row" style="justify-content:space-between">
                  <code style="color:#c4b5fd">{t.name}</code>
                  <span class="pill">Tier {t.required_permission}</span>
                </div>
                <div class="muted" style="margin-top:4px">{t.description}</div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      {#if activeView === 'vault'}
        <h2 class="section-title">Persistent Browser Profiles & Encrypted OS Credential Vault</h2>
        <div class="cards-grid">
          <div class="card">
            <div class="card-title">Create Persistent Browser Profile</div>
            <input class="input" bind:value={newProfileName} placeholder="Profile Name (e.g., Work GitHub)" />
            <input class="input" bind:value={newProfilePurpose} placeholder="Purpose" />
            <select class="select" bind:value={newProfileSharing}>
              <option value="isolated">Isolated (Single Agent Only)</option>
              <option value="shared_auth_isolated_tabs">Shared Auth / Isolated Tabs</option>
              <option value="shared_session">Shared Session</option>
              <option value="read_only">Read-Only Session</option>
            </select>
            <button class="btn btn-primary" on:click={handleCreateProfile}>Create Profile</button>
          </div>

          <div class="card">
            <div class="card-title">Save Encrypted Site Credential</div>
            <input class="input" bind:value={credLabel} placeholder="Label (e.g., GitHub Account)" />
            <input class="input" bind:value={credDomain} placeholder="Domain (e.g., github.com)" />
            <input class="input" bind:value={credUsername} placeholder="Username / Email" />
            <input class="input" type="password" bind:value={credPassword} placeholder="Password (encrypted in OS Vault)" />
            <button class="btn btn-primary" on:click={handleSaveCredential}>Save to OS Vault</button>
          </div>
        </div>

        <div class="card">
          <div class="card-title">Saved Credentials ({credentials.length}) — Passwords Never Exposed to Agents</div>
          {#each credentials as c}
            <div class="resource-row">
              <span><strong>{c.label}</strong> ({c.domain}) · {c.username}</span>
              <span class="pill green">Vault Encrypted</span>
            </div>
          {/each}
        </div>
      {/if}

      {#if activeView === 'settings'}
        <h2 class="section-title">Settings & Native In-App Updater</h2>
        <div class="card">
          <div class="card-header">
            <div>
              <div class="card-title">Aether Desk Software Updates</div>
              <div class="muted">Current installed version: <strong>v{status?.app_version || '1.1.0'}</strong></div>
            </div>
            <button class="btn btn-primary" disabled={checkingUpdate} on:click={handleCheckUpdates}>
              {checkingUpdate ? 'Checking...' : 'Check for Updates'}
            </button>
          </div>
          {#if updateInfo}
            <div class="resource-row">
              <span>Latest GitHub Release: <strong>v{updateInfo.latest_version}</strong></span>
              <span class="pill" class:green={updateInfo.update_available}>
                {updateInfo.update_available ? 'Update Available' : 'Up to Date'}
              </span>
            </div>
            {#if updateInfo.release_notes}
              <div class="muted" style="white-space:pre-wrap">{updateInfo.release_notes}</div>
            {/if}
            {#if updateInfo.update_available && updateInfo.download_url}
              <button class="btn btn-success" disabled={installingUpdate} on:click={handleInstallUpdate}>
                {installingUpdate ? `Downloading... ${updateProgress}%` : `Download & Install v${updateInfo.latest_version}`}
              </button>
            {/if}
          {/if}
        </div>
        <div class="card">
          <div class="card-title">Workspace Storage & Security</div>
          <div class="resource-row"><span>Data Directory</span><code class="endpoint-text">{status?.data_dir || ''}</code></div>
          <div class="resource-row"><span>Embedded Browser Engine</span><code class="endpoint-text">{status?.detected_browser || 'Not detected'}</code></div>
          <div class="resource-row"><span>Local MCP Server</span><code>{status?.mcp_server_url || 'http://127.0.0.1:7337/mcp'}</code></div>
        </div>
      {/if}
    </div>
  </main>
</div>

{#if showAgentModal && editingAgent}
  <div class="modal-backdrop" on:click|self={() => (showAgentModal = false)} role="presentation">
    <div class="modal">
      <div class="card-header">
        <div class="card-title">{editingAgent.id ? `Configure ${editingAgent.name}` : 'Create New Agent'}</div>
        <button class="btn btn-sm" on:click={() => (showAgentModal = false)}>✕</button>
      </div>
      <div class="form-grid">
        <div class="field">
          <label>Agent Name</label>
          <input class="input" bind:value={editingAgent.name} placeholder="e.g., Code Reviewer" />
        </div>
        <div class="field">
          <label>Role</label>
          <input class="input" bind:value={editingAgent.role} placeholder="e.g., Security Auditor" />
        </div>
        <div class="field">
          <label>AI Provider / Gateway</label>
          <select class="select" bind:value={editingAgent.provider_id} on:change={handleAgentProviderChange}>
            {#each sortedProviders as p}
              <option value={p.id}>{p.name} {p.has_api_key || p.is_local ? '✓' : '(needs key)'}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label>AI Model (Auto-Populated)</label>
          <select class="select" bind:value={editingAgent.model_id}>
            {#each providerModelsFor(editingAgent.provider_id) as m}
              <option value={m}>{m}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label>Custom Model Override (optional)</label>
          <input class="input" bind:value={customModelInput} placeholder="Leave blank to use dropdown above" />
        </div>
        <div class="field">
          <label>Thinking Mode</label>
          <select class="select" bind:value={editingAgent.thinking_mode}>
            <option value="fast">Fast</option>
            <option value="balanced">Balanced</option>
            <option value="deep">Deep</option>
          </select>
        </div>
        <div class="field">
          <label>Permission Level</label>
          <select class="select" bind:value={editingAgent.permission_level}>
            <option value={0}>Level 0 — Read Only</option>
            <option value={1}>Level 1 — Browser Interaction</option>
            <option value={2}>Level 2 — Workspace Write</option>
            <option value={3}>Level 3 — Authenticated Sessions</option>
            <option value={4}>Level 4 — Full Autonomy</option>
          </select>
        </div>
        <div class="field">
          <label>Session Sharing Mode</label>
          <select class="select" bind:value={editingAgent.session_sharing_mode}>
            <option value="isolated">Isolated (Own Browser)</option>
            <option value="shared_auth_isolated_tabs">Shared Auth / Isolated Tabs</option>
            <option value="shared_session">Shared Session</option>
            <option value="read_only">Read Only</option>
          </select>
        </div>
      </div>

      <div class="field">
        <label>Assigned Browser Profile</label>
        <select class="select" bind:value={editingAgent.browser_profile_id} disabled={createDedicatedProfileOnSave}>
          {#each profiles as prof}
            <option value={prof.id}>{prof.name} ({prof.sharing_mode})</option>
          {/each}
        </select>
        {#if !editingAgent.id}
          <label class="row-nowrap muted" style="margin-top:4px">
            <input type="checkbox" bind:checked={createDedicatedProfileOnSave} />
            Auto-create dedicated persistent browser profile for this agent
          </label>
        {/if}
      </div>

      <div class="field">
        <label>System Prompt</label>
        <textarea class="textarea" bind:value={editingAgent.system_prompt}></textarea>
      </div>

      <div class="row" style="justify-content:flex-end">
        <button class="btn" on:click={() => (showAgentModal = false)}>Cancel</button>
        <button class="btn btn-primary" on:click={saveAgentModal}>Save Agent</button>
      </div>
    </div>
  </div>
{/if}

{#if showProviderModal}
  <div class="modal-backdrop" on:click|self={() => (showProviderModal = false)} role="presentation">
    <div class="modal">
      <div class="card-header">
        <div class="card-title">Add Custom OpenAI-Compatible Provider / Gateway</div>
        <button class="btn btn-sm" on:click={() => (showProviderModal = false)}>✕</button>
      </div>
      <div class="field">
        <label>Provider Name</label>
        <input class="input" bind:value={newProvName} placeholder="e.g., Groq / Together / Custom Gateway" />
      </div>
      <div class="field">
        <label>OpenAI-Compatible Base URL</label>
        <input class="input" bind:value={newProvUrl} placeholder="https://api.example.com/v1" />
      </div>
      <div class="field">
        <label>Default Model ID</label>
        <input class="input" bind:value={newProvModel} placeholder="e.g., llama-3.3-70b-versatile" />
      </div>
      <div class="row" style="justify-content:flex-end">
        <button class="btn" on:click={() => (showProviderModal = false)}>Cancel</button>
        <button class="btn btn-primary" on:click={createCustomProvider}>Add Provider</button>
      </div>
    </div>
  </div>
{/if}

{#if expandedInstance}
  {@const agentOwner = agents.find((a) => a.id === expandedInstance.agent_id)}
  <div class="modal-backdrop" on:click|self={() => (expandedInstanceId = null)} role="presentation">
    <div class="modal browser-modal">
      <div class="card-header">
        <div class="row-nowrap">
          <strong>{agentOwner?.name || 'Agent'} — Embedded In-App Browser</strong>
          <span class="pill green">Persistent Session</span>
        </div>
        <div class="row-nowrap">
          <button class="btn btn-sm" on:click={() => sendBrowserNavAction(expandedInstance, 'back')}>←</button>
          <button class="btn btn-sm" on:click={() => sendBrowserNavAction(expandedInstance, 'forward')}>→</button>
          <button class="btn btn-sm" on:click={() => sendBrowserNavAction(expandedInstance, 'reload')}>↻</button>
          <button class="btn btn-sm" on:click={() => (expandedInstanceId = null)}>Close ✕</button>
        </div>
      </div>
      <div class="row-nowrap">
        <input
          class="url-input"
          value={expandedInstance.current_url}
          on:keydown={(e) => {
            if (e.key === 'Enter') {
              api.navigateBrowser(expandedInstance.instance_id, e.currentTarget.value).then(upsertInstanceInState);
            }
          }}
        />
        <input
          class="url-input"
          style="max-width:300px"
          bind:value={typeInputs['expanded']}
          placeholder="Type into page & press Enter..."
          on:keydown={(e) => e.key === 'Enter' && sendBrowserText(expandedInstance, 'expanded', true)}
        />
        <button class="btn btn-sm" on:click={() => sendBrowserText(expandedInstance, 'expanded', true)}>Type</button>
        <button class="btn btn-sm" on:click={() => sendBrowserKey(expandedInstance, 'Backspace')}>⌫</button>
        <button class="btn btn-sm" on:click={() => sendBrowserKey(expandedInstance, 'Enter')}>↵</button>
      </div>
      <div class="browser-viewport" style="flex:1; aspect-ratio:auto">
        {#if expandedInstance.last_screenshot_base64}
          <img
            src={`data:image/jpeg;base64,${expandedInstance.last_screenshot_base64}`}
            alt="Full-screen embedded browser"
            style="object-fit:contain; background:#05070e"
            on:click={(e) => handleViewportClick(expandedInstance, e)}
            on:wheel={(e) => handleViewportWheel(expandedInstance, e)}
          />
        {:else}
          <div class="browser-placeholder">Loading live frame...</div>
        {/if}
      </div>
    </div>
  </div>
{/if}
