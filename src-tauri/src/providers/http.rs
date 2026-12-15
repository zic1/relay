//! The one place provider HTTP requests are sent. Behind a trait so adapters can be tested
//! with canned responses and no network.

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use super::types::{ProviderError, ProviderErrorKind};
use crate::exec::redact::{redact_text, MASK};

const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
/// A streamed response may be long, but not unbounded.
const MAX_STREAM_BYTES: u64 = 64 * 1024 * 1024;
/// Error bodies of a failed stream are read up to this size.
const MAX_ERROR_BYTES: u64 = 64 * 1024;
/// One line of a stream (an SSE `data:` line or an NDJSON object).
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// JSON body for POST.
    pub body: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: String,
}

/// How a streamed request ended.
#[derive(Debug)]
pub enum StreamEnd {
    /// The body was read to the end.
    Finished,
    /// The line callback asked to stop (cancelled, or the stream said it was done).
    Stopped,
    /// A non-2xx status; the (bounded) body is in the response.
    Status(HttpResponse),
}

pub trait Http: Send + Sync {
    /// Transport failures only; any HTTP status comes back as a response.
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError>;

    /// Sends the request and hands each line of a 2xx body to `on_line` as it arrives,
    /// until it returns `false` or the body ends. The default reads the whole body first,
    /// which is what test doubles want.
    fn stream(
        &self,
        request: &HttpRequest,
        on_line: &mut dyn FnMut(&str) -> bool,
    ) -> Result<StreamEnd, ProviderError> {
        let response = self.send(request)?;
        if !(200..300).contains(&response.status) {
            return Ok(StreamEnd::Status(response));
        }
        for line in response.body.lines() {
            if !on_line(line) {
                return Ok(StreamEnd::Stopped);
            }
        }
        Ok(StreamEnd::Finished)
    }
}

pub struct UreqHttp {
    agent: ureq::Agent,
    /// No overall deadline: a long answer may take minutes. Instead each read must make
    /// progress, and the first byte must arrive, within generous limits.
    streaming: ureq::Agent,
}

impl UreqHttp {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(45)))
            .http_status_as_error(false)
            // Never follow redirects: a redirect could carry the key's headers to another host.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("Relay/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        let streaming = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            // Local servers may load a model before answering; reasoning models may think first.
            .timeout_recv_response(Some(Duration::from_secs(300)))
            .timeout_per_read(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("Relay/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self { agent, streaming }
    }
}

fn call(
    agent: &ureq::Agent,
    request: &HttpRequest,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    let result = match request.method {
        Method::Get => {
            let mut builder = agent.get(&request.url);
            for (name, value) in &request.headers {
                builder = builder.header(name, value);
            }
            builder.call()
        }
        Method::Post => {
            let mut builder = agent
                .post(&request.url)
                .header("content-type", "application/json");
            for (name, value) in &request.headers {
                builder = builder.header(name, value);
            }
            builder.send(request.body.as_deref().unwrap_or("{}"))
        }
    };
    result.map_err(|err| {
        ProviderError::new(
            ProviderErrorKind::Network,
            scrub(&format!("Couldn't reach the provider: {err}"), None),
        )
    })
}

fn read_error() -> impl Fn(std::io::Error) -> ProviderError {
    |err| {
        ProviderError::new(
            ProviderErrorKind::Network,
            scrub(&format!("Couldn't read the response: {err}"), None),
        )
    }
}

impl Http for UreqHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
        let mut response = call(&self.agent, request)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_string());
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_string()
            .map_err(|err| {
                ProviderError::new(
                    ProviderErrorKind::Network,
                    scrub(&format!("Couldn't read the response: {err}"), None),
                )
            })?;
        Ok(HttpResponse {
            status,
            retry_after,
            body,
        })
    }

    fn stream(
        &self,
        request: &HttpRequest,
        on_line: &mut dyn FnMut(&str) -> bool,
    ) -> Result<StreamEnd, ProviderError> {
        let mut response = call(&self.streaming, request)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string());
            let body = response
                .body_mut()
                .with_config()
                .limit(MAX_ERROR_BYTES)
                .read_to_string()
                .unwrap_or_default();
            return Ok(StreamEnd::Status(HttpResponse {
                status,
                retry_after,
                body,
            }));
        }
        let mut reader = BufReader::new(
            response
                .into_body()
                .into_with_config()
                .limit(MAX_STREAM_BYTES)
                .reader(),
        );
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = (&mut reader)
                .take(MAX_LINE_BYTES as u64 + 1)
                .read_until(b'\n', &mut buf)
                .map_err(read_error())?;
            if n == 0 {
                return Ok(StreamEnd::Finished);
            }
            if buf.len() > MAX_LINE_BYTES {
                return Err(ProviderError::new(
                    ProviderErrorKind::Unsupported,
                    "The provider sent a line too long to read.",
                ));
            }
            let line = String::from_utf8_lossy(&buf);
            if !on_line(line.trim_end_matches(['\r', '\n'])) {
                return Ok(StreamEnd::Stopped);
            }
        }
    }
}

/// Removes the key (if given) and anything secret-looking, and bounds the length.
pub fn scrub(text: &str, secret: Option<&str>) -> String {
    let mut s = text.to_string();
    if let Some(secret) = secret.filter(|s| s.len() >= 4) {
        s = s.replace(secret, MASK);
    }
    let s = redact_text(&s);
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > MAX_MESSAGE_CHARS {
        let cut: String = s.chars().take(MAX_MESSAGE_CHARS).collect();
        format!("{cut}…")
    } else {
        s
    }
}

/// Pulls a human message out of the usual error bodies:
/// `{"error":{"message":…}}` (Anthropic, OpenAI, Gemini), `{"error":"…"}` (Ollama), `{"message":…}`.
fn body_message(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let candidates = [
        value.pointer("/error/message"),
        value.get("error").filter(|v| v.is_string()),
        value.get("message"),
        value.get("detail").filter(|v| v.is_string()),
    ];
    for candidate in candidates.into_iter().flatten() {
        if let Some(s) = candidate.as_str() {
            return Some(s.to_string());
        }
    }
    None
}

fn parse_retry_after(value: Option<&str>) -> Option<u64> {
    // Seconds form only; HTTP-date retry-after values are rare from these APIs.
    value?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(|s| (s * 1000.0) as u64)
}

/// Maps a non-2xx response to a provider error with a redacted message.
pub fn status_error(response: &HttpResponse, secret: Option<&str>) -> ProviderError {
    let status = response.status;
    let kind = match status {
        401 | 403 => ProviderErrorKind::Auth,
        404 => ProviderErrorKind::NotFound,
        429 => ProviderErrorKind::RateLimit,
        400 | 405 | 409 | 413 | 415 | 422 => ProviderErrorKind::InvalidRequest,
        300..=399 => ProviderErrorKind::Unsupported,
        500..=599 => ProviderErrorKind::Server,
        _ => ProviderErrorKind::Unknown,
    };
    let fallback = match kind {
        ProviderErrorKind::Auth => "The provider rejected the API key.",
        ProviderErrorKind::NotFound => "The endpoint wasn't found. Check the base URL.",
        ProviderErrorKind::RateLimit => "The provider is rate limiting requests.",
        ProviderErrorKind::Unsupported => {
            "The provider redirected the request. Check the base URL."
        }
        ProviderErrorKind::Server => "The provider had a server error.",
        _ => "The provider returned an error.",
    };
    let message = body_message(&response.body)
        .map(|m| scrub(&m, secret))
        .filter(|m| !m.is_empty());
    let message = match message {
        Some(m) => format!("HTTP {status}: {m}"),
        None => format!("HTTP {status}: {fallback}"),
    };
    ProviderError {
        kind,
        message,
        status: Some(status),
        retry_after_ms: if status == 429 {
            parse_retry_after(response.retry_after.as_deref())
        } else {
            None
        },
    }
}

/// Parses a successful JSON body, or maps the status to an error.
pub fn json_body(
    response: &HttpResponse,
    secret: Option<&str>,
) -> Result<serde_json::Value, ProviderError> {
    if !(200..300).contains(&response.status) {
        return Err(status_error(response, secret));
    }
    serde_json::from_str(&response.body).map_err(|_| {
        ProviderError::new(
            ProviderErrorKind::Unsupported,
            "The provider's response wasn't the JSON Relay expected. Check the base URL and protocol.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(status: u16, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            retry_after: None,
            body: body.to_string(),
        }
    }

    #[test]
    fn maps_statuses() {
        let kind = |s| status_error(&resp(s, ""), None).kind;
        assert_eq!(kind(401), ProviderErrorKind::Auth);
        assert_eq!(kind(403), ProviderErrorKind::Auth);
        assert_eq!(kind(404), ProviderErrorKind::NotFound);
        assert_eq!(kind(429), ProviderErrorKind::RateLimit);
        assert_eq!(kind(400), ProviderErrorKind::InvalidRequest);
        assert_eq!(kind(302), ProviderErrorKind::Unsupported);
        assert_eq!(kind(503), ProviderErrorKind::Server);
        assert_eq!(kind(418), ProviderErrorKind::Unknown);
    }

    #[test]
    fn reads_provider_messages_and_retry_after() {
        let e = status_error(
            &resp(
                401,
                r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
            ),
            None,
        );
        assert_eq!(e.message, "HTTP 401: invalid x-api-key");
        assert_eq!(e.status, Some(401));
        let e = status_error(&resp(404, r#"{"error":"model not found"}"#), None);
        assert_eq!(e.message, "HTTP 404: model not found");
        let mut r = resp(429, "{}");
        r.retry_after = Some("7".into());
        assert_eq!(status_error(&r, None).retry_after_ms, Some(7000));
    }

    #[test]
    fn never_echoes_the_key() {
        let key = "my-provider-key-1234567890";
        let body = format!(r#"{{"error":{{"message":"Incorrect API key provided: {key}"}}}}"#);
        let e = status_error(&resp(401, &body), Some(key));
        assert!(!e.message.contains(key), "{}", e.message);
        assert!(e.message.contains(MASK));
        // Well-known shapes are caught even without the exact key.
        let e = status_error(
            &resp(
                401,
                r#"{"error":{"message":"bad key sk-ant-api03-abcdefghijklmnopqrstuvwxyz"}}"#,
            ),
            None,
        );
        assert!(!e.message.contains("abcdefghijklmnop"), "{}", e.message);
    }

    #[test]
    fn bounds_message_length() {
        let long = format!(r#"{{"error":{{"message":"{}"}}}}"#, "x ".repeat(1000));
        assert!(
            status_error(&resp(500, &long), None)
                .message
                .chars()
                .count()
                < 320
        );
    }

    #[test]
    fn non_json_success_is_unsupported() {
        let e = json_body(&resp(200, "<html>"), None).unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Unsupported);
    }
}
