//! Conversations and streaming answers. Each answer runs on its own thread; text reaches the
//! WebView as numbered delta events, is saved every couple of seconds while it arrives, and is
//! written in full when the answer ends.
//!
//! Invariants (tested below):
//! - A conversation has at most one answer in flight.
//! - Exactly one of {the answer's thread, `cancel`, `delete`} finalizes an answer: whoever
//!   removes it from `active` first. Lock order is always `active` → database.
//! - Messages are only sent to the provider of the conversation's chosen model.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Utc;
use rusqlite::Connection;

use super::context;
use super::store::{self, Finished, NewMessage};
use super::types::{
    AttachmentInput, Conversation, DeltaEvent, Message, MessageRole, MessageStatus, SendResult,
};
use crate::providers::adapters::Target;
use crate::providers::chat::{self, ChatParams, Delta, StopReason};
use crate::providers::service::ProviderService;
use crate::providers::store as provider_store;
use crate::providers::types::{ModelDescriptor, ModelRef, ProviderError, ProviderErrorKind};
use crate::AppError;

pub const MAX_MESSAGE_CHARS: usize = 100_000;
pub const MAX_INSTRUCTIONS_CHARS: usize = 20_000;
/// How often an answer's text so far is saved while it streams.
const SAVE_INTERVAL: Duration = Duration::from_secs(2);
/// Deltas are batched so a fast model doesn't flood the WebView with events.
const DELTA_INTERVAL: Duration = Duration::from_millis(40);

pub trait ChatEvents: Send + Sync {
    fn delta(&self, event: &DeltaEvent);
    fn message(&self, message: &Message);
}

#[derive(Default)]
struct Live {
    text: String,
    reasoning: String,
    /// Number of delta events already emitted; `text` includes exactly those.
    seq: u64,
}

struct Active {
    conversation_id: String,
    cancel: Arc<AtomicBool>,
    live: Arc<Mutex<Live>>,
}

pub struct ChatService {
    db: Arc<Mutex<Connection>>,
    providers: Arc<ProviderService>,
    events: Arc<dyn ChatEvents>,
    active: Mutex<HashMap<String, Active>>,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, AppError> {
    m.lock()
        .map_err(|_| AppError::Internal("chat lock poisoned".into()))
}

impl ChatService {
    pub fn new(
        db: Arc<Mutex<Connection>>,
        providers: Arc<ProviderService>,
        events: Arc<dyn ChatEvents>,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            providers,
            events,
            active: Mutex::new(HashMap::new()),
        })
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        lock(&self.db)
    }

    /// The model, if it is still registered and its provider is turned on.
    fn usable_model(
        conn: &Connection,
        model: Option<&ModelRef>,
    ) -> Result<ModelDescriptor, AppError> {
        let model = model.ok_or_else(|| {
            AppError::InvalidInput("Choose a model for this conversation first.".into())
        })?;
        let descriptor = provider_store::get_model(conn, &model.provider_id, &model.model_id)
            .map_err(|_| {
                AppError::InvalidInput(format!(
                    "The model {} is no longer available. Choose another one.",
                    model.model_id
                ))
            })?;
        let provider = provider_store::get_provider(conn, &model.provider_id)?;
        if !provider.enabled {
            return Err(AppError::InvalidInput(format!(
                "{} is turned off. Turn it on in Providers.",
                provider.name
            )));
        }
        Ok(descriptor)
    }

    pub fn list(&self, workspace_id: &str) -> Result<Vec<Conversation>, AppError> {
        store::list_conversations(&*self.db()?, workspace_id)
    }

    pub fn get(&self, id: &str) -> Result<Conversation, AppError> {
        store::get_conversation(&*self.db()?, id)
    }

    /// Starts a conversation with the given model, or the default chat model if it still exists.
    pub fn create(
        &self,
        workspace_id: &str,
        model: Option<ModelRef>,
    ) -> Result<Conversation, AppError> {
        let conn = self.db()?;
        let model = match model {
            Some(m) => {
                provider_store::get_model(&conn, &m.provider_id, &m.model_id)?;
                Some(m)
            }
            None => provider_store::load_defaults(&conn)?
                .chat
                .filter(|m| provider_store::get_model(&conn, &m.provider_id, &m.model_id).is_ok()),
        };
        let id = uuid::Uuid::new_v4().to_string();
        store::create_conversation(&conn, &id, workspace_id, model.as_ref(), &now())
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<Conversation, AppError> {
        store::rename_conversation(&*self.db()?, id, title)
    }

    /// Sets the conversation's standing instructions (its system prompt). Applies to answers
    /// requested from now on; earlier answers keep what they were given.
    pub fn set_instructions(&self, id: &str, instructions: &str) -> Result<Conversation, AppError> {
        let instructions = instructions.trim();
        if instructions.chars().count() > MAX_INSTRUCTIONS_CHARS {
            return Err(AppError::InvalidInput(format!(
                "Instructions can be at most {MAX_INSTRUCTIONS_CHARS} characters."
            )));
        }
        store::set_instructions(&*self.db()?, id, instructions, &now())
    }

    pub fn set_model(&self, id: &str, model: &ModelRef) -> Result<Conversation, AppError> {
        let conn = self.db()?;
        provider_store::get_model(&conn, &model.provider_id, &model.model_id)?;
        store::set_conversation_model(&conn, id, model)
    }

    /// Stops any answer in flight, then deletes the conversation and its messages.
    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        let mut active = lock(&self.active)?;
        active.retain(|_, a| {
            let keep = a.conversation_id != id;
            if !keep {
                a.cancel.store(true, Ordering::SeqCst);
            }
            keep
        });
        store::delete_conversation(&*self.db()?, id)
    }

    /// Messages in order. Answers still streaming carry the text received so far.
    pub fn messages(&self, conversation_id: &str) -> Result<Vec<Message>, AppError> {
        let active = lock(&self.active)?;
        let mut messages = store::list_messages(&*self.db()?, conversation_id)?;
        for m in messages
            .iter_mut()
            .filter(|m| m.status == MessageStatus::Streaming)
        {
            if let Some(a) = active.get(&m.id) {
                let live = lock(&a.live)?;
                m.content = live.text.clone();
                m.reasoning = live.reasoning.clone();
                m.delta_seq = Some(live.seq);
            }
        }
        Ok(messages)
    }

    fn check_text(text: &str, has_attachments: bool) -> Result<(), AppError> {
        if text.is_empty() && !has_attachments {
            return Err(AppError::InvalidInput(
                "Write a message or attach a file.".into(),
            ));
        }
        if text.chars().count() > MAX_MESSAGE_CHARS {
            return Err(AppError::InvalidInput(format!(
                "The message is too long (over {MAX_MESSAGE_CHARS} characters). Attach it as a file instead."
            )));
        }
        Ok(())
    }

    fn check_idle(active: &HashMap<String, Active>, conversation_id: &str) -> Result<(), AppError> {
        if active
            .values()
            .any(|a| a.conversation_id == conversation_id)
        {
            return Err(AppError::Conflict(
                "Wait for the current answer to finish, or stop it.".into(),
            ));
        }
        Ok(())
    }

    pub fn send(
        self: &Arc<Self>,
        conversation_id: &str,
        text: &str,
        attachments: Vec<AttachmentInput>,
    ) -> Result<SendResult, AppError> {
        let text = text.trim();
        Self::check_text(text, !attachments.is_empty())?;
        let mut active = lock(&self.active)?;
        Self::check_idle(&active, conversation_id)?;
        let mut conn = self.db()?;
        let conversation = store::get_conversation(&conn, conversation_id)?;
        let model = Self::usable_model(&conn, conversation.model.as_ref())?;
        let at = now();
        let seq = store::next_seq(&conn, conversation_id)?;
        let user_id = uuid::Uuid::new_v4().to_string();
        let user = store::insert_message(
            &mut conn,
            &NewMessage {
                id: &user_id,
                conversation_id,
                seq,
                role: MessageRole::User,
                content: text,
                status: MessageStatus::Complete,
                model: None,
                attachments: &attachments,
                now: &at,
            },
        )?;
        let assistant = self.start_answer(&mut active, &mut conn, &conversation, model, seq + 1)?;
        store::touch_conversation(
            &conn,
            conversation_id,
            &at,
            Some(&store::derive_title(text, &attachments)),
        )?;
        let conversation = store::get_conversation(&conn, conversation_id)?;
        Ok(SendResult {
            conversation,
            user,
            assistant,
        })
    }

    /// Changes an earlier message of yours and asks again from there: the message's text is
    /// replaced (its attachments stay) and every message after it is removed, then a new answer
    /// starts with the conversation's current model. The WebView confirms the removal first.
    pub fn edit(self: &Arc<Self>, message_id: &str, text: &str) -> Result<SendResult, AppError> {
        let text = text.trim();
        let mut active = lock(&self.active)?;
        let mut conn = self.db()?;
        let message = store::get_message(&conn, message_id)?;
        if message.role != MessageRole::User {
            return Err(AppError::InvalidInput(
                "Only your own messages can be edited.".into(),
            ));
        }
        Self::check_text(text, !message.attachments.is_empty())?;
        Self::check_idle(&active, &message.conversation_id)?;
        let conversation = store::get_conversation(&conn, &message.conversation_id)?;
        let model = Self::usable_model(&conn, conversation.model.as_ref())?;
        store::rewrite_from(&mut conn, &message, text)?;
        let user = store::get_message(&conn, message_id)?;
        let assistant = self.start_answer(
            &mut active,
            &mut conn,
            &conversation,
            model,
            message.seq + 1,
        )?;
        let at = now();
        store::touch_conversation(&conn, &conversation.id, &at, None)?;
        let conversation = store::get_conversation(&conn, &conversation.id)?;
        Ok(SendResult {
            conversation,
            user,
            assistant,
        })
    }

    /// Answers the last message again, with the conversation's current model: "retry" after a
    /// failure, "regenerate" after a finished answer. Only the last answer can be redone.
    pub fn retry(self: &Arc<Self>, message_id: &str) -> Result<Message, AppError> {
        let mut active = lock(&self.active)?;
        let mut conn = self.db()?;
        let message = store::get_message(&conn, message_id)?;
        if message.role != MessageRole::Assistant || active.contains_key(message_id) {
            return Err(AppError::InvalidInput(
                "Only a finished answer can be retried.".into(),
            ));
        }
        let last = store::last_message(&conn, &message.conversation_id)?;
        if last.map(|m| m.id) != Some(message.id.clone()) {
            return Err(AppError::InvalidInput(
                "Only the last answer can be retried.".into(),
            ));
        }
        let conversation = store::get_conversation(&conn, &message.conversation_id)?;
        let model = Self::usable_model(&conn, conversation.model.as_ref())?;
        store::delete_message(&conn, message_id)?;
        let answer =
            self.start_answer(&mut active, &mut conn, &conversation, model, message.seq)?;
        store::touch_conversation(&conn, &conversation.id, &now(), None)?;
        Ok(answer)
    }

    /// Stops an answer, keeping the text that arrived. A finished answer is returned unchanged.
    pub fn cancel(&self, message_id: &str) -> Result<Message, AppError> {
        let mut active = lock(&self.active)?;
        let Some(a) = active.remove(message_id) else {
            return store::get_message(&*self.db()?, message_id);
        };
        a.cancel.store(true, Ordering::SeqCst);
        let live = lock(&a.live)?;
        let message = store::finish_message(
            &*self.db()?,
            message_id,
            &Finished {
                content: &live.text,
                reasoning: &live.reasoning,
                status: MessageStatus::Cancelled,
                usage: None,
                stop_reason: Some(StopReason::Cancelled),
                error: None,
            },
        )?;
        self.events.message(&message);
        Ok(message)
    }

    fn start_answer(
        self: &Arc<Self>,
        active: &mut HashMap<String, Active>,
        conn: &mut Connection,
        conversation: &Conversation,
        model: ModelDescriptor,
        seq: i64,
    ) -> Result<Message, AppError> {
        let id = uuid::Uuid::new_v4().to_string();
        let model_ref = ModelRef {
            provider_id: model.provider_id.clone(),
            model_id: model.model_id.clone(),
        };
        let mut message = store::insert_message(
            conn,
            &NewMessage {
                id: &id,
                conversation_id: &conversation.id,
                seq,
                role: MessageRole::Assistant,
                content: "",
                status: MessageStatus::Streaming,
                model: Some(&model_ref),
                attachments: &[],
                now: &now(),
            },
        )?;
        message.delta_seq = Some(0);
        let cancel = Arc::new(AtomicBool::new(false));
        let live = Arc::new(Mutex::new(Live::default()));
        active.insert(
            id.clone(),
            Active {
                conversation_id: conversation.id.clone(),
                cancel: Arc::clone(&cancel),
                live: Arc::clone(&live),
            },
        );
        let service = Arc::clone(self);
        let conversation_id = conversation.id.clone();
        std::thread::Builder::new()
            .name("relay-chat".into())
            .spawn(move || service.answer(&id, &conversation_id, seq, &model, &cancel, &live))
            .map_err(|e| AppError::Internal(format!("couldn't start the answer: {e}")))?;
        Ok(message)
    }

    /// Runs on the answer's thread.
    fn answer(
        &self,
        id: &str,
        conversation_id: &str,
        seq: i64,
        model: &ModelDescriptor,
        cancel: &AtomicBool,
        live: &Mutex<Live>,
    ) {
        let mut pending = (String::new(), String::new());
        // The first piece goes out at once; later ones are batched.
        let mut last_emit = Instant::now()
            .checked_sub(DELTA_INTERVAL)
            .unwrap_or_else(Instant::now);
        let mut last_save = Instant::now();
        let emit = |pending: &mut (String, String)| {
            if pending.0.is_empty() && pending.1.is_empty() {
                return;
            }
            let Ok(mut live) = live.lock() else { return };
            live.text.push_str(&pending.0);
            live.reasoning.push_str(&pending.1);
            let event = DeltaEvent {
                conversation_id: conversation_id.to_string(),
                message_id: id.to_string(),
                seq: live.seq,
                text: std::mem::take(&mut pending.0),
                reasoning: std::mem::take(&mut pending.1),
            };
            live.seq += 1;
            self.events.delta(&event);
        };

        let outcome = self.run_request(id, conversation_id, seq, model, &mut |delta| {
            if cancel.load(Ordering::SeqCst) {
                return false;
            }
            match delta {
                Delta::Text(s) => pending.0.push_str(&s),
                Delta::Reasoning(s) => pending.1.push_str(&s),
            }
            if last_emit.elapsed() >= DELTA_INTERVAL {
                emit(&mut pending);
                last_emit = Instant::now();
            }
            if last_save.elapsed() >= SAVE_INTERVAL {
                self.save_progress(id, live);
                last_save = Instant::now();
            }
            true
        });
        if !cancel.load(Ordering::SeqCst) {
            emit(&mut pending);
        }

        let Ok(mut active) = self.active.lock() else {
            return;
        };
        if active.remove(id).is_none() {
            return; // Cancelled or deleted; already finalized.
        }
        let status = match outcome.stop {
            StopReason::Cancelled => MessageStatus::Cancelled,
            StopReason::Error => MessageStatus::Error,
            _ => MessageStatus::Complete,
        };
        let Ok(live) = live.lock() else { return };
        let finished = Finished {
            content: &live.text,
            reasoning: &live.reasoning,
            status,
            usage: outcome.usage.as_ref(),
            stop_reason: Some(outcome.stop),
            error: outcome.error.as_ref(),
        };
        if let Ok(conn) = self.db() {
            if let Ok(message) = store::finish_message(&conn, id, &finished) {
                if let (Some(u), Some(model)) = (&message.usage, &message.model) {
                    let tokens = crate::settings::usage::Tokens {
                        input: u.input_tokens,
                        output: u.output_tokens,
                        reasoning: 0,
                        cache_read: u.cache_read_tokens.unwrap_or(0),
                        cache_write: u.cache_write_tokens.unwrap_or(0),
                    };
                    // Usage stats are secondary: failing to record never fails the answer.
                    let _ = crate::settings::usage::record(
                        &conn,
                        crate::settings::usage::Source::Chat,
                        model,
                        tokens,
                        None,
                        &now(),
                    );
                }
                self.events.message(&message);
            }
        }
        drop(active);
    }

    /// Saves the text received so far. Skipped if the database is busy: the next save or the
    /// final write catches up. Never blocks the stream on the `active` lock.
    fn save_progress(&self, id: &str, live: &Mutex<Live>) {
        let Ok(live) = live.lock() else { return };
        if let Ok(conn) = self.db.try_lock() {
            let _ = store::save_progress(&conn, id, &live.text, &live.reasoning);
        }
    }

    fn run_request(
        &self,
        id: &str,
        conversation_id: &str,
        seq: i64,
        model: &ModelDescriptor,
        on_delta: &mut dyn FnMut(Delta) -> bool,
    ) -> chat::Outcome {
        let failed = |error: ProviderError| chat::Outcome {
            stop: StopReason::Error,
            usage: None,
            error: Some(error),
        };
        let loaded = self.db().and_then(|conn| {
            let instructions = store::get_conversation(&conn, conversation_id)?.instructions;
            Ok((store::history(&conn, conversation_id, seq)?, instructions))
        });
        let (turns, instructions) = match loaded {
            Ok(t) => t,
            Err(e) => {
                return failed(ProviderError::new(
                    ProviderErrorKind::Unknown,
                    e.to_string(),
                ))
            }
        };
        let system = Some(instructions.as_str()).filter(|s| !s.is_empty());
        let caps = &model.capabilities;
        let budget = context::budget(caps.context_window, caps.max_output_tokens, system);
        let turns = match context::fit(turns, budget, &model.display_name) {
            Ok(fitted) => {
                if fitted.omitted > 0 {
                    if let Ok(conn) = self.db() {
                        let _ = store::set_context_omitted(&conn, id, fitted.omitted);
                    }
                }
                fitted.turns
            }
            Err(e) => return failed(e),
        };
        let (provider, key) = match self.providers.chat_target(&model.provider_id) {
            Ok(t) => t,
            Err(e) => return failed(e),
        };
        let target = Target {
            protocol: provider.protocol,
            base_url: &provider.base_url,
            headers: &provider.headers,
            key: key.as_deref(),
        };
        let params = ChatParams {
            model_id: &model.model_id,
            turns: &turns,
            stream: model.capabilities.streaming,
            max_output_tokens: model.capabilities.max_output_tokens,
            system,
            system_supported: model.capabilities.system_prompt,
        };
        chat::run(self.providers.http(), &target, &params, on_delta)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::db::open_in_memory;
    use crate::providers::http::{Http, HttpRequest, HttpResponse, StreamEnd};
    use crate::providers::secrets::MemoryStore;
    use crate::providers::types::{ModelCapabilities, Preset, Protocol, ProviderInput};

    /// Streams canned lines, optionally waiting for a signal before the last one.
    struct Fake {
        lines: Vec<String>,
        status: u16,
        gate: Mutex<Option<mpsc::Receiver<()>>>,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl Http for Fake {
        fn send(&self, _: &HttpRequest) -> Result<HttpResponse, ProviderError> {
            unreachable!("chat streams in these tests")
        }

        fn stream(
            &self,
            request: &HttpRequest,
            on_line: &mut dyn FnMut(&str) -> bool,
        ) -> Result<StreamEnd, ProviderError> {
            self.seen.lock().unwrap().push(request.clone());
            if self.status != 200 {
                let body = r#"{"error":{"message":"nope"}}"#.to_string();
                return Ok(StreamEnd::Status(HttpResponse {
                    status: self.status,
                    retry_after: None,
                    body,
                }));
            }
            let gate = self.gate.lock().unwrap().take();
            for (i, line) in self.lines.iter().enumerate() {
                if i + 1 == self.lines.len() {
                    if let Some(gate) = &gate {
                        let _ = gate.recv();
                    }
                }
                if !on_line(line) {
                    return Ok(StreamEnd::Stopped);
                }
            }
            Ok(StreamEnd::Finished)
        }
    }

    #[derive(Default)]
    struct Recorder {
        deltas: Mutex<Vec<DeltaEvent>>,
        messages: Mutex<Vec<Message>>,
        done: Mutex<Option<mpsc::Sender<Message>>>,
    }

    impl ChatEvents for Recorder {
        fn delta(&self, event: &DeltaEvent) {
            self.deltas.lock().unwrap().push(event.clone());
        }
        fn message(&self, message: &Message) {
            self.messages.lock().unwrap().push(message.clone());
            if let Some(tx) = &*self.done.lock().unwrap() {
                let _ = tx.send(message.clone());
            }
        }
    }

    fn openai_lines(words: &[&str]) -> Vec<String> {
        let mut lines: Vec<String> = words
            .iter()
            .map(|w| format!(r#"data: {{"choices":[{{"delta":{{"content":"{w}"}}}}]}}"#))
            .collect();
        lines.push(r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}"#.into());
        lines.push("data: [DONE]".into());
        lines
    }

    struct Setup {
        chat: Arc<ChatService>,
        http: Arc<Fake>,
        events: Arc<Recorder>,
        done: mpsc::Receiver<Message>,
        conversation: Conversation,
        gate: Option<mpsc::Sender<()>>,
    }

    fn setup(lines: Vec<String>, status: u16, gated: bool) -> Setup {
        let db = Arc::new(Mutex::new(open_in_memory().unwrap()));
        let (gate_tx, gate_rx) = mpsc::channel();
        let http = Arc::new(Fake {
            lines,
            status,
            gate: Mutex::new(gated.then_some(gate_rx)),
            seen: Mutex::new(Vec::new()),
        });
        let providers = Arc::new(ProviderService::new(
            Arc::clone(&db),
            http.clone(),
            Arc::new(MemoryStore::default()),
        ));
        let input = ProviderInput {
            name: "Local".into(),
            preset: Preset::Custom,
            protocol: Protocol::OpenaiCompatible,
            base_url: "http://localhost:9/v1".into(),
            headers: Default::default(),
        };
        let provider = providers.create(&input, None).unwrap();
        let caps = ModelCapabilities {
            streaming: true,
            ..Default::default()
        };
        provider_store::add_manual_model(&providers.db().unwrap(), &provider.id, "m1", "M1", &caps)
            .unwrap();
        let (tx, done) = mpsc::channel();
        let events = Arc::new(Recorder {
            done: Mutex::new(Some(tx)),
            ..Default::default()
        });
        let chat = ChatService::new(db, providers, events.clone());
        let model = ModelRef {
            provider_id: provider.id,
            model_id: "m1".into(),
        };
        let conversation = chat.create("w1", Some(model)).unwrap();
        Setup {
            chat,
            http,
            events,
            done,
            conversation,
            gate: gated.then_some(gate_tx),
        }
    }

    fn wait(done: &mpsc::Receiver<Message>) -> Message {
        done.recv_timeout(Duration::from_secs(5))
            .expect("answer finished")
    }

    #[test]
    fn streams_an_answer_and_stores_it() {
        let s = setup(openai_lines(&["Hel", "lo"]), 200, false);
        let sent = s
            .chat
            .send(&s.conversation.id, "  Hi there  ", vec![])
            .unwrap();
        assert_eq!(sent.user.content, "Hi there");
        assert_eq!(sent.assistant.status, MessageStatus::Streaming);
        assert_eq!(sent.conversation.title, "Hi there");
        let done = wait(&s.done);
        assert_eq!(done.id, sent.assistant.id);
        assert_eq!(done.status, MessageStatus::Complete);
        assert_eq!(done.content, "Hello");
        assert_eq!(done.usage.as_ref().unwrap().output_tokens, 2);
        let deltas = s.events.deltas.lock().unwrap();
        let joined: String = deltas.iter().map(|d| d.text.as_str()).collect();
        assert_eq!(joined, "Hello");
        assert!(deltas.iter().enumerate().all(|(i, d)| d.seq == i as u64));
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[1].content, "Hello");
        let body = s.http.seen.lock().unwrap()[0].body.clone().unwrap();
        assert!(body.contains("Hi there") && body.contains(r#""model":"m1""#));
    }

    #[test]
    fn attachments_are_sent_with_the_message() {
        let s = setup(openai_lines(&["ok"]), 200, false);
        let file = AttachmentInput {
            path: "src/a.rs".into(),
            text: "fn a() {}".into(),
            size_bytes: 9,
            sha256: "h".into(),
        };
        let sent = s.chat.send(&s.conversation.id, "", vec![file]).unwrap();
        assert_eq!(sent.conversation.title, "a.rs");
        wait(&s.done);
        let body = s.http.seen.lock().unwrap()[0].body.clone().unwrap();
        assert!(
            body.contains(r#"<file path=\"src/a.rs\">\nfn a() {}\n</file>"#),
            "{body}"
        );
    }

    #[test]
    fn one_answer_at_a_time_and_cancel_keeps_partial_text() {
        let mut s = setup(openai_lines(&["Par", "tial"]), 200, true);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let busy = s
            .chat
            .send(&s.conversation.id, "Again", vec![])
            .unwrap_err();
        assert!(matches!(busy, AppError::Conflict(_)));
        // Wait until some text has streamed, then stop.
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.chat.messages(&s.conversation.id).unwrap()[1]
            .content
            .is_empty()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let live = &s.chat.messages(&s.conversation.id).unwrap()[1];
        assert!(live.delta_seq.unwrap() >= 1);
        let cancelled = s.chat.cancel(&sent.assistant.id).unwrap();
        assert_eq!(cancelled.status, MessageStatus::Cancelled);
        assert!(cancelled.content.starts_with("Par"));
        s.gate.take().unwrap().send(()).unwrap();
        assert_eq!(wait(&s.done).status, MessageStatus::Cancelled);
        // The thread exits without overwriting the cancelled answer.
        std::thread::sleep(Duration::from_millis(100));
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert_eq!(stored[1].status, MessageStatus::Cancelled);
        assert_eq!(s.events.messages.lock().unwrap().len(), 1);
        // And the conversation can continue.
        assert!(s.chat.send(&s.conversation.id, "Next", vec![]).is_ok());
    }

    #[test]
    fn provider_errors_are_stored_and_can_be_retried() {
        let s = setup(Vec::new(), 401, false);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let failed = wait(&s.done);
        assert_eq!(failed.status, MessageStatus::Error);
        assert_eq!(failed.error.as_ref().unwrap().kind, ProviderErrorKind::Auth);
        let retried = s.chat.retry(&sent.assistant.id).unwrap();
        assert_ne!(retried.id, sent.assistant.id);
        assert_eq!(retried.seq, sent.assistant.seq);
        wait(&s.done);
        assert_eq!(s.chat.messages(&s.conversation.id).unwrap().len(), 2);
        // Only the last answer can be retried, and never a user message.
        assert!(s.chat.retry(&sent.user.id).is_err());
    }

    #[test]
    fn refuses_without_a_usable_model() {
        let s = setup(openai_lines(&["x"]), 200, false);
        let empty = s.chat.create("w1", None).unwrap();
        assert!(empty.model.is_none());
        assert!(matches!(
            s.chat.send(&empty.id, "Hi", vec![]).unwrap_err(),
            AppError::InvalidInput(_)
        ));
        assert!(matches!(
            s.chat.send(&s.conversation.id, "   ", vec![]).unwrap_err(),
            AppError::InvalidInput(_)
        ));
        let provider_id = s.conversation.model.as_ref().unwrap().provider_id.clone();
        provider_store::set_enabled(&s.chat.providers.db().unwrap(), &provider_id, false).unwrap();
        assert!(matches!(
            s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap_err(),
            AppError::InvalidInput(_)
        ));
        assert!(s.http.seen.lock().unwrap().is_empty());
    }

    fn bodies(s: &Setup) -> Vec<serde_json::Value> {
        s.http
            .seen
            .lock()
            .unwrap()
            .iter()
            .map(|r| serde_json::from_str(r.body.as_deref().unwrap()).unwrap())
            .collect()
    }

    fn roles_and_text(body: &serde_json::Value) -> Vec<(String, String)> {
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["role"].as_str().unwrap().to_string(),
                    m["content"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    /// Adds a second OpenAI-compatible provider with one model, returning the model's ref.
    fn second_model(s: &Setup, caps: ModelCapabilities) -> ModelRef {
        let input = ProviderInput {
            name: "Other".into(),
            preset: Preset::Custom,
            protocol: Protocol::OpenaiCompatible,
            base_url: "http://localhost:10/v1".into(),
            headers: Default::default(),
        };
        let provider = s.chat.providers.create(&input, None).unwrap();
        provider_store::add_manual_model(
            &s.chat.providers.db().unwrap(),
            &provider.id,
            "m2",
            "M2",
            &caps,
        )
        .unwrap();
        ModelRef {
            provider_id: provider.id,
            model_id: "m2".into(),
        }
    }

    #[test]
    fn instructions_go_to_the_system_channel_not_the_history() {
        let s = setup(openai_lines(&["ok"]), 200, false);
        let updated = s
            .chat
            .set_instructions(&s.conversation.id, "  Answer in French.  ")
            .unwrap();
        assert_eq!(updated.instructions, "Answer in French.");
        // A model with a system prompt gets them through it.
        let with_system = second_model(
            &s,
            ModelCapabilities {
                streaming: true,
                system_prompt: true,
                ..Default::default()
            },
        );
        s.chat.set_model(&s.conversation.id, &with_system).unwrap();
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        wait(&s.done);
        let body = &bodies(&s)[0];
        assert_eq!(
            roles_and_text(body),
            vec![
                ("system".into(), "Answer in French.".into()),
                ("user".into(), "Hi".into())
            ]
        );
        // One without leads the first message with them, marked, instead of dropping them.
        let first_model = ModelRef {
            provider_id: s.conversation.model.clone().unwrap().provider_id,
            model_id: "m1".into(),
        };
        s.chat.set_model(&s.conversation.id, &first_model).unwrap();
        s.chat.send(&s.conversation.id, "Again", vec![]).unwrap();
        wait(&s.done);
        let sent = roles_and_text(&bodies(&s)[1]);
        assert_eq!(
            sent[0],
            (
                "user".into(),
                "<instructions>\nAnswer in French.\n</instructions>\n\nHi".into()
            )
        );
        assert!(sent.iter().all(|(role, _)| role != "system"));
        // Never stored or shown as a message.
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert!(stored.iter().all(|m| !m.content.contains("French")));
        assert!(s
            .chat
            .set_instructions(&s.conversation.id, &"x".repeat(MAX_INSTRUCTIONS_CHARS + 1))
            .is_err());
    }

    #[test]
    fn editing_a_message_replaces_it_and_removes_what_followed() {
        let s = setup(openai_lines(&["ok"]), 200, false);
        let first = s.chat.send(&s.conversation.id, "One", vec![]).unwrap();
        wait(&s.done);
        s.chat.send(&s.conversation.id, "Two", vec![]).unwrap();
        wait(&s.done);
        assert_eq!(s.chat.messages(&s.conversation.id).unwrap().len(), 4);

        let edited = s.chat.edit(&first.user.id, "Uno").unwrap();
        assert_eq!(edited.user.id, first.user.id);
        assert_eq!(edited.user.content, "Uno");
        assert_eq!(edited.assistant.seq, first.user.seq + 1);
        wait(&s.done);
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert_eq!(
            stored
                .iter()
                .map(|m| m.content.as_str())
                .collect::<Vec<_>>(),
            vec!["Uno", "ok"]
        );
        // The new request carries only the edited message.
        let last = bodies(&s).pop().unwrap();
        assert_eq!(roles_and_text(&last), vec![("user".into(), "Uno".into())]);
        // Answers can't be edited, and an edit can't empty a message.
        assert!(s.chat.edit(&stored[1].id, "x").is_err());
        assert!(s.chat.edit(&stored[0].id, "   ").is_err());
    }

    #[test]
    fn edits_and_sends_wait_for_the_answer_in_flight() {
        let mut s = setup(openai_lines(&["a", "b"]), 200, true);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        assert!(matches!(
            s.chat.edit(&sent.user.id, "Hey").unwrap_err(),
            AppError::Conflict(_)
        ));
        assert!(matches!(
            s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap_err(),
            AppError::Conflict(_)
        ));
        assert!(
            s.chat.retry(&sent.assistant.id).is_err(),
            "a streaming answer can't be retried"
        );
        s.gate.take().unwrap().send(()).unwrap();
        wait(&s.done);
        assert_eq!(
            s.chat.messages(&s.conversation.id).unwrap().len(),
            2,
            "no duplicate messages"
        );
    }

    #[test]
    fn different_conversations_answer_at_the_same_time() {
        let mut s = setup(openai_lines(&["a", "b"]), 200, true);
        let model = s.conversation.model.clone();
        let other = s.chat.create("w1", model).unwrap();
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        // The second conversation isn't blocked by the first one's answer.
        let second = s.chat.send(&other.id, "Hello", vec![]).unwrap();
        assert_eq!(second.assistant.status, MessageStatus::Streaming);
        s.gate.take().unwrap().send(()).unwrap();
        let a = wait(&s.done);
        let b = wait(&s.done);
        assert_ne!(a.conversation_id, b.conversation_id);
        assert!([a, b].iter().all(|m| m.status == MessageStatus::Complete));
    }

    #[test]
    fn regenerating_a_finished_answer_replaces_it() {
        let s = setup(openai_lines(&["first"]), 200, false);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        assert_eq!(wait(&s.done).status, MessageStatus::Complete);
        let again = s.chat.retry(&sent.assistant.id).unwrap();
        wait(&s.done);
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[1].id, again.id);
        // The replaced answer isn't sent back to the model.
        let last = bodies(&s).pop().unwrap();
        assert_eq!(roles_and_text(&last), vec![("user".into(), "Hi".into())]);
    }

    #[test]
    fn switching_models_keeps_the_history_and_records_who_answered() {
        let s = setup(openai_lines(&["ok"]), 200, false);
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        wait(&s.done);
        let other = second_model(
            &s,
            ModelCapabilities {
                streaming: true,
                ..Default::default()
            },
        );
        s.chat.set_model(&s.conversation.id, &other).unwrap();
        s.chat.send(&s.conversation.id, "And you?", vec![]).unwrap();
        wait(&s.done);
        let seen = s.http.seen.lock().unwrap().clone();
        assert!(
            seen[1].url.starts_with("http://localhost:10/"),
            "sent to the new model's provider: {}",
            seen[1].url
        );
        let last = bodies(&s).pop().unwrap();
        assert_eq!(last["model"], "m2");
        assert_eq!(
            roles_and_text(&last),
            vec![
                ("user".into(), "Hi".into()),
                ("assistant".into(), "ok".into()),
                ("user".into(), "And you?".into())
            ]
        );
        let stored = s.chat.messages(&s.conversation.id).unwrap();
        assert_eq!(stored[1].model.as_ref().unwrap().model_id, "m1");
        assert_eq!(stored[3].model.as_ref().unwrap().model_id, "m2");
    }

    #[test]
    fn long_conversations_are_trimmed_to_the_window_and_say_so() {
        let s = setup(openai_lines(&["ok"]), 200, false);
        let tiny = second_model(
            &s,
            ModelCapabilities {
                streaming: true,
                context_window: Some(2000),
                max_output_tokens: Some(200),
                ..Default::default()
            },
        );
        // Four exchanges of ~400-token messages; the window fits about three messages.
        for i in 0..4 {
            s.chat
                .send(
                    &s.conversation.id,
                    &format!("{i}{}", "x".repeat(1200)),
                    vec![],
                )
                .unwrap();
            wait(&s.done);
        }
        s.chat.set_model(&s.conversation.id, &tiny).unwrap();
        s.chat
            .send(
                &s.conversation.id,
                &format!("last{}", "y".repeat(1200)),
                vec![],
            )
            .unwrap();
        let answer = wait(&s.done);
        assert_eq!(answer.status, MessageStatus::Complete);
        let omitted = answer
            .context_omitted
            .expect("the answer records the trimming") as usize;
        let sent = roles_and_text(&bodies(&s).pop().unwrap());
        assert_eq!(
            omitted + sent.len(),
            9,
            "everything is either sent or counted"
        );
        assert!(omitted > 0);
        assert_eq!(sent.first().unwrap().0, "user");
        assert!(
            sent.last().unwrap().1.starts_with("last"),
            "the newest message is always sent"
        );
        // Too long on its own: refused before anything is sent.
        let before = s.http.seen.lock().unwrap().len();
        s.chat
            .send(&s.conversation.id, &"z".repeat(9000), vec![])
            .unwrap();
        let refused = wait(&s.done);
        assert_eq!(refused.status, MessageStatus::Error);
        assert!(refused.error.unwrap().message.contains("too long for M2"));
        assert_eq!(s.http.seen.lock().unwrap().len(), before);
    }

    #[test]
    fn a_cut_off_stream_keeps_its_text_as_an_error() {
        let lines = vec![r#"data: {"choices":[{"delta":{"content":"Half an ans"}}]}"#.to_string()];
        let s = setup(lines, 200, false);
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let done = wait(&s.done);
        assert_eq!(done.status, MessageStatus::Error);
        assert_eq!(done.content, "Half an ans");
        assert_eq!(done.error.unwrap().kind, ProviderErrorKind::Network);
        // Not complete, so the next request leaves it out.
        let history = store::history(&s.chat.db().unwrap(), &s.conversation.id, 99).unwrap();
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn a_malformed_chunk_ends_the_answer_with_what_arrived() {
        let lines = vec![
            r#"data: {"choices":[{"delta":{"content":"Good "}}]}"#.to_string(),
            "data: {not json".to_string(),
            r#"data: {"choices":[{"delta":{"content":"never"}}]}"#.to_string(),
        ];
        let s = setup(lines, 200, false);
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let done = wait(&s.done);
        assert_eq!(done.status, MessageStatus::Error);
        assert_eq!(done.content, "Good ");
        assert_eq!(done.error.unwrap().kind, ProviderErrorKind::Unsupported);
    }

    #[test]
    fn rate_limits_and_server_errors_are_reported_by_kind() {
        for (status, kind) in [
            (429, ProviderErrorKind::RateLimit),
            (503, ProviderErrorKind::Server),
        ] {
            let s = setup(Vec::new(), status, false);
            s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
            let failed = wait(&s.done);
            assert_eq!(failed.status, MessageStatus::Error);
            assert_eq!(failed.error.unwrap().kind, kind);
        }
    }

    #[test]
    fn progress_is_saved_so_a_restart_keeps_partial_text() {
        let mut s = setup(openai_lines(&["Saved", " text"]), 200, true);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.chat.messages(&s.conversation.id).unwrap()[1]
            .content
            .is_empty()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let active = s.chat.active.lock().unwrap();
        s.chat
            .save_progress(&sent.assistant.id, &active[&sent.assistant.id].live);
        drop(active);
        // Simulate Relay closing now: the next start marks the answer interrupted.
        {
            let conn = s.chat.db().unwrap();
            store::mark_interrupted(&conn).unwrap();
            let m = store::get_message(&conn, &sent.assistant.id).unwrap();
            assert_eq!(m.status, MessageStatus::Error);
            assert_eq!(m.content, "Saved");
        }
        s.gate.take().unwrap().send(()).unwrap();
    }

    /// Talks to a real provider through Relay's own HTTP client and the OS credential store.
    /// Runs only when asked, against a COPY of Relay's database (never the live one):
    /// `RELAY_LIVE_DB=<copy of relay.db> RELAY_LIVE_MODELS=<model id>,<second model id>
    ///  cargo test --lib -- --ignored --nocapture live_provider_round_trip`
    /// Prints statuses and answers only; the API key never leaves the credential store.
    #[test]
    #[ignore]
    fn live_provider_round_trip() {
        use crate::providers::http::UreqHttp;
        use crate::providers::secrets::KeyringStore;

        let path = std::env::var("RELAY_LIVE_DB").expect("RELAY_LIVE_DB");
        let models_env = std::env::var("RELAY_LIVE_MODELS").expect("RELAY_LIVE_MODELS");
        let wanted: Vec<&str> = models_env.split(',').collect();
        let db = Arc::new(Mutex::new(
            crate::db::open(std::path::Path::new(&path)).unwrap(),
        ));
        let providers = Arc::new(ProviderService::new(
            Arc::clone(&db),
            Arc::new(UreqHttp::new()),
            Arc::new(KeyringStore),
        ));
        let all = provider_store::list_models(&db.lock().unwrap(), None).unwrap();
        let pick = |id: &str| {
            let m = all
                .iter()
                .find(|m| m.model_id == id)
                .unwrap_or_else(|| panic!("model {id} not found"));
            ModelRef {
                provider_id: m.provider_id.clone(),
                model_id: m.model_id.clone(),
            }
        };
        let (first, second) = (
            pick(wanted[0]),
            pick(wanted.get(1).copied().unwrap_or(wanted[0])),
        );
        let (tx, done) = mpsc::channel();
        let events = Arc::new(Recorder {
            done: Mutex::new(Some(tx)),
            ..Default::default()
        });
        let chat = ChatService::new(db, providers, events.clone());
        let wait_long = |done: &mpsc::Receiver<Message>| {
            done.recv_timeout(Duration::from_secs(120)).expect("answer")
        };
        let show = |label: &str, m: &Message| {
            let model = m.model.as_ref().map(|r| r.model_id.as_str()).unwrap_or("?");
            println!(
                "[{label}] {model} {:?} {:?} -> {:?}",
                m.status,
                m.stop_reason,
                m.content.trim()
            );
            if let Some(e) = &m.error {
                println!("    error {:?}: {}", e.kind, e.message);
            }
        };

        let c = chat.create("live-test", Some(first.clone())).unwrap();
        chat.set_instructions(
            &c.id,
            "Reply in at most six words. Never use punctuation other than full stops.",
        )
        .unwrap();
        let sent = chat
            .send(&c.id, "What is the capital of France?", vec![])
            .unwrap();
        let a = wait_long(&done);
        show("send", &a);
        assert_eq!(a.status, MessageStatus::Complete);
        assert!(a.content.to_lowercase().contains("paris"));
        assert!(
            !events.deltas.lock().unwrap().is_empty(),
            "streamed as deltas"
        );

        let edited = chat
            .edit(&sent.user.id, "What is the capital of Italy?")
            .unwrap();
        let b = wait_long(&done);
        show("edit", &b);
        assert_eq!(b.status, MessageStatus::Complete);
        assert!(
            b.content.to_lowercase().contains("rome") || b.content.to_lowercase().contains("roma")
        );
        assert_eq!(chat.messages(&c.id).unwrap().len(), 2);

        chat.retry(&edited.assistant.id).unwrap();
        let r = wait_long(&done);
        show("regenerate", &r);
        assert_eq!(r.status, MessageStatus::Complete);

        chat.set_model(&c.id, &second).unwrap();
        chat.send(&c.id, "And of Spain? Answer the same way.", vec![])
            .unwrap();
        let d = wait_long(&done);
        show("switched model", &d);
        assert_eq!(d.status, MessageStatus::Complete);
        assert!(
            d.content.to_lowercase().contains("madrid"),
            "history carried over"
        );

        chat.set_instructions(&c.id, "").unwrap();
        let long = chat
            .send(
                &c.id,
                "Write a 600-word story about a lighthouse keeper.",
                vec![],
            )
            .unwrap();
        let started = Instant::now();
        let first_delta = || {
            events
                .deltas
                .lock()
                .unwrap()
                .iter()
                .any(|d| d.message_id == long.assistant.id)
        };
        while !first_delta() && started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let stopped = chat.cancel(&long.assistant.id).unwrap();
        let _ = wait_long(&done);
        let deltas = events
            .deltas
            .lock()
            .unwrap()
            .iter()
            .filter(|d| d.message_id == long.assistant.id)
            .count();
        println!(
            "[stop] {:?} after {} chars of answer and {} of reasoning, {} delta events, first at {:?}",
            stopped.status,
            stopped.content.len(),
            stopped.reasoning.len(),
            deltas,
            started.elapsed()
        );
        assert_eq!(stopped.status, MessageStatus::Cancelled);
        assert!(
            !stopped.content.is_empty() || !stopped.reasoning.is_empty(),
            "what arrived is kept"
        );
        std::thread::sleep(Duration::from_millis(300));
        let stored = chat.messages(&c.id).unwrap();
        assert_eq!(stored.last().unwrap().status, MessageStatus::Cancelled);
        chat.delete(&c.id).unwrap();
    }

    #[test]
    fn delete_stops_the_answer() {
        let mut s = setup(openai_lines(&["a", "b"]), 200, true);
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        s.chat.delete(&s.conversation.id).unwrap();
        // The thread may already have given up (the conversation is gone) and dropped the gate.
        let _ = s.gate.take().unwrap().send(());
        std::thread::sleep(Duration::from_millis(100));
        assert!(s.events.messages.lock().unwrap().is_empty());
        assert!(s.chat.get(&s.conversation.id).is_err());
    }
}
