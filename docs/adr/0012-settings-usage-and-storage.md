# ADR-0012: Settings live in Rust; command rules only tighten; usage is counted from what providers report; cleanup never touches live or audit-critical data

Status: accepted · 2026-12-16

## Context
M9 fills Settings with four sections: Appearance, rules for agent commands, token usage per
model, and storage management. Each touches something that earlier milestones made strict:

- Command rules change how agent commands are gated (ADR-0004). A rules editor is an
  obvious place to weaken approval by accident ("always allow `npm`").
- Usage and cost figures are easy to fake or guess. Most providers don't publish prices
  through an API, and a made-up price is worse than none.
- Storage cleanup deletes records, some of which are part of the audit trail (ADR-0004,
  ADR-0011), and some of which may belong to a command that is still running.

The roadmap's M9 also listed accessibility, a keyboard map, onboarding, installers, signing
and auto-update. Those are moved to M10: they are separate work, and signing needs a
certificate only the user can provide.

## Decision
1. **Settings are stored and validated in Rust.** Appearance is a JSON value under
   `ui.appearance` in the `settings` table; command rules are part of the existing
   `ExecPolicy`. The WebView sends a whole value; Rust validates it (zoom from a fixed list,
   code font 11–20 px, rules parsed and bounded) and returns what it stored. Unreadable or
   out-of-range stored values fall back to defaults instead of failing startup.
2. **Interface zoom is applied by Rust** with `WebviewWindow::set_zoom`, at startup and on
   save, so the WebView needs no extra Tauri permission. The code font size and the
   "reduce motion" choice are applied in the WebView (a CSS variable and a class on `<html>`)
   and used by the editor, diffs and terminals.
3. **Command rules can only make agent commands stricter.** A rule is a command prefix
   (same program, ignoring path and `.exe`/`.cmd`/…; arguments starting with the rule's) and
   an action: *always ask* or *block*. There is no *allow*. `gate()` still denies anything
   classified as blocked and still asks for everything but read-only commands; a rule can
   turn an auto-run read into a question, or anything into a denial. Block beats ask when
   several rules match. The reason is shown with the request. Rules don't apply to commands
   the user types (their own execution, as in ADR-0010). Patterns are parsed with the same
   parser as commands, so what the user sees is what is matched; at most 100 rules of 200
   characters.
4. **Usage is recorded from what providers report, never estimated from text.** A new
   `usage_events` table gets one row per chat answer (the token usage the provider returned)
   and one per agent step (OpenCode's `session.step.ended` / `failed` token counts). Rows
   with no tokens are not recorded. Migration 9 backfills from chat messages that already
   stored usage; agent steps before M9 weren't recorded and can't be.
5. **Cost only where a price is known.** Cost = Relay's stored price for the model (input and
   output per million tokens, from OpenRouter discovery), else the agent engine's own figure
   when it reports one above zero, else nothing. Older rows without a cost are priced at the
   model's current price if one is now known. Where any request in a row has no price the UI
   shows "≥" with the known part, and "—" when nothing is priced. The UI calls these
   estimates and points to the provider's bill.
6. **Cleanup is explicit, confirmed and conservative.** The Storage section can delete the
   agent command log (all, or older than 30 days), agent change records (same, plus turns
   left with no changes), and usage history. Each asks inline first. Command runs that are
   awaiting approval or running are never deleted. The agent action log (`agent_actions`),
   conversations and sessions are not cleared here; they are deleted where they are shown.
   *Compact* runs `wal_checkpoint(TRUNCATE)` and `VACUUM`. Sizes shown are the database (with
   its WAL) and the agent engine's private folder; nothing outside the app data folder is
   read.

## Consequences
- Weakening approval stays impossible from Settings; the only ways to relax it are the
  existing read-only choice and nothing else.
- Usage numbers are as good as what providers return. Providers that send no usage (some
  OpenAI-compatible servers) don't appear. Cache reads and writes are counted but not priced
  separately: providers that include cached tokens in their input count (OpenAI) are priced
  at the full input rate, those that report them apart (Anthropic, OpenCode) leave them out,
  so costs are approximate either way.
- Clearing the command log removes part of the audit trail at the user's request; it is
  the user's data and the confirmation says it can't be undone.
- No light theme: the app has one dark theme and Settings says so rather than offering a
  switch that does nothing.
