# ADR-0007: Chat streams through Rust as numbered deltas; attachments are explicit and stored as sent

Status: accepted · 2026-12-15

## Context
M4 adds conversations: a user picks a model, writes messages, optionally attaches project files,
and reads answers as they stream in. The key (ADR-0006) and the project files must not reach
the WebView or any provider the user didn't choose. Answers can be long, can fail halfway and
must be stoppable. The WebView can reload (or switch conversations) while an answer is arriving.

## Decision
1. **Rust makes every chat request** (`providers::chat`), one request shape and one decoder per
   protocol: Anthropic Messages, OpenAI-compatible Chat Completions, Gemini
   `streamGenerateContent?alt=sse`, Ollama `/api/chat` (NDJSON). Text only in M4: no tools,
   images or system prompt. Reasoning text the provider returns is shown, never sent back.
2. **Streaming honours capabilities.** A model streams only if `capabilities.streaming` is true;
   otherwise the same adapter asks for one complete answer. Unknown models therefore answer in
   one piece until the user marks them as streaming (ADR-0002).
3. **One answer per conversation at a time, on its own thread** (`chat::service`). The streaming
   HTTP client has no overall deadline but needs the first byte and each read within 300 s.
   Text reaches the WebView as `chat-delta` events, batched every 40 ms and numbered per
   message; `chat-message` carries the final state. Text is written to SQLite when the answer
   ends; answers still streaming when Relay closes become errors on the next start.
4. **Numbered deltas make reloads safe.** `conversation_messages` returns a streaming answer's
   text so far plus how many deltas it includes. The WebView applies only the next expected
   delta and reloads on a gap, so no text is lost or doubled.
5. **Stop keeps the partial text.** `chat_cancel` finalizes the answer at once; the thread sees
   the flag and drops the connection at the next line. Whoever removes the answer from the
   active map first (thread, cancel or delete) writes the final state.
6. **Retry replaces the last answer only**, with the conversation's current model. Failed
   answers stay visible but are left out of the history sent next time; consecutive user turns
   are merged so every protocol sees alternating roles.
7. **Attachments are explicit.** The WebView names workspace paths; Rust reads them through the
   conversation's workspace scope (text only, ≤ 256 KB each, ≤ 1 MB and 20 files per message)
   and sends them as `<file path="…">` blocks to the conversation's model only. The text is
   stored with the message, exactly as sent, so history is reproducible and auditable. File
   names that usually hold secrets (`.env`, keys, credentials) are flagged before sending.
8. **Markdown is rendered without dependencies or HTML strings.** A small parser builds React
   elements, so an answer can't inject markup. Links are shown, not followed: following one
   would navigate the app window.

## Consequences
- No new dependencies. Conversations work with every provider M3 can connect to.
- Attached file contents live in the app database. Deleting a conversation deletes them.
- Very long conversations were sent whole in M4. M6 trims them to the model's context window
  and adds instructions and editing (ADR-0009). Summarizing history, a repo map, tools and
  images are later work.
