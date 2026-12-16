# Relay — Roadmap

Each milestone ends in something usable and verified. No milestone ships UI for a feature
whose backend does not exist yet; unbuilt areas show an honest "not available yet" state.

## M0 — Foundation and shell (done)
- Architecture docs, ADRs, domain interfaces (`src/core/**/types.ts`).
- Tauri 2 + React + Vite + Tailwind v4 + shadcn/ui scaffold.
- Application shell: activity rail, area navigation (Ctrl+1…6), status bar, design tokens.
- One real IPC command (`app_info`) proving the typed IPC path.
- **Done when:** `npm run tauri dev` opens the shell on Windows; `npm run typecheck`, `cargo clippy` clean.

## M1 — Workspaces and storage (done)
- SQLite (rusqlite) + migrations; settings table.
- Open folder dialog → workspace registry; recent workspaces.
- Scoped FS commands (list, read, stat) with canonicalization + scope tests.
- File explorer (virtualized tree), read-only file viewer.
- File watcher (notify crate) → tree updates.

## M2 — Command execution and approval (done)
- Commands parsed and run by Rust without a shell, only inside an open workspace (ADR-0004).
- Classification: read-only, write, network, destructive, or blocked (shells, privilege
  escalation, system tools, paths outside the workspace).
- Terminal panel: commands you type run immediately. Agent commands go through the approval
  state machine; destructive ones are confirmed again in a native dialog; read-only ones can be
  set to run automatically.
- Streaming stdout/stderr, exit codes, timeout and cancellation (whole process tree).
- Redacted audit log of agent commands in SQLite (`command_runs`), to be shown in the M5 action
  log view.

## M3 — Providers, models and secrets (done)
- API keys in the OS credential store via `keyring`, write-only from the WebView (ADR-0006).
- Provider CRUD, enable/disable, "test connection"; presets for Anthropic, OpenAI, Gemini,
  DeepSeek, OpenRouter, Ollama and custom endpoints.
- Discovery adapters in Rust per protocol: Anthropic, OpenAI-compatible (covers OpenAI,
  DeepSeek, OpenRouter, local servers), Gemini, Ollama. Keys only over HTTPS or to loopback,
  no redirects, redacted errors.
- Model discovery with capabilities where the API reports them, a small built-in table
  otherwise; manual registration and per-model capability overrides (ADR-0002).
- Default chat, agent and utility models; the agent model must be able to call tools.
- Chat requests through the adapters arrive with M4.

## M4 — Conversations (done)
- Conversations per workspace, with messages and attachment snapshots in SQLite.
- Chat through Rust per protocol (Anthropic, OpenAI-compatible, Gemini, Ollama), streamed as
  numbered delta events to the WebView; stop (keeps partial text), retry the last answer.
  Models without streaming answer in one piece. Text only: no tools or images yet.
- Project context: files attached explicitly from the workspace (text, ≤ 256 KB each, ≤ 1 MB
  per message), read through the workspace scope and sent only to the conversation's model.
  Secret-looking file names are flagged before sending. A repo map comes later.
- Dependency-free Markdown rendering (React elements only), per-conversation model picker.

## M5 — Agent mode (OpenCode) (done)
- OpenCode 2.5.1 as a Tauri `externalBin` sidecar; `npm run fetch:opencode` downloads it and
  checks a pinned SHA-256 (ADR-0008).
- One engine per open workspace, supervised in Rust (`agent/`): cleared environment, private
  config/data dirs, random password on 127.0.0.1, keys only in the child's environment,
  restart on config change, stale engines from a killed Relay cleaned up.
- Engine permissions: reads allowed (except `.env` files), edits and web access asked, shell
  denied. Commands go through Relay's MCP tool `run_command` into the M2 approval service
  (`Origin::Agent`, per session). Edits are approved in Relay with their diff; paths outside
  the workspace or inside `.git` are refused. Relay never answers "always".
- Agent area: sessions per workspace, transcript with tool calls, inline approvals, Stop
  (rejects anything still waiting), action log of every request, decision and command.
- Relay Office shows live sessions on office agents; the rest stay simulated and labelled.
- Tested on Windows against a scripted model (commands, edits, reject, stop, denied shell).
- Later: engine builds for macOS/Linux, model
  capability checks against the engine's own catalogue.

## M6 — Real AI conversations (done)
- Context budgeting: each request keeps the newest messages that fit the model's context window
  (minus room for the answer, a safety margin and the instructions); older ones are left out
  and the answer says how many. A message too long on its own is refused before sending.
  Unknown windows send everything (ADR-0009).
- Per-conversation instructions, sent through each protocol's system channel (or, for models
  without a system prompt, marked at the start of the first message); never shown as messages.
- Edit and resend an earlier message (later messages are removed, after a confirm), regenerate
  the last answer, retry a failed one; duplicate sends are refused while an answer runs.
- Reliability: a stream that ends without its end marker is an error that keeps the text; text
  is saved every 2 s while streaming, so a crash keeps what arrived; malformed chunks end the
  answer with what arrived.
- UI: syntax-highlighted code blocks (dependency-free), copy per message, hints for auth,
  rate-limit, network and server errors, keyboard-reachable rename and delete.
- Verified end to end against a real OpenAI-compatible provider (send, instructions, edit,
  regenerate, model switch, stop) through Relay's own backend; tests cover the rest with fakes.

## M7 — Interactive terminal and editing (done)
- Terminal tabs beside the Commands log: a real shell (pwsh / PowerShell / cmd, or `$SHELL`)
  on a PTY (portable-pty, ConPTY on Windows) drawn by xterm.js. Input, colours, scrollback,
  resizing, Ctrl+C and other control keys, long-running programs, exit codes, several tabs.
- Rust picks the shell and starts it in the open workspace's root; the UI can't choose a
  program, arguments or folder. Terminals are user-only: agents still go through M2 approvals.
  Process trees end with the tab, the workspace or Relay; an elevated Relay is labelled.
- Editor: line numbers, syntax highlighting, Tab/Shift+Tab indent, auto-indent, normal undo,
  cursor position, line endings preserved, live reload of clean files after outside changes
  (terminal included), conflict banners for edited ones, a check on window focus, and a
  Save / Discard / Cancel prompt before closing the window with unsaved edits (ADR-0010).
- Tested: PTY lifecycle in Rust (13 tests on real shells) and by hand in the running app on
  Windows (commands, Ctrl+C, exit codes, tabs, terminal-driven file changes, conflicts,
  CRLF files, close guard).
- Later: Unix process-group handling is written but tested on Windows only; terminals don't
  survive quitting Relay.

## M8 — Change review (done)
- Review area: Staged and Changes sections from the workspace's Git repository, unified and
  side-by-side diffs with syntax highlighting, branch and HEAD, merge/rebase in progress.
- Accept and reject per file and per hunk: stage, unstage, discard. Discard is confirmed and
  can be undone right after; untracked files go to the trash; conflicted files can only be
  marked resolved.
- Git through libgit2 (`git2`, vendored): no hooks, fsmonitor or filters run, no `git`
  install needed. The planned CLI fallback was dropped for that reason (ADR-0011). Only a
  repository rooted at the workspace with its `.git` inside it is used.
- Agent change sets: every edit the user approves is recorded with its diff under the prompt
  that caused it and listed per turn, newest first.
- Refreshes on file and Git changes (including `git` run elsewhere), window focus and actions.
- Tested: 18 Rust tests on real temporary repositories (hunks, stale ids, undo, line endings
  with and without autocrlf, unborn HEAD, binary, worktrees, path checks), the change-set
  store, and by hand in the running app on Windows with a scratch repository.
- Later: commit, branch and stash UI; reverting an agent turn as a whole; submodules and
  linked worktrees. Agent change sets were checked with tests, not with a live agent run.

## M9 — Settings, usage and storage (done)
- Appearance: interface zoom (80–150 %, applied by Rust to the window), code font size for the
  editor, diffs and terminals (applied live, including to open terminals), and reduce motion.
- Agent command rules: a command prefix that always asks or is blocked for agents. Rules can
  only tighten approval; there is no "allow" (ADR-0012). Validated and stored in Rust.
- Usage: tokens per provider, model and source (chat or agent) for 24 hours, 7 or 30 days or
  all time, recorded from what providers report; chat usage from before M9 is backfilled.
  Estimated cost only where a price is known, otherwise "—".
- Storage: data folder, database and engine sizes, record counts; clear the agent command log
  or agent change records (all or older than 30 days) and usage history, each confirmed;
  compact the database. Waiting or running commands are never cleared.
- Moved to M10: accessibility pass, keyboard map, onboarding, installers, signing, auto-update.
- Tested: Rust tests for rule matching, validation and gating, appearance validation, usage
  grouping and pricing, cleanup and sizes; by hand in the running app on Windows (zoom, font
  size in editor and an open terminal, motion, adding, rejecting and removing rules, usage
  from backfilled chat data, compacting).
- Not tested live: usage from an agent run (covered by a test on the event format), and the
  zoom being reapplied after a restart.

## M10 — Accessibility and distribution
- Accessibility pass (screen readers, focus order, contrast), keyboard map, first-run onboarding.
- Installers for Windows, macOS and Linux, code signing (needs the user's certificates), auto-update.
