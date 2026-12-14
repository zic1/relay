# Relay — Roadmap

Each milestone ends in something usable and verified. No milestone ships UI for a feature
whose backend does not exist yet; unbuilt areas show an honest "not available yet" state.

## M0 — Foundation and shell (current)
- Architecture docs, ADRs, domain interfaces (`src/core/**/types.ts`).
- Tauri 2 + React + Vite + Tailwind v4 + shadcn/ui scaffold.
- Application shell: activity rail, area navigation (Ctrl+1…6), status bar, design tokens.
- One real IPC command (`app_info`) proving the typed IPC path.
- **Done when:** `npm run tauri dev` opens the shell on Windows; `npm run typecheck`, `cargo clippy` clean.

## M1 — Workspaces and storage
- SQLite (rusqlite) + migrations; settings table.
- Open folder dialog → workspace registry; recent workspaces.
- Scoped FS commands (list, read, stat) with canonicalization + scope tests.
- File explorer (virtualized tree), read-only file viewer.
- File watcher (notify crate) → tree updates.

## M2 — Providers, models and secrets
- `keyring`-backed secret store; provider CRUD; "test connection".
- Provider adapters in Rust: Anthropic, OpenAI-compatible (covers OpenAI, DeepSeek,
  OpenRouter, custom), Gemini, Ollama.
- Model discovery where the API supports it + manual registration with capability flags.
- Default model settings.

## M3 — Conversations
- Sessions + messages persisted in SQLite.
- Streaming chat through Rust (events to WebView), cancel, retry.
- Project context: explicit file attachments first; repo map later.
- Markdown + code rendering, model picker honoring capabilities.

## M4 — Agent mode (OpenCode)
- Sidecar fetch/verify script, `externalBin` bundling, `agent_host` supervisor.
- `OpenCodeEngine` adapter implementing `AgentEngine`; event mapping.
- Approval UI for edits/commands; action log view.
- Windows-first engine testing (risk R3).

## M5 — Change review
- Git status/diff via `git2` (fallback to CLI); per-file and per-hunk accept/reject.
- Unified and side-by-side diff views; agent change sets grouped per turn.

## M6 — Terminal and editing
- PTY terminal (portable-pty + xterm.js); command policy shared with agent mode.
- Editable files (CodeMirror 6 or Monaco — decide in an ADR on bundle size and Linux perf).

## M7 — Settings, usage and polish
- Appearance, permission rules editor, storage management, token/usage stats per provider.
- Accessibility pass, keyboard map, onboarding, installers + signing, auto-update.
