//! SQLite persistence for conversations, messages and attachment snapshots.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::types::{
    AttachmentInfo, AttachmentInput, Conversation, Message, MessageRole, MessageStatus,
};
use crate::providers::chat::{Role, StopReason, TokenUsage, Turn};
use crate::providers::types::{ModelRef, ProviderError};
use crate::AppError;

pub const MAX_TITLE_CHARS: usize = 80;

fn model_ref(provider: Option<String>, model: Option<String>) -> Option<ModelRef> {
    Some(ModelRef {
        provider_id: provider?,
        model_id: model?,
    })
}

fn conversation_from_row(row: &Row) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: row.get("id")?,
        workspace_id: row.get("workspace_id")?,
        title: row.get("title")?,
        model: model_ref(row.get("provider_id")?, row.get("model_id")?),
        instructions: row.get("instructions")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub fn clean_title(title: &str) -> Result<String, AppError> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(AppError::InvalidInput("The title can't be empty.".into()));
    }
    Ok(title.chars().take(MAX_TITLE_CHARS).collect())
}

/// A title from the first message: its first line, or the first attached file's name.
pub fn derive_title(text: &str, attachments: &[AttachmentInput]) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let source = if line.is_empty() {
        attachments
            .first()
            .map(|a| a.path.rsplit('/').next().unwrap_or(&a.path))
            .unwrap_or("New conversation")
    } else {
        line
    };
    let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if source.chars().count() > 60 {
        format!(
            "{}…",
            source.chars().take(60).collect::<String>().trim_end()
        )
    } else {
        source
    }
}

pub fn create_conversation(
    conn: &Connection,
    id: &str,
    workspace_id: &str,
    model: Option<&ModelRef>,
    now: &str,
) -> Result<Conversation, AppError> {
    conn.execute(
        "INSERT INTO conversations (id, workspace_id, title, provider_id, model_id, created_at, updated_at)
         VALUES (?1, ?2, '', ?3, ?4, ?5, ?5)",
        params![id, workspace_id, model.map(|m| &m.provider_id), model.map(|m| &m.model_id), now],
    )?;
    get_conversation(conn, id)
}

pub fn list_conversations(
    conn: &Connection,
    workspace_id: &str,
) -> Result<Vec<Conversation>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT * FROM conversations WHERE workspace_id = ?1 ORDER BY updated_at DESC, id",
    )?;
    let rows = stmt.query_map([workspace_id], conversation_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_conversation(conn: &Connection, id: &str) -> Result<Conversation, AppError> {
    conn.query_row(
        "SELECT * FROM conversations WHERE id = ?1",
        [id],
        conversation_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("conversation {id}")))
}

pub fn rename_conversation(
    conn: &Connection,
    id: &str,
    title: &str,
) -> Result<Conversation, AppError> {
    let title = clean_title(title)?;
    let n = conn.execute(
        "UPDATE conversations SET title = ?2 WHERE id = ?1",
        params![id, title],
    )?;
    if n == 0 {
        return Err(AppError::NotFound(format!("conversation {id}")));
    }
    get_conversation(conn, id)
}

pub fn set_conversation_model(
    conn: &Connection,
    id: &str,
    model: &ModelRef,
) -> Result<Conversation, AppError> {
    let n = conn.execute(
        "UPDATE conversations SET provider_id = ?2, model_id = ?3 WHERE id = ?1",
        params![id, model.provider_id, model.model_id],
    )?;
    if n == 0 {
        return Err(AppError::NotFound(format!("conversation {id}")));
    }
    get_conversation(conn, id)
}

/// Records activity; gives an untitled conversation a title.
pub fn touch_conversation(
    conn: &Connection,
    id: &str,
    now: &str,
    title_if_empty: Option<&str>,
) -> Result<(), AppError> {
    conn.execute(
        "UPDATE conversations SET updated_at = ?2,
            title = CASE WHEN title = '' AND ?3 IS NOT NULL THEN ?3 ELSE title END
         WHERE id = ?1",
        params![id, now, title_if_empty],
    )?;
    Ok(())
}

pub fn delete_conversation(conn: &Connection, id: &str) -> Result<(), AppError> {
    let n = conn.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(AppError::NotFound(format!("conversation {id}")));
    }
    Ok(())
}

pub fn next_seq(conn: &Connection, conversation_id: &str) -> Result<i64, AppError> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(seq), -1) + 1 FROM messages WHERE conversation_id = ?1",
        [conversation_id],
        |r| r.get(0),
    )?)
}

pub struct NewMessage<'a> {
    pub id: &'a str,
    pub conversation_id: &'a str,
    pub seq: i64,
    pub role: MessageRole,
    pub content: &'a str,
    pub status: MessageStatus,
    pub model: Option<&'a ModelRef>,
    pub attachments: &'a [AttachmentInput],
    pub now: &'a str,
}

pub fn insert_message(conn: &mut Connection, m: &NewMessage) -> Result<Message, AppError> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO messages (id, conversation_id, seq, role, content, status, provider_id, model_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            m.id,
            m.conversation_id,
            m.seq,
            m.role.as_str(),
            m.content,
            m.status.as_str(),
            m.model.map(|r| &r.provider_id),
            m.model.map(|r| &r.model_id),
            m.now
        ],
    )?;
    for (i, a) in m.attachments.iter().enumerate() {
        tx.execute(
            "INSERT INTO message_attachments (message_id, position, path, sha256, size_bytes, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                m.id,
                i as i64,
                a.path,
                a.sha256,
                a.size_bytes as i64,
                a.text
            ],
        )?;
    }
    tx.commit()?;
    get_message(conn, m.id)
}

fn json_col<T: serde::de::DeserializeOwned>(value: Option<String>) -> Option<T> {
    value.and_then(|s| serde_json::from_str(&s).ok())
}

fn message_from_row(row: &Row) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get("id")?,
        conversation_id: row.get("conversation_id")?,
        seq: row.get("seq")?,
        role: MessageRole::parse(&row.get::<_, String>("role")?),
        content: row.get("content")?,
        reasoning: row.get("reasoning")?,
        status: MessageStatus::parse(&row.get::<_, String>("status")?),
        model: model_ref(row.get("provider_id")?, row.get("model_id")?),
        usage: json_col(row.get("usage_json")?),
        stop_reason: row
            .get::<_, Option<String>>("stop_reason")?
            .as_deref()
            .and_then(StopReason::parse),
        error: json_col(row.get("error_json")?),
        attachments: Vec::new(),
        context_omitted: row
            .get::<_, Option<i64>>("context_omitted")?
            .map(|n| n as u32),
        created_at: row.get("created_at")?,
        delta_seq: None,
    })
}

fn attachment_infos(conn: &Connection, message_id: &str) -> Result<Vec<AttachmentInfo>, AppError> {
    let mut stmt =
        conn.prepare("SELECT path, size_bytes, sha256 FROM message_attachments WHERE message_id = ?1 ORDER BY position")?;
    let rows = stmt.query_map([message_id], |r| {
        Ok(AttachmentInfo {
            path: r.get(0)?,
            size_bytes: r.get::<_, i64>(1)? as u64,
            sha256: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_message(conn: &Connection, id: &str) -> Result<Message, AppError> {
    let mut message = conn
        .query_row(
            "SELECT * FROM messages WHERE id = ?1",
            [id],
            message_from_row,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("message {id}")))?;
    message.attachments = attachment_infos(conn, id)?;
    Ok(message)
}

pub fn list_messages(conn: &Connection, conversation_id: &str) -> Result<Vec<Message>, AppError> {
    let mut stmt =
        conn.prepare("SELECT * FROM messages WHERE conversation_id = ?1 ORDER BY seq")?;
    let mut messages: Vec<Message> = stmt
        .query_map([conversation_id], message_from_row)?
        .collect::<Result<_, _>>()?;
    for m in &mut messages {
        m.attachments = attachment_infos(conn, &m.id)?;
    }
    Ok(messages)
}

pub fn last_message(conn: &Connection, conversation_id: &str) -> Result<Option<Message>, AppError> {
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY seq DESC LIMIT 1",
            [conversation_id],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| get_message(conn, &id)).transpose()
}

/// How a user message is sent: each attached file in a `<file>` block, then the text.
pub fn user_turn_text(text: &str, files: &[(String, String)]) -> String {
    let mut out = String::new();
    for (path, body) in files {
        out.push_str(&format!("<file path=\"{path}\">\n{body}\n</file>\n\n"));
    }
    out.push_str(text);
    out.trim_end().to_string()
}

/// The conversation as the provider sees it, up to (not including) message `before_seq`.
/// Answers that failed or never produced text are left out.
pub fn history(
    conn: &Connection,
    conversation_id: &str,
    before_seq: i64,
) -> Result<Vec<Turn>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, role, content, status FROM messages WHERE conversation_id = ?1 AND seq < ?2 ORDER BY seq",
    )?;
    let rows: Vec<(String, String, String, String)> = stmt
        .query_map(params![conversation_id, before_seq], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut files = conn.prepare(
        "SELECT path, text FROM message_attachments WHERE message_id = ?1 ORDER BY position",
    )?;
    let mut turns = Vec::new();
    for (id, role, content, status) in rows {
        match MessageRole::parse(&role) {
            MessageRole::User => {
                let attached: Vec<(String, String)> = files
                    .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                turns.push(Turn {
                    role: Role::User,
                    text: user_turn_text(&content, &attached),
                });
            }
            MessageRole::Assistant => {
                let usable = matches!(
                    MessageStatus::parse(&status),
                    MessageStatus::Complete | MessageStatus::Cancelled
                );
                if usable && !content.trim().is_empty() {
                    turns.push(Turn {
                        role: Role::Assistant,
                        text: content,
                    });
                }
            }
        }
    }
    Ok(turns)
}

pub struct Finished<'a> {
    pub content: &'a str,
    pub reasoning: &'a str,
    pub status: MessageStatus,
    pub usage: Option<&'a TokenUsage>,
    pub stop_reason: Option<StopReason>,
    pub error: Option<&'a ProviderError>,
}

pub fn finish_message(conn: &Connection, id: &str, f: &Finished) -> Result<Message, AppError> {
    conn.execute(
        "UPDATE messages SET content = ?2, reasoning = ?3, status = ?4, usage_json = ?5, stop_reason = ?6, error_json = ?7
         WHERE id = ?1",
        params![
            id,
            f.content,
            f.reasoning,
            f.status.as_str(),
            f.usage.and_then(|u| serde_json::to_string(u).ok()),
            f.stop_reason.map(StopReason::as_str),
            f.error.and_then(|e| serde_json::to_string(e).ok()),
        ],
    )?;
    get_message(conn, id)
}

pub fn set_context_omitted(conn: &Connection, id: &str, omitted: usize) -> Result<(), AppError> {
    conn.execute(
        "UPDATE messages SET context_omitted = ?2 WHERE id = ?1",
        params![id, omitted as i64],
    )?;
    Ok(())
}

/// Saves an answer's text so far, so a crash or forced quit keeps it.
pub fn save_progress(
    conn: &Connection,
    id: &str,
    content: &str,
    reasoning: &str,
) -> Result<(), AppError> {
    conn.execute(
        "UPDATE messages SET content = ?2, reasoning = ?3 WHERE id = ?1 AND status = 'streaming'",
        params![id, content, reasoning],
    )?;
    Ok(())
}

pub fn set_instructions(
    conn: &Connection,
    id: &str,
    instructions: &str,
    now: &str,
) -> Result<Conversation, AppError> {
    let n = conn.execute(
        "UPDATE conversations SET instructions = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, instructions, now],
    )?;
    if n == 0 {
        return Err(AppError::NotFound(format!("conversation {id}")));
    }
    get_conversation(conn, id)
}

/// Replaces a user message's text (its attachments stay) and removes every message after it,
/// in one transaction. Returns how many later messages were removed.
pub fn rewrite_from(
    conn: &mut Connection,
    message: &Message,
    text: &str,
) -> Result<usize, AppError> {
    let tx = conn.transaction()?;
    let removed = tx.execute(
        "DELETE FROM messages WHERE conversation_id = ?1 AND seq > ?2",
        params![message.conversation_id, message.seq],
    )?;
    tx.execute(
        "UPDATE messages SET content = ?2 WHERE id = ?1",
        params![message.id, text],
    )?;
    tx.commit()?;
    Ok(removed)
}

pub fn delete_message(conn: &Connection, id: &str) -> Result<(), AppError> {
    conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(())
}

/// Answers that were streaming when Relay last closed can never finish.
pub fn mark_interrupted(conn: &Connection) -> Result<usize, AppError> {
    let error = ProviderError::new(
        crate::providers::types::ProviderErrorKind::Network,
        "Relay closed before this answer finished. What had arrived is kept.",
    );
    Ok(conn.execute(
        "UPDATE messages SET status = 'error', stop_reason = 'error', error_json = ?1 WHERE status = 'streaming'",
        [serde_json::to_string(&error).unwrap_or_default()],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn att(path: &str, text: &str) -> AttachmentInput {
        AttachmentInput {
            path: path.into(),
            text: text.into(),
            size_bytes: text.len() as u64,
            sha256: "x".into(),
        }
    }

    fn add(
        conn: &mut Connection,
        conv: &str,
        role: MessageRole,
        content: &str,
        status: MessageStatus,
        files: &[AttachmentInput],
    ) -> Message {
        let id = uuid::Uuid::new_v4().to_string();
        let seq = next_seq(conn, conv).unwrap();
        insert_message(
            conn,
            &NewMessage {
                id: &id,
                conversation_id: conv,
                seq,
                role,
                content,
                status,
                model: None,
                attachments: files,
                now: "t",
            },
        )
        .unwrap()
    }

    #[test]
    fn titles() {
        assert_eq!(
            derive_title("\n  Fix the   parser\nplease", &[]),
            "Fix the parser"
        );
        assert_eq!(derive_title("", &[att("src/lib/main.rs", "")]), "main.rs");
        assert_eq!(derive_title("", &[]), "New conversation");
        assert!(derive_title(&"word ".repeat(40), &[]).ends_with('…'));
        assert!(clean_title("   ").is_err());
    }

    #[test]
    fn conversations_and_messages_round_trip() {
        let mut conn = open_in_memory().unwrap();
        let model = ModelRef {
            provider_id: "p".into(),
            model_id: "m".into(),
        };
        create_conversation(&conn, "c1", "w1", Some(&model), "2026-01-01").unwrap();
        create_conversation(&conn, "c2", "w1", None, "2026-01-02").unwrap();
        create_conversation(&conn, "c3", "w2", None, "2026-01-03").unwrap();
        let list = list_conversations(&conn, "w1").unwrap();
        assert_eq!(
            list.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["c2", "c1"]
        );
        assert_eq!(list[1].model, Some(model));

        let user = add(
            &mut conn,
            "c1",
            MessageRole::User,
            "look",
            MessageStatus::Complete,
            &[att("a.rs", "fn a() {}")],
        );
        assert_eq!(user.seq, 0);
        assert_eq!(user.attachments[0].path, "a.rs");
        let answer = add(
            &mut conn,
            "c1",
            MessageRole::Assistant,
            "",
            MessageStatus::Streaming,
            &[],
        );
        let usage = TokenUsage {
            input_tokens: 3,
            output_tokens: 4,
            ..Default::default()
        };
        let done = finish_message(
            &conn,
            &answer.id,
            &Finished {
                content: "ok",
                reasoning: "r",
                status: MessageStatus::Complete,
                usage: Some(&usage),
                stop_reason: Some(StopReason::End),
                error: None,
            },
        )
        .unwrap();
        assert_eq!(done.usage, Some(usage));
        assert_eq!(done.stop_reason, Some(StopReason::End));
        assert_eq!(last_message(&conn, "c1").unwrap().unwrap().id, answer.id);

        touch_conversation(&conn, "c1", "2026-02-01", Some("look")).unwrap();
        touch_conversation(&conn, "c1", "2026-02-02", Some("other")).unwrap();
        assert_eq!(get_conversation(&conn, "c1").unwrap().title, "look");

        delete_conversation(&conn, "c1").unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM message_attachments", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
        assert!(get_message(&conn, &answer.id).is_err());
    }

    #[test]
    fn history_includes_files_and_skips_failed_answers() {
        let mut conn = open_in_memory().unwrap();
        create_conversation(&conn, "c", "w", None, "t").unwrap();
        add(
            &mut conn,
            "c",
            MessageRole::User,
            "What does this do?",
            MessageStatus::Complete,
            &[att("src/a.rs", "fn a() {}")],
        );
        add(
            &mut conn,
            "c",
            MessageRole::Assistant,
            "",
            MessageStatus::Error,
            &[],
        );
        add(
            &mut conn,
            "c",
            MessageRole::User,
            "Hello?",
            MessageStatus::Complete,
            &[],
        );
        add(
            &mut conn,
            "c",
            MessageRole::Assistant,
            "Partial",
            MessageStatus::Cancelled,
            &[],
        );
        let last = add(
            &mut conn,
            "c",
            MessageRole::User,
            "Go on",
            MessageStatus::Complete,
            &[],
        );
        let turns = history(&conn, "c", last.seq + 1).unwrap();
        assert_eq!(turns.len(), 4);
        assert_eq!(
            turns[0].text,
            "<file path=\"src/a.rs\">\nfn a() {}\n</file>\n\nWhat does this do?"
        );
        assert_eq!(turns[1].role, Role::User);
        assert_eq!(turns[2].text, "Partial");
        assert_eq!(history(&conn, "c", last.seq).unwrap().len(), 3);
    }

    #[test]
    fn interrupted_answers_become_errors() {
        let mut conn = open_in_memory().unwrap();
        create_conversation(&conn, "c", "w", None, "t").unwrap();
        let m = add(
            &mut conn,
            "c",
            MessageRole::Assistant,
            "",
            MessageStatus::Streaming,
            &[],
        );
        assert_eq!(mark_interrupted(&conn).unwrap(), 1);
        let m = get_message(&conn, &m.id).unwrap();
        assert_eq!(m.status, MessageStatus::Error);
        assert!(m.error.unwrap().message.contains("closed"));
    }
}
