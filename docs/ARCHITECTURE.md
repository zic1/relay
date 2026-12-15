# Relay â€” Architecture

Status: foundation (Milestone 0). This document is the source of truth for structural
decisions. Decisions with lasting consequences are recorded as ADRs in `docs/adr/`.

## 1. Goals that shape the architecture

1. **Provider-agnostic.** No module outside `core/providers` and the Rust provider adapters may
   know which company serves a model. Capabilities are data, not assumptions.
2. **Secure by construction.** Secrets never touch SQLite, logs or the WebView's storage.
   The filesystem and the shell are reachable only through Rust commands that check scope.
3. **Replaceable agent engine.** OpenCode is the first engine, behind an `AgentEngine`
   interface. The UI never imports an engine SDK directly.
4. **UI is a view of state, not the owner of it.** React components render state from stores;
   business logic lives in `src/core` (pure TS) and `src-tauri` (Rust).

## 2. Process model

```
â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ Relay (Tauri 2 process) â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
â”‚                                                                                  â”‚
â”‚  WebView (React)                         Rust core                               â”‚
â”‚  â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€                       â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€   â”‚
â”‚  features/*  (views)                     commands/   typed IPC surface           â”‚
â”‚     â”‚                                    workspace/  scoped FS, watcher, git     â”‚
â”‚     â–¼                                    secrets/    OS keychain (keyring)       â”‚
â”‚  core/*  (domain, interfaces)            db/         SQLite (rusqlite + migrations)â”‚
â”‚     â”‚                                    terminal/   PTY sessions (portable-pty) â”‚
â”‚     â–¼                                    exec/       commands, approvals, audit  â”‚
â”‚  core/ipc  â”€â”€ invoke / events â”€â”€â”€â”€â”€â”€â”€â”€â”€â–º agent_host/ supervises engine sidecar   â”‚
â”‚                                                 â”‚                                â”‚
â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”¼â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
                                                  â”‚ spawn, 127.0.0.1, random password,
                                                  â”‚ isolated OPENCODE_CONFIG_DIR,
                                                  â”‚ provider keys injected via env
                                                  â–¼
                                    OpenCode server (sidecar binary)
                                    â†’ talks to the provider the user chose
```

**Why Rust owns the sidecar:** the engine needs provider credentials. Only Rust can read the
OS keychain, so only Rust starts the engine, injects keys as environment variables of that one
child process, and holds the engine's server password. The WebView talks to the engine through
Rust (proxied requests + forwarded event stream), so the password and keys never enter JS.

## 3. Folder structure

```
relay/
â”œâ”€ docs/
â”‚  â”œâ”€ ARCHITECTURE.md          this file
â”‚  â”œâ”€ ROADMAP.md               milestones
â”‚  â””â”€ adr/                     architecture decision records
â”œâ”€ src/                        WebView (React + TS)
â”‚  â”œâ”€ main.tsx                 entry
â”‚  â”œâ”€ app/                     shell: layout, navigation, global shortcuts
â”‚  â”œâ”€ features/                one folder per product area (views + feature hooks)
â”‚  â”‚  â”œâ”€ workspace/
â”‚  â”‚  â”œâ”€ conversations/
â”‚  â”‚  â”œâ”€ agent/
â”‚  â”‚  â”œâ”€ review/
â”‚  â”‚  â”œâ”€ office/              Relay Office: Canvas 2D pixel-art view of agent activity (ADR-0005)
â”‚  â”‚  â”œâ”€ providers/
â”‚  â”‚  â””â”€ settings/
â”‚  â”œâ”€ core/                    framework-free domain layer (no React imports)
â”‚  â”‚  â”œâ”€ models/               model descriptors + capabilities
â”‚  â”‚  â”œâ”€ providers/            provider kinds, config, ProviderAdapter interface
â”‚  â”‚  â”œâ”€ agent/                AgentEngine / AgentSession interfaces, action log
â”‚  â”‚  â”œâ”€ workspace/            workspace, file tree, change set types
â”‚  â”‚  â””â”€ ipc/                  typed wrappers around Tauri invoke/events
â”‚  â”œâ”€ components/ui/           shadcn/ui primitives (owned source, restyled)
â”‚  â”œâ”€ lib/                     small utilities
â”‚  â””â”€ styles/                  Tailwind entry + design tokens
â”œâ”€ src-tauri/                  Rust core
â”‚  â”œâ”€ src/
â”‚  â”‚  â”œâ”€ lib.rs                builder, plugin + command registration
â”‚  â”‚  â”œâ”€ error.rs              serializable AppError
â”‚  â”‚  â”œâ”€ state.rs              AppState: database, open workspaces, command and provider services
â”‚  â”‚  â”œâ”€ db/                   SQLite connection + migrations
â”‚  â”‚  â”œâ”€ workspace/            scope checks, file operations, registry, watcher
â”‚  â”‚  â”œâ”€ exec/                 parse, classify, policy, redact, runner, service, audit (ADR-0004)
â”‚  â”‚  â”œâ”€ providers/            secrets (keyring), HTTP client, per-protocol adapters, model store (ADR-0006)
â”‚  â”‚  â””â”€ commands/             IPC handlers (thin; delegate to domain modules)
â”‚  â”‚     (planned: terminal/, agent_host/)
â”‚  â”œâ”€ capabilities/            Tauri 2 permission sets (least privilege)
â”‚  â””â”€ tauri.conf.json
â””â”€ (planned) engines/opencode/ adapter package + sidecar fetch script
```

Rules:
- `features/*` may import `core/*`, `components/*`, `lib/*`, and another feature's public
  components and hooks (e.g. `CommandPanel`, `useCommands`), never its internal state.
- `core/*` imports nothing from React, Tauri UI packages or engine SDKs, except `core/ipc`,
  which is the one place that imports `@tauri-apps/api`.
- Engine SDKs are imported only inside their adapter (`engines/<name>`).

## 4. Data and storage

| Data | Where | Notes |
|---|---|---|
| API keys, tokens | OS credential store (Windows Credential Manager, macOS Keychain, Secret Service) via `keyring` crate | service `relay`, account `provider/<id>`; SQLite stores only a `has_key` flag (ADR-0006) |
| Providers, models, sessions, messages, action log, settings | SQLite in the app data dir | migrations versioned in Rust |
| Workspace files | user's disk | accessed only through scoped Rust commands |
| Agent command log | SQLite `command_runs` | agent commands only; redacted command, args and output (max 512 KB per run); never environment variables |
| Engine state | isolated `OPENCODE_CONFIG_DIR` under app data | never the user's global OpenCode config |

## 5. Security model

- **Filesystem scope.** Rust keeps a set of opened workspace roots. Every path argument is
  canonicalized and must be inside one of them (symlinks resolved). Anything else returns
  `AppError::OutOfScope` unless the user approves a one-off grant. The Tauri `fs` plugin is
  not exposed to the WebView.
- **Commands** (ADR-0004, `src-tauri/src/exec`). Every command, from the user or an agent, goes
  through `CommandService`: parsed without a shell, classified (read / write / network /
  destructive / blocked) and shown verbatim. Commands the user types run immediately; agent
  commands run only after approval, except read-only ones if the user allows that; destructive
  ones are confirmed again in a native dialog the WebView cannot answer. The WebView approves a pending request *id*, never an argv.
  Engine permission requests (OpenCode's `permission.asked`) will be mapped onto the same
  service: Relay is the single approval authority, and the engine is configured with `ask`.
- **Command audit log.** `command_runs` records each agent request's command, working directory,
  classification, decision, timestamps, exit code and output, all redacted (`exec::redact`);
  environment variables are never stored.
- **Action log.** Every tool call, file write, command, approval and rejection is appended to an
  `agent_actions` table. The log is append-only from the app's point of view.
- **Provider keys** (ADR-0006, `src-tauri/src/providers`). Write-only from the WebView; read by
  Rust only to fill a request header. Sent only over HTTPS or to a loopback host, never in a URL,
  never across a redirect; provider errors are redacted before they reach the UI.
- **Egress.** Project content leaves the machine only inside a request to the provider bound to
  the active session. No telemetry by default.
- **CSP.** Strict `default-src 'self'`; no remote scripts; IPC only.

## 6. Agent engine integration

`AgentEngine` (see `src/core/agent/types.ts`) is the boundary. The OpenCode adapter:
1. asks Rust to ensure the sidecar is running for a workspace (`agent_host_start`),
2. creates sessions scoped to the workspace directory,
3. maps OpenCode events (message parts, tool calls, permission requests, file edits) onto
   Relay's `AgentEvent` union,
4. forwards approvals back with `permission.reply`.

Models that lack tool calling cannot run agent mode: `canRunAgent(model)` checks capabilities
and the UI offers chat-only mode instead of failing at runtime.

## 7. Compatibility and integration risks

| # | Risk | Impact | Mitigation |
|---|---|---|---|
| R1 | **OpenCode SDK churn.** The SDK moved from `@opencode-ai/sdk` to `@opencode/sdk` / `@opencode/client`, with new session APIs (`location: { directory }`). More breakage is likely. | Adapter rewrites | Pin exact versions; isolate in `engines/opencode`; contract tests against a recorded event stream. |
| R2 | **Sidecar packaging.** OpenCode ships as a standalone (Bun-compiled) binary. Tauri `externalBin` needs one binary per target triple, named `opencode-<triple>[.exe]`, plus code signing on macOS/Windows. | Build pipeline complexity, larger installer | Fetch-and-verify script pinned by version + checksum; CI matrix per target. |
| R3 | **Windows behaviour** of the engine (paths, shells, PTY, line endings) gets less upstream testing than macOS/Linux. | Agent tool failures on Windows | Test Windows early (Milestone 5); normalize paths in the adapter; PowerShell vs bash detection. |
| R4 | **Credential handling.** OpenCode normally persists provider auth to its own files in plaintext JSON. | Violates "no plaintext keys" | Isolated `OPENCODE_CONFIG_DIR`; inject keys per launch via env from the keychain; never call engine auth-persist APIs; verify on disk in tests. |
| R5 | **Two permission systems.** OpenCode has its own allow/ask/deny config. | Silent auto-approval if misconfigured | Generate engine config with `ask` for edit/bash/webfetch; Relay policy decides; reject unknown permission types by default. |
| R6 | **Engine server exposure.** A localhost HTTP server is reachable by other local processes. | Local privilege abuse | Bind 127.0.0.1, random per-launch password (OpenCode supports `OPENCODE_PASSWORD`), password held only in Rust. |
| R7 | **Provider/model drift.** The engine's model catalogue may not match Relay's registry, and capabilities differ (e.g. small Ollama models without tools). | Runtime errors mid-task | Relay's registry is authoritative; explicit capability flags; gate agent mode on `toolCalling`. |
| R8 | **WebView differences** (WebView2 / WKWebView / WebKitGTK): fonts, scrolling, Monaco performance on Linux. | Visual/perf inconsistency | Test on all three; avoid bleeding-edge CSS; virtualize big lists. |
| R9 | **Tauri 2 capability model.** Plugins (shell, fs) are deny-by-default per window. | Accidental over-permission | Do not expose `shell`/`fs` plugins to the WebView at all; custom Rust commands only. |

## 8. Key decisions (summary)

- ADR-0001: Rust supervises the agent engine; WebView never holds secrets.
- ADR-0002: Relay's model registry + capability flags are authoritative; engines adapt to it.
- ADR-0003: No router library at the shell level; navigation is typed app state (desktop app, no URLs).
- ADR-0004: Commands run without a shell through one Rust approval service shared by users and agents.
- ADR-0005: Relay Office is a dependency-free Canvas 2D view that only consumes agent events; simulated activity is labelled as such.
- ADR-0006: Provider keys live in the OS credential store and are write-only from the WebView; Rust is the only provider HTTP client.
