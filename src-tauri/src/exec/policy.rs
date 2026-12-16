//! The user's command permission policy, stored in the `settings` table.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::classify::Risk;
use super::parse::{parse, ParsedCommand};
use crate::AppError;

const KEY: &str = "exec.policy";
pub const MIN_TIMEOUT_SECS: u64 = 1;
pub const MAX_TIMEOUT_SECS: u64 = 60 * 60;
pub const MAX_RULES: usize = 100;
const MAX_PATTERN_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReadOnlyMode {
    /// Read-only commands still wait for approval (default).
    Ask,
    /// Read-only commands start immediately; everything else still asks.
    Auto,
}

/// What a rule does to an agent command it matches. Rules can only make the policy stricter:
/// there is deliberately no "allow" action (ADR-0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleAction {
    /// Always wait for approval, even when read-only commands run automatically.
    Ask,
    /// Agents may not run it at all.
    Block,
}

/// Matches a command whose program is `pattern`'s program and whose arguments start with
/// `pattern`'s arguments: `git push` matches `git push origin main`, not `git pull`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRule {
    pub pattern: String,
    pub action: RuleAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecPolicy {
    pub read_only: ReadOnlyMode,
    pub default_timeout_secs: u64,
    #[serde(default)]
    pub rules: Vec<CommandRule>,
}

impl Default for ExecPolicy {
    fn default() -> Self {
        Self {
            read_only: ReadOnlyMode::Ask,
            default_timeout_secs: 120,
            rules: Vec::new(),
        }
    }
}

/// What happens to a request before any user input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    RunNow,
    Ask,
    Deny,
}

/// The single place that maps a classification (and the user's matching rule, if any) to a
/// gate for an agent command. Only `Read` can ever skip approval, and a rule can only add
/// approval or block.
pub fn gate(risk: Risk, policy: &ExecPolicy, rule: Option<RuleAction>) -> Gate {
    match (risk, rule) {
        (Risk::Blocked, _) | (_, Some(RuleAction::Block)) => Gate::Deny,
        (_, Some(RuleAction::Ask)) => Gate::Ask,
        (Risk::Read, None) if policy.read_only == ReadOnlyMode::Auto => Gate::RunNow,
        _ => Gate::Ask,
    }
}

/// The program as rules compare it: file name only, lower case, without a Windows launcher
/// extension, so `C:\\Git\\cmd\\git.EXE` and `git` are the same program.
fn program_key(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com", ".ps1"] {
        if let Some(stem) = name.strip_suffix(ext) {
            if !stem.is_empty() {
                return stem.to_string();
            }
        }
    }
    name
}

fn rule_matches(rule: &CommandRule, cmd: &ParsedCommand) -> bool {
    let Ok(pattern) = parse(&rule.pattern) else {
        return false;
    };
    program_key(&pattern.program) == program_key(&cmd.program)
        && cmd.args.len() >= pattern.args.len()
        && pattern.args.iter().zip(&cmd.args).all(|(p, a)| p == a)
}

/// The rule that applies to `cmd`: a matching block rule wins over a matching ask rule.
pub fn matching_rule<'a>(policy: &'a ExecPolicy, cmd: &ParsedCommand) -> Option<&'a CommandRule> {
    let mut matching = policy.rules.iter().filter(|r| rule_matches(r, cmd));
    let first = matching.next()?;
    if first.action == RuleAction::Block {
        return Some(first);
    }
    matching
        .find(|r| r.action == RuleAction::Block)
        .or(Some(first))
}

/// Trims patterns, drops duplicates and refuses ones Relay couldn't run anyway.
fn validate_rules(rules: &[CommandRule]) -> Result<Vec<CommandRule>, AppError> {
    if rules.len() > MAX_RULES {
        return Err(AppError::InvalidInput(format!(
            "At most {MAX_RULES} rules."
        )));
    }
    let mut out: Vec<CommandRule> = Vec::new();
    for r in rules {
        let pattern = r.pattern.trim().to_string();
        if pattern.is_empty() {
            return Err(AppError::InvalidInput("A rule needs a command.".into()));
        }
        if pattern.chars().count() > MAX_PATTERN_CHARS {
            return Err(AppError::InvalidInput("That rule is too long.".into()));
        }
        let parsed = parse(&pattern).map_err(|e| match e {
            AppError::InvalidCommand(m) => AppError::InvalidInput(format!("{pattern}: {m}")),
            other => other,
        })?;
        let pattern = parsed.display();
        if let Some(existing) = out.iter_mut().find(|o| o.pattern == pattern) {
            // The stricter action wins.
            if r.action == RuleAction::Block {
                existing.action = RuleAction::Block;
            }
            continue;
        }
        out.push(CommandRule {
            pattern,
            action: r.action,
        });
    }
    Ok(out)
}

pub fn clamp_timeout(secs: u64) -> u64 {
    secs.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS)
}

pub fn load(conn: &Connection) -> Result<ExecPolicy, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save(conn: &Connection, policy: &ExecPolicy) -> Result<ExecPolicy, AppError> {
    let policy = ExecPolicy {
        read_only: policy.read_only,
        default_timeout_secs: clamp_timeout(policy.default_timeout_secs),
        rules: validate_rules(&policy.rules)?,
    };
    let json = serde_json::to_string(&policy).map_err(|e| AppError::Internal(e.to_string()))?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, json],
    )?;
    Ok(policy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_read_can_skip_approval() {
        let auto = ExecPolicy {
            read_only: ReadOnlyMode::Auto,
            ..Default::default()
        };
        let ask = ExecPolicy::default();
        assert_eq!(gate(Risk::Read, &auto, None), Gate::RunNow);
        assert_eq!(gate(Risk::Read, &ask, None), Gate::Ask);
        for risk in [Risk::Write, Risk::Network, Risk::Destructive] {
            assert_eq!(gate(risk, &auto, None), Gate::Ask, "{risk:?}");
            assert_eq!(gate(risk, &ask, None), Gate::Ask, "{risk:?}");
        }
        assert_eq!(gate(Risk::Blocked, &auto, None), Gate::Deny);
    }

    #[test]
    fn rules_only_make_things_stricter() {
        let auto = ExecPolicy {
            read_only: ReadOnlyMode::Auto,
            ..Default::default()
        };
        for risk in [Risk::Read, Risk::Write, Risk::Network, Risk::Destructive] {
            assert_eq!(
                gate(risk, &auto, Some(RuleAction::Ask)),
                Gate::Ask,
                "{risk:?}"
            );
            assert_eq!(
                gate(risk, &auto, Some(RuleAction::Block)),
                Gate::Deny,
                "{risk:?}"
            );
        }
        assert_eq!(
            gate(Risk::Blocked, &auto, Some(RuleAction::Ask)),
            Gate::Deny
        );
    }

    fn rule(pattern: &str, action: RuleAction) -> CommandRule {
        CommandRule {
            pattern: pattern.into(),
            action,
        }
    }

    #[test]
    fn rules_match_program_and_argument_prefix() {
        let policy = ExecPolicy {
            rules: vec![
                rule("git", RuleAction::Ask),
                rule("git push", RuleAction::Block),
                rule("cat .env", RuleAction::Block),
            ],
            ..Default::default()
        };
        let m = |line: &str| matching_rule(&policy, &parse(line).unwrap()).map(|r| r.action);
        assert_eq!(m("git push origin main"), Some(RuleAction::Block));
        assert_eq!(m(r"C:\Git\cmd\GIT.EXE push"), Some(RuleAction::Block));
        assert_eq!(m("git pull"), Some(RuleAction::Ask));
        assert_eq!(m("git"), Some(RuleAction::Ask));
        assert_eq!(m("gitk"), None);
        assert_eq!(m("cat .env"), Some(RuleAction::Block));
        assert_eq!(m("cat .env.example"), None, "arguments match whole");
        assert_eq!(m("npm test"), None);
    }

    #[test]
    fn rules_are_validated_on_save() {
        let conn = crate::db::open_in_memory().unwrap();
        let saved = save(
            &conn,
            &ExecPolicy {
                rules: vec![
                    rule("  git   push ", RuleAction::Ask),
                    rule("git push", RuleAction::Block),
                ],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(saved.rules, vec![rule("git push", RuleAction::Block)]);
        for bad in ["", "   ", "a | b", "x && y"] {
            let p = ExecPolicy {
                rules: vec![rule(bad, RuleAction::Ask)],
                ..Default::default()
            };
            assert!(save(&conn, &p).is_err(), "{bad:?}");
        }
        // A policy saved before rules existed still loads.
        conn.execute(
            "UPDATE settings SET value = '{\"readOnly\":\"auto\",\"defaultTimeoutSecs\":60}' WHERE key = 'exec.policy'",
            [],
        )
        .unwrap();
        assert_eq!(load(&conn).unwrap().rules, vec![]);
    }

    #[test]
    fn persists_and_clamps() {
        let conn = crate::db::open_in_memory().unwrap();
        assert_eq!(load(&conn).unwrap(), ExecPolicy::default());
        let saved = save(
            &conn,
            &ExecPolicy {
                read_only: ReadOnlyMode::Auto,
                default_timeout_secs: 999_999,
                rules: vec![],
            },
        )
        .unwrap();
        assert_eq!(saved.default_timeout_secs, MAX_TIMEOUT_SECS);
        assert_eq!(load(&conn).unwrap(), saved);
    }
}
