# ADR-0010: Interactive terminals are user-only PTYs owned by Rust; the editor stays a textarea with a highlight layer

Status: accepted · 2026-12-15

## Context
M2 (ADR-0004) runs single commands without a shell, and every agent command goes through its
approval service. That can't run programs that need input (prompts, REPLs, `git rebase -i`,
test watchers) or anything that needs a shell (pipes, `&&`, environment changes). Users need a
real terminal next to their files. At the same time an interactive shell is unrestricted by
nature, so it must not become a way around agent approvals, workspace scoping or the WebView's
narrow IPC surface. The file editor (M1) was a plain textarea: correct and conflict-safe, but
without line numbers, highlighting, indentation help or a guard against closing the window with
unsaved edits.

## Decision
1. **A real shell on a real PTY, in Rust** (`terminal::service`, `portable-pty`, ConPTY on
   Windows). xterm.js only draws: it sends keystrokes and receives output. Nothing is parsed,
   filtered or simulated in between.
2. **Rust chooses everything but the keystrokes.** The WebView names an *open* workspace; Rust
   picks the shell (pwsh, then Windows PowerShell, then cmd; `$SHELL`, then bash, then sh) and
   starts it in that workspace's canonical root. No command accepts a program, arguments, a
   working directory or environment variables.
3. **User-only.** Terminals are created and written only through `terminal_*` IPC commands,
   i.e. by the person at the keyboard. The agent engine and Relay's MCP tool have no handle to
   them, so agent commands still go only through the M2 approval service, unchanged. Typed
   terminal input is user-authorized interactive execution, like any terminal app, and is not
   classified or logged; that is the boundary between the two paths.
4. **No silent elevation.** The shell runs with Relay's own rights, never more. If Relay itself
   runs as administrator/root, the terminal says so in its status line.
5. **Environment.** The shell inherits the user's environment minus Relay's engine settings
   (`OPENCODE_*`, `RELAY_ENGINE_PASSWORD`). Provider keys are never in Relay's own environment
   (ADR-0006), so a terminal cannot see them. `TERM=xterm-256color`, `COLORTERM`,
   `TERM_PROGRAM=Relay` are set.
6. **Lifecycle.** One reader thread streams output as numbered events (`terminal-output`) and
   keeps a 512 KB scrollback; a waiter thread records the exit code and closes the PTY. A view
   that mounts later (reload, tab switch) takes a snapshot plus `nextSeq` and continues without
   gaps or duplicates. Closing a tab, closing or forgetting the workspace, quitting Relay or
   dropping the service kills the shell's whole process tree. Limits: 16 terminals, 64 KB per
   write, sizes clamped to 2–1000 columns and 1–500 rows. An ended terminal keeps its output
   and refuses input until closed.
7. **Editor: keep the textarea, add layers.** A native textarea keeps selection, IME, undo and
   every platform shortcut correct. A highlighted copy of the text (the M6 tokenizer, moved to
   `src/lib/highlight.ts`) and a line-number gutter sit behind it in the same box. Tab and
   Shift+Tab indent selections, Enter keeps indentation; edits go through the browser's
   editing command so undo still works. CodeMirror or Monaco would add hundreds of KB for
   features M7 doesn't need; this can be revisited when change review needs inline diffs.
8. **Line endings are the file's.** The editor works in `\n` and writes back the file's
   dominant line ending, so saving a CRLF file doesn't rewrite every line.
9. **No stale editors.** The workspace watcher reloads a clean editor when its file changes
   (for example from a terminal command) and flags an edited one, which keeps M1's
   conflict-safe save (the hash read must match). The file is checked again when Relay regains
   focus, in case the watcher missed something.
10. **Closing with unsaved edits asks first, enforced in Rust.** The WebView reports whether it
    has unsaved edits; on a close request Rust prevents the close and emits an event; the
    WebView offers Save / Discard / Cancel and calls `app_quit`. No window permissions are added
    to the WebView's capabilities.

## Consequences
- Anything the user types in a terminal runs with the user's own rights, as in any terminal; it
  can reach outside the workspace once started. That is intended and is the user's action.
  Agents can't use it.
- `freezePrototype` stays on. xterm.js assigns `toString` on one internal object, which fails
  under a frozen prototype; a build-time transform rewrites that one assignment
  (`vite.config.ts`) and fails the build if the code it expects changes.
- Two dependencies: `portable-pty` (Rust) and `@xterm/xterm` + `@xterm/addon-fit` (UI).
- Terminals don't survive quitting Relay; scrollback is in memory only.
