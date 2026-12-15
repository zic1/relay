//! Per-protocol chat: request bodies and response decoding, streamed or in one piece.
//! Text only (no tools, no images), with an optional system instruction kept apart from the
//! conversation. Requests are built by `adapters::build_request`,
//! so the key transport rule applies here too.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::adapters::{build_request, Target};
use super::http::{json_body, scrub, status_error, Http, HttpRequest, Method, StreamEnd};
use super::types::{Protocol, ProviderError, ProviderErrorKind};
use super::url::{encode_query, join};

/// Used when a model's output limit isn't known. Anthropic requires a value.
const DEFAULT_MAX_OUTPUT: u64 = 8192;
const MAX_OUTPUT_CAP: u64 = 32_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub role: Role,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StopReason {
    End,
    MaxTokens,
    ToolUse,
    StopSequence,
    /// The provider declined to answer (safety filter, refusal).
    Refusal,
    Cancelled,
    Error,
}

impl StopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::End => "end",
            Self::MaxTokens => "max-tokens",
            Self::ToolUse => "tool-use",
            Self::StopSequence => "stop-sequence",
            Self::Refusal => "refusal",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "end" => Self::End,
            "max-tokens" => Self::MaxTokens,
            "tool-use" => Self::ToolUse,
            "stop-sequence" => Self::StopSequence,
            "refusal" => Self::Refusal,
            "cancelled" => Self::Cancelled,
            "error" => Self::Error,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
}

/// A piece of the answer as it arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delta {
    Text(String),
    Reasoning(String),
}

pub struct ChatParams<'a> {
    pub model_id: &'a str,
    pub turns: &'a [Turn],
    pub stream: bool,
    pub max_output_tokens: Option<u64>,
    /// Standing instructions for the model, sent through the protocol's system channel.
    pub system: Option<&'a str>,
    /// Whether the model accepts a system prompt. If not, the instructions lead the first
    /// message instead, marked as instructions, rather than being dropped.
    pub system_supported: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub stop: StopReason,
    pub usage: Option<TokenUsage>,
    pub error: Option<ProviderError>,
}

/// Merges consecutive turns of the same role (left behind when a failed answer is skipped)
/// and drops empty ones: several APIs require user and assistant turns to alternate.
pub fn normalize(turns: &[Turn]) -> Vec<Turn> {
    let mut out: Vec<Turn> = Vec::new();
    for turn in turns.iter().filter(|t| !t.text.trim().is_empty()) {
        match out.last_mut() {
            Some(last) if last.role == turn.role => {
                last.text.push_str("\n\n");
                last.text.push_str(&turn.text);
            }
            _ => out.push(turn.clone()),
        }
    }
    out
}

fn role_name(role: Role, protocol: Protocol) -> &'static str {
    match (role, protocol) {
        (Role::User, _) => "user",
        (Role::Assistant, Protocol::Gemini) => "model",
        (Role::Assistant, _) => "assistant",
    }
}

pub fn request(t: &Target, p: &ChatParams) -> Result<HttpRequest, ProviderError> {
    let mut turns = normalize(p.turns);
    if turns.first().map(|t| t.role) != Some(Role::User) {
        return Err(ProviderError::new(
            ProviderErrorKind::InvalidRequest,
            "A conversation has to start with a message from you.",
        ));
    }
    let system = p.system.map(str::trim).filter(|s| !s.is_empty());
    let system = match system {
        Some(s) if !p.system_supported => {
            turns[0].text = format!("<instructions>\n{s}\n</instructions>\n\n{}", turns[0].text);
            None
        }
        other => other,
    };
    let mut messages: Vec<Value> = turns
        .iter()
        .map(|turn| json!({ "role": role_name(turn.role, t.protocol), "content": turn.text }))
        .collect();
    if let (Some(s), Protocol::OpenaiCompatible | Protocol::Ollama) = (system, t.protocol) {
        messages.insert(0, json!({ "role": "system", "content": s }));
    }
    let (url, body) = match t.protocol {
        Protocol::Anthropic => {
            let max = p
                .max_output_tokens
                .unwrap_or(DEFAULT_MAX_OUTPUT)
                .clamp(1, MAX_OUTPUT_CAP);
            let mut body = json!({ "model": p.model_id, "max_tokens": max, "messages": messages, "stream": p.stream });
            if let Some(s) = system {
                body["system"] = json!(s);
            }
            (join(t.root(), "v1/messages"), body)
        }
        Protocol::OpenaiCompatible => {
            let mut body = json!({ "model": p.model_id, "messages": messages, "stream": p.stream });
            if p.stream {
                body["stream_options"] = json!({ "include_usage": true });
            }
            (join(t.base_url, "chat/completions"), body)
        }
        Protocol::Gemini => {
            let contents: Vec<Value> = turns
                .iter()
                .map(|turn| json!({ "role": role_name(turn.role, Protocol::Gemini), "parts": [{ "text": turn.text }] }))
                .collect();
            let method = if p.stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            let url = join(
                t.root(),
                &format!("v1beta/models/{}:{method}", encode_query(p.model_id)),
            );
            let mut body = json!({ "contents": contents });
            if let Some(s) = system {
                body["systemInstruction"] = json!({ "parts": [{ "text": s }] });
            }
            (url, body)
        }
        Protocol::Ollama => (
            join(t.root(), "api/chat"),
            json!({ "model": p.model_id, "messages": messages, "stream": p.stream }),
        ),
    };
    build_request(t, Method::Post, url, Some(body))
}

/// Turns stream lines (or a whole response) into deltas, remembering usage and the stop reason.
pub struct Decoder<'a> {
    protocol: Protocol,
    key: Option<&'a str>,
    pub usage: Option<TokenUsage>,
    pub stop: Option<StopReason>,
}

fn u64_at(v: &Value, path: &str) -> Option<u64> {
    v.pointer(path).and_then(Value::as_u64)
}

fn str_at<'v>(v: &'v Value, path: &str) -> Option<&'v str> {
    v.pointer(path).and_then(Value::as_str)
}

impl<'a> Decoder<'a> {
    pub fn new(protocol: Protocol, key: Option<&'a str>) -> Self {
        Self {
            protocol,
            key,
            usage: None,
            stop: None,
        }
    }

    fn error(&self, kind: ProviderErrorKind, message: &str) -> ProviderError {
        ProviderError::new(
            kind,
            format!(
                "The provider reported an error: {}",
                scrub(message, self.key)
            ),
        )
    }

    /// One line of a stream. Returns the deltas and whether the stream says it is finished.
    pub fn line(&mut self, line: &str) -> Result<(Vec<Delta>, bool), ProviderError> {
        let payload = match self.protocol {
            Protocol::Ollama => line.trim(),
            _ => match line.strip_prefix("data:") {
                Some(p) => p.trim(),
                // SSE comments, `event:` lines and blank separators carry nothing we need.
                None => return Ok((Vec::new(), false)),
            },
        };
        if payload.is_empty() {
            return Ok((Vec::new(), false));
        }
        if payload == "[DONE]" {
            return Ok((Vec::new(), true));
        }
        let value: Value = serde_json::from_str(payload).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::Unsupported,
                "The provider's stream wasn't the JSON Relay expected. Check the base URL and protocol.",
            )
        })?;
        self.decode(&value)
    }

    /// A complete (non-streamed) response.
    pub fn full(&mut self, value: &Value) -> Result<Vec<Delta>, ProviderError> {
        if self.protocol == Protocol::Anthropic {
            let mut out = Vec::new();
            for block in value
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => out.extend(
                        block
                            .get("text")
                            .and_then(Value::as_str)
                            .map(|s| Delta::Text(s.into())),
                    ),
                    Some("thinking") => out.extend(
                        block
                            .get("thinking")
                            .and_then(Value::as_str)
                            .map(|s| Delta::Reasoning(s.into())),
                    ),
                    _ => {}
                }
            }
            self.stop = value
                .get("stop_reason")
                .and_then(Value::as_str)
                .map(anthropic_stop);
            self.usage = anthropic_usage(value.get("usage"), None);
            return Ok(out);
        }
        if self.protocol == Protocol::OpenaiCompatible {
            if let Some(err) = value.get("error").filter(|e| !e.is_null()) {
                return Err(self.error(ProviderErrorKind::Unknown, err_message(err)));
            }
            let mut out = Vec::new();
            let message = value.pointer("/choices/0/message");
            if let Some(r) = message.and_then(openai_reasoning) {
                out.push(Delta::Reasoning(r.into()));
            }
            if let Some(text) = message
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
            {
                out.push(Delta::Text(text.into()));
            }
            self.stop = str_at(value, "/choices/0/finish_reason").map(openai_stop);
            self.usage = openai_usage(value.get("usage"));
            return Ok(out);
        }
        // Gemini and Ollama answer in the same shape whether streamed or not.
        self.decode(value).map(|(deltas, _)| deltas)
    }

    fn decode(&mut self, v: &Value) -> Result<(Vec<Delta>, bool), ProviderError> {
        match self.protocol {
            Protocol::Anthropic => self.anthropic(v),
            Protocol::OpenaiCompatible => self.openai(v),
            Protocol::Gemini => self.gemini(v),
            Protocol::Ollama => self.ollama(v),
        }
    }

    fn anthropic(&mut self, v: &Value) -> Result<(Vec<Delta>, bool), ProviderError> {
        match v.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.usage = anthropic_usage(v.pointer("/message/usage"), None);
                Ok((Vec::new(), false))
            }
            Some("content_block_delta") => {
                let delta = v.get("delta");
                let out = match delta.and_then(|d| d.get("type")).and_then(Value::as_str) {
                    Some("text_delta") => str_at(v, "/delta/text").map(|s| Delta::Text(s.into())),
                    Some("thinking_delta") => {
                        str_at(v, "/delta/thinking").map(|s| Delta::Reasoning(s.into()))
                    }
                    _ => None,
                };
                Ok((out.into_iter().collect(), false))
            }
            Some("message_delta") => {
                if let Some(reason) = str_at(v, "/delta/stop_reason") {
                    self.stop = Some(anthropic_stop(reason));
                }
                self.usage = anthropic_usage(v.get("usage"), self.usage.take());
                Ok((Vec::new(), false))
            }
            Some("message_stop") => Ok((Vec::new(), true)),
            Some("error") => {
                let kind = match str_at(v, "/error/type") {
                    Some("overloaded_error" | "api_error") => ProviderErrorKind::Server,
                    Some("rate_limit_error") => ProviderErrorKind::RateLimit,
                    Some("authentication_error" | "permission_error") => ProviderErrorKind::Auth,
                    Some("invalid_request_error") => ProviderErrorKind::InvalidRequest,
                    Some("not_found_error") => ProviderErrorKind::NotFound,
                    _ => ProviderErrorKind::Unknown,
                };
                Err(self.error(kind, err_message(v.get("error").unwrap_or(v))))
            }
            _ => Ok((Vec::new(), false)),
        }
    }

    fn openai(&mut self, v: &Value) -> Result<(Vec<Delta>, bool), ProviderError> {
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            return Err(self.error(ProviderErrorKind::Unknown, err_message(err)));
        }
        let mut out = Vec::new();
        if let Some(delta) = v.pointer("/choices/0/delta") {
            if let Some(r) = openai_reasoning(delta) {
                out.push(Delta::Reasoning(r.into()));
            }
            if let Some(text) = delta
                .get("content")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                out.push(Delta::Text(text.into()));
            }
        }
        if let Some(reason) = str_at(v, "/choices/0/finish_reason") {
            self.stop = Some(openai_stop(reason));
        }
        if let Some(usage) = openai_usage(v.get("usage")) {
            self.usage = Some(usage);
        }
        Ok((out, false))
    }

    fn gemini(&mut self, v: &Value) -> Result<(Vec<Delta>, bool), ProviderError> {
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            return Err(self.error(ProviderErrorKind::Unknown, err_message(err)));
        }
        let mut out = Vec::new();
        for part in v
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(text) = part.get("text").and_then(Value::as_str) else {
                continue;
            };
            if part
                .get("thought")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                out.push(Delta::Reasoning(text.into()));
            } else {
                out.push(Delta::Text(text.into()));
            }
        }
        if let Some(reason) = str_at(v, "/candidates/0/finishReason") {
            self.stop = Some(match reason {
                "STOP" => StopReason::End,
                "MAX_TOKENS" => StopReason::MaxTokens,
                "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
                | "IMAGE_SAFETY" => StopReason::Refusal,
                _ => StopReason::End,
            });
        }
        if v.pointer("/promptFeedback/blockReason").is_some() {
            self.stop = Some(StopReason::Refusal);
        }
        if let Some(meta) = v.get("usageMetadata") {
            let output = u64_at(meta, "/candidatesTokenCount").unwrap_or(0)
                + u64_at(meta, "/thoughtsTokenCount").unwrap_or(0);
            self.usage = Some(TokenUsage {
                input_tokens: u64_at(meta, "/promptTokenCount").unwrap_or(0),
                output_tokens: output,
                cache_read_tokens: u64_at(meta, "/cachedContentTokenCount"),
                cache_write_tokens: None,
            });
        }
        Ok((out, false))
    }

    fn ollama(&mut self, v: &Value) -> Result<(Vec<Delta>, bool), ProviderError> {
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            return Err(self.error(ProviderErrorKind::Unknown, err_message(err)));
        }
        let mut out = Vec::new();
        if let Some(thinking) = str_at(v, "/message/thinking").filter(|s| !s.is_empty()) {
            out.push(Delta::Reasoning(thinking.into()));
        }
        if let Some(text) = str_at(v, "/message/content").filter(|s| !s.is_empty()) {
            out.push(Delta::Text(text.into()));
        }
        let done = v.get("done").and_then(Value::as_bool).unwrap_or(false);
        if done {
            self.stop = Some(match v.get("done_reason").and_then(Value::as_str) {
                Some("length") => StopReason::MaxTokens,
                _ => StopReason::End,
            });
            self.usage = Some(TokenUsage {
                input_tokens: u64_at(v, "/prompt_eval_count").unwrap_or(0),
                output_tokens: u64_at(v, "/eval_count").unwrap_or(0),
                cache_read_tokens: None,
                cache_write_tokens: None,
            });
        }
        Ok((out, done))
    }
}

fn err_message(err: &Value) -> &str {
    err.as_str()
        .or_else(|| err.get("message").and_then(Value::as_str))
        .unwrap_or("unknown error")
}

fn anthropic_stop(reason: &str) -> StopReason {
    match reason {
        "max_tokens" | "model_context_window_exceeded" => StopReason::MaxTokens,
        "stop_sequence" => StopReason::StopSequence,
        "tool_use" => StopReason::ToolUse,
        "refusal" => StopReason::Refusal,
        _ => StopReason::End,
    }
}

/// Anthropic sends input usage at the start and output usage at the end; later values win.
fn anthropic_usage(usage: Option<&Value>, previous: Option<TokenUsage>) -> Option<TokenUsage> {
    let Some(u) = usage.filter(|u| u.is_object()) else {
        return previous;
    };
    let prev = previous.unwrap_or_default();
    Some(TokenUsage {
        input_tokens: u64_at(u, "/input_tokens").unwrap_or(prev.input_tokens),
        output_tokens: u64_at(u, "/output_tokens").unwrap_or(prev.output_tokens),
        cache_read_tokens: u64_at(u, "/cache_read_input_tokens").or(prev.cache_read_tokens),
        cache_write_tokens: u64_at(u, "/cache_creation_input_tokens").or(prev.cache_write_tokens),
    })
}

fn openai_stop(reason: &str) -> StopReason {
    match reason {
        "length" => StopReason::MaxTokens,
        "tool_calls" | "function_call" => StopReason::ToolUse,
        "content_filter" => StopReason::Refusal,
        _ => StopReason::End,
    }
}

/// DeepSeek and vLLM call it `reasoning_content`; OpenRouter and Ollama call it `reasoning`.
fn openai_reasoning(v: &Value) -> Option<&str> {
    ["reasoning_content", "reasoning"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
}

fn openai_usage(usage: Option<&Value>) -> Option<TokenUsage> {
    let u = usage.filter(|u| u.is_object())?;
    Some(TokenUsage {
        input_tokens: u64_at(u, "/prompt_tokens").unwrap_or(0),
        output_tokens: u64_at(u, "/completion_tokens").unwrap_or(0),
        cache_read_tokens: u64_at(u, "/prompt_tokens_details/cached_tokens"),
        cache_write_tokens: None,
    })
}

/// Runs one chat request, handing each piece of the answer to `on_delta` as it arrives.
/// `on_delta` returns `false` to cancel; the connection is dropped at the next line.
pub fn run(
    http: &dyn Http,
    t: &Target,
    p: &ChatParams,
    on_delta: &mut dyn FnMut(Delta) -> bool,
) -> Outcome {
    let failed = |error: ProviderError| Outcome {
        stop: StopReason::Error,
        usage: None,
        error: Some(error),
    };
    let request = match request(t, p) {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    let mut decoder = Decoder::new(t.protocol, t.key);
    let mut got_text = false;
    let mut saw_done = false;
    let mut cancelled = false;
    let mut error: Option<ProviderError> = None;

    if p.stream {
        let mut on_line = |line: &str| -> bool {
            match decoder.line(line) {
                Ok((deltas, done)) => {
                    for delta in deltas {
                        got_text |= matches!(delta, Delta::Text(_));
                        if !on_delta(delta) {
                            cancelled = true;
                            return false;
                        }
                    }
                    saw_done |= done;
                    !done
                }
                Err(e) => {
                    error = Some(e);
                    false
                }
            }
        };
        match http.stream(&request, &mut on_line) {
            Ok(StreamEnd::Status(response)) => error = Some(status_error(&response, t.key)),
            Ok(StreamEnd::Finished | StreamEnd::Stopped) => {}
            Err(e) => error = error.or(Some(e)),
        }
    } else {
        let result = http
            .send(&request)
            .and_then(|r| json_body(&r, t.key))
            .and_then(|v| decoder.full(&v));
        match result {
            Ok(deltas) => {
                for delta in deltas {
                    got_text |= matches!(delta, Delta::Text(_));
                    if !on_delta(delta) {
                        cancelled = true;
                        break;
                    }
                }
            }
            Err(e) => error = Some(e),
        }
    }

    let usage = decoder.usage.take();
    if cancelled {
        return Outcome {
            stop: StopReason::Cancelled,
            usage,
            error: None,
        };
    }
    if let Some(error) = error {
        return Outcome {
            stop: StopReason::Error,
            usage,
            error: Some(error),
        };
    }
    match decoder.stop {
        Some(stop) => Outcome { stop, usage, error: None },
        // A stream that stops without its end marker or a finish reason was cut off (dropped
        // connection, proxy timeout): keep what arrived, but don't present it as complete.
        None if p.stream && !saw_done && got_text => Outcome {
            stop: StopReason::Error,
            usage,
            error: Some(ProviderError::new(
                ProviderErrorKind::Network,
                "The connection closed before the answer finished. What arrived is kept; retry for a full answer.",
            )),
        },
        None if got_text => Outcome { stop: StopReason::End, usage, error: None },
        None => failed(ProviderError::new(
            ProviderErrorKind::Unsupported,
            "The provider ended the response without any text. Check the base URL and protocol.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::super::http::HttpResponse;
    use super::*;

    struct Canned {
        status: u16,
        body: String,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl Http for Canned {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
            self.seen.lock().unwrap().push(request.clone());
            Ok(HttpResponse {
                status: self.status,
                retry_after: None,
                body: self.body.clone(),
            })
        }
    }

    fn canned(status: u16, body: &str) -> Canned {
        Canned {
            status,
            body: body.into(),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn turns() -> Vec<Turn> {
        vec![
            Turn {
                role: Role::User,
                text: "Hi".into(),
            },
            Turn {
                role: Role::Assistant,
                text: "Hello!".into(),
            },
            Turn {
                role: Role::User,
                text: "What is 2+2?".into(),
            },
        ]
    }

    fn collect(
        http: &dyn Http,
        protocol: Protocol,
        base: &str,
        key: Option<&str>,
        stream: bool,
    ) -> (String, String, Outcome) {
        let headers = BTreeMap::new();
        let t = Target {
            protocol,
            base_url: base,
            headers: &headers,
            key,
        };
        let turns = turns();
        let p = ChatParams {
            model_id: "m-1",
            turns: &turns,
            stream,
            max_output_tokens: None,
            system: None,
            system_supported: true,
        };
        let (mut text, mut reasoning) = (String::new(), String::new());
        let outcome = run(http, &t, &p, &mut |d| {
            match d {
                Delta::Text(s) => text.push_str(&s),
                Delta::Reasoning(s) => reasoning.push_str(&s),
            }
            true
        });
        (text, reasoning, outcome)
    }

    #[test]
    fn normalize_merges_and_drops() {
        let t = normalize(&[
            Turn {
                role: Role::User,
                text: "a".into(),
            },
            Turn {
                role: Role::Assistant,
                text: "  ".into(),
            },
            Turn {
                role: Role::User,
                text: "b".into(),
            },
        ]);
        assert_eq!(
            t,
            vec![Turn {
                role: Role::User,
                text: "a\n\nb".into()
            }]
        );
    }

    #[test]
    fn anthropic_stream() {
        let body = r#"event: message_start
data: {"type":"message_start","message":{"usage":{"input_tokens":12,"output_tokens":1,"cache_read_input_tokens":3}}}

event: ping
data: {"type":"ping"}

data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"It is "}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"4."}}
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}
data: {"type":"message_stop"}"#;
        let http = canned(200, body);
        let (text, reasoning, outcome) = collect(
            &http,
            Protocol::Anthropic,
            "https://api.anthropic.com/v1",
            Some("k-123456"),
            true,
        );
        assert_eq!(text, "It is 4.");
        assert_eq!(reasoning, "hmm");
        assert_eq!(outcome.stop, StopReason::End);
        assert_eq!(
            outcome.usage,
            Some(TokenUsage {
                input_tokens: 12,
                output_tokens: 7,
                cache_read_tokens: Some(3),
                cache_write_tokens: None
            })
        );
        let req = &http.seen.lock().unwrap()[0];
        assert_eq!(req.url, "https://api.anthropic.com/v1/messages");
        let body: Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["max_tokens"], 8192);
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][1]["role"], "assistant");
        assert!(req
            .headers
            .iter()
            .any(|(k, v)| k == "x-api-key" && v == "k-123456"));
    }

    #[test]
    fn anthropic_stream_error_is_redacted() {
        let body = r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"Par"}}
data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded for key k-secret-998877"}}"#;
        let (text, _, outcome) = collect(
            &canned(200, body),
            Protocol::Anthropic,
            "https://api.anthropic.com",
            Some("k-secret-998877"),
            true,
        );
        assert_eq!(text, "Par");
        assert_eq!(outcome.stop, StopReason::Error);
        let err = outcome.error.unwrap();
        assert_eq!(err.kind, ProviderErrorKind::Server);
        assert!(!err.message.contains("998877"), "{}", err.message);
    }

    #[test]
    fn openai_stream_with_reasoning_and_usage() {
        let body = r#"data: {"choices":[{"delta":{"role":"assistant","content":""}}]}
data: {"choices":[{"delta":{"reasoning_content":"think"}}]}
data: {"choices":[{"delta":{"content":"Four"}}]}
data: {"choices":[{"delta":{},"finish_reason":"length"}]}
data: {"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":2}}
data: [DONE]"#;
        let http = canned(200, body);
        let (text, reasoning, outcome) = collect(
            &http,
            Protocol::OpenaiCompatible,
            "http://localhost:1234/v1",
            None,
            true,
        );
        assert_eq!((text.as_str(), reasoning.as_str()), ("Four", "think"));
        assert_eq!(outcome.stop, StopReason::MaxTokens);
        assert_eq!(outcome.usage.unwrap().output_tokens, 2);
        let req = &http.seen.lock().unwrap()[0];
        assert_eq!(req.url, "http://localhost:1234/v1/chat/completions");
        assert!(!req.headers.iter().any(|(k, _)| k == "authorization"));
        assert!(req.body.as_deref().unwrap().contains("include_usage"));
    }

    #[test]
    fn openai_without_streaming() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"Hi there"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2}}"#;
        let http = canned(200, body);
        let (text, _, outcome) = collect(
            &http,
            Protocol::OpenaiCompatible,
            "https://api.openai.com/v1",
            Some("sk-x123"),
            false,
        );
        assert_eq!(text, "Hi there");
        assert_eq!(outcome.stop, StopReason::End);
        assert!(!http.seen.lock().unwrap()[0]
            .body
            .as_deref()
            .unwrap()
            .contains("stream_options"));
    }

    #[test]
    fn gemini_stream_and_refusal() {
        let body = r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"plan","thought":true},{"text":"Answer"}]}}]}
data: {"candidates":[{"content":{"parts":[{"text":"."}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":3,"thoughtsTokenCount":2}}"#;
        let http = canned(200, body);
        let (text, reasoning, outcome) = collect(
            &http,
            Protocol::Gemini,
            "https://generativelanguage.googleapis.com/v1beta",
            Some("g-key-1"),
            true,
        );
        assert_eq!((text.as_str(), reasoning.as_str()), ("Answer.", "plan"));
        assert_eq!(outcome.usage.unwrap().output_tokens, 5);
        let req = &http.seen.lock().unwrap()[0];
        assert_eq!(req.url, "https://generativelanguage.googleapis.com/v1beta/models/m-1:streamGenerateContent?alt=sse");
        assert!(!req.url.contains("g-key-1"));
        assert!(req.body.as_deref().unwrap().contains(r#""role":"model""#));

        let blocked = r#"data: {"promptFeedback":{"blockReason":"SAFETY"}}"#;
        let (_, _, outcome) = collect(
            &canned(200, blocked),
            Protocol::Gemini,
            "https://g.example",
            Some("k-1234"),
            true,
        );
        assert_eq!(outcome.stop, StopReason::Refusal);
    }

    #[test]
    fn ollama_ndjson() {
        let body = r#"{"message":{"role":"assistant","content":"","thinking":"ok"},"done":false}
{"message":{"role":"assistant","content":"Yes"},"done":false}
{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":4,"eval_count":1}"#;
        let http = canned(200, body);
        let (text, reasoning, outcome) = collect(
            &http,
            Protocol::Ollama,
            "http://localhost:11434",
            None,
            true,
        );
        assert_eq!((text.as_str(), reasoning.as_str()), ("Yes", "ok"));
        assert_eq!(outcome.stop, StopReason::End);
        assert_eq!(
            http.seen.lock().unwrap()[0].url,
            "http://localhost:11434/api/chat"
        );
    }

    #[test]
    fn http_errors_and_empty_answers() {
        let (_, _, outcome) = collect(
            &canned(401, r#"{"error":{"message":"bad key sk-abc12345"}}"#),
            Protocol::OpenaiCompatible,
            "https://api.openai.com/v1",
            Some("sk-abc12345"),
            true,
        );
        let err = outcome.error.unwrap();
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(!err.message.contains("sk-abc12345"));

        let (_, _, outcome) = collect(
            &canned(200, "<html>"),
            Protocol::OpenaiCompatible,
            "http://localhost:8080/v1",
            None,
            true,
        );
        assert_eq!(outcome.error.unwrap().kind, ProviderErrorKind::Unsupported);
        let (_, _, outcome) = collect(
            &canned(200, ""),
            Protocol::OpenaiCompatible,
            "http://localhost:8080/v1",
            None,
            true,
        );
        assert_eq!(outcome.stop, StopReason::Error);
    }

    #[test]
    fn cancel_stops_reading() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\ndata: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}";
        let http = canned(200, body);
        let headers = BTreeMap::new();
        let t = Target {
            protocol: Protocol::OpenaiCompatible,
            base_url: "http://localhost:1/v1",
            headers: &headers,
            key: None,
        };
        let turns = turns();
        let p = ChatParams {
            model_id: "m",
            turns: &turns,
            stream: true,
            max_output_tokens: None,
            system: None,
            system_supported: true,
        };
        let mut seen = 0;
        let outcome = run(&http, &t, &p, &mut |_| {
            seen += 1;
            false
        });
        assert_eq!(seen, 1);
        assert_eq!(outcome.stop, StopReason::Cancelled);
    }

    #[test]
    fn system_instructions_use_each_protocols_channel() {
        let headers = BTreeMap::new();
        let turns = turns();
        let body = |protocol, base: &str, supported| {
            let t = Target {
                protocol,
                base_url: base,
                headers: &headers,
                key: Some("test-key-1"),
            };
            let p = ChatParams {
                model_id: "m",
                turns: &turns,
                stream: true,
                max_output_tokens: None,
                system: Some("Be brief."),
                system_supported: supported,
            };
            serde_json::from_str::<Value>(request(&t, &p).unwrap().body.as_deref().unwrap())
                .unwrap()
        };
        let a = body(Protocol::Anthropic, "http://localhost:1", true);
        assert_eq!(a["system"], "Be brief.");
        assert!(a["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["role"] != "system"));
        let o = body(Protocol::OpenaiCompatible, "http://localhost:1/v1", true);
        assert_eq!(
            o["messages"][0],
            json!({ "role": "system", "content": "Be brief." })
        );
        let g = body(Protocol::Gemini, "http://localhost:1", true);
        assert_eq!(g["systemInstruction"]["parts"][0]["text"], "Be brief.");
        let l = body(Protocol::Ollama, "http://localhost:1", true);
        assert_eq!(l["messages"][0]["role"], "system");
        // Without system prompt support the instructions lead the first message.
        let n = body(Protocol::OpenaiCompatible, "http://localhost:1/v1", false);
        assert_eq!(n["messages"][0]["role"], "user");
        assert!(n["messages"][0]["content"]
            .as_str()
            .unwrap()
            .starts_with("<instructions>\nBe brief.\n</instructions>"));
    }

    #[test]
    fn a_stream_without_an_end_is_reported_as_cut_off() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"part\"}}]}";
        let (text, _, outcome) = collect(
            &canned(200, body),
            Protocol::OpenaiCompatible,
            "http://localhost:1/v1",
            None,
            true,
        );
        assert_eq!(text, "part");
        assert_eq!(outcome.stop, StopReason::Error);
        assert_eq!(outcome.error.unwrap().kind, ProviderErrorKind::Network);
        // [DONE] without a finish reason is a normal end.
        let done = format!("{body}\ndata: [DONE]");
        let (_, _, outcome) = collect(
            &canned(200, &done),
            Protocol::OpenaiCompatible,
            "http://localhost:1/v1",
            None,
            true,
        );
        assert_eq!(outcome.stop, StopReason::End);
    }

    #[test]
    fn keys_never_go_over_plain_http_to_remote_hosts() {
        let http = canned(200, "");
        let (_, _, outcome) = collect(
            &http,
            Protocol::OpenaiCompatible,
            "http://example.com/v1",
            Some("sk-1234567"),
            true,
        );
        assert_eq!(
            outcome.error.unwrap().kind,
            ProviderErrorKind::InvalidRequest
        );
        assert!(http.seen.lock().unwrap().is_empty());
    }
}
