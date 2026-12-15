//! Provider and model types shared by the store, the adapters and IPC.
//! Mirrored in `src/core/providers/types.ts` and `src/core/models/types.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    Anthropic,
    OpenaiCompatible,
    Gemini,
    Ollama,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Anthropic => "anthropic",
            Protocol::OpenaiCompatible => "openai-compatible",
            Protocol::Gemini => "gemini",
            Protocol::Ollama => "ollama",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "anthropic" => Protocol::Anthropic,
            "openai-compatible" => Protocol::OpenaiCompatible,
            "gemini" => Protocol::Gemini,
            "ollama" => Protocol::Ollama,
            _ => return None,
        })
    }
}

/// Presets only pre-fill the form; nothing in the backend branches on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Anthropic,
    Openai,
    Gemini,
    Deepseek,
    Openrouter,
    Ollama,
    Custom,
}

impl Preset {
    pub fn as_str(self) -> &'static str {
        match self {
            Preset::Anthropic => "anthropic",
            Preset::Openai => "openai",
            Preset::Gemini => "gemini",
            Preset::Deepseek => "deepseek",
            Preset::Openrouter => "openrouter",
            Preset::Ollama => "ollama",
            Preset::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "anthropic" => Preset::Anthropic,
            "openai" => Preset::Openai,
            "gemini" => Preset::Gemini,
            "deepseek" => Preset::Deepseek,
            "openrouter" => Preset::Openrouter,
            "ollama" => Preset::Ollama,
            "custom" => Preset::Custom,
            _ => return None,
        })
    }
}

/// How a provider authenticates. Only a reference to the OS credential store entry is
/// ever exposed; the key itself never leaves Rust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProviderAuth {
    None,
    #[serde(rename_all = "camelCase")]
    ApiKey {
        secret_ref: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub preset: Preset,
    pub protocol: Protocol,
    pub base_url: String,
    pub auth: ProviderAuth,
    pub headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub created_at: String,
}

/// What the WebView sends to create or edit a provider. The API key travels separately
/// (`provider_set_key`) so it is never part of a config object.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub name: String,
    pub preset: Preset,
    pub protocol: Protocol,
    pub base_url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderErrorKind {
    Auth,
    Network,
    RateLimit,
    NotFound,
    Unsupported,
    InvalidRequest,
    Server,
    Unknown,
}

/// A failure talking to a provider. The message is redacted before it is built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            status: None,
            retry_after_ms: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ProviderStatus {
    #[serde(rename_all = "camelCase")]
    Ok {
        checked_at: String,
        latency_ms: u64,
        model_count: usize,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        checked_at: String,
        error: ProviderError,
    },
}

/// What a model can do on a given provider. Unknown is `false` / `None` (ADR-0002).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCapabilities {
    pub streaming: bool,
    pub tool_calling: bool,
    pub parallel_tool_calls: bool,
    pub vision: bool,
    pub system_prompt: bool,
    pub reasoning: bool,
    pub structured_output: bool,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilitySource {
    User,
    Discovered,
    Builtin,
    Unknown,
}

impl CapabilitySource {
    pub fn as_str(self) -> &'static str {
        match self {
            CapabilitySource::User => "user",
            CapabilitySource::Discovered => "discovered",
            CapabilitySource::Builtin => "builtin",
            CapabilitySource::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "user" => CapabilitySource::User,
            "discovered" => CapabilitySource::Discovered,
            "builtin" => CapabilitySource::Builtin,
            _ => CapabilitySource::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pricing {
    pub input_per_m_tok: f64,
    pub output_per_m_tok: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDescriptor {
    pub provider_id: String,
    pub model_id: String,
    pub display_name: String,
    /// The effective capabilities: the user's override if any, else what was discovered.
    pub capabilities: ModelCapabilities,
    pub capability_source: CapabilitySource,
    /// What the provider (or the built-in table) reported, kept so an override can be reset.
    pub detected: Option<ModelCapabilities>,
    pub pricing: Option<Pricing>,
    pub manual: bool,
}

/// One model as an adapter reports it, before it is merged with stored overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredModel {
    pub model_id: String,
    pub display_name: String,
    pub capabilities: ModelCapabilities,
    pub source: CapabilitySource,
    pub pricing: Option<Pricing>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRef {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultModels {
    pub chat: Option<ModelRef>,
    pub agent: Option<ModelRef>,
    pub utility: Option<ModelRef>,
}
