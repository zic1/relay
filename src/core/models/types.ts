import type { ProviderId } from "../providers/types";

/** Model id as the provider names it, e.g. "claude-opus-5-5", "llama3.1:8b". */
export type ModelId = string & { readonly __brand: "ModelId" };

/** A model is only unique together with the provider that serves it (ADR-0002). */
export interface ModelRef {
  providerId: ProviderId;
  modelId: ModelId;
}

/**
 * What a model can do on a given provider. Unknown capabilities are `false`:
 * features must never assume support.
 */
export interface ModelCapabilities {
  streaming: boolean;
  toolCalling: boolean;
  /** Can run several tool calls in one turn. */
  parallelToolCalls: boolean;
  vision: boolean;
  /** Supports a system prompt / instructions field. */
  systemPrompt: boolean;
  /** Exposes an extended thinking / reasoning control. */
  reasoning: boolean;
  /** Can be forced to emit JSON matching a schema. */
  structuredOutput: boolean;
  contextWindow: number | null;
  maxOutputTokens: number | null;
}

export type CapabilitySource = "user" | "discovered" | "builtin" | "unknown";

export interface ModelDescriptor extends ModelRef {
  displayName: string;
  capabilities: ModelCapabilities;
  /** Where each capability value came from, for UI explanations. */
  capabilitySource: CapabilitySource;
  /** What the provider (or the built-in table) reported, so a user override can be reset. */
  detected: ModelCapabilities | null;
  /** Price per million tokens in USD, if known. Used for usage estimates only. */
  pricing: { inputPerMTok: number; outputPerMTok: number } | null;
  /** Registered by hand rather than discovered from the provider. */
  manual: boolean;
}

export const UNKNOWN_CAPABILITIES: ModelCapabilities = {
  streaming: false,
  toolCalling: false,
  parallelToolCalls: false,
  vision: false,
  systemPrompt: false,
  reasoning: false,
  structuredOutput: false,
  contextWindow: null,
  maxOutputTokens: null,
};

/** Agent mode needs a model that can call tools. */
export function canRunAgent(model: ModelDescriptor): boolean {
  return model.capabilities.toolCalling;
}

export function sameModel(a: ModelRef, b: ModelRef): boolean {
  return a.providerId === b.providerId && a.modelId === b.modelId;
}
