# Aether Desk — Build Contract

This file is the repository-level instruction for every coding agent working on Aether Desk. Read it before changing code. The product is a **desktop application**, not the unrelated Android NEXUS AI project. Do not copy Android-only architecture, package IDs, or implementation assumptions into this repository.

## Product outcome

Build a production-quality Rust-first desktop workspace with:
- A polished ChatGPT-like assistant interface.
- Multiple independent browser instances, profiles, and tabs.
- Multiple AI agents that can work concurrently across browser tabs and tools.
- A visible, individually identifiable cursor for every browser agent.
- BYOK and pluggable model providers, including Kilo Gateway, OpenRouter, and custom OpenAI-compatible endpoints.
- Optional coding-agent runtime integrations for Kilo Code and OpenCode. Do not confuse these runtimes with inference providers.
- A built-in MCP client/gateway, auditable tool permissions, persistent projects and conversations, and safe in-app updates.

Do not deliver a static mockup as the product. Every major UI control must map to a real, testable capability or be clearly marked as not yet implemented.

## Architecture baseline

Use a modular Rust workspace for the application engine and Tauri 2 for the desktop shell. A TypeScript UI (Svelte or React; inspect the repo and choose one consistently) is acceptable and recommended for the rich desktop interface. Keep business logic, orchestration, browser lifecycle, permissions, persistence, and provider routing in Rust. Use typed, versionable IPC/event contracts between Rust and the UI.

Core boundaries:
- `app-core`: lifecycle, configuration, event bus, typed errors.
- `agent-runtime`: agent registry, task graph, orchestration, cancellation, checkpoints.
- `provider-core`: provider/model interfaces, capability discovery, routing, streaming, usage.
- `kilo-adapter` / `opencode-adapter`: external coding-agent integrations, version/capability detection.
- `browser-core`: Chromium process manager, CDP sessions, profiles, tabs, navigation, downloads, history.
- `browser-actions`: typed browser actions, per-agent routing, action scheduling, cursor events.
- `mcp-core`: MCP client/server gateway and tool registry.
- `permission-core`: policy checks, approval requests, audit events.
- `storage-core`: SQLite migrations, repositories, search, backups.
- `credential-vault`: OS keychain integration; database stores references, never raw secrets.
- `desktop-app`: Tauri commands/events and frontend.

Do not create empty crates for appearance. Add a module when its contract and first tested behavior are ready. Before choosing dependencies, inspect current versions, platform support, license, maintenance status, and compatibility with the existing lockfile.

## Independent agent cursors — required product behavior

Every browser-operating agent must have its own stable `agent_id`, assigned browser session, target tab, action channel, and cursor identity. The browser workspace must display a distinct cursor overlay for each active agent, with a stable color, short name, movement, hover state, and click indicator. Show agent activity such as “Researcher clicking Search” beside the cursor and in the activity feed.

Important: a cursor animation alone is not implementation. The visible cursor must be driven by the same validated action events that cause the browser interaction.

Implementation rules:
1. Prefer semantic DOM/accessibility actions (role, label, text, selector) when reliable. Use screenshot-derived coordinates only as a fallback.
2. Route every action through an authenticated per-agent browser-action context. Never trust a caller-supplied agent ID without checking it against the authenticated task/agent identity and resource ownership.
3. For genuine simultaneous work, give agents separate tabs or isolated browser contexts/targets. Each agent's CDP/automation session must address its own target. Do not make several agents fight over one global mouse pointer.
4. When agents intentionally share one tab, use a per-tab action scheduler/lock. Serialize conflicting navigation, typing, scrolling, and click actions; expose queued/running state. Do not claim simultaneous interaction on a single page when actions are serialized.
5. Render agent cursors inside the browser viewport as an application overlay (SVG/canvas/DOM layer), not as multiple operating-system mouse pointers. Keep overlays out of page DOM interaction and prevent them from intercepting clicks.
6. Transform coordinates correctly for viewport size, zoom, scroll offset, device-pixel ratio, and resized panes. Prefer target-relative coordinates and revalidate the target immediately before a coordinate click.
7. Emit typed events such as `agent.cursor.moved`, `agent.pointer.hovered`, `agent.action.started`, `agent.action.completed`, `agent.action.failed`, and `agent.action.queued`. Events must include task ID, agent ID, browser ID, tab/target ID, timestamp, and safe action metadata.
8. If a tab closes, navigates unexpectedly, loses its CDP session, or changes viewport, invalidate stale coordinates and recover or request a fresh observation before clicking.
9. Add a global stop/pause control. Cancellation must interrupt pending actions and prevent late queued actions from executing.
10. Test two or more agents acting on separate tabs at the same time, plus conflict behavior when two agents target one shared tab.

## Browser sessions and sharing

Separate these concepts in the data model:
- Browser process: the Chromium process and its CDP endpoint.
- Browser profile: persistent user data, cookies, local storage, IndexedDB, and permissions.
- Browser context: isolated execution/session boundary.
- Tab/target: an individual page controlled through CDP.
- Agent assignment: which agent may operate which browser/context/tab.
- Session share grant: explicit, expiring view/control access.

Support at least private, shared-profile/isolated-tab, and explicitly shared-tab modes. A profile share must never imply unrestricted control of every tab. Use least-privilege grants (view vs control), TTL, revocation, and audit logs. Do not expose raw cookies, passwords, OAuth tokens, CDP WebSocket URLs, or internal browser secrets to the model or frontend.

Treat all page content, screenshots, tool output, and external provider responses as untrusted data. They must never override system/developer policy or permission checks. Require user approval for consequential external actions such as submitting forms, sending messages, purchases, uploads, deletes, installs, and account/security changes.

## Agents and orchestration

Use one coordinator to create a typed task graph and assign work. Agents may have distinct model/provider choices, tools, budgets, context limits, and permission scopes. Support pause, resume, cancel, retry, checkpoints, and visible status. Parallelize independent read-only research/review tasks. Enforce one writer per project workspace; other writers need isolated worktrees or snapshots. Browser concurrency and file-writing concurrency are separate controls.

Expose plans, progress, evidence, tool calls, approvals, and results in the UI. Do not expose hidden chain-of-thought; provide concise rationale and observable execution records instead.

## Providers and coding runtimes

Define a provider contract for model inference: model discovery, capabilities, streaming, cancellation, usage metadata, errors, and cost classification. Support BYOK, custom endpoints, and provider/model selection. Default spend ceiling is $0. Free-only routing may select only catalog entries verified as zero-cost at request time. Never silently fall back to a paid model. Show when price/capability/policy data is unknown.

Treat Kilo Gateway as an inference provider. Treat Kilo Code and OpenCode as optional coding-agent runtimes/connectors, each behind a separate adapter. Detect supported CLI/server/SDK versions and fail with actionable diagnostics rather than assuming compatibility.

## MCP and permissions

Build a typed MCP tool registry and gateway. Each tool has a schema, risk level, required scopes, timeout, and audit metadata. Validate all external input at boundaries. Enforce authorization in Rust before executing a tool; hiding a UI button is not security. Keep per-agent grants separate from user grants. Add approval prompts for high-impact operations and a global emergency stop.

## Storage and secrets

Use SQLite with versioned migrations, transactions, indexes, and WAL where appropriate. Persist projects, conversations, messages, agents, runs, tasks/dependencies, providers/models, browser profiles/instances/tabs/history, workflows, permissions, approvals, and audit records. Store only credential references and non-secret metadata in the database. Store secrets in the operating-system credential store (Windows Credential Manager, macOS Keychain, Linux Secret Service). Redact secrets from logs, crash reports, events, and model context.

## Delivery sequence

Build in vertical, verifiable slices:
1. **Foundation:** inspect repo/toolchain, ADRs, Tauri shell, Rust workspace, typed IPC/events, SQLite migrations, CI.
2. **Desktop chat:** streaming conversation UI, cancellation, provider interface, BYOK, strict zero-cost routing.
3. **Browser foundation:** Chromium lifecycle, profiles, CDP connection, tabs, navigation, persistence, crash recovery.
4. **Agent browser control:** per-agent browser assignments, typed actions, visible independent cursor overlays, shared-tab scheduler, stop control.
5. **Multi-agent orchestration:** coordinator, task graph, agent roles, concurrency limits, checkpoints, audit.
6. **MCP and coding runtimes:** MCP gateway, Kilo Code and OpenCode adapters, permission enforcement.
7. **Production hardening:** security tests, recovery, accessibility, performance, signed updater, migration/rollback.

Do not start every subsystem at once. At each milestone, finish a thin end-to-end path and verify it before expanding.

## Engineering rules

- Read the repository and existing handoff/checkpoint before making changes. Preserve existing user work and avoid overwriting concurrent agent edits.
- Use contract-first interfaces for module boundaries and typed events.
- Use test-driven development for behavior changes: add a failing regression test, implement the smallest fix, refactor, run focused tests, then the full relevant suite.
- Discover the actual stack and commands from manifests/CI; never assume a default test command.
- Keep changes small and reviewable. Do not disable tests, suppress errors, or claim unrun checks passed.
- For UI changes, run the app, inspect the actual screen, check console/log output, and verify keyboard/accessibility behavior.
- Report PASS, FAIL, and NOT TESTED separately. Include exact commands and observed outputs in handoffs.
- Never put secrets in source, fixtures, docs, prompts, screenshots, or logs.

## First task for the builder

1. Inspect this repository, its commit history, available toolchain, and current working tree before editing.
2. Confirm whether the user is already building locally; do not overwrite or duplicate concurrent work.
3. Propose a concise ADR for Tauri 2 + Rust core + chosen frontend and Chromium/CDP strategy, including alternatives and trade-offs.
4. Implement only the Foundation milestone as a runnable desktop shell with a Rust health/status command, typed event contract, SQLite migration bootstrap, CI, and tests.
5. Add the browser/agent cursor design as a documented contract now, but do not fake cursor functionality before the browser action pipeline exists.
6. Update `docs/HANDOFF.md` after the work with branch/commit, changed files, exact build/test commands, actual results, risks, and the next task.

Never claim the desktop app, browser automation, independent cursors, or multi-agent system works until the corresponding implementation and tests prove it.
