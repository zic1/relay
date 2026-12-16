//! Maps OpenCode's message history and live events onto Relay's transcript and events.
//! Pure functions over JSON, so the mapping is tested against shapes recorded from the
//! real engine (2.5.1).

use serde_json::Value;

use super::types::{AgentEvent, Part, ToolStatus, TranscriptItem, TurnOutcome};

/// Tool output shown in the UI is capped; the engine keeps the full text.
const MAX_OUTPUT_CHARS: usize = 8_000;

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn cap(text: String) -> String {
    if text.chars().count() <= MAX_OUTPUT_CHARS {
        return text;
    }
    let mut out: String = text.chars().take(MAX_OUTPUT_CHARS).collect();
    out.push_str("\n… (output shortened)");
    out
}

/// One line describing a tool call: the command, the file, the URL...
pub fn tool_summary(tool: &str, input: &Value) -> String {
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| input.get(*k).and_then(Value::as_str))
            .map(str::to_string)
    };
    let found = match tool {
        "relay_run_command" | "shell" | "bash" => pick(&["command"]),
        "read" | "edit" | "write" => pick(&["filePath", "path", "file"]),
        "glob" | "grep" => pick(&["pattern", "query"]),
        "webfetch" => pick(&["url"]),
        "websearch" => pick(&["query"]),
        "subagent" | "task" => pick(&["description", "prompt"]),
        _ => None,
    };
    found
        .or_else(|| {
            input
                .as_object()
                .and_then(|o| o.values().find_map(Value::as_str))
                .map(str::to_string)
        })
        .map(|t| {
            t.lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect()
        })
        .unwrap_or_default()
}

/// Text from a list of tool content blocks (`[{type: "text", text}]`).
pub fn content_text(content: Option<&Value>) -> String {
    let text = content
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    cap(text)
}

fn part(v: &Value) -> Option<Part> {
    match s(v, "type") {
        "text" => Some(Part::Text {
            text: s(v, "text").to_string(),
        }),
        "reasoning" => Some(Part::Reasoning {
            text: s(v, "text").to_string(),
        }),
        "tool" => {
            let tool = s(v, "name").to_string();
            let state = v.get("state").cloned().unwrap_or(Value::Null);
            let input = state.get("input").cloned().unwrap_or(Value::Null);
            let status = match s(&state, "status") {
                "completed" => ToolStatus::Completed,
                "error" | "failed" => ToolStatus::Failed,
                _ => ToolStatus::Running,
            };
            let mut output = content_text(state.get("content"));
            if output.is_empty() {
                output = state
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
            }
            Some(Part::Tool {
                call_id: s(v, "id").to_string(),
                summary: tool_summary(&tool, &input),
                tool,
                status,
                output,
            })
        }
        _ => None,
    }
}

/// Converts the engine's message list (newest first, as it pages) to a transcript, oldest first.
pub fn transcript(messages: &[Value]) -> Vec<TranscriptItem> {
    let created = |m: &Value| {
        m.pointer("/time/created")
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    let mut ordered: Vec<&Value> = messages.iter().collect();
    if ordered.first().map(|m| created(m)) > ordered.last().map(|m| created(m)) {
        ordered.reverse();
    }
    // Stable: messages created in the same millisecond keep the engine's order.
    ordered.sort_by_key(|m| created(m));
    ordered
        .into_iter()
        .filter_map(|m| {
            let at = created(m);
            let id = s(m, "id").to_string();
            Some(match s(m, "type") {
                "user" => TranscriptItem::User {
                    id,
                    text: s(m, "text").to_string(),
                    at,
                },
                "assistant" => TranscriptItem::Assistant {
                    id,
                    model_id: m
                        .pointer("/model/id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    parts: m
                        .get("content")
                        .and_then(Value::as_array)
                        .map(|c| c.iter().filter_map(part).collect())
                        .unwrap_or_default(),
                    finish: m.get("finish").and_then(Value::as_str).map(str::to_string),
                    at,
                },
                "idle" => TranscriptItem::Idle {
                    id,
                    outcome: s(m, "outcome").to_string(),
                    at,
                },
                _ => return None,
            })
        })
        .collect()
}

/// Remembers each tool call's name from `session.tool.input.started`, so later events (which
/// only carry the call id) can be described.
#[derive(Default)]
pub struct ToolNames(std::collections::HashMap<String, String>);

impl ToolNames {
    pub fn name(&self, call_id: &str) -> String {
        self.0.get(call_id).cloned().unwrap_or_default()
    }
}

/// The tokens of a `session.step.ended` / `session.step.failed` event, if it has any.
pub fn step_tokens(data: &Value) -> Option<crate::settings::usage::Tokens> {
    let t = data.get("tokens")?;
    let n = |ptr: &str| {
        t.pointer(ptr)
            .and_then(Value::as_f64)
            .map_or(0, |v| v.max(0.0) as u64)
    };
    Some(crate::settings::usage::Tokens {
        input: n("/input"),
        output: n("/output"),
        reasoning: n("/reasoning"),
        cache_read: n("/cache/read"),
        cache_write: n("/cache/write"),
    })
}

/// Maps one engine event to a Relay event. `None` for events Relay doesn't show.
pub fn map_event(kind: &str, data: &Value, tools: &mut ToolNames) -> Option<AgentEvent> {
    let message_id = || s(data, "assistantMessageID").to_string();
    let ordinal = || data.get("ordinal").and_then(Value::as_u64).unwrap_or(0) as u32;
    Some(match kind {
        "session.execution.started" => AgentEvent::TurnStarted,
        "session.text.delta" => AgentEvent::TextDelta {
            message_id: message_id(),
            ordinal: ordinal(),
            text: s(data, "delta").to_string(),
        },
        "session.reasoning.delta" => AgentEvent::ReasoningDelta {
            message_id: message_id(),
            ordinal: ordinal(),
            text: s(data, "delta").to_string(),
        },
        "session.tool.input.started" => {
            tools
                .0
                .insert(s(data, "id").to_string(), s(data, "name").to_string());
            return None;
        }
        "session.tool.called" => {
            let call_id = s(data, "id").to_string();
            let tool = tools.name(&call_id);
            let summary = tool_summary(&tool, data.get("input").unwrap_or(&Value::Null));
            AgentEvent::ToolStarted {
                message_id: message_id(),
                call_id,
                tool,
                summary,
            }
        }
        "session.tool.success" => AgentEvent::ToolFinished {
            message_id: message_id(),
            call_id: s(data, "id").to_string(),
            ok: true,
            output: content_text(data.get("content")),
        },
        "session.tool.failed" => {
            let mut output = content_text(data.get("content"));
            if output.is_empty() {
                output = data
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("The tool failed.")
                    .to_string();
            }
            AgentEvent::ToolFinished {
                message_id: message_id(),
                call_id: s(data, "id").to_string(),
                ok: false,
                output,
            }
        }
        "session.execution.succeeded" => AgentEvent::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        },
        "session.execution.interrupted" => AgentEvent::TurnFinished {
            outcome: TurnOutcome::Cancelled,
            error: None,
        },
        "session.execution.failed" => AgentEvent::TurnFinished {
            outcome: TurnOutcome::Failed,
            error: Some(
                data.pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("The agent stopped with an error.")
                    .to_string(),
            ),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Recorded from OpenCode 2.5.1 (`GET /api/session/{id}/message`), trimmed.
    fn history() -> Vec<Value> {
        vec![
            json!({"id":"msg_3","time":{"created":3},"type":"idle","outcome":"succeeded"}),
            json!({"id":"msg_2","time":{"created":2},"type":"assistant","agent":"build","model":{"id":"fake-agent","providerID":"p"},
                "content":[{"type":"text","text":"Let me do that."},
                    {"type":"tool","id":"call_1","name":"relay_run_command","executed":false,
                     "state":{"status":"completed","input":{"command":"git status --short"},"content":[{"type":"text","text":"M a.rs\n"}]}}],
                "finish":"stop"}),
            json!({"id":"msg_1","time":{"created":1},"text":"RUN: git status","type":"user"}),
        ]
    }

    #[test]
    fn step_tokens_are_read_from_step_events() {
        let t = step_tokens(&json!({"sessionID":"s","cost":0.01,
            "tokens":{"input":120,"output":30,"reasoning":5,"cache":{"read":1000,"write":0}}}))
        .unwrap();
        assert_eq!(
            (t.input, t.output, t.reasoning, t.cache_read),
            (120, 30, 5, 1000)
        );
        assert!(step_tokens(&json!({"sessionID":"s"})).is_none());
    }

    #[test]
    fn history_becomes_an_oldest_first_transcript() {
        let t = transcript(&history());
        assert_eq!(t.len(), 3);
        assert!(matches!(&t[0], TranscriptItem::User { text, .. } if text == "RUN: git status"));
        match &t[1] {
            TranscriptItem::Assistant {
                parts,
                model_id,
                finish,
                ..
            } => {
                assert_eq!(model_id.as_deref(), Some("fake-agent"));
                assert_eq!(finish.as_deref(), Some("stop"));
                assert_eq!(
                    parts[0],
                    Part::Text {
                        text: "Let me do that.".into()
                    }
                );
                assert_eq!(
                    parts[1],
                    Part::Tool {
                        call_id: "call_1".into(),
                        tool: "relay_run_command".into(),
                        summary: "git status --short".into(),
                        status: ToolStatus::Completed,
                        output: "M a.rs\n".into(),
                    }
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&t[2], TranscriptItem::Idle { outcome, .. } if outcome == "succeeded"));
    }

    #[test]
    fn events_map_with_tool_names() {
        let mut names = ToolNames::default();
        assert!(map_event(
            "session.tool.input.started",
            &json!({"id":"c1","name":"edit","assistantMessageID":"m"}),
            &mut names
        )
        .is_none());
        match map_event(
            "session.tool.called",
            &json!({"id":"c1","assistantMessageID":"m","input":{"filePath":"src/a.rs"}}),
            &mut names,
        ) {
            Some(AgentEvent::ToolStarted { tool, summary, .. }) => {
                assert_eq!(tool, "edit");
                assert_eq!(summary, "src/a.rs");
            }
            other => panic!("{other:?}"),
        }
        match map_event(
            "session.tool.failed",
            &json!({"id":"c1","assistantMessageID":"m","error":{"type":"permission.rejected","message":"Rejected in Relay."}}),
            &mut names,
        ) {
            Some(AgentEvent::ToolFinished { ok, output, .. }) => {
                assert!(!ok);
                assert_eq!(output, "Rejected in Relay.");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            map_event("session.text.delta", &json!({"assistantMessageID":"m","ordinal":0,"delta":"Hi"}), &mut names),
            Some(AgentEvent::TextDelta { text, .. }) if text == "Hi"
        ));
        assert!(map_event("session.step.started", &json!({}), &mut names).is_none());
    }

    #[test]
    fn long_output_is_capped() {
        let long = "x".repeat(MAX_OUTPUT_CHARS + 10);
        let out = content_text(Some(&json!([{ "type": "text", "text": long }])));
        assert!(out.ends_with("(output shortened)"));
    }
}
