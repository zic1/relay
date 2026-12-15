# ADR-0006: Provider keys live in the OS credential store; Rust alone talks to providers

Status: accepted · 2026-12-15

## Context
M3 adds model providers: hosted APIs (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter), local
servers (Ollama, LM Studio, vLLM) and arbitrary OpenAI-compatible endpoints. Each needs an API
key or none, a base URL, and a way to list models and learn what they can do. Keys are the most
sensitive data Relay holds: they must never land in SQLite, logs, error messages or the WebView,
and must not be sent somewhere the user didn't intend.

## Decision
1. **Keys go to the OS credential store** through the `keyring` crate (Windows Credential
   Manager, macOS Keychain, Secret Service): service `relay`, account `provider/<id>`. SQLite
   stores only a `has_key` flag; the UI shows the reference `relay/provider/<id>`. Behind a
   `SecretStore` trait, so tests use an in-memory store; one `#[ignore]` test checks the real one.
2. **Keys are write-only from the WebView.** `provider_create` (optional key), `provider_set_key`
   and `provider_remove_key` accept a key; no command returns one. Rust reads a key only to
   put it in a request header for the provider it belongs to. Deleting a provider deletes its key.
3. **Rust is the only HTTP client for providers** (`providers::http`, `ureq` 3 with rustls:
   blocking, no async runtime of its own, and IPC commands already run off the main thread).
   The client:
   - sends keys only in headers (`x-api-key`, `x-goog-api-key`, `Authorization: Bearer`), never in URLs;
   - refuses to send a key over plain `http://` unless the host is loopback;
   - never follows redirects, so a redirect can't carry auth headers to another host;
   - redacts the key and secret-looking text (`exec::redact`) from every error message it builds.
4. **Base URLs and extra headers are validated in Rust.** URLs must be `http(s)` with no
   user-info, query or fragment. Extra headers are for non-secret values (OpenRouter's
   `X-Title`): auth header names, secret-looking names and values that look like tokens are
   refused with a pointer to the key field.
5. **One adapter per protocol, not per brand.** `anthropic`, `openai-compatible`, `gemini`,
   `ollama`. Presets only pre-fill the form. Discovery uses each API's list endpoint (Anthropic
   `/v1/models` and its `capabilities`, OpenAI-style `/models` plus OpenRouter's metadata,
   Gemini `v1beta/models` filtered to `generateContent`, Ollama `/api/tags` + `/api/show`).
6. **Capabilities follow ADR-0002**: the user's override, else what was discovered, else a small
   built-in table for well-known families, else unknown (all false). Overrides and manual models
   survive refreshes; changing a provider's URL or protocol drops what was discovered there.
7. **Defaults** (chat, agent, utility) are stored in `settings` and validated in Rust: each must
   be a registered model, and the agent model must be able to call tools.

## Consequences
- No keys in the database, logs, IPC payloads or URLs, which is testable in Rust.
- A locked or missing credential store surfaces as a `credential-store` error instead of a fallback
  to plaintext. On Linux without a Secret Service, keys cannot be saved; keyless local
  providers still work.
- Two new dependencies (`keyring`, `ureq`). `reqwest` was not chosen to avoid pulling in a
  second async stack just for a few JSON requests; M4 chat streaming is planned to read the
  response body incrementally through the same client.
- A key typed into the WebView still passes through it once on its way in. That is unavoidable
  for a form, and it is never stored or echoed there.
