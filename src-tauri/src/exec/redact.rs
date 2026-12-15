//! Removes secrets from command lines and output before they are shown or stored.
//!
//! Heuristic by design; it catches the common shapes:
//! - well-known token prefixes (`sk-…`, `ghp_…`, `github_pat_…`, `AKIA…`, `xoxb-…`, `AIza…`, `glpat-…`)
//! - `Bearer <token>` / `Basic <token>`
//! - credentials in URLs (`https://user:pass@host`)
//! - assignments whose name looks secret (`OPENAI_API_KEY=…`, `"password": "…"`)
//! - secret-looking flags in argv (`--token X`, `--password=X`, `-pX` for mysql-style tools)
//!
//! The real argv is never persisted; only redacted copies reach SQLite or the UI.

pub const MASK: &str = "[REDACTED]";

const TOKEN_PREFIXES: &[(&str, usize)] = &[
    // (prefix, minimum length of the rest)
    ("sk-ant-", 16),
    ("sk-proj-", 16),
    ("sk-or-", 16),
    ("sk-", 20),
    ("github_pat_", 20),
    ("ghp_", 20),
    ("gho_", 20),
    ("ghu_", 20),
    ("ghs_", 20),
    ("ghr_", 20),
    ("glpat-", 16),
    ("xoxb-", 10),
    ("xoxp-", 10),
    ("xoxa-", 10),
    ("xoxs-", 10),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("hf_", 30),
    ("npm_", 30),
    ("pypi-", 30),
];

const SECRET_WORDS: &[&str] = &[
    "KEY",
    "APIKEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "PASS",
    "PWD",
    "AUTH",
    "AUTHORIZATION",
    "CREDENTIAL",
    "CREDENTIALS",
    "PRIVATE",
    "COOKIE",
    "SESSION",
    "SIGNATURE",
];

const SECRET_FLAGS: &[&str] = &[
    "--token",
    "--password",
    "--passwd",
    "--pass",
    "--secret",
    "--api-key",
    "--apikey",
    "--auth",
    "--auth-token",
    "--access-token",
    "--client-secret",
    "--private-key",
    "--key",
    "--otp",
    "--npm-token",
    "--registry-token",
];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// True if an identifier like `OPENAI_API_KEY` or `clientSecret` names a secret.
pub fn is_secret_name(name: &str) -> bool {
    // Split on `_`, `-`, `.` and camelCase boundaries.
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c == '_' || c == '-' || c == '.' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        current.push(c.to_ascii_uppercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words.iter().any(|w| SECRET_WORDS.contains(&w.as_str()))
        || words
            .last()
            .is_some_and(|w| w.ends_with("KEY") || w.ends_with("TOKEN") || w.ends_with("SECRET"))
}

/// Redacts secrets in free text (command output, a command line).
pub fn redact_text(input: &str) -> String {
    let s = redact_url_credentials(input);
    let s = redact_auth_schemes(&s);
    let s = redact_assignments(&s);
    redact_token_prefixes(&s)
}

/// Redacts an argv list: secret flags hide their value, then each arg goes through `redact_text`.
pub fn redact_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut hide_next = false;
    for arg in args {
        if hide_next {
            out.push(MASK.to_string());
            hide_next = false;
            continue;
        }
        let lower = arg.to_ascii_lowercase();
        if let Some((flag, _)) = lower.split_once('=') {
            if flag.starts_with('-')
                && (SECRET_FLAGS.contains(&flag) || is_secret_name(flag.trim_start_matches('-')))
            {
                let keep = &arg[..flag.len() + 1];
                out.push(format!("{keep}{MASK}"));
                continue;
            }
        }
        if SECRET_FLAGS.contains(&lower.as_str())
            || (lower.starts_with("--") && is_secret_name(&lower[2..]) && !lower.contains('='))
        {
            out.push(arg.clone());
            hide_next = true;
            continue;
        }
        // mysql/psql style: -pSECRET (but not "-p" alone, which commonly means port/path)
        if arg.starts_with("-p")
            && !arg.starts_with("--")
            && arg.len() > 2
            && !arg[2..].starts_with('=')
            && !arg[2..].chars().all(|c| c.is_ascii_digit())
        {
            out.push(format!("-p{MASK}"));
            continue;
        }
        out.push(redact_text(arg));
    }
    out
}

fn redact_token_prefixes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let at_boundary = i == 0 || !is_token_char(input[..i].chars().next_back().unwrap_or(' '));
        let mut matched = false;
        if at_boundary {
            for (prefix, min_rest) in TOKEN_PREFIXES {
                if input[i..].starts_with(prefix) {
                    let rest_start = i + prefix.len();
                    let rest_len = input[rest_start..]
                        .chars()
                        .take_while(|c| is_token_char(*c))
                        .count();
                    if rest_len >= *min_rest {
                        out.push_str(prefix);
                        out.push_str(MASK);
                        i = rest_start + rest_len; // token chars are ASCII
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_url_credentials(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("://") {
        let (head, tail) = rest.split_at(pos + 3);
        out.push_str(head);
        let authority_end = tail
            .find(|c: char| {
                c == '/' || c == '?' || c == '#' || c.is_whitespace() || c == '"' || c == '\''
            })
            .unwrap_or(tail.len());
        let authority = &tail[..authority_end];
        match authority.rfind('@') {
            Some(at) => {
                let userinfo = &authority[..at];
                match userinfo.split_once(':') {
                    Some((user, _)) => out.push_str(&format!("{user}:{MASK}")),
                    // A lone token as username (https://TOKEN@github.com) is also a secret.
                    None if userinfo.len() >= 20 => out.push_str(MASK),
                    None => out.push_str(userinfo),
                }
                out.push_str(&authority[at..]);
            }
            None => out.push_str(authority),
        }
        rest = &tail[authority_end..];
    }
    out.push_str(rest);
    out
}

fn redact_auth_schemes(input: &str) -> String {
    let mut out = input.to_string();
    for scheme in ["Bearer ", "bearer ", "Basic ", "Token ", "token "] {
        let mut search_from = 0;
        while let Some(rel) = out[search_from..].find(scheme) {
            let start = search_from + rel + scheme.len();
            let len = out[start..]
                .chars()
                .take_while(|c| is_token_char(*c) || matches!(c, '.' | '=' | '+' | '/'))
                .count();
            if len >= 8 {
                out.replace_range(start..start + len, MASK);
                search_from = start + MASK.len();
            } else {
                search_from = start;
            }
        }
    }
    out
}

/// `NAME=value`, `NAME: value`, `"name": "value"` where NAME looks secret.
fn redact_assignments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut idx = 0;
    let mut copied_to = 0;
    while idx < chars.len() {
        let (pos, c) = chars[idx];
        if c == '=' || c == ':' {
            // Name: identifier chars immediately before (allowing one closing quote).
            let mut name_end = pos;
            if name_end > 0 && matches!(input.as_bytes()[name_end - 1], b'"' | b'\'') {
                name_end -= 1;
            }
            let name_start = input[..name_end]
                .char_indices()
                .rev()
                .take_while(|(_, ch)| {
                    ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-' || *ch == '.'
                })
                .last()
                .map(|(i, _)| i)
                .unwrap_or(name_end);
            let name = &input[name_start..name_end];
            if !name.is_empty()
                && is_secret_name(name)
                && !(c == ':' && input[pos..].starts_with("://"))
            {
                // Value: skip spaces and an opening quote, then take until whitespace/quote/separator.
                let mut v = pos + c.len_utf8();
                while input[v..].starts_with(' ') {
                    v += 1;
                }
                let quote = input[v..]
                    .chars()
                    .next()
                    .filter(|q| *q == '"' || *q == '\'');
                if let Some(q) = quote {
                    v += 1;
                    let end = input[v..].find(q).map(|e| v + e).unwrap_or(input.len());
                    if end > v {
                        out.push_str(&input[copied_to..v]);
                        out.push_str(MASK);
                        copied_to = end;
                    }
                } else {
                    // "Bearer abc" after a secret name: hide the scheme and its token together.
                    let scheme_len = ["Bearer ", "bearer ", "Basic ", "Token ", "token "]
                        .iter()
                        .find(|s| input[v..].starts_with(**s))
                        .map(|s| s.len())
                        .unwrap_or(0);
                    let len: usize = scheme_len
                        + input[v + scheme_len..]
                            .chars()
                            .take_while(|ch| {
                                !ch.is_whitespace()
                                    && !matches!(ch, ',' | ';' | '&' | '"' | '\'' | '}' | ')')
                            })
                            .map(char::len_utf8)
                            .sum::<usize>();
                    if len > 0 {
                        out.push_str(&input[copied_to..v]);
                        out.push_str(MASK);
                        copied_to = v + len;
                    }
                }
                // Continue scanning after what we consumed.
                while idx < chars.len() && chars[idx].0 < copied_to {
                    idx += 1;
                }
                continue;
            }
        }
        idx += 1;
    }
    out.push_str(&input[copied_to..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_prefixes() {
        let t =
            "key sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAA and ghp_0123456789abcdefghijABCDEFGHIJ end";
        let r = redact_text(t);
        assert!(!r.contains("AAAAAAAAAAAAAAAA"), "{r}");
        assert!(!r.contains("0123456789abcdef"), "{r}");
        assert!(
            r.starts_with("key sk-ant-[REDACTED] and ghp_[REDACTED] end"),
            "{r}"
        );
        assert_eq!(redact_text("AKIAIOSFODNN7EXAMPLE"), "AKIA[REDACTED]");
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        for t in [
            "risk-free sk-short",
            "compiling serde v1.0.0",
            "keyboard layout",
            "src/main.rs:12:5 warning",
            "https://github.com/zic1/relay",
            "PATH=C:\\bin",
            "Finished `dev` profile",
        ] {
            assert_eq!(redact_text(t), t);
        }
    }

    #[test]
    fn env_style_assignments() {
        assert_eq!(
            redact_text("OPENAI_API_KEY=abc123"),
            "OPENAI_API_KEY=[REDACTED]"
        );
        assert_eq!(
            redact_text("DB_PASSWORD: hunter2 next"),
            "DB_PASSWORD: [REDACTED] next"
        );
        assert_eq!(
            redact_text(r#"{"clientSecret": "s3cr3t", "id": 1}"#),
            r#"{"clientSecret": "[REDACTED]", "id": 1}"#
        );
        assert_eq!(
            redact_text("export GITHUB_TOKEN='x y z'"),
            "export GITHUB_TOKEN='[REDACTED]'"
        );
        assert_eq!(redact_text("A=1 SECRET=2 B=3"), "A=1 SECRET=[REDACTED] B=3");
    }

    #[test]
    fn url_credentials_and_bearer() {
        assert_eq!(
            redact_text("git clone https://bob:pa55@host/repo"),
            "git clone https://bob:[REDACTED]@host/repo"
        );
        assert_eq!(
            redact_text("https://ghp_abcdefghijklmnopqrstuvwxyz0123@github.com/a/b"),
            "https://[REDACTED]@github.com/a/b"
        );
        assert_eq!(
            redact_text("Authorization: Bearer abc.def.ghi123"),
            "Authorization: [REDACTED]"
        );
        assert_eq!(
            redact_text("curl -H \"x: Bearer abcdefgh12345\""),
            "curl -H \"x: Bearer [REDACTED]\""
        );
    }

    #[test]
    fn argv_flags() {
        let args: Vec<String> = [
            "login",
            "--token",
            "abc",
            "--password=pw",
            "-psecret",
            "-p",
            "8080",
            "--verbose",
            "--api-key",
            "k",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            redact_args(&args),
            [
                "login",
                "--token",
                MASK,
                "--password=[REDACTED]",
                "-p[REDACTED]",
                "-p",
                "8080",
                "--verbose",
                "--api-key",
                MASK
            ]
        );
    }

    #[test]
    fn secret_names() {
        for n in [
            "OPENAI_API_KEY",
            "apiKey",
            "clientSecret",
            "DB_PASSWORD",
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "password",
        ] {
            assert!(is_secret_name(n), "{n}");
        }
        for n in [
            "PATH",
            "HOME",
            "keyboard",
            "MONKEY_BUSINESS_X",
            "TOKENIZER_MODE",
            "id",
            "name",
        ] {
            assert!(!is_secret_name(n), "{n}");
        }
    }

    #[test]
    fn multibyte_text_is_safe() {
        let t = "résumé — 日本語 TOKEN=ü✓ done";
        assert_eq!(redact_text(t), "résumé — 日本語 TOKEN=[REDACTED] done");
    }
}
