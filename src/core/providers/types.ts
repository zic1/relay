import type { ModelCapabilities, ModelDescriptor, ModelId, ModelRef } from "../models/types";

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

/** What the form sends to create or edit a provider. The API key is sent separately. */
export interface ProviderInput {
  name: string;
  preset: ProviderPreset;
  protocol: ProviderProtocol;
  baseUrl: string;
  headers: Record<string, string>;
}

export type ProviderStatus =
  | { state: "unchecked" }
  | { state: "checking" }
  | { state: "ok"; checkedAt: string; latencyMs: number; modelCount: number }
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

export type StopReason =
  | "end"
  | "max-tokens"
  | "tool-use"
  | "stop-sequence"
  /** The provider declined to answer (safety filter, refusal). */
  | "refusal"
  | "cancelled"
  | "error";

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

/**
 * Provider configuration and model registry, backed by Rust (src-tauri/src/providers).
 * API keys can be saved or removed here but never read back.
 */
export interface ProviderService {
  list(): Promise<ProviderConfig[]>;
  create(input: ProviderInput, apiKey: string | null): Promise<ProviderConfig>;
  update(id: ProviderId, input: ProviderInput): Promise<ProviderConfig>;
  setEnabled(id: ProviderId, enabled: boolean): Promise<ProviderConfig>;
  setKey(id: ProviderId, apiKey: string): Promise<ProviderConfig>;
  removeKey(id: ProviderId): Promise<ProviderConfig>;
  delete(id: ProviderId): Promise<void>;
  /** Lists models to check the endpoint and key. Stores nothing. */
  test(id: ProviderId): Promise<Exclude<ProviderStatus, { state: "unchecked" } | { state: "checking" }>>;
  listModels(): Promise<ModelDescriptor[]>;
  /** Discovers the provider's models and stores them; manual models and overrides are kept. */
  refreshModels(id: ProviderId): Promise<ModelDescriptor[]>;
  addModel(id: ProviderId, modelId: string, displayName: string, capabilities: ModelCapabilities): Promise<ModelDescriptor>;
  /** `null` removes the user's override. */
  setCapabilities(id: ProviderId, modelId: ModelId, capabilities: ModelCapabilities | null): Promise<ModelDescriptor>;
  deleteModel(id: ProviderId, modelId: ModelId): Promise<void>;
  getDefaults(): Promise<DefaultModels>;
  setDefaults(defaults: DefaultModels): Promise<DefaultModels>;
}

export type { ModelId };
