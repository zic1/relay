# ADR-0009: Chat fits history to the context window, keeps instructions apart, and edits rewrite from the edited message on

Status: accepted · 2026-12-15

## Context
M4 (ADR-0007) sent every conversation whole, had no system prompt, and could only redo the
last answer. Real use needs long conversations that keep working, standing instructions that
aren't part of the visible history, a way to correct an earlier question, and answers that
survive a crash or a dropped connection. Chat must stay a separate experience from Agent mode
(ADR-0008): no tools, no commands, no workspace changes.

## Decision
1. **Newest messages first, within a budget** (`chat::context`). The budget is the model's
   context window minus room for the answer (its max output, or 4 096 tokens, at most half the
   window), a 10 % safety margin and the instructions. Tokens are estimated at one per three
   characters plus a small per-message overhead: deliberately pessimistic, with no tokenizer
   dependency. The newest message is always sent; older ones are added while they fit, and a
   leading answer is dropped so the history starts with the user.
2. **Never silently.** How many messages were left out is stored on the answer
   (`messages.context_omitted`) and shown above it. A message too long for the model on its own
   fails before any request is made. Models with an unknown context window get the whole
   history, as before, and a provider's own context error is shown as is.
3. **Instructions are a conversation setting, not a message** (`conversations.instructions`,
   at most 20 000 characters). They go through each protocol's system channel: Anthropic
   `system`, Gemini `systemInstruction`, a leading `system` message for OpenAI-compatible and
   Ollama. For a model whose capabilities say it has no system prompt, they lead the first
   message inside `<instructions>` tags, so they are never dropped. They count against the
   budget and apply to answers requested after the change.
4. **Editing rewrites history from the edited message on.** `chat_edit` replaces a user
   message's text (its attachments stay as sent), deletes every later message in the same
   transaction, and starts a new answer with the conversation's current model. The WebView says
   how many messages will be removed before sending. Only the user's own messages can be
   edited, and not while an answer is running.
5. **Regenerate is retry for a finished answer.** Both replace the conversation's last answer;
   the UI calls it Retry after a failure or a stop and Regenerate otherwise.
6. **Model switches never touch history.** Each answer records the model that wrote it; the
   next request goes to the conversation's current model with the same stored history, fitted
   to that model's window.
7. **What arrived is kept.** A stream that ends without the protocol's end marker is an error
   (network) that keeps its text and is left out of the next request. While streaming, the
   text so far is saved every 2 s (skipped if the database is busy), so an answer interrupted
   by a crash keeps it when `mark_interrupted` turns it into an error on the next start.
8. **Code highlighting stays dependency-free.** A small tokenizer marks comments, strings,
   numbers, keywords and tags for common languages; output is React text, never markup, and
   blocks over 40 000 characters stay plain.

## Consequences
- No new dependencies and no schema rewrite: migration 7 adds two columns.
- Character-based estimates leave unused room on models with efficient tokenizers. A real
  tokenizer, or the provider's token counts from earlier answers, can refine this later.
- Trimming loses older context instead of summarizing it. Summaries and a repo map are later
  work, and would be a separate, visible step rather than a silent rewrite.
- Verified against a real OpenAI-compatible provider through Relay's backend with
  `live_provider_round_trip`, an ignored test that runs only on request, against a copy of the
  database, with the key read from the OS credential store.
