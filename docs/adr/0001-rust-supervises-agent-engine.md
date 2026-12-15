# ADR-0001: Rust supervises the agent engine; the WebView never holds secrets

Status: accepted · 2026-12-14

## Context
The OpenCode SDK is TypeScript and could run its server from Node/Bun or be called directly from
the WebView. The engine needs provider API keys, and its HTTP server is password-protected.

## Options
1. **WebView talks to the engine directly** with a password handed over by Rust.
   Simple, but the password (and anything the WebView can reach) is exposed to any script that
   runs in the WebView, and CSP must allow localhost connections.
2. **Rust spawns the engine as a sidecar and proxies all traffic.** Rust reads keys from the
   keychain, injects them into the child's environment, generates the server password, and
   exposes typed commands + forwarded events to the WebView.
3. **Embed the engine in a Node sidecar we write.** More control, but a second runtime to ship.

## Decision
Option 2. The TS adapter (`engines/opencode`) keeps the SDK's types for mapping, but its
transport goes through `core/ipc` to Rust instead of HTTP from the WebView.

Update (M5): implemented as described, with the engine adapter in Rust (`src-tauri/src/agent/`)
rather than a TS adapter: the WebView only sees Relay's own `AgentService` commands and events.
Details in ADR-0008.

## Consequences
- + Secrets stay in Rust; strict CSP keeps working; one approval authority.
- + Engine crashes are supervised and restartable from Rust.
- − We write a small proxy layer and must keep event forwarding efficient (batching).
- − Swapping engines means writing a Rust host module and a TS adapter for each one.
