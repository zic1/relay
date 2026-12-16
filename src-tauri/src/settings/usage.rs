//! Token usage per provider and model, recorded when a chat answer or an agent step ends.
//! Costs are estimates: the price Relay knows for the model (from the provider's listing) at
//! the time, else the agent engine's own figure, else computed later from today's price.

use chrono::{Duration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::providers::store as provider_store;
use crate::providers::types::{ModelRef, Pricing};
use crate::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Chat,
    Agent,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::Chat => "chat",
            Source::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    fn is_empty(&self) -> bool {
        self.input + self.output + self.reasoning + self.cache_read + self.cache_write == 0
    }
}

fn price(p: &Pricing, input: u64, output: u64) -> f64 {
    (input as f64 * p.input_per_m_tok + output as f64 * p.output_per_m_tok) / 1_000_000.0
}

fn pricing_of(conn: &Connection, provider_id: &str, model_id: &str) -> Option<Pricing> {
    provider_store::get_model(conn, provider_id, model_id)
        .ok()
        .and_then(|m| m.pricing)
}

/// Records one answer or step. Nothing is recorded when there were no tokens.
pub fn record(
    conn: &Connection,
    source: Source,
    model: &ModelRef,
    tokens: Tokens,
    engine_cost_usd: Option<f64>,
    at: &str,
) -> Result<(), AppError> {
    if tokens.is_empty() {
        return Ok(());
    }
    let cost = pricing_of(conn, &model.provider_id, &model.model_id)
        .map(|p| price(&p, tokens.input, tokens.output + tokens.reasoning))
        .or(engine_cost_usd.filter(|c| c.is_finite() && *c > 0.0));
    conn.execute(
        "INSERT INTO usage_events (at, source, provider_id, model_id, input_tokens, output_tokens,
             reasoning_tokens, cache_read_tokens, cache_write_tokens, cost_usd)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            at,
            source.as_str(),
            model.provider_id,
            model.model_id,
            tokens.input as i64,
            tokens.output as i64,
            tokens.reasoning as i64,
            tokens.cache_read as i64,
            tokens.cache_write as i64,
            cost
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Period {
    Day,
    Week,
    Month,
    All,
}

impl Period {
    fn since(self) -> Option<String> {
        let days = match self {
            Period::Day => 1,
            Period::Week => 7,
            Period::Month => 30,
            Period::All => return None,
        };
        Some((Utc::now() - Duration::days(days)).to_rfc3339())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRow {
    pub provider_id: String,
    /// `None` when the provider was removed since.
    pub provider_name: Option<String>,
    pub model_id: String,
    pub model_name: Option<String>,
    pub source: Source,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// Sum of the costs that are known.
    pub cost_usd: Option<f64>,
    /// Some requests have no price, so `cost_usd` (if any) is a lower bound.
    pub cost_incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub rows: Vec<UsageRow>,
    /// When the oldest recorded usage is from.
    pub recorded_since: Option<String>,
}

/// Usage in `period`, per provider, model and source, most tokens first.
pub fn summary(conn: &Connection, period: Period) -> Result<UsageSummary, AppError> {
    let since = period.since().unwrap_or_default();
    let mut stmt = conn.prepare(
        "SELECT u.provider_id, p.name, u.model_id, m.display_name, u.source, COUNT(*),
                SUM(u.input_tokens), SUM(u.output_tokens), SUM(u.reasoning_tokens),
                SUM(u.cache_read_tokens), SUM(u.cache_write_tokens),
                SUM(u.cost_usd),
                SUM(CASE WHEN u.cost_usd IS NULL THEN u.input_tokens ELSE 0 END),
                SUM(CASE WHEN u.cost_usd IS NULL THEN u.output_tokens + u.reasoning_tokens ELSE 0 END),
                SUM(CASE WHEN u.cost_usd IS NULL THEN 1 ELSE 0 END)
         FROM usage_events u
         LEFT JOIN providers p ON p.id = u.provider_id
         LEFT JOIN models m ON m.provider_id = u.provider_id AND m.model_id = u.model_id
         WHERE u.at >= ?1
         GROUP BY u.provider_id, u.model_id, u.source
         ORDER BY SUM(u.input_tokens + u.output_tokens + u.reasoning_tokens) DESC",
    )?;
    let raw = stmt
        .query_map([&since], |r| {
            let n = |i: usize| r.get::<_, i64>(i).map(|v| v.max(0) as u64);
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                [n(5)?, n(6)?, n(7)?, n(8)?, n(9)?, n(10)?],
                r.get::<_, Option<f64>>(11)?,
                [n(12)?, n(13)?, n(14)?],
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let rows = raw
        .into_iter()
        .map(
            |(provider_id, provider_name, model_id, model_name, source, sums, known, unpriced)| {
                let [requests, input, output, reasoning, cache_read, cache_write] = sums;
                let [u_in, u_out, u_count] = unpriced;
                // Requests recorded without a price: use today's price when Relay knows one.
                let (extra, incomplete) = if u_count == 0 {
                    (None, false)
                } else {
                    match pricing_of(conn, &provider_id, &model_id) {
                        Some(p) => (Some(price(&p, u_in, u_out)), false),
                        None => (None, true),
                    }
                };
                let cost = match (known, extra) {
                    (None, None) => None,
                    (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
                };
                UsageRow {
                    provider_id,
                    provider_name,
                    model_id,
                    model_name,
                    source: if source == "agent" {
                        Source::Agent
                    } else {
                        Source::Chat
                    },
                    requests,
                    input_tokens: input,
                    output_tokens: output,
                    reasoning_tokens: reasoning,
                    cache_read_tokens: cache_read,
                    cache_write_tokens: cache_write,
                    cost_usd: cost,
                    cost_incomplete: incomplete,
                }
            },
        )
        .collect();
    let recorded_since = conn.query_row("SELECT MIN(at) FROM usage_events", [], |r| r.get(0))?;
    Ok(UsageSummary {
        rows,
        recorded_since,
    })
}

pub fn clear(conn: &Connection) -> Result<u64, AppError> {
    Ok(conn.execute("DELETE FROM usage_events", [])? as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(p: &str, m: &str) -> ModelRef {
        ModelRef {
            provider_id: p.into(),
            model_id: m.into(),
        }
    }

    fn tokens(input: u64, output: u64) -> Tokens {
        Tokens {
            input,
            output,
            ..Default::default()
        }
    }

    #[test]
    fn groups_by_model_and_source_and_filters_by_period() {
        let conn = crate::db::open_in_memory().unwrap();
        let now = Utc::now().to_rfc3339();
        let old = (Utc::now() - Duration::days(40)).to_rfc3339();
        record(
            &conn,
            Source::Chat,
            &model("p", "a"),
            tokens(100, 10),
            None,
            &now,
        )
        .unwrap();
        record(
            &conn,
            Source::Chat,
            &model("p", "a"),
            tokens(50, 5),
            None,
            &now,
        )
        .unwrap();
        record(
            &conn,
            Source::Agent,
            &model("p", "a"),
            Tokens {
                reasoning: 7,
                ..tokens(1000, 20)
            },
            Some(0.5),
            &now,
        )
        .unwrap();
        record(
            &conn,
            Source::Chat,
            &model("p", "b"),
            tokens(1, 1),
            None,
            &old,
        )
        .unwrap();
        record(
            &conn,
            Source::Chat,
            &model("p", "b"),
            Tokens::default(),
            None,
            &now,
        )
        .unwrap();

        let month = summary(&conn, Period::Month).unwrap();
        assert_eq!(month.rows.len(), 2, "{:?}", month.rows);
        let agent = &month.rows[0];
        assert_eq!(
            (agent.source, agent.requests, agent.reasoning_tokens),
            (Source::Agent, 1, 7)
        );
        assert_eq!(
            agent.cost_usd,
            Some(0.5),
            "the engine's figure when Relay has no price"
        );
        let chat = &month.rows[1];
        assert_eq!(
            (chat.requests, chat.input_tokens, chat.output_tokens),
            (2, 150, 15)
        );
        assert_eq!((chat.cost_usd, chat.cost_incomplete), (None, true));

        let all = summary(&conn, Period::All).unwrap();
        assert_eq!(all.rows.len(), 3);
        assert_eq!(all.recorded_since, Some(old));
        assert_eq!(clear(&conn).unwrap(), 4);
        assert!(summary(&conn, Period::All).unwrap().rows.is_empty());
    }

    #[test]
    fn known_prices_give_costs_including_for_older_unpriced_rows() {
        let conn = crate::db::open_in_memory().unwrap();
        let now = Utc::now().to_rfc3339();
        record(
            &conn,
            Source::Chat,
            &model("p", "m"),
            tokens(1_000_000, 0),
            None,
            &now,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO providers (id, name, preset, protocol, base_url, created_at)
             VALUES ('p', 'OR', 'openrouter', 'openai', 'https://example.invalid', ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO models (provider_id, model_id, display_name, discovered_json, discovered_source, pricing_json, manual)
             VALUES ('p', 'm', 'Model M', NULL, NULL, '{\"inputPerMTok\":2.0,\"outputPerMTok\":8.0}', 0)",
            [],
        )
        .unwrap();
        record(
            &conn,
            Source::Chat,
            &model("p", "m"),
            tokens(0, 500_000),
            None,
            &now,
        )
        .unwrap();
        let row = &summary(&conn, Period::Day).unwrap().rows[0];
        assert_eq!(row.provider_name.as_deref(), Some("OR"));
        assert_eq!(row.model_name.as_deref(), Some("Model M"));
        // 1M input at $2 (priced now) + 0.5M output at $8 (priced when recorded).
        assert!((row.cost_usd.unwrap() - 6.0).abs() < 1e-9, "{row:?}");
        assert!(!row.cost_incomplete);
    }
}
