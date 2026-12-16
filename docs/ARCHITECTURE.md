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
│     ▼                                    exec/       commands, approvals, audit  │
│  core/ipc  ── invoke / events ─────────► agent/      supervises engine sidecar   │
│                                                 │                                │
└─────────────────────────────────────────────────┼────────────────────────────────┘
                                                  │ spawn, 127.0.0.1, random password,
                                                  │ cleared env, private XDG dirs,
                                                  │ provider keys injected via env,
                                                  │ commands back through Relay's MCP tool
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
│  │  ├─ terminal/            xterm.js views of Rust PTY sessions (ADR-0010)
│  │  ├─ review/              Git changes and agent change sets, unified / side-by-side diffs (ADR-0011)
│  │  ├─ office/              Relay Office: Canvas 2D pixel-art view of agent activity (ADR-0005)
│  │  ├─ providers/
│  │  └─ settings/            appearance, command rules, usage and storage sections (ADR-0012)
│  ├─ core/                    framework-free domain layer (no React imports)
│  │  ├─ models/               model descriptors + capabilities
│  │  ├─ conversations/        conversation, message and stream event types
│  │  ├─ providers/            provider kinds, config, ProviderAdapter interface
│  │  ├─ agent/                AgentEngine / AgentSession interfaces, action log
│  │  ├─ workspace/            workspace, file tree, change set types
│  │  ├─ terminal/             terminal session, output and service types
│  │  ├─ review/               repository status, diff, hunk and change-set types
│  │  ├─ settings/             appearance, usage and storage types
│  │  └─ ipc/                  typed wrappers around Tauri invoke/events
│  ├─ components/ui/           shadcn/ui primitives (owned source, restyled)
│  ├─ lib/                     small utilities (incl. the dependency-free syntax highlighter)
│  └─ styles/                  Tailwind entry + design tokens
├─ src-tauri/                  Rust core
│  ├─ src/
│  │  ├─ lib.rs                builder, plugin + command registration
│  │  ├─ error.rs              serializable AppError
│  │  ├─ state.rs              AppState: database, open workspaces, command and provider services
│  │  ├─ db/                   SQLite connection + migrations
│  │  ├─ workspace/            scope checks, file operations, registry, watcher
│  │  ├─ exec/                 parse, classify, policy, redact, runner, service, audit (ADR-0004)
│  │  ├─ providers/            secrets (keyring), HTTP client, per-protocol adapters and chat, model store (ADR-0006)
│  │  ├─ chat/                 conversations, messages, attachments, streaming answers (ADR-0007)
│  │  ├─ terminal/             interactive shells on PTYs: shell choice, sessions, scrollback (ADR-0010)
│  │  ├─ review/               Git status, diffs, stage/unstage/discard via libgit2, discard undo (ADR-0011)
│  │  ├─ settings/             appearance, usage recording and summary, storage sizes and cleanup (ADR-0012)
│  │  └─ commands/             IPC handlers (thin; delegate to domain modules)
│  ├─ capabilities/            Tauri 2 permission sets (least privilege)
│  └─ tauri.conf.json
└─ (planned) engines/opencode/ adapter package + sidecar fetch script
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
| Conversations | SQLite `conversations`, `messages`, `message_attachments` | instructions per conversation; attachments keep the exact text that was sent; answers record how many messages were left out to fit the context window; never API keys |
| Agent change sets | SQLite `agent_turns`, `agent_changes` | one row per prompt; one per file of each approved edit, with its diff (max 1 MB); kept when a session is deleted |
| Agent command log | SQLite `command_runs` | agent commands only; redacted command, args and output (max 512 KB per run); never environment variables |
| Token usage | SQLite `usage_events` | one row per chat answer and agent step: provider, model, source, token counts, cost when known; no text (ADR-0012) |
| Appearance, command rules | SQLite `settings` (`ui.appearance`, exec policy) | validated in Rust; invalid stored values fall back to defaults |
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
  the active session. In conversations that means files the user attached, read by Rust through
  the workspace scope and sent to the conversation's model only (ADR-0007). No telemetry by default.
- **Change review** (ADR-0011, `src-tauri/src/review`). Git is read with libgit2, which runs
  no hooks, fsmonitor commands or filters from the repository. Only a repository rooted at the
  workspace with its `.git` inside it is used; Relay never searches parent folders. The
  WebView sends a scoped path and a content-based hunk id; Rust recomputes the diff and applies
  only a hunk that still matches. Discards are confirmed, backed up in memory for undo, and
  undo is refused if the file changed since.
- **Interactive terminals** (ADR-0010, `src-tauri/src/terminal`). Created only by the user
  through `terminal_*` IPC; the WebView names an open workspace, Rust picks the shell and starts
  it in that workspace's root. Typed input is the user's own interactive execution and isn't
  classified; agents have no route to terminals, so their commands still need M2 approval.
  Shells run with Relay's rights (an elevated Relay is shown as such), without Relay's engine
  settings in their environment, and their process trees are killed when the tab, the
  workspace or Relay closes.
- **Command rules** (ADR-0012). The user's rules can make an agent command ask or be denied;
  they never turn a question into an automatic run. They don't apply to commands the user types.
- **Storage cleanup** (ADR-0012). Clearing logs is confirmed, never removes a command that is
  waiting or running, and leaves the agent action log, conversations and sessions alone.
- **CSP and prototype freeze.** Strict `default-src 'self'`; no remote scripts; IPC only;
  `Object.prototype` frozen (`freezePrototype`).

## 6. Chat and agent are separate paths

| | Chat (`src-tauri/src/chat/`) | Agent (`src-tauri/src/agent/`) |
|---|---|---|
| Who calls the provider | Rust, directly (`providers::chat`) | the OpenCode engine, with the key Relay passes it |
| What the model sees | messages, the conversation's instructions, files the user attached | the workspace, through the engine's tools |
| Tools | none | read files; edits and commands only after approval in Relay |
| Can change the workspace | no | yes, per approved edit or command |
| History | SQLite, trimmed to the context window per request (ADR-0009) | the engine's session, mirrored in Relay's action log |

Chat never starts the engine and has no path to the command runner or the file-writing
commands, so a conversation can't do anything but answer. The two share only the provider
registry and the credential store.

## 7. Terminal and editor

**PTY lifecycle.** `terminal_create(workspaceId, cols, rows)` → `TerminalService::create`
opens a PTY, spawns the shell in the workspace root and starts two threads. The reader streams
output as `terminal-output` events numbered per terminal (`seq`) and keeps 512 KB of
scrollback; the waiter records the exit code, closes the PTY and emits `terminal-updated`.
Input (`terminal_write`) and size changes (`terminal_resize`) go straight to the PTY. A view
that mounts late calls `terminal_snapshot` (scrollback + `nextSeq`), applies queued events
from there and reloads if it ever sees a gap. Ending: `terminal_close`, `workspace_close`,
`workspace_forget`, app exit and `Drop` all kill the shell's process tree (`taskkill /T` on
Windows, the process group on Unix). An ended terminal stays listed with its exit code and
output until its tab is closed.

**Panel.** The panel under the workspace has a **Commands** tab (the M2 log, agent approval
cards, single commands) and one tab per terminal. It stays mounted while hidden, so terminals
keep their screens; pending agent approvals still pull it open on the Commands tab.

**Editor.** `CodeEditor` is a native textarea over a highlighted copy of its text plus a
line-number gutter. `FileEditor` keeps M1's conflict-safe save (Rust refuses a write whose
expected hash no longer matches), reloads a clean file when the watcher reports a change
(terminal commands included), flags an edited one with Discard / Overwrite, re-checks on window
focus, preserves the file's line endings, and reports unsaved edits to Rust so closing the
window asks first.

## 8. Agent engine integration

Rust owns the engine end to end (`src-tauri/src/agent/`, ADR-0008); the WebView sees only
`AgentService` (`src/core/agent/types.ts`) over typed commands and two events:
1. `AgentService` (Rust) starts one OpenCode server per open workspace on demand, writes its
   config (providers from Relay's registry, keys as `{env:…}` references, permission rules)
   and restarts it when that config changes while no session is busy.
2. Sessions are created in the workspace directory with Relay's chosen model; prompts, model
   changes, stop and delete go through Rust to the engine's HTTP API.
3. Rust reads the engine's event stream and maps it (`agent/transcript.rs`) onto
   `AgentEvent`s: text and reasoning deltas, tool calls, permission requests, turn results.
4. Permission requests are classified in Rust (`agent/permissions.rs`); out-of-scope edits are
   refused without asking, the rest are shown and answered once or rejected.
5. The engine's shell is denied. Commands come back through Relay's MCP server (`agent/mcp.rs`,
   loopback, per-launch token) as `run_command`, and run through `CommandService` like any
   agent command: classified, approved, audited, cancelled when the session stops.
6. Every request and decision is written to `agent_actions`; with `command_runs` it forms the
   session's action log.

Models that lack tool calling cannot run agent mode: `canRunAgent(model)` checks capabilities
and the UI offers chat-only mode instead of failing at runtime.

## 9. Compatibility and integration risks

| # | Risk | Impact | Mitigation |
|---|---|---|---|
| R1 | **OpenCode API churn.** v2 replaced the v1 session and event APIs (`/api/session`, `location: { directory }`, `session.*` events). More breakage is likely. | Adapter rewrites | Exact version pinned by checksum; the mapping lives in `agent/transcript.rs` and `agent/permissions.rs`, with tests on recorded 2.5.1 payloads. No SDK dependency. |
| R2 | **Sidecar packaging.** OpenCode ships as a standalone (Bun-compiled) binary. Tauri `externalBin` needs one binary per target triple, named `opencode-<triple>[.exe]`, plus code signing on macOS/Windows. | Build pipeline complexity, larger installer | Fetch-and-verify script pinned by version + checksum; CI matrix per target. |
| R3 | **Windows behaviour** of the engine (paths, shells, PTY, line endings) gets less upstream testing than macOS/Linux. | Agent tool failures on Windows | Test Windows early (Milestone 5); normalize paths in the adapter; PowerShell vs bash detection. |
| R4 | **Credential handling.** OpenCode normally persists provider auth to its own files in plaintext JSON. | Violates "no plaintext keys" | Private XDG dirs per workspace; the written config holds only `{env:RELAY_KEY_n}` references, the keys live in the child's environment; engine auth APIs are never called. A test checks no key reaches the config. |
| R5 | **Two permission systems.** OpenCode has its own allow/ask/deny config. | Silent auto-approval if misconfigured | Generated rules: everything `ask` by default; reads allowed except `.env` files; shell, execute and automation denied. Relay answers only "once" or "reject", never "always", and logs each decision. |
| R10 | **Engine's own shell inherits the environment.** Anything the engine runs itself sees its environment, which includes the provider keys. | Key exposure through commands | The engine's shell tool is denied; commands go through Relay's `run_command` tool and `CommandService`, which runs them, after approval, from Relay's own process: its environment never holds provider keys, which exist only in the engine's. |
| R6 | **Engine server exposure.** A localhost HTTP server is reachable by other local processes. | Local privilege abuse | Bind 127.0.0.1, random per-launch password (OpenCode supports `OPENCODE_PASSWORD`), password held only in Rust. |
| R7 | **Provider/model drift.** The engine's model catalogue may not match Relay's registry, and capabilities differ (e.g. small Ollama models without tools). | Runtime errors mid-task | Relay's registry is authoritative; explicit capability flags; gate agent mode on `toolCalling`. |
| R8 | **WebView differences** (WebView2 / WKWebView / WebKitGTK): fonts, scrolling, Monaco performance on Linux. | Visual/perf inconsistency | Test on all three; avoid bleeding-edge CSS; virtualize big lists. |
| R9 | **Tauri 2 capability model.** Plugins (shell, fs) are deny-by-default per window. | Accidental over-permission | Do not expose `shell`/`fs` plugins to the WebView at all; custom Rust commands only. |

## 10. Key decisions (summary)

- ADR-0001: Rust supervises the agent engine; WebView never holds secrets.
- ADR-0002: Relay's model registry + capability flags are authoritative; engines adapt to it.
- ADR-0003: No router library at the shell level; navigation is typed app state (desktop app, no URLs).
- ADR-0004: Commands run without a shell through one Rust approval service shared by users and agents.
- ADR-0005: Relay Office is a dependency-free Canvas 2D view that only consumes agent events; simulated activity is labelled as such.
- ADR-0006: Provider keys live in the OS credential store and are write-only from the WebView; Rust is the only provider HTTP client.
- ADR-0007: Chat streams through Rust as numbered deltas; attachments are explicit, scoped and stored as sent.
- ADR-0008: OpenCode v2 runs as a locked-down sidecar per workspace; its commands and edits are approved in Relay.
- ADR-0009: Chat fits history to the model's context window newest-first, keeps instructions in the system channel, and edits rewrite history from the edited message on. Chat has no tools; doing things in the workspace is Agent mode.
- ADR-0011: Change review uses libgit2 (no CLI, so nothing from the repository runs), only the workspace's own repository, content-based hunk ids, undoable discards, and approved agent edits recorded per turn.
- ADR-0012: Settings are validated and stored in Rust; zoom is applied by Rust; command rules can only tighten approval; usage comes from provider reports and cost only from known prices; cleanup is confirmed and spares live commands.
- ADR-0010: Interactive terminals are user-only PTY shells owned by Rust, started in the workspace root, outside the agent path; the editor stays a textarea with highlighting, line numbers and line-ending preservation.
