# Relay — Architecture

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
┌──────────────────────────── Relay (Tauri 2 process) ─────────────────────────────┐
│                                                                                  │
│  WebView (React)                         Rust core                               │
│  ─────────────────                       ─────────────────────────────────────   │
│  features/*  (views)                     commands/   typed IPC surface           │
│     │                                    workspace/  scoped FS, watcher, git     │
│     ▼                                    secrets/    OS keychain (keyring)       │
│  core/*  (domain, interfaces)            db/         SQLite (rusqlite + migrations)│
│     │                                    terminal/   PTY sessions (portable-pty) │
│     ▼                                    policy/     command approval rules      │
│  core/ipc  ── invoke / events ─────────► agent_host/ supervises engine sidecar   │
│                                                 │                                │
└─────────────────────────────────────────────────┼────────────────────────────────┘
                                                  │ spawn, 127.0.0.1, random password,
                                                  │ isolated OPENCODE_CONFIG_DIR,
                                                  │ provider keys injected via env
                                                  ▼
                                    OpenCode server (sidecar binary)
                                    → talks to the provider the user chose
```

**Why Rust owns the sidecar:** the engine needs provider credentials. Only Rust can read the
OS keychain, so only Rust starts the engine, injects keys as environment variables of that one
child process, and holds the engine's server password. The WebView talks to the engine through
Rust (proxied requests + forwarded event stream), so the password and keys never enter JS.

## 3. Folder structure

```
relay/
├─ docs/
│  ├─ ARCHITECTURE.md          this file
│  ├─ ROADMAP.md               milestones
│  └─ adr/                     architecture decision records
├─ src/                        WebView (React + TS)
│  ├─ main.tsx                 entry
│  ├─ app/                     shell: layout, navigation, global shortcuts
│  ├─ features/                one folder per product area (views + feature hooks)
│  │  ├─ workspace/
│  │  ├─ conversations/
│  │  ├─ agent/
│  │  ├─ review/
│  │  ├─ providers/
│  │  └─ settings/
│  ├─ core/                    framework-free domain layer (no React imports)
│  │  ├─ models/               model descriptors + capabilities
│  │  ├─ providers/            provider kinds, config, ProviderAdapter interface
│  │  ├─ agent/                AgentEngine / AgentSession interfaces, action log
│  │  ├─ workspace/            workspace, file tree, change set types
│  │  └─ ipc/                  typed wrappers around Tauri invoke/events
│  ├─ components/ui/           shadcn/ui primitives (owned source, restyled)
│  ├─ lib/                     small utilities
│  └─ styles/                  Tailwind entry + design tokens
├─ src-tauri/                  Rust core
│  ├─ src/
│  │  ├─ lib.rs                builder, plugin + command registration
│  │  ├─ error.rs              serializable AppError
│  │  └─ commands/             IPC handlers (thin; delegate to domain modules)
│  │     (planned: workspace/, secrets/, db/, terminal/, policy/, agent_host/)
│  ├─ capabilities/            Tauri 2 permission sets (least privilege)
│  └─ tauri.conf.json
└─ (planned) engines/opencode/ adapter package + sidecar fetch script
```

Rules:
- `features/*` may import `core/*`, `components/*`, `lib/*`. Never another feature's internals.
- `core/*` imports nothing from React, Tauri UI packages or engine SDKs, except `core/ipc`,
  which is the one place that imports `@tauri-apps/api`.
- Engine SDKs are imported only inside their adapter (`engines/<name>`).

## 4. Data and storage

| Data | Where | Notes |
|---|---|---|
| API keys, tokens | OS credential store (Windows Credential Manager, macOS Keychain, Secret Service) via `keyring` crate | SQLite stores only a `secret_ref` like `relay/provider/<id>` |
| Providers, models, sessions, messages, action log, settings | SQLite in the app data dir | migrations versioned in Rust |
| Workspace files | user's disk | accessed only through scoped Rust commands |
| Engine state | isolated `OPENCODE_CONFIG_DIR` under app data | never the user's global OpenCode config |

## 5. Security model

- **Filesystem scope.** Rust keeps a set of opened workspace roots. Every path argument is
  canonicalized and must be inside one of them (symlinks resolved). Anything else returns
  `AppError::OutOfScope` unless the user approves a one-off grant. The Tauri `fs` plugin is
  not exposed to the WebView.
- **Commands.** Agent-requested shell commands go through `policy/`: classified
  (read-only / mutating / destructive / network), shown verbatim to the user, and executed only
  after approval unless the user created an explicit allow rule. Engine permission requests
  (OpenCode's `permission.asked`) are mapped onto the same approval UI — Relay is the single
  approval authority, and the engine is configured with `ask` for edits and bash.
- **Action log.** Every tool call, file write, command, approval and rejection is appended to an
  `agent_actions` table. The log is append-only from the app's point of view.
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
| R3 | **Windows behaviour** of the engine (paths, shells, PTY, line endings) gets less upstream testing than macOS/Linux. | Agent tool failures on Windows | Test Windows early (Milestone 4); normalize paths in the adapter; PowerShell vs bash detection. |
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
