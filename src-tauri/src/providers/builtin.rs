//! Built-in capability defaults for well-known model families, used only when the provider's
//! listing doesn't say (ADR-0002: user → discovered → built-in → unknown).
//!
//! Deliberately small and conservative: a family is listed only when every model in it supports
//! what is claimed. Context sizes are left unknown rather than guessed.

use super::types::{ModelCapabilities, Protocol};

/// Chat models on the OpenAI API that take tools, images and JSON schemas.
const OPENAI_CHAT_FAMILIES: &[&str] = &["gpt-4o", "gpt-4.1", "gpt-5"];
/// OpenAI reasoning models with the same surface.
const OPENAI_REASONING_FAMILIES: &[&str] = &["o3", "o4-mini"];
/// Variants of those families that are not general chat models.
const NOT_CHAT: &[&str] = &[
    "audio",
    "realtime",
    "transcribe",
    "tts",
    "image",
    "embedding",
    "search",
    "moderation",
];

fn tool_chat(vision: bool, reasoning: bool) -> ModelCapabilities {
    ModelCapabilities {
        streaming: true,
        tool_calling: true,
        parallel_tool_calls: true,
        vision,
        system_prompt: true,
        reasoning,
        structured_output: true,
        context_window: None,
        max_output_tokens: None,
    }
}

fn in_family(id: &str, family: &str) -> bool {
    id == family || id.starts_with(&format!("{family}-")) || id.starts_with(&format!("{family}."))
}

pub fn builtin(protocol: Protocol, model_id: &str) -> Option<ModelCapabilities> {
    let id = model_id.to_ascii_lowercase();
    let id = id.rsplit('/').next().unwrap_or(&id);
    match protocol {
        // Every model served by the Messages API takes tools and a system prompt.
        Protocol::Anthropic if id.starts_with("claude-") => Some(ModelCapabilities {
            streaming: true,
            tool_calling: true,
            parallel_tool_calls: true,
            system_prompt: true,
            ..Default::default()
        }),
        Protocol::OpenaiCompatible => {
            if NOT_CHAT.iter().any(|w| id.contains(w)) {
                return None;
            }
            if OPENAI_CHAT_FAMILIES.iter().any(|f| in_family(id, f)) {
                return Some(tool_chat(true, id.starts_with("gpt-5")));
            }
            if OPENAI_REASONING_FAMILIES.iter().any(|f| in_family(id, f)) {
                return Some(tool_chat(true, true));
            }
            if id == "deepseek-chat" {
                return Some(ModelCapabilities {
                    streaming: true,
                    tool_calling: true,
                    system_prompt: true,
                    ..Default::default()
                });
            }
            if id == "deepseek-reasoner" {
                return Some(ModelCapabilities {
                    streaming: true,
                    system_prompt: true,
                    reasoning: true,
                    ..Default::default()
                });
            }
            None
        }
        Protocol::Gemini
            if id.starts_with("gemini-") && !NOT_CHAT.iter().any(|w| id.contains(w)) =>
        {
            Some(ModelCapabilities {
                parallel_tool_calls: true,
                ..tool_chat(true, false)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_common_families() {
        let gpt = builtin(Protocol::OpenaiCompatible, "gpt-4o-mini").unwrap();
        assert!(gpt.tool_calling && gpt.vision && !gpt.reasoning);
        assert!(
            builtin(Protocol::OpenaiCompatible, "o4-mini")
                .unwrap()
                .reasoning
        );
        assert!(
            builtin(Protocol::OpenaiCompatible, "deepseek-chat")
                .unwrap()
                .tool_calling
        );
        assert!(
            !builtin(Protocol::OpenaiCompatible, "deepseek-reasoner")
                .unwrap()
                .tool_calling
        );
        assert!(
            builtin(Protocol::Gemini, "gemini-2.5-flash")
                .unwrap()
                .tool_calling
        );
        assert!(
            builtin(Protocol::Anthropic, "claude-opus-5-5")
                .unwrap()
                .tool_calling
        );
    }

    #[test]
    fn leaves_the_rest_unknown() {
        assert_eq!(
            builtin(Protocol::OpenaiCompatible, "gpt-4o-audio-preview"),
            None
        );
        assert_eq!(
            builtin(Protocol::OpenaiCompatible, "gpt-4o-realtime-preview"),
            None
        );
        assert_eq!(
            builtin(Protocol::OpenaiCompatible, "text-embedding-3-large"),
            None
        );
        assert_eq!(
            builtin(Protocol::OpenaiCompatible, "gpt-40-something"),
            None
        );
        assert_eq!(builtin(Protocol::OpenaiCompatible, "llama-3.1-8b"), None);
        assert_eq!(builtin(Protocol::Gemini, "gemini-embedding-001"), None);
        assert_eq!(builtin(Protocol::Ollama, "llama3.1:8b"), None);
        // Capabilities are per provider: a Claude id on another protocol isn't assumed.
        assert_eq!(builtin(Protocol::OpenaiCompatible, "claude-opus-5-5"), None);
    }
}
