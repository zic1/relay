# ADR-0011: Change review reads Git through libgit2, scoped to the workspace, and keeps agent edits as an audit trail

Status: accepted · 2026-12-15

## Context
M8 adds a Review area: what changed in the working tree, staged versus unstaged, with the
choice to accept (stage) or reject (discard) a whole file or a single hunk, plus the edits the
agent made, grouped by the prompt that caused them. Three things make this delicate:

- Opening a repository is not passive with the `git` CLI. `git status` can run
  `core.fsmonitor` commands, filters and hooks configured by the repository itself, so a
  cloned repository could execute code just by being reviewed.
- Discarding is destructive. The user's working-tree edits may exist nowhere else.
- The WebView must not gain a way to touch files outside the workspace or inside `.git`, and
  it must not be able to apply arbitrary patches.

## Decision
1. **libgit2 (`git2` crate, vendored, no default features), no CLI fallback.** libgit2 does
   not run hooks, fsmonitor or external filters, and it needs no `git` install. The roadmap
   mentioned a CLI fallback; it was dropped because the CLI is exactly what can execute
   repository-configured programs. Without HTTPS/SSH features Relay can't fetch or push.
2. **Only the workspace's own repository.** Relay opens the workspace root with
   `NO_SEARCH`, never a parent folder. The work tree must be the workspace root and the Git
   directory must be inside it (no `gitdir:` files pointing elsewhere, no bare repositories);
   otherwise Review says the repository is unsupported. Repositories owned by another user are
   reported, not trusted.
3. **The WebView sends names, Rust decides.** Commands take a workspace id, a
   workspace-relative path (checked by the workspace scope, `.git` refused) and optionally a
   hunk id. Rust recomputes the diff and applies only the hunk whose content still matches.
4. **Content-based hunk ids.** A hunk's id is a hash of its old side and new side plus an
   occurrence counter, not its position. The same hunk keeps its id when it moves between
   Changes and Staged, and a hunk that changed on disk since the view was drawn no longer
   matches, so the action fails with a conflict and the view refreshes. Nothing is ever
   applied to text the user didn't see.
5. **Stage / unstage** change only the index (libgit2 `apply` to the index for hunks,
   `add_path` / `reset_default` for files; before the first commit, unstaging removes the
   index entry). The working tree is untouched.
6. **Discard is confirmed and undoable.**
   - Tracked file: back to its staged version via a forced checkout of that one path.
   - Single hunk: reverted in the file's own bytes (the added lines removed, the removed lines
     put back), so line endings and every other byte stay as they were whatever
     `core.autocrlf` says.
   - Before either, Rust keeps the file's bytes in memory (last 30 discards). Undo writes them
     back only if the file still equals what the discard left; otherwise it refuses rather
     than overwrite newer work. Backups are dropped when the workspace closes or Relay exits.
   - Untracked file: moved to the system trash (whole file only); Git can't restore it, so
     the confirmation says so.
   - Conflicted files: no hunk actions and no discard; staging the file marks it resolved.
7. **Agent change sets are a record, not a second undo system.** Each prompt to an agent
   session is stored as a turn (`agent_turns`, prompt truncated to 2,000 characters). When the
   user approves an edit request, its files and diff are stored under that turn
   (`agent_changes`, diffs over 1 MB stored without text). Review lists them newest first and
   shows each diff as it was approved. They are not reverted from Review: what's on disk is
   reviewed and rejected through the Git sections. Records stay when a session is deleted,
   as part of the audit trail.
8. **Refresh** on the watcher's file events, on a new `workspace-git-changed` event (index,
   HEAD, MERGE_HEAD, refs), on window focus and after every action.

## Consequences
- Reviewing an untrusted repository runs nothing from it.
- Bigger binary: libgit2 is compiled in (vendored, so builds don't depend on a system lib).
- No submodule, worktree-in-another-folder or bare-repository support; those show as
  unsupported. No commit, branch, stash or push UI in M8.
- Limits: 2 MB of diff text and 20,000 lines per file; line counts for the first 400 files;
  5,000 files listed.
- Undo of a discard lasts until the workspace closes or Relay quits; it isn't persisted.
- Agent edits made before M8 have no recorded diffs. Edits the engine makes without asking
  (none with Relay's configuration) would not be recorded.
