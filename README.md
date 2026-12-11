# Aether Desk (v1.0.0)

**Rust-first Multi-Agent Desktop Workspace** built with **Tauri 2**, **Svelte + TypeScript**, **SQLite (WAL)**, **Persistent Multi-Instance Chromium (CDP)**, **BYOK + Kilo Code + OpenCode**, **Built-in MCP Gateway**, and a **Native In-App Updater**.

## Key Capabilities in v1.0.0

- **Per-Agent Ownership**: Every built-in or custom agent can have its own dedicated persistent Chromium profile, AI provider & model, thinking mode (`Instant`, `Balanced`, `Deep`, `Maximum`), permission level (`0`–`4`), and accent color.
- **Multi-Agent Browser Grid**: Launch, navigate, and monitor multiple independent Chromium processes concurrently with controlled session sharing modes (`Isolated`, `Shared Session`, `Shared Auth / Isolated Tabs`, `Read-Only`).
- **BYOK & Coding Agent Runtimes**: Native adapters for OpenRouter, OpenAI, Anthropic, Google Gemini, Ollama (local), **Kilo Code**, and **OpenCode** with dynamic model discovery and OS-keychain secret storage.
- **Built-in MCP Server (`http://127.0.0.1:7337/mcp`)**: Exposes permission-checked `browser.*`, `session.*`, `agent.*`, and `audit.*` tools to internal agents and external MCP clients.
- **Native In-App Updater**: Automatically checks GitHub Releases (`kzen390-debug/aether-desk`), displays release notes, streams downloads with live progress, and launches the platform installer without touching persistent browser profiles.
