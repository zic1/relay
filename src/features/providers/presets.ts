import type { ProviderPreset, ProviderProtocol } from "@/core/providers/types";

export interface PresetInfo {
  preset: ProviderPreset;
  label: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  /** "required": the API refuses requests without one; "optional": local or self-hosted. */
  key: "required" | "optional";
  blurb: string;
}

/** Presets only pre-fill the form (see ProviderPreset). */
export const PRESETS: PresetInfo[] = [
  {
    preset: "anthropic",
    label: "Anthropic",
    protocol: "anthropic",
    baseUrl: "https://api.anthropic.com",
    key: "required",
    blurb: "Claude models",
  },
  {
    preset: "openai",
    label: "OpenAI",
    protocol: "openai-compatible",
    baseUrl: "https://api.openai.com/v1",
    key: "required",
    blurb: "GPT and o-series models",
  },
  {
    preset: "gemini",
    label: "Google Gemini",
    protocol: "gemini",
    baseUrl: "https://generativelanguage.googleapis.com",
    key: "required",
    blurb: "Gemini API (AI Studio key)",
  },
  {
    preset: "deepseek",
    label: "DeepSeek",
    protocol: "openai-compatible",
    baseUrl: "https://api.deepseek.com",
    key: "required",
    blurb: "DeepSeek API",
  },
  {
    preset: "openrouter",
    label: "OpenRouter",
    protocol: "openai-compatible",
    baseUrl: "https://openrouter.ai/api/v1",
    key: "required",
    blurb: "Many providers behind one key",
  },
  {
    preset: "ollama",
    label: "Ollama",
    protocol: "ollama",
    baseUrl: "http://localhost:11434",
    key: "optional",
    blurb: "Local models on this computer",
  },
  {
    preset: "custom",
    label: "Custom endpoint",
    protocol: "openai-compatible",
    baseUrl: "",
    key: "optional",
    blurb: "LM Studio, vLLM, a proxy, any compatible API",
  },
];

const CUSTOM: PresetInfo = { preset: "custom", label: "Custom endpoint", protocol: "openai-compatible", baseUrl: "", key: "optional", blurb: "" };

export function presetInfo(preset: ProviderPreset): PresetInfo {
  return PRESETS.find((p) => p.preset === preset) ?? CUSTOM;
}

export const PROTOCOL_LABELS: Record<ProviderProtocol, string> = {
  anthropic: "Anthropic Messages API",
  "openai-compatible": "OpenAI-compatible",
  gemini: "Gemini API",
  ollama: "Ollama API",
};
