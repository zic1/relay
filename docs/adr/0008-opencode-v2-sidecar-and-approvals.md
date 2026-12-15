# ADR-0008: OpenCode 2 runs isolated; Relay runs the agent's commands and approves its edits

Status: accepted · 2026-12-15 · refines ADR-0001 and ADR-0004

## Context
ADR-0001 chose to run OpenCode as a sidecar that only Rust talks to. M5 builds it against
OpenCode 2.5.1, whose API differs from what ADR-0001 assumed (risk R1): routes live under
`/api`, events arrive on `GET /api/event`, permission requests are `permission.asked` events
answered with `once`, `always` or `reject`, and the permission actions were renamed (`shell`,
`edit`, `subagent`, `execute`, ...). Its base policy **allows** every action that no rule
mentions.

Probing the real binary on Windows showed three things that decide the design:
1. With an "ask for everything" rule set, OpenCode does stop before every shell command and
   every file edit, and the request carries the exact command line or the full diff.
2. **Commands run by OpenCode's own `shell` tool inherit OpenCode's environment**: the
   provider API keys and the server password. An approved command (or a script the agent
   wrote earlier) could print the key into the conversation, which is then sent to the model
   and stored, or use the password to call the engine's API and approve its own requests.
3. A workspace may contain its own `opencode.json`, which can add plugins or local MCP
   servers (arbitrary programs started by the engine) and loosen permissions.

## Decision
1. **One engine process per open workspace**, started on demand by Rust
   (`agent::host`). Binary: `binaries/opencode-<target-triple>` (Tauri `externalBin`),
   fetched and checked against a pinned SHA-256 by `scripts/fetch-opencode.mjs`.
2. **Isolation.** The child gets a cleared environment plus a short allow list (system
   variables Windows needs, `PATH`), private `XDG_*` directories under Relay's app data,
   `OPENCODE_DISABLE_PROJECT_CONFIG`, `OPENCODE_DISABLE_AUTOUPDATE`,
   `OPENCODE_DISABLE_CLAUDE_CODE*`, a random per-launch `OPENCODE_PASSWORD`, and
   `--hostname 127.0.0.1 --port 0`. The password and the port stay in Rust. Relay writes the
   engine config itself: only Relay's enabled providers, each key referenced as
   `{env:RELAY_KEY_n}` and passed through the child's environment for that launch only;
   every other provider is denied by policy (`provider.use`). Keys never touch the config
   file, the WebView or the logs.
3. **The agent never gets a shell of its own.** The rule set denies `shell`, `execute`
   (code mode) and `question`, and asks for everything else except reading inside the
   workspace (`read`, `glob`, `grep`; reading `.env` files still asks). Commands go through a
   tool Relay provides over MCP (`relay_run_command`, served by Rust on 127.0.0.1 with a
   per-launch bearer token). Each call becomes a `CommandService` request with
   `Origin::Agent`: the M2 parser, classifier, policy, approval card, native confirmation for
   destructive commands, audit log and runner all apply unchanged, and the command runs with
   Relay's environment, never the engine's.
4. **Edits are approved in Relay.** `edit` requests show the exact diff the engine sent and
   are answered `once` or `reject`. Paths must resolve inside the workspace; anything outside
   is rejected without asking. Web access (`webfetch`, `websearch`), subagents, skills and
   actions Relay doesn't recognize ask, described as plainly as the request allows.
5. **Relay never answers `always`.** There are no standing grants in M5; every write,
   command and network request is a separate decision, and each one is written to the
   agent action log.
6. **Models.** Agent mode needs `capabilities.toolCalling`; other models stay chat-only
   (`canRunAgent`). The session's model is set when the session starts and can be changed.

## Consequences
- + The approval authority stays in Rust (ADR-0001, ADR-0004) and the WebView still cannot
  reach the engine. Agent commands get exactly the same checks as commands the user types.
- + A malicious repository can't reconfigure the engine through its own config files.
- − Agent commands are single programs without pipes or redirection, like M2. Agents adapt
  (the tool description says so), but some tasks take an extra step.
- − One engine per workspace costs memory (about 150 MB each); engines stop when their
  workspace closes or Relay exits.
- − Provider or key changes take effect when an idle engine restarts.
