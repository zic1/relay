# ADR-0004: Command execution runs through one Rust approval service, without a shell

Status: accepted · 2026-12-14

## Context
Relay must run development tools (git, npm, cargo, test runners) for the user and, later, for
agents. Arbitrary command execution is the most dangerous capability in the app: a command can
delete data, exfiltrate code or escape the workspace. The approval decision must not be
something the WebView can skip or forge, and the same mechanism must serve the future agent engine.

## Decision
1. **No shell by default.** A command line is tokenized in Rust into `program + args` and
   spawned directly. Shell operators (`|`, `&&`, `;`, `>`, `<`, backticks, `$(`) are rejected
   with an explanation. Shell interpreters (`cmd`, `powershell`, `pwsh`, `bash`, `sh`, …) are
   classified **Blocked**; they would hide the real command from classification.
2. **Classification in Rust** (`exec::classify`): `read`, `write`, `network`, `destructive`
   (ordered by severity), or `blocked`. Known programs and subcommands have rules; unknown
   programs are `write` ("may modify files"). Any path-like argument that resolves outside the
   workspace makes the command `blocked`.
3. **Policy:** commands the user types in the terminal run immediately (they are the user's own
   action). Agent commands follow the policy: read-only ones follow a setting (run automatically
   or ask); everything else always needs explicit approval. Blocked commands never run, whoever
   asks. *(Amended: user commands originally needed approval too.)*
4. **State machine in Rust** (`exec::service`): `request → pending → approved | rejected →
   running → succeeded | failed | cancelled | timed_out | error`. The WebView can create a
   request (origin is always `user` over IPC, so it can never create a request that needs
   approval), and approve or reject a *pending agent request id*. On
   approval Rust executes the argv it stored; the WebView never supplies it again.
5. **Native second confirmation for destructive commands.** After in-app approval, Rust shows an
   OS dialog with the exact command. A compromised WebView cannot click a native dialog.
6. **Execution:** working directory resolved through the workspace `Scope`; stdin closed;
   stdout/stderr streamed as events; timeout (default 120 s) and cancellation kill the whole
   process tree (`taskkill /T` on Windows, process groups on Unix).
7. **Audit:** every agent request is written to `command_runs` in SQLite with classification,
   decision and result. Command lines and stored output pass through `exec::redact`; the
   environment is never recorded. Commands the user types are not recorded: the panel is a
   terminal with session-only scrollback, not a history.

## Consequences
- + One choke point for users and agents; approvals are enforced where the process is spawned.
- + Pipes and shell scripts are unavailable for now. Users run `npm run <script>` instead, which
  is classified like any other command. A future, explicitly opt-in "allow shell" policy can be
  added on top of the same service.
- − Classification is heuristic. Unknown programs default to *write*, so they always ask.
- − A program can still do anything it is capable of once approved (e.g. a test suite that
  deletes files). Approval is consent, not sandboxing; OS-level sandboxing is future work.
