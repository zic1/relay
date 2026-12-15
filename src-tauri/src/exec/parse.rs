//! Turns a command line into `program + args` without involving a shell.
//!
//! Supported: whitespace separation, 'single quotes' (literal), "double quotes" (with `\"`
//! and `\\` escapes). Backslashes outside quotes are literal so Windows paths work.
//! Rejected: anything a shell would interpret (pipes, redirection, chaining, substitution,
//! inline environment assignments), because Relay never runs a shell and silently passing
//! those characters through as literal arguments would surprise the user.

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl ParsedCommand {
    pub fn argv(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.program.as_str()).chain(self.args.iter().map(String::as_str))
    }

    /// Display form with minimal quoting, for the UI and the audit log.
    pub fn display(&self) -> String {
        self.argv()
            .map(quote_for_display)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn quote_for_display(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
        return arg.to_string();
    }
    format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
}

fn unsupported(what: &str) -> AppError {
    AppError::InvalidCommand(format!(
        "{what} isn't supported: Relay runs programs directly, without a shell. Run one command at a time, or put the steps in a package script and run that."
    ))
}

pub fn parse(line: &str) -> Result<ParsedCommand, AppError> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(ch) => current.push(ch),
                        None => return Err(AppError::InvalidCommand("unclosed ' quote".into())),
                    }
                }
            }
            '"' => {
                in_token = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"') | Some('\\')) => {
                            current.push(chars.next().unwrap_or_default());
                        }
                        Some(ch) => current.push(ch),
                        None => return Err(AppError::InvalidCommand("unclosed \" quote".into())),
                    }
                }
            }
            '|' => return Err(unsupported("Piping (|)")),
            '&' => return Err(unsupported("Chaining or backgrounding (&, &&)")),
            ';' => return Err(unsupported("Chaining commands (;)")),
            '<' | '>' => return Err(unsupported("Redirection (<, >)")),
            '`' => return Err(unsupported("Command substitution (`…`)")),
            '$' if matches!(chars.peek(), Some('(') | Some('{')) => {
                return Err(unsupported("Shell substitution ($(…), ${…})"));
            }
            '$' if chars
                .peek()
                .is_some_and(|n| n.is_ascii_alphabetic() || *n == '_') =>
            {
                return Err(unsupported("Variable expansion ($NAME)"));
            }
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }
    if in_token {
        tokens.push(current);
    }

    let mut iter = tokens.into_iter();
    let program = iter
        .next()
        .ok_or_else(|| AppError::InvalidCommand("enter a command".into()))?;
    if program.contains('=') && !program.starts_with('=') {
        return Err(unsupported(
            "Setting environment variables inline (NAME=value)",
        ));
    }
    if program.is_empty() {
        return Err(AppError::InvalidCommand("the program name is empty".into()));
    }
    Ok(ParsedCommand {
        program,
        args: iter.collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(line: &str) -> Vec<String> {
        let p = parse(line).unwrap();
        p.argv().map(str::to_string).collect()
    }

    #[test]
    fn splits_and_quotes() {
        assert_eq!(argv("git status"), ["git", "status"]);
        assert_eq!(argv("  git   log  --oneline "), ["git", "log", "--oneline"]);
        assert_eq!(
            argv(r#"git commit -m "fix: a \"quoted\" bug""#),
            ["git", "commit", "-m", r#"fix: a "quoted" bug"#]
        );
        assert_eq!(
            argv("echo 'single $HOME | literal'"),
            ["echo", "single $HOME | literal"]
        );
        assert_eq!(argv(r"type src\main.rs"), ["type", r"src\main.rs"]);
        assert_eq!(argv(r#"x "" y"#), ["x", "", "y"]);
        assert_eq!(argv(r#"a"b c"d"#), ["ab cd"]);
    }

    #[test]
    fn rejects_shell_syntax() {
        for bad in [
            "ls | grep x",
            "npm test && rm -rf .",
            "a; b",
            "echo hi > out.txt",
            "cat < in",
            "echo `whoami`",
            "echo $(whoami)",
            "echo ${HOME}",
            "echo $HOME",
            "FOO=bar npm test",
            "server &",
        ] {
            assert!(
                matches!(parse(bad), Err(AppError::InvalidCommand(_))),
                "accepted {bad}"
            );
        }
    }

    #[test]
    fn rejects_empty_and_unclosed() {
        for bad in ["", "   ", "echo 'oops", "echo \"oops"] {
            assert!(parse(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn allows_dollar_that_is_not_expansion() {
        assert_eq!(argv("echo $5 a$"), ["echo", "$5", "a$"]);
    }

    #[test]
    fn display_round_trips_quoting() {
        let p = parse(r#"git commit -m "two words""#).unwrap();
        assert_eq!(p.display(), r#"git commit -m "two words""#);
        assert_eq!(parse(&p.display()).unwrap(), p);
    }
}
