//! The engine's configuration and environment, written by Relay for every launch (ADR-0008).
//! Keys are only ever referenced (`{env:RELAY_KEY_n}`); the values travel in the child's
//! environment and never touch the config file.

use serde_json::{json, Map, Value};

use crate::providers::adapters::Target;
use crate::providers::types::{ModelDescriptor, Protocol, ProviderConfig};
use crate::providers::url::join;

/// The tool Relay serves over MCP, as the engine names it (`<server>_<tool>`).
pub const MCP_SERVER: &str = "relay";
pub const RUN_COMMAND_TOOL: &str = "run_command";
pub const RUN_COMMAND_ACTION: &str = "relay_run_command";

/// A provider the engine may use, with its key (if it needs one) and its agent-capable models.
pub struct EngineProvider<'a> {
    pub provider: &'a ProviderConfig,
    pub key: Option<&'a str>,
    pub models: Vec<&'a ModelDescriptor>,
}

pub struct EngineConfig {
    pub json: Value,
    /// Extra environment for the child (the keys). Never logged.
    pub env: Vec<(String, String)>,
}

/// Rules applied to every session, in order; the last matching rule wins.
///
/// Everything asks, except reading inside the workspace. The engine's own shell, code mode
/// and questions are denied: commands go through Relay's tool, which Relay gates itself.
/// Background automations are denied because nothing would show or approve what they do.
pub fn permission_rules() -> Value {
    json!([
        { "action": "*", "resource": "*", "effect": "ask" },
        { "action": "read", "resource": "*", "effect": "allow" },
        { "action": "glob", "resource": "*", "effect": "allow" },
        { "action": "grep", "resource": "*", "effect": "allow" },
        { "action": "read", "resource": "*.env", "effect": "ask" },
        { "action": "read", "resource": "*.env.*", "effect": "ask" },
        { "action": RUN_COMMAND_ACTION, "resource": "*", "effect": "allow" },
        { "action": "shell", "resource": "*", "effect": "deny" },
        { "action": "execute", "resource": "*", "effect": "deny" },
        { "action": "question", "resource": "*", "effect": "deny" },
        { "action": "automation_*", "resource": "*", "effect": "deny" },
    ])
}

/// The id the engine knows a Relay provider by. Engine provider ids can't contain `/` or `#`.
pub fn engine_provider_id(relay_id: &str) -> String {
    relay_id.replace(['/', '#'], "-")
}

fn package_and_base(p: &ProviderConfig) -> (&'static str, String) {
    let target = Target {
        protocol: p.protocol,
        base_url: &p.base_url,
        headers: &p.headers,
        key: None,
    };
    let root = target.root().to_string();
    match p.protocol {
        Protocol::Anthropic => ("@opencode/ai/providers/anthropic", join(&root, "v1")),
        Protocol::OpenaiCompatible => (
            "@opencode/ai/providers/openai-compatible",
            p.base_url.trim_end_matches('/').to_string(),
        ),
        Protocol::Gemini => ("@opencode/ai/providers/google", join(&root, "v1beta")),
        // Ollama's OpenAI-compatible endpoint supports tool calls.
        Protocol::Ollama => (
            "@opencode/ai/providers/openai-compatible",
            join(&root, "v1"),
        ),
    }
}

pub fn build(providers: &[EngineProvider<'_>], mcp_url: &str, mcp_token: &str) -> EngineConfig {
    let mut env = Vec::new();
    let mut engine_providers = Map::new();
    let mut policies = vec![json!({ "action": "provider.use", "resource": "*", "effect": "deny" })];

    for (i, ep) in providers.iter().enumerate() {
        if ep.models.is_empty() {
            continue;
        }
        let id = engine_provider_id(&ep.provider.id);
        let (package, base_url) = package_and_base(ep.provider);
        let mut settings = Map::new();
        settings.insert("baseURL".into(), json!(base_url));
        match ep.key {
            Some(key) => {
                let var = format!("RELAY_KEY_{i}");
                settings.insert("apiKey".into(), json!(format!("{{env:{var}}}")));
                env.push((var, key.to_string()));
            }
            // Keyless local servers (Ollama, LM Studio) still expect some value.
            None => {
                settings.insert("apiKey".into(), json!("none"));
            }
        }
        let models: Map<String, Value> = ep
            .models
            .iter()
            .map(|m| {
                let mut model = Map::new();
                model.insert("name".into(), json!(m.display_name));
                let mut limit = Map::new();
                if let Some(c) = m.capabilities.context_window {
                    limit.insert("context".into(), json!(c));
                }
                if let Some(o) = m.capabilities.max_output_tokens {
                    limit.insert("output".into(), json!(o));
                }
                if !limit.is_empty() {
                    model.insert("limit".into(), Value::Object(limit));
                }
                (m.model_id.clone(), Value::Object(model))
            })
            .collect();
        let mut provider = Map::new();
        provider.insert("name".into(), json!(ep.provider.name));
        provider.insert("package".into(), json!(package));
        provider.insert("settings".into(), Value::Object(settings));
        if !ep.provider.headers.is_empty() {
            provider.insert("headers".into(), json!(ep.provider.headers));
        }
        provider.insert("models".into(), Value::Object(models));
        engine_providers.insert(id.clone(), Value::Object(provider));
        policies.push(json!({ "action": "provider.use", "resource": id, "effect": "allow" }));
    }

    let json = json!({
        "$schema": "https://opencode.ai/config.json",
        "update": "disable",
        "share": "disabled",
        "providers": engine_providers,
        "policies": policies,
        "permissions": permission_rules(),
        "mcp": {
            // Commands wait for the user's approval, so a call may take a long time.
            "timeout": { "execution": 60 * 60 * 1000 },
            "servers": {
                MCP_SERVER: {
                    "type": "remote",
                    "url": mcp_url,
                    "headers": { "Authorization": format!("Bearer {mcp_token}") },
                    "oauth": false,
                    "protocol": "legacy"
                }
            }
        }
    });
    EngineConfig { json, env }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::types::{CapabilitySource, ModelCapabilities, Preset, ProviderAuth};
    use std::collections::BTreeMap;

    fn provider(id: &str, protocol: Protocol, base: &str) -> ProviderConfig {
        ProviderConfig {
            id: id.into(),
            name: format!("P {id}"),
            preset: Preset::Custom,
            protocol,
            base_url: base.into(),
            auth: ProviderAuth::None,
            headers: BTreeMap::new(),
            enabled: true,
            created_at: String::new(),
        }
    }

    fn model(provider: &str, id: &str) -> ModelDescriptor {
        ModelDescriptor {
            provider_id: provider.into(),
            model_id: id.into(),
            display_name: id.to_uppercase(),
            capabilities: ModelCapabilities {
                tool_calling: true,
                context_window: Some(1000),
                ..Default::default()
            },
            capability_source: CapabilitySource::Builtin,
            detected: None,
            pricing: None,
            manual: false,
        }
    }

    #[test]
    fn keys_are_referenced_never_written() {
        let a = provider("a", Protocol::Anthropic, "https://api.anthropic.com/v1");
        let o = provider("o", Protocol::Ollama, "http://127.0.0.1:11434");
        let ma = model("a", "claude");
        let mo = model("o", "qwen");
        let cfg = build(
            &[
                EngineProvider {
                    provider: &a,
                    key: Some("sk-secret-value"),
                    models: vec![&ma],
                },
                EngineProvider {
                    provider: &o,
                    key: None,
                    models: vec![&mo],
                },
            ],
            "http://127.0.0.1:1/mcp",
            "tok",
        );
        let text = cfg.json.to_string();
        assert!(!text.contains("sk-secret-value"));
        assert_eq!(
            cfg.env,
            vec![("RELAY_KEY_0".to_string(), "sk-secret-value".to_string())]
        );
        assert_eq!(
            cfg.json["providers"]["a"]["settings"]["apiKey"],
            "{env:RELAY_KEY_0}"
        );
        assert_eq!(
            cfg.json["providers"]["a"]["settings"]["baseURL"],
            "https://api.anthropic.com/v1"
        );
        assert_eq!(
            cfg.json["providers"]["o"]["settings"]["baseURL"],
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            cfg.json["providers"]["a"]["models"]["claude"]["limit"]["context"],
            1000
        );
        // Only Relay's providers may be used.
        assert_eq!(
            cfg.json["policies"][0],
            json!({ "action": "provider.use", "resource": "*", "effect": "deny" })
        );
        assert_eq!(cfg.json["policies"].as_array().unwrap().len(), 3);
        assert_eq!(
            cfg.json["mcp"]["servers"]["relay"]["headers"]["Authorization"],
            "Bearer tok"
        );
    }

    #[test]
    fn rules_deny_the_engine_shell_and_end_with_denials() {
        let rules = permission_rules();
        let rules = rules.as_array().unwrap();
        assert_eq!(
            rules[0],
            json!({ "action": "*", "resource": "*", "effect": "ask" })
        );
        // Last match wins, so the denials must come after every broader rule.
        let tail: Vec<&str> = rules[rules.len() - 4..]
            .iter()
            .map(|r| r["action"].as_str().unwrap())
            .collect();
        assert_eq!(tail, ["shell", "execute", "question", "automation_*"]);
        assert!(rules.iter().all(|r| r["effect"] != "allow"
            || ["read", "glob", "grep", RUN_COMMAND_ACTION]
                .contains(&r["action"].as_str().unwrap())));
    }

    #[test]
    fn providers_without_agent_models_are_left_out() {
        let a = provider("a", Protocol::OpenaiCompatible, "https://x.test/v1");
        let cfg = build(
            &[EngineProvider {
                provider: &a,
                key: Some("k"),
                models: vec![],
            }],
            "u",
            "t",
        );
        assert!(cfg.json["providers"].as_object().unwrap().is_empty());
        assert!(cfg.env.is_empty());
    }
}
