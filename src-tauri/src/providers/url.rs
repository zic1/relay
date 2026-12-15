//! Base URL validation and endpoint building.

use std::net::IpAddr;

use ureq::http::Uri;

use crate::AppError;

/// Checks a user-entered base URL and returns it without a trailing slash.
/// Credentials, queries and fragments are refused: keys go in the credential store, not URLs.
pub fn normalize_base_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let invalid = |why: &str| AppError::InvalidInput(format!("base URL {why}"));
    if trimmed.is_empty() {
        return Err(invalid("is empty"));
    }
    if trimmed.contains('#') || trimmed.contains('?') {
        return Err(invalid("can't contain a query or fragment"));
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid("can't contain spaces"));
    }
    let uri: Uri = trimmed.parse().map_err(|_| invalid("isn't a valid URL"))?;
    match uri.scheme_str() {
        Some("http") | Some("https") => {}
        _ => return Err(invalid("must start with http:// or https://")),
    }
    let authority = uri.authority().ok_or_else(|| invalid("has no host"))?;
    if authority.as_str().contains('@') {
        return Err(invalid(
            "can't contain a user name or password; save the key separately",
        ));
    }
    if authority.host().is_empty() {
        return Err(invalid("has no host"));
    }
    Ok(trimmed.to_string())
}

/// True for `localhost`, `*.localhost` and loopback IP addresses.
pub fn is_loopback(base_url: &str) -> bool {
    let Ok(uri) = base_url.parse::<Uri>() else {
        return false;
    };
    let Some(host) = uri.host() else { return false };
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// An API key is only sent over TLS, or over plain HTTP to this machine (Ollama, local proxies).
pub fn may_send_key(base_url: &str) -> bool {
    base_url.starts_with("https://") || (base_url.starts_with("http://") && is_loopback(base_url))
}

pub fn join(base_url: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

/// Percent-encodes a query parameter value (page tokens, model ids).
pub fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_good_urls() {
        assert_eq!(
            normalize_base_url(" https://api.openai.com/v1/ ").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url("http://[::1]:8080/v1").unwrap(),
            "http://[::1]:8080/v1"
        );
    }

    #[test]
    fn refuses_bad_urls() {
        for bad in [
            "",
            "api.openai.com",
            "ftp://example.com",
            "file:///etc/passwd",
            "https://user:pass@example.com",
            "https://example.com/v1?key=abc",
            "https://example.com/#x",
            "https://exa mple.com",
        ] {
            assert!(normalize_base_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keys_only_over_tls_or_loopback() {
        assert!(may_send_key("https://api.anthropic.com"));
        assert!(may_send_key("http://localhost:11434"));
        assert!(may_send_key("http://127.0.0.1:8000/v1"));
        assert!(may_send_key("http://[::1]:8000"));
        assert!(may_send_key("http://ollama.localhost"));
        assert!(!may_send_key("http://192.168.1.20:11434"));
        assert!(!may_send_key("http://example.com/v1"));
        assert!(!may_send_key("http://localhost.example.com"));
    }

    #[test]
    fn joins_and_encodes() {
        assert_eq!(join("https://a.b/v1/", "/models"), "https://a.b/v1/models");
        assert_eq!(encode_query("a b/c+d"), "a%20b%2Fc%2Bd");
    }
}
