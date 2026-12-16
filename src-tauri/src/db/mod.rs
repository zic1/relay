//! SQLite application database. Holds no secrets (see docs/ARCHITECTURE.md §4).

use std::path::Path;

use rusqlite::Connection;

use crate::AppError;

/// Ordered migrations; `PRAGMA user_version` records how many have run.
const MIGRATIONS: &[&str] = &[
    // 1: approved workspaces
    "CREATE TABLE workspaces (
        id             TEXT PRIMARY KEY,
        name           TEXT NOT NULL,
        root_path      TEXT NOT NULL UNIQUE,
        last_opened_at TEXT NOT NULL
    );",
    // 2: key/value settings and the command audit log.
    // Command lines and output are stored redacted; environment variables are never stored.
    // workspace_id has no foreign key so history survives "remove from list".
    "CREATE TABLE settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE command_runs (
        id               TEXT PRIMARY KEY,
        workspace_id     TEXT NOT NULL,
        workspace_name   TEXT NOT NULL,
        origin           TEXT NOT NULL,
        command          TEXT NOT NULL,
        program          TEXT NOT NULL,
        args_json        TEXT NOT NULL,
        cwd              TEXT NOT NULL,
        risk             TEXT NOT NULL,
        summary          TEXT NOT NULL,
        reasons_json     TEXT NOT NULL,
        decision         TEXT NOT NULL,
        status           TEXT NOT NULL,
        exit_code        INTEGER,
        error            TEXT,
        timeout_secs     INTEGER NOT NULL,
        requested_at     TEXT NOT NULL,
        decided_at       TEXT,
        started_at       TEXT,
        finished_at      TEXT,
        output_json      TEXT,
        output_truncated INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX command_runs_by_workspace ON command_runs (workspace_id, requested_at DESC);
    CREATE INDEX command_runs_by_time ON command_runs (requested_at DESC);",
    // 3: commands typed by the user are no longer recorded (they run like a terminal);
    // only agent commands are audited. Remove user rows written by earlier builds.
    "DELETE FROM command_runs WHERE origin = 'user';",
    // 4: model providers and their models. API keys live in the OS credential store;
    // `has_key` only records that one was saved there. Default models are in `settings`.
    "CREATE TABLE providers (
        id           TEXT PRIMARY KEY,
        name         TEXT NOT NULL,
        preset       TEXT NOT NULL,
        protocol     TEXT NOT NULL,
        base_url     TEXT NOT NULL,
        has_key      INTEGER NOT NULL DEFAULT 0,
        headers_json TEXT NOT NULL DEFAULT '{}',
        enabled      INTEGER NOT NULL DEFAULT 1,
        created_at   TEXT NOT NULL
    );
    CREATE TABLE models (
        provider_id       TEXT NOT NULL REFERENCES providers (id) ON DELETE CASCADE,
        model_id          TEXT NOT NULL,
        display_name      TEXT NOT NULL,
        discovered_json   TEXT,
        discovered_source TEXT,
        user_json         TEXT,
        pricing_json      TEXT,
        manual            INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (provider_id, model_id)
    );",
    // 5: conversations. workspace_id has no foreign key, like command_runs, so history isn't
    // silently deleted when a workspace is removed from the list. Attachments keep the exact
    // text that was sent to the provider.
    "CREATE TABLE conversations (
        id           TEXT PRIMARY KEY,
        workspace_id TEXT NOT NULL,
        title        TEXT NOT NULL,
        provider_id  TEXT,
        model_id     TEXT,
        created_at   TEXT NOT NULL,
        updated_at   TEXT NOT NULL
    );
    CREATE INDEX conversations_by_workspace ON conversations (workspace_id, updated_at);
    CREATE TABLE messages (
        id              TEXT PRIMARY KEY,
        conversation_id TEXT NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
        seq             INTEGER NOT NULL,
        role            TEXT NOT NULL,
        content         TEXT NOT NULL DEFAULT '',
        reasoning       TEXT NOT NULL DEFAULT '',
        status          TEXT NOT NULL,
        provider_id     TEXT,
        model_id        TEXT,
        usage_json      TEXT,
        stop_reason     TEXT,
        error_json      TEXT,
        created_at      TEXT NOT NULL,
        UNIQUE (conversation_id, seq)
    );
    CREATE TABLE message_attachments (
        message_id TEXT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
        position   INTEGER NOT NULL,
        path       TEXT NOT NULL,
        sha256     TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        text       TEXT NOT NULL,
        PRIMARY KEY (message_id, position)
    );",
    // 6: agent mode. Commands remember which agent session asked for them. Agent sessions are
    // OpenCode sessions (same id); their transcript lives in the engine's own store, Relay keeps
    // the index and an append-only log of what the agent did and what the user decided.
    "ALTER TABLE command_runs ADD COLUMN session_id TEXT;
    CREATE INDEX command_runs_by_session ON command_runs (session_id, requested_at);
    CREATE TABLE agent_sessions (
        id           TEXT PRIMARY KEY,
        workspace_id TEXT NOT NULL,
        title        TEXT NOT NULL,
        provider_id  TEXT NOT NULL,
        model_id     TEXT NOT NULL,
        created_at   TEXT NOT NULL,
        updated_at   TEXT NOT NULL
    );
    CREATE INDEX agent_sessions_by_workspace ON agent_sessions (workspace_id, updated_at);
    CREATE TABLE agent_actions (
        id           TEXT PRIMARY KEY,
        session_id   TEXT NOT NULL,
        workspace_id TEXT NOT NULL,
        kind         TEXT NOT NULL,
        detail       TEXT NOT NULL,
        at           TEXT NOT NULL
    );
    CREATE INDEX agent_actions_by_session ON agent_actions (session_id, at);",
    // 7: chat instructions per conversation (sent as the system prompt, never shown as a
    // message), and how many earlier messages an answer's request left out to fit the
    // model's context window.
    "ALTER TABLE conversations ADD COLUMN instructions TEXT NOT NULL DEFAULT '';
    ALTER TABLE messages ADD COLUMN context_omitted INTEGER;",
    // 8: agent change sets for review. A turn is one prompt; each edit the user approved is
    // kept with its diff and the turn it belongs to (NULL: before turns were recorded).
    "CREATE TABLE agent_turns (
        id           TEXT PRIMARY KEY,
        session_id   TEXT NOT NULL,
        workspace_id TEXT NOT NULL,
        prompt       TEXT NOT NULL,
        at           TEXT NOT NULL
    );
    CREATE INDEX agent_turns_by_session ON agent_turns (session_id, at);
    CREATE TABLE agent_changes (
        id           TEXT PRIMARY KEY,
        turn_id      TEXT,
        session_id   TEXT NOT NULL,
        workspace_id TEXT NOT NULL,
        path         TEXT NOT NULL,
        status       TEXT NOT NULL,
        patch        TEXT NOT NULL,
        additions    INTEGER NOT NULL,
        deletions    INTEGER NOT NULL,
        at           TEXT NOT NULL
    );
    CREATE INDEX agent_changes_by_workspace ON agent_changes (workspace_id, at);",
    // 9: token usage, one row per chat answer or agent step. Kept apart from messages so it
    // survives deleting a conversation; earlier chat answers are copied in.
    "CREATE TABLE usage_events (
        id                 INTEGER PRIMARY KEY,
        at                 TEXT NOT NULL,
        source             TEXT NOT NULL,
        provider_id        TEXT NOT NULL,
        model_id           TEXT NOT NULL,
        input_tokens       INTEGER NOT NULL,
        output_tokens      INTEGER NOT NULL,
        reasoning_tokens   INTEGER NOT NULL,
        cache_read_tokens  INTEGER NOT NULL,
        cache_write_tokens INTEGER NOT NULL,
        cost_usd           REAL
    );
    CREATE INDEX usage_events_by_time ON usage_events (at);
    INSERT INTO usage_events (at, source, provider_id, model_id, input_tokens, output_tokens,
                              reasoning_tokens, cache_read_tokens, cache_write_tokens)
    SELECT created_at, 'chat', provider_id, model_id,
           COALESCE(json_extract(usage_json, '$.inputTokens'), 0),
           COALESCE(json_extract(usage_json, '$.outputTokens'), 0),
           0,
           COALESCE(json_extract(usage_json, '$.cacheReadTokens'), 0),
           COALESCE(json_extract(usage_json, '$.cacheWriteTokens'), 0)
    FROM messages
    WHERE usage_json IS NOT NULL AND json_valid(usage_json)
      AND provider_id IS NOT NULL AND model_id IS NOT NULL;",
];

pub fn open(path: &Path) -> Result<Connection, AppError> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&mut conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> Result<Connection, AppError> {
    let mut conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&mut conn)?;
    Ok(conn)
}

fn migrate(conn: &mut Connection) -> Result<(), AppError> {
    let current: usize =
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    if current > MIGRATIONS.len() {
        return Err(AppError::Database(format!(
            "database schema version {current} is newer than this build of Relay supports"
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
