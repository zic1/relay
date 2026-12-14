# ADR-0002: Relay's model registry and explicit capabilities are authoritative

Status: accepted · 2026-12-14

## Context
Providers differ in streaming, tool calling, vision, context size and reasoning controls. The same
model can behave differently on different hosts (e.g. through OpenRouter vs. directly). Agent
engines carry their own model catalogues.

## Decision
- A model is identified by `(providerId, modelId)`; capabilities are stored per pair.
- Capabilities come from (in order of precedence) user overrides → provider discovery →
  built-in defaults for known models → conservative unknowns (`false`).
- Features check capabilities before offering themselves (`canRunAgent`, `canStream`).
- Engines receive the selected model from Relay; they do not choose models themselves.

## Consequences
- + No hidden "every model can do tools" assumption; custom endpoints work safely.
- − Users may have to tick capabilities for unknown custom models. The UI must explain this.
