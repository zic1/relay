import type { ModelDescriptor, ModelId, ModelRef } from "../models/types";

export type ProviderId = string & { readonly __brand: "ProviderId" };

/**
 * The wire protocol a provider speaks. Several brands share a protocol:
 * OpenAI, DeepSeek, OpenRouter and most custom endpoints are "openai-compatible".
 */
export type ProviderProtocol = "anthropic" | "openai-compatible" | "gemini" | "ollama";

/** Presets only pre-fill config; nothing else in the app branches on them. */
export type ProviderPreset =
  | "anthropic"
  | "openai"
  | "gemini"
  | "deepseek"
  | "openrouter"
  | "ollama"
  | "custom";

export type ProviderAuth =
  | { kind: "none" }
  /**
   * Reference to a secret held in the OS credential store.
   * The secret value itself never appears in TS types or in SQLite.
   */
  | { kind: "api-key"; secretRef: string };

export interface ProviderConfig {
  id: ProviderId;
  name: string;
  preset: ProviderPreset;
  protocol: ProviderProtocol;
  baseUrl: string;
  auth: ProviderAuth;
  /** Extra headers that are not secret (e.g. OpenRouter's app attribution). */
  headers: Record<string, string>;
  enabled: boolean;
  createdAt: string;
}

export type ProviderStatus =
  | { state: "unchecked" }
  | { state: "checking" }
  | { state: "ok"; checkedAt: string; latencyMs: number }
  | { state: "error"; checkedAt: string; error: ProviderError };

export type ProviderErrorKind =
  | "auth"
  | "network"
  | "rate-limit"
  | "not-found"
  | "unsupported"
  | "invalid-request"
  | "server"
  | "unknown";

export interface ProviderError {
  kind: ProviderErrorKind;
  message: string;
  /** HTTP status when there was one. */
  status?: number;
  retryAfterMs?: number;
}

// ── Chat primitives shared by every adapter ────────────────────────────────

export type ChatRole = "system" | "user" | "assistant" | "tool";

export type ContentPart =
  | { type: "text"; text: string }
  | { type: "image"; mediaType: string; dataBase64: string }
  | { type: "tool-call"; callId: string; name: string; input: unknown }
  | { type: "tool-result"; callId: string; output: string; isError: boolean };

export interface ChatMessage {
  role: ChatRole;
  content: ContentPart[];
}

export interface ToolDefinition {
  name: string;
  description: string;
  /** JSON Schema for the tool input. */
  inputSchema: Record<string, unknown>;
}

export interface ChatRequest {
  model: ModelRef;
  messages: ChatMessage[];
  system?: string;
  tools?: ToolDefinition[];
  maxOutputTokens?: number;
  temperature?: number;
}

export interface TokenUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
}

export type StopReason = "end" | "max-tokens" | "tool-use" | "stop-sequence" | "cancelled" | "error";

/** Normalized stream events. Non-streaming models emit one `text-delta` and `done`. */
export type ChatStreamEvent =
  | { type: "text-delta"; text: string }
  | { type: "reasoning-delta"; text: string }
  | { type: "tool-call"; callId: string; name: string; input: unknown }
  | { type: "usage"; usage: TokenUsage }
  | { type: "done"; stopReason: StopReason }
  | { type: "error"; error: ProviderError };

/**
 * One implementation per protocol. Adapters run in Rust (they need secrets);
 * this interface is the TS-side contract the IPC layer fulfils.
 */
export interface ProviderAdapter {
  readonly protocol: ProviderProtocol;
  testConnection(provider: ProviderConfig): Promise<ProviderStatus>;
  /** Returns null when the provider has no listing endpoint; the user registers models manually. */
  listModels(provider: ProviderConfig): Promise<ModelDescriptor[] | null>;
  streamChat(request: ChatRequest, signal: AbortSignal): AsyncIterable<ChatStreamEvent>;
}

export interface DefaultModels {
  chat: ModelRef | null;
  agent: ModelRef | null;
  /** Cheap model for titles, summaries, commit messages. */
  utility: ModelRef | null;
}

export type { ModelId };
