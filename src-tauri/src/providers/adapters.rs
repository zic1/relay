//! Per-protocol model discovery. One request shape and one response parser per protocol;
//! everything goes through [`send`], which attaches auth and enforces the transport rule.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::builtin::builtin;
use super::http::{json_body, Http, HttpRequest, Method};
use super::types::{
    CapabilitySource, DiscoveredModel, ModelCapabilities, Pricing, Protocol, ProviderError,
    ProviderErrorKind,
};
use super::url::{encode_query, join, may_send_key};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
const MAX_PAGES: usize = 20;
/// Ollama is asked about each model separately; past this many, the rest stay unknown.
const MAX_OLLAMA_DETAILS: usize = 100;

/// Everything an adapter needs to reach one provider.
pub struct Target<'a> {
    pub protocol: Protocol,
    pub base_url: &'a str,
    pub headers: &'a BTreeMap<String, String>,
    pub key: Option<&'a str>,
}

impl Target<'_> {
    fn key_required(&self) -> bool {
        matches!(self.protocol, Protocol::Anthropic | Protocol::Gemini)
    }

    /// The base URL with a version or API suffix the user may have pasted removed,
    /// for protocols whose paths Relay builds itself.
    pub fn root(&self) -> &str {
        let base = self.base_url.trim_end_matches('/');
        let suffixes: &[&str] = match self.protocol {
            Protocol::Anthropic => &["/v1"],
            Protocol::Gemini => &["/v1beta", "/v1"],
            Protocol::Ollama => &["/api", "/v1"],
            Protocol::OpenaiCompatible => &[],
        };
        suffixes
            .iter()
            .find_map(|s| base.strip_suffix(s))
            .unwrap_or(base)
    }
}

/// Builds a request with the provider's auth headers, enforcing the key transport rule:
/// keys only go over HTTPS or to this computer, and only in headers.
pub fn build_request(
    t: &Target,
    method: Method,
    url: String,
    body: Option<Value>,
) -> Result<HttpRequest, ProviderError> {
    if t.key.is_none() && t.key_required() {
        return Err(ProviderError::new(
            ProviderErrorKind::Auth,
            "No API key is saved for this provider.",
        ));
    }
    if t.key.is_some() && !may_send_key(t.base_url) {
        return Err(ProviderError::new(
            ProviderErrorKind::InvalidRequest,
            "Relay only sends API keys over HTTPS, or over HTTP to this computer. Use an https:// base URL.",
        ));
    }
    let mut headers: Vec<(String, String)> = t
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    match t.protocol {
        Protocol::Anthropic => {
            headers.push(("anthropic-version".into(), ANTHROPIC_VERSION.into()));
            if let Some(key) = t.key {
                headers.push(("x-api-key".into(), key.into()));
            }
        }
        Protocol::Gemini => {
            // The key goes in a header, never in the URL where it could end up in logs.
            if let Some(key) = t.key {
                headers.push(("x-goog-api-key".into(), key.into()));
            }
        }
        Protocol::OpenaiCompatible | Protocol::Ollama => {
            if let Some(key) = t.key {
                headers.push(("authorization".into(), format!("Bearer {key}")));
            }
        }
    }
    Ok(HttpRequest {
        method,
        url,
        headers,
        body: body.map(|b| b.to_string()),
    })
}

fn send(
    http: &dyn Http,
    t: &Target,
    method: Method,
    url: String,
    body: Option<Value>,
) -> Result<Value, ProviderError> {
    let request = build_request(t, method, url, body)?;
    let response = http.send(&request)?;
    json_body(&response, t.key)
}

fn unexpected(what: &str) -> ProviderError {
    ProviderError::new(
        ProviderErrorKind::Unsupported,
        format!("The provider's model list didn't have {what}. Check the base URL and protocol."),
    )
}

/// Lists the provider's models. With `detailed`, Ollama is also asked about each model's
/// capabilities (one request per model); without it, this is a cheap connection test.
pub fn list_models(
    http: &dyn Http,
    t: &Target,
    detailed: bool,
) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let mut models = match t.protocol {
        Protocol::Anthropic => list_anthropic(http, t)?,
        Protocol::OpenaiCompatible => parse_openai(&send(
            http,
            t,
            Method::Get,
            join(t.base_url, "models"),
            None,
        )?)?,
        Protocol::Gemini => list_gemini(http, t)?,
        Protocol::Ollama => list_ollama(http, t, detailed)?,
    };
    models.sort_by(|a, b| a.model_id.cmp(&b.model_id));
    models.dedup_by(|a, b| a.model_id == b.model_id);
    Ok(models)
}

// ── Anthropic ───────────────────────────────────────────────────────────────

fn list_anthropic(http: &dyn Http, t: &Target) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = join(t.root(), "v1/models?limit=1000");
        if let Some(id) = &after {
            url.push_str(&format!("&after_id={}", encode_query(id)));
        }
        let page = send(http, t, Method::Get, url, None)?;
        let (models, next) = parse_anthropic_page(&page)?;
        out.extend(models);
        match next {
            Some(id) => after = Some(id),
            None => break,
        }
    }
    Ok(out)
}

fn supported(v: &Value, path: &str) -> bool {
    v.pointer(path).and_then(Value::as_bool).unwrap_or(false)
}

/// Returns the page's models and the cursor for the next page, if any.
pub fn parse_anthropic_page(
    page: &Value,
) -> Result<(Vec<DiscoveredModel>, Option<String>), ProviderError> {
    let data = page
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| unexpected("a \"data\" list"))?;
    let models = data
        .iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_string();
            let base = builtin(Protocol::Anthropic, &id).unwrap_or(ModelCapabilities {
                streaming: true,
                tool_calling: true,
                parallel_tool_calls: true,
                system_prompt: true,
                ..Default::default()
            });
            let caps = m.get("capabilities").filter(|c| c.is_object());
            let capabilities = ModelCapabilities {
                vision: caps.is_some_and(|c| supported(c, "/image_input/supported")),
                reasoning: caps.is_some_and(|c| supported(c, "/thinking/supported")),
                structured_output: caps
                    .is_some_and(|c| supported(c, "/structured_outputs/supported")),
                context_window: m.get("max_input_tokens").and_then(Value::as_u64),
                max_output_tokens: m.get("max_tokens").and_then(Value::as_u64),
                ..base
            };
            Some(DiscoveredModel {
                display_name: m
                    .get("display_name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string(),
                model_id: id,
                capabilities,
                source: if caps.is_some() {
                    CapabilitySource::Discovered
                } else {
                    CapabilitySource::Builtin
                },
                pricing: None,
            })
        })
        .collect();
    let has_more = page
        .get("has_more")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let next = if has_more {
        page.get("last_id")
            .and_then(Value::as_str)
            .map(str::to_string)
    } else {
        None
    };
    Ok((models, next))
}

// ── OpenAI-compatible (OpenAI, DeepSeek, OpenRouter, local servers) ────────────

fn per_m_tok(v: Option<&Value>) -> Option<f64> {
    let per_token = match v? {
        Value::String(s) => s.parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    (per_token.is_finite() && per_token >= 0.0)
        .then(|| (per_token * 1_000_000.0 * 1e6).round() / 1e6)
}

pub fn parse_openai(body: &Value) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let data = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| unexpected("a \"data\" list"))?;
    Ok(data
        .iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_string();
            let context = m.get("context_length").and_then(Value::as_u64);
            let max_out = m
                .pointer("/top_provider/max_completion_tokens")
                .and_then(Value::as_u64);
            // OpenRouter-style metadata, when the endpoint provides it.
            let params: Option<Vec<&str>> = m
                .get("supported_parameters")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect());
            let (capabilities, source) = if let Some(params) = params {
                let inputs: Vec<&str> = m
                    .pointer("/architecture/input_modalities")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let has = |p: &str| params.contains(&p);
                let caps = ModelCapabilities {
                    streaming: true,
                    tool_calling: has("tools"),
                    parallel_tool_calls: has("parallel_tool_calls"),
                    vision: inputs.contains(&"image"),
                    system_prompt: true,
                    reasoning: has("reasoning") || has("include_reasoning"),
                    structured_output: has("structured_outputs"),
                    context_window: context,
                    max_output_tokens: max_out,
                };
                (caps, CapabilitySource::Discovered)
            } else if let Some(caps) = builtin(Protocol::OpenaiCompatible, &id) {
                let caps = ModelCapabilities {
                    context_window: context.or(caps.context_window),
                    max_output_tokens: max_out.or(caps.max_output_tokens),
                    ..caps
                };
                (caps, CapabilitySource::Builtin)
            } else {
                let caps = ModelCapabilities {
                    context_window: context,
                    max_output_tokens: max_out,
                    ..Default::default()
                };
                let source = if context.is_some() {
                    CapabilitySource::Discovered
                } else {
                    CapabilitySource::Unknown
                };
                (caps, source)
            };
            let pricing = match (
                per_m_tok(m.pointer("/pricing/prompt")),
                per_m_tok(m.pointer("/pricing/completion")),
            ) {
                (Some(input), Some(output)) => Some(Pricing {
                    input_per_m_tok: input,
                    output_per_m_tok: output,
                }),
                _ => None,
            };
            Some(DiscoveredModel {
                display_name: m
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&id)
                    .to_string(),
                model_id: id,
                capabilities,
                source,
                pricing,
            })
        })
        .collect())
}

// ── Gemini ───────────────────────────────────────────────────────────────────

fn list_gemini(http: &dyn Http, t: &Target) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let mut out = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = join(t.root(), "v1beta/models?pageSize=1000");
        if let Some(tok) = &token {
            url.push_str(&format!("&pageToken={}", encode_query(tok)));
        }
        let page = send(http, t, Method::Get, url, None)?;
        let (models, next) = parse_gemini_page(&page)?;
        out.extend(models);
        match next {
            Some(tok) => token = Some(tok),
            None => break,
        }
    }
    Ok(out)
}

pub fn parse_gemini_page(
    page: &Value,
) -> Result<(Vec<DiscoveredModel>, Option<String>), ProviderError> {
    // An empty account legitimately returns `{}`.
    let empty = Vec::new();
    let data = match page.get("models") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| unexpected("a \"models\" list"))?,
        None if page.is_object() => &empty,
        None => return Err(unexpected("a \"models\" list")),
    };
    let models = data
        .iter()
        .filter_map(|m| {
            let methods: Vec<&str> = m
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if !methods.contains(&"generateContent") {
                return None; // embeddings, AQA, etc.
            }
            let name = m.get("name")?.as_str()?;
            let id = name.strip_prefix("models/").unwrap_or(name).to_string();
            let base = builtin(Protocol::Gemini, &id).unwrap_or_default();
            let capabilities = ModelCapabilities {
                streaming: true,
                reasoning: base.reasoning
                    || m.get("thinking").and_then(Value::as_bool).unwrap_or(false),
                context_window: m.get("inputTokenLimit").and_then(Value::as_u64),
                max_output_tokens: m.get("outputTokenLimit").and_then(Value::as_u64),
                ..base
            };
            Some(DiscoveredModel {
                display_name: m
                    .get("displayName")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string(),
                model_id: id,
                capabilities,
                source: CapabilitySource::Discovered,
                pricing: None,
            })
        })
        .collect();
    let next = page
        .get("nextPageToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok((models, next))
}

// ── Ollama ───────────────────────────────────────────────────────────────────

fn list_ollama(
    http: &dyn Http,
    t: &Target,
    detailed: bool,
) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let tags = send(http, t, Method::Get, join(t.root(), "api/tags"), None)?;
    let names = parse_ollama_tags(&tags)?;
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let show = if detailed && i < MAX_OLLAMA_DETAILS {
                send(
                    http,
                    t,
                    Method::Post,
                    join(t.root(), "api/show"),
                    Some(json!({ "model": name })),
                )
                .ok()
            } else {
                None
            };
            match show.as_ref().and_then(parse_ollama_show) {
                Some(capabilities) => DiscoveredModel {
                    display_name: name.clone(),
                    model_id: name,
                    capabilities,
                    source: CapabilitySource::Discovered,
                    pricing: None,
                },
                None => DiscoveredModel {
                    display_name: name.clone(),
                    model_id: name,
                    capabilities: ModelCapabilities::default(),
                    source: CapabilitySource::Unknown,
                    pricing: None,
                },
            }
        })
        .collect())
}

pub fn parse_ollama_tags(body: &Value) -> Result<Vec<String>, ProviderError> {
    let models = body
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| unexpected("a \"models\" list"))?;
    Ok(models
        .iter()
        .filter_map(|m| {
            m.get("model")
                .or_else(|| m.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect())
}

/// Reads `capabilities` (e.g. `["completion","tools","vision","thinking"]`) and the context
/// length from `model_info`. Returns `None` for an older Ollama that doesn't report capabilities.
pub fn parse_ollama_show(body: &Value) -> Option<ModelCapabilities> {
    let caps: Vec<&str> = body
        .get("capabilities")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let context = body
        .get("model_info")
        .and_then(Value::as_object)
        .and_then(|info| {
            info.iter()
                .find(|(k, _)| k.ends_with(".context_length"))
                .and_then(|(_, v)| v.as_u64())
        });
    let completion = caps.contains(&"completion");
    Some(ModelCapabilities {
        streaming: completion,
        tool_calling: caps.contains(&"tools"),
        parallel_tool_calls: false,
        vision: caps.contains(&"vision"),
        system_prompt: completion,
        reasoning: caps.contains(&"thinking"),
        structured_output: false,
        context_window: context,
        max_output_tokens: None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::super::http::HttpResponse;
    use super::*;

    /// Answers requests from a list of (url substring, status, body) and records them.
    struct FakeHttp {
        routes: Vec<(&'static str, u16, String)>,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl FakeHttp {
        fn new(routes: Vec<(&'static str, u16, String)>) -> Self {
            Self {
                routes,
                seen: Mutex::new(Vec::new()),
            }
        }
        fn seen(&self) -> Vec<HttpRequest> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl Http for FakeHttp {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
            self.seen.lock().unwrap().push(request.clone());
            let (_, status, body) = self
                .routes
                .iter()
                .find(|(path, _, _)| request.url.contains(path))
                .unwrap_or_else(|| panic!("unexpected request to {}", request.url));
            Ok(HttpResponse {
                status: *status,
                retry_after: None,
                body: body.clone(),
            })
        }
    }

    fn target<'a>(
        protocol: Protocol,
        base: &'a str,
        key: Option<&'a str>,
        headers: &'a BTreeMap<String, String>,
    ) -> Target<'a> {
        Target {
            protocol,
            base_url: base,
            headers,
            key,
        }
    }

    fn header<'a>(req: &'a HttpRequest, name: &str) -> Option<&'a str> {
        req.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    const KEY: &str = "test-key-0123456789";

    #[test]
    fn anthropic_pages_and_reads_capabilities() {
        let page1 = json!({
            "data": [{
                "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "type": "model",
                "max_input_tokens": 1000000, "max_tokens": 128000,
                "capabilities": {
                    "image_input": {"supported": true},
                    "structured_outputs": {"supported": true},
                    "thinking": {"supported": true, "types": {"adaptive": {"supported": true}}}
                }
            }],
            "has_more": true, "first_id": "claude-opus-5-5", "last_id": "claude-opus-5-5"
        });
        let page2 = json!({ "data": [{ "id": "claude-haiku-4-5", "display_name": "Claude Haiku 4.5" }], "has_more": false });
        let http = FakeHttp::new(vec![
            ("after_id=claude-opus-5-5", 200, page2.to_string()),
            ("/v1/models", 200, page1.to_string()),
        ]);
        let headers = BTreeMap::new();
        let models = list_models(
            &http,
            &target(
                Protocol::Anthropic,
                "https://api.anthropic.com/v1",
                Some(KEY),
                &headers,
            ),
            true,
        )
        .unwrap();
        assert_eq!(models.len(), 2);
        let opus = models
            .iter()
            .find(|m| m.model_id == "claude-opus-5-5")
            .unwrap();
        assert_eq!(opus.display_name, "Claude Opus 5.5");
        assert_eq!(opus.source, CapabilitySource::Discovered);
        assert!(
            opus.capabilities.tool_calling
                && opus.capabilities.vision
                && opus.capabilities.reasoning
        );
        assert_eq!(opus.capabilities.context_window, Some(1_000_000));
        assert_eq!(opus.capabilities.max_output_tokens, Some(128_000));
        let haiku = models
            .iter()
            .find(|m| m.model_id == "claude-haiku-4-5")
            .unwrap();
        assert_eq!(haiku.source, CapabilitySource::Builtin);
        assert!(haiku.capabilities.tool_calling && !haiku.capabilities.vision);

        let seen = http.seen();
        assert_eq!(
            seen[0].url,
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        assert_eq!(header(&seen[0], "x-api-key"), Some(KEY));
        assert_eq!(
            header(&seen[0], "anthropic-version"),
            Some(ANTHROPIC_VERSION)
        );
        assert!(seen.iter().all(|r| !r.url.contains(KEY)));
    }

    #[test]
    fn openai_compatible_uses_bearer_and_builtins() {
        let body = json!({ "object": "list", "data": [
            { "id": "gpt-4o", "object": "model", "owned_by": "openai" },
            { "id": "whisper-1", "object": "model" },
        ]});
        let http = FakeHttp::new(vec![("/models", 200, body.to_string())]);
        let headers = BTreeMap::from([("X-Title".to_string(), "Relay".to_string())]);
        let models = list_models(
            &http,
            &target(
                Protocol::OpenaiCompatible,
                "https://api.openai.com/v1",
                Some(KEY),
                &headers,
            ),
            true,
        )
        .unwrap();
        assert_eq!(models[0].model_id, "gpt-4o");
        assert_eq!(models[0].source, CapabilitySource::Builtin);
        assert!(models[0].capabilities.tool_calling);
        assert_eq!(models[1].source, CapabilitySource::Unknown);
        assert!(!models[1].capabilities.tool_calling);
        let req = &http.seen()[0];
        assert_eq!(req.url, "https://api.openai.com/v1/models");
        assert_eq!(
            header(req, "authorization"),
            Some(format!("Bearer {KEY}").as_str())
        );
        assert_eq!(header(req, "x-title"), Some("Relay"));
    }

    #[test]
    fn openrouter_metadata_is_discovered() {
        let body = json!({ "data": [{
            "id": "anthropic/claude-sonnet-5-5", "name": "Anthropic: Claude Sonnet 5.5",
            "context_length": 1000000,
            "architecture": { "input_modalities": ["text", "image"] },
            "pricing": { "prompt": "0.000002", "completion": "0.00001" },
            "top_provider": { "max_completion_tokens": 128000 },
            "supported_parameters": ["tools", "tool_choice", "reasoning", "structured_outputs", "max_tokens"]
        }]});
        let models = parse_openai(&body).unwrap();
        let m = &models[0];
        assert_eq!(m.display_name, "Anthropic: Claude Sonnet 5.5");
        assert_eq!(m.source, CapabilitySource::Discovered);
        let c = m.capabilities;
        assert!(
            c.tool_calling
                && c.vision
                && c.reasoning
                && c.structured_output
                && !c.parallel_tool_calls
        );
        assert_eq!(c.context_window, Some(1_000_000));
        assert_eq!(
            m.pricing,
            Some(Pricing {
                input_per_m_tok: 2.0,
                output_per_m_tok: 10.0
            })
        );
    }

    #[test]
    fn gemini_filters_and_pages_with_header_key() {
        let page1 = json!({ "models": [
            { "name": "models/gemini-2.5-pro", "displayName": "Gemini 2.5 Pro", "inputTokenLimit": 1048576,
              "outputTokenLimit": 65536, "supportedGenerationMethods": ["generateContent", "countTokens"], "thinking": true },
            { "name": "models/text-embedding-004", "supportedGenerationMethods": ["embedContent"] },
        ], "nextPageToken": "tok/2" });
        let page2 = json!({ "models": [
            { "name": "models/gemma-3-27b-it", "displayName": "Gemma 3 27B", "supportedGenerationMethods": ["generateContent"] },
        ]});
        let http = FakeHttp::new(vec![
            ("pageToken=tok%2F2", 200, page2.to_string()),
            ("/v1beta/models", 200, page1.to_string()),
        ]);
        let headers = BTreeMap::new();
        let models = list_models(
            &http,
            &target(
                Protocol::Gemini,
                "https://generativelanguage.googleapis.com",
                Some(KEY),
                &headers,
            ),
            true,
        )
        .unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.model_id.as_str()).collect();
        assert_eq!(ids, ["gemini-2.5-pro", "gemma-3-27b-it"]);
        let pro = &models[0];
        assert!(pro.capabilities.reasoning && pro.capabilities.tool_calling);
        assert_eq!(pro.capabilities.context_window, Some(1_048_576));
        assert!(!models[1].capabilities.tool_calling);
        let seen = http.seen();
        assert_eq!(header(&seen[0], "x-goog-api-key"), Some(KEY));
        assert!(seen.iter().all(|r| !r.url.contains(KEY)));
    }

    #[test]
    fn ollama_reads_show_capabilities_only_when_detailed() {
        let tags = json!({ "models": [{ "name": "llama3.1:8b", "model": "llama3.1:8b" }, { "name": "llava:7b", "model": "llava:7b" }] });
        let show = json!({ "capabilities": ["completion", "tools"], "model_info": { "llama.context_length": 131072 } });
        let http = FakeHttp::new(vec![
            ("/api/tags", 200, tags.to_string()),
            ("/api/show", 200, show.to_string()),
        ]);
        let headers = BTreeMap::new();
        let t = target(Protocol::Ollama, "http://localhost:11434", None, &headers);

        let quick = list_models(&http, &t, false).unwrap();
        assert_eq!(quick.len(), 2);
        assert_eq!(quick[0].source, CapabilitySource::Unknown);
        assert_eq!(http.seen().len(), 1);

        let full = list_models(&http, &t, true).unwrap();
        assert_eq!(full[0].source, CapabilitySource::Discovered);
        assert!(full[0].capabilities.tool_calling && full[0].capabilities.streaming);
        assert_eq!(full[0].capabilities.context_window, Some(131_072));
        let posts: Vec<_> = http
            .seen()
            .into_iter()
            .filter(|r| r.method == Method::Post)
            .collect();
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].body.as_deref(), Some(r#"{"model":"llama3.1:8b"}"#));
        assert!(header(&posts[0], "authorization").is_none());
    }

    #[test]
    fn refuses_to_send_a_key_over_plain_http_to_another_host() {
        let http = FakeHttp::new(vec![]);
        let headers = BTreeMap::new();
        let err = list_models(
            &http,
            &target(
                Protocol::OpenaiCompatible,
                "http://example.com/v1",
                Some(KEY),
                &headers,
            ),
            false,
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidRequest);
        assert!(http.seen().is_empty());
        // Without a key the same endpoint may be reached (a keyless LAN server).
        let http = FakeHttp::new(vec![("/models", 200, json!({"data": []}).to_string())]);
        assert!(list_models(
            &http,
            &target(
                Protocol::OpenaiCompatible,
                "http://example.com/v1",
                None,
                &headers
            ),
            false
        )
        .is_ok());
    }

    #[test]
    fn missing_key_fails_before_any_request_where_one_is_required() {
        let http = FakeHttp::new(vec![]);
        let headers = BTreeMap::new();
        let err = list_models(
            &http,
            &target(
                Protocol::Anthropic,
                "https://api.anthropic.com",
                None,
                &headers,
            ),
            false,
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(http.seen().is_empty());
    }

    #[test]
    fn errors_are_mapped_and_redacted() {
        let body = json!({ "error": { "message": format!("Incorrect API key provided: {KEY}"), "type": "invalid_request_error" } });
        let http = FakeHttp::new(vec![("/models", 401, body.to_string())]);
        let headers = BTreeMap::new();
        let err = list_models(
            &http,
            &target(
                Protocol::OpenaiCompatible,
                "https://api.openai.com/v1",
                Some(KEY),
                &headers,
            ),
            false,
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert_eq!(err.status, Some(401));
        assert!(!err.message.contains(KEY), "{}", err.message);
    }

    #[test]
    fn wrong_shape_is_unsupported() {
        let http = FakeHttp::new(vec![("/models", 200, json!({ "ok": true }).to_string())]);
        let headers = BTreeMap::new();
        let err = list_models(
            &http,
            &target(
                Protocol::OpenaiCompatible,
                "https://x.test/v1",
                None,
                &headers,
            ),
            false,
        )
        .unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Unsupported);
    }
}
