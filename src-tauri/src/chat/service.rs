//! Conversations and streaming answers. Each answer runs on its own thread; text reaches the
//! WebView as numbered delta events and is written to the database when the answer ends.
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

use super::store::{self, Finished, NewMessage};
use super::types::{AttachmentInput, Conversation, DeltaEvent, Message, MessageRole, MessageStatus, SendResult};
use crate::providers::adapters::Target;
use crate::providers::chat::{self, ChatParams, Delta, StopReason};
use crate::providers::service::ProviderService;
use crate::providers::store as provider_store;
use crate::providers::types::{ModelDescriptor, ModelRef, ProviderError, ProviderErrorKind};
use crate::AppError;

pub const MAX_MESSAGE_CHARS: usize = 100_000;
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
    m.lock().map_err(|_| AppError::Internal("chat lock poisoned".into()))
}

impl ChatService {
    pub fn new(db: Arc<Mutex<Connection>>, providers: Arc<ProviderService>, events: Arc<dyn ChatEvents>) -> Arc<Self> {
        Arc::new(Self { db, providers, events, active: Mutex::new(HashMap::new()) })
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        lock(&self.db)
    }

    /// The model, if it is still registered and its provider is turned on.
    fn usable_model(conn: &Connection, model: Option<&ModelRef>) -> Result<ModelDescriptor, AppError> {
        let model = model.ok_or_else(|| AppError::InvalidInput("Choose a model for this conversation first.".into()))?;
        let descriptor = provider_store::get_model(conn, &model.provider_id, &model.model_id).map_err(|_| {
            AppError::InvalidInput(format!("The model {} is no longer available. Choose another one.", model.model_id))
        })?;
        let provider = provider_store::get_provider(conn, &model.provider_id)?;
        if !provider.enabled {
            return Err(AppError::InvalidInput(format!("{} is turned off. Turn it on in Providers.", provider.name)));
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
    pub fn create(&self, workspace_id: &str, model: Option<ModelRef>) -> Result<Conversation, AppError> {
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
        for m in messages.iter_mut().filter(|m| m.status == MessageStatus::Streaming) {
            if let Some(a) = active.get(&m.id) {
                let live = lock(&a.live)?;
                m.content = live.text.clone();
                m.reasoning = live.reasoning.clone();
                m.delta_seq = Some(live.seq);
            }
        }
        Ok(messages)
    }

    pub fn send(
        self: &Arc<Self>,
        conversation_id: &str,
        text: &str,
        attachments: Vec<AttachmentInput>,
    ) -> Result<SendResult, AppError> {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(AppError::InvalidInput("Write a message or attach a file.".into()));
        }
        if text.chars().count() > MAX_MESSAGE_CHARS {
            return Err(AppError::InvalidInput(format!(
                "The message is too long (over {MAX_MESSAGE_CHARS} characters). Attach it as a file instead."
            )));
        }
        let mut active = lock(&self.active)?;
        if active.values().any(|a| a.conversation_id == conversation_id) {
            return Err(AppError::Conflict("Wait for the current answer to finish, or stop it.".into()));
        }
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
        store::touch_conversation(&conn, conversation_id, &at, Some(&store::derive_title(text, &attachments)))?;
        let conversation = store::get_conversation(&conn, conversation_id)?;
        Ok(SendResult { conversation, user, assistant })
    }

    /// Answers the last message again, with the conversation's current model. Only the
    /// conversation's last answer can be retried.
    pub fn retry(self: &Arc<Self>, message_id: &str) -> Result<Message, AppError> {
        let mut active = lock(&self.active)?;
        let mut conn = self.db()?;
        let message = store::get_message(&conn, message_id)?;
        if message.role != MessageRole::Assistant || active.contains_key(message_id) {
            return Err(AppError::InvalidInput("Only a finished answer can be retried.".into()));
        }
        let last = store::last_message(&conn, &message.conversation_id)?;
        if last.map(|m| m.id) != Some(message.id.clone()) {
            return Err(AppError::InvalidInput("Only the last answer can be retried.".into()));
        }
        let conversation = store::get_conversation(&conn, &message.conversation_id)?;
        let model = Self::usable_model(&conn, conversation.model.as_ref())?;
        store::delete_message(&conn, message_id)?;
        let answer = self.start_answer(&mut active, &mut conn, &conversation, model, message.seq)?;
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
        let model_ref = ModelRef { provider_id: model.provider_id.clone(), model_id: model.model_id.clone() };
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
            Active { conversation_id: conversation.id.clone(), cancel: Arc::clone(&cancel), live: Arc::clone(&live) },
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
    fn answer(&self, id: &str, conversation_id: &str, seq: i64, model: &ModelDescriptor, cancel: &AtomicBool, live: &Mutex<Live>) {
        let mut pending = (String::new(), String::new());
        // The first piece goes out at once; later ones are batched.
        let mut last_emit = Instant::now().checked_sub(DELTA_INTERVAL).unwrap_or_else(Instant::now);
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

        let outcome = self.run_request(conversation_id, seq, model, &mut |delta| {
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
            true
        });
        if !cancel.load(Ordering::SeqCst) {
            emit(&mut pending);
        }

        let Ok(mut active) = self.active.lock() else { return };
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
                self.events.message(&message);
            }
        }
        drop(active);
    }

    fn run_request(
        &self,
        conversation_id: &str,
        seq: i64,
        model: &ModelDescriptor,
        on_delta: &mut dyn FnMut(Delta) -> bool,
    ) -> chat::Outcome {
        let failed = |error: ProviderError| chat::Outcome { stop: StopReason::Error, usage: None, error: Some(error) };
        let turns = match self.db().and_then(|conn| store::history(&conn, conversation_id, seq)) {
            Ok(t) => t,
            Err(e) => return failed(ProviderError::new(ProviderErrorKind::Unknown, e.to_string())),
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

        fn stream(&self, request: &HttpRequest, on_line: &mut dyn FnMut(&str) -> bool) -> Result<StreamEnd, ProviderError> {
            self.seen.lock().unwrap().push(request.clone());
            if self.status != 200 {
                let body = r#"{"error":{"message":"nope"}}"#.to_string();
                return Ok(StreamEnd::Status(HttpResponse { status: self.status, retry_after: None, body }));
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
        let mut lines: Vec<String> =
            words.iter().map(|w| format!(r#"data: {{"choices":[{{"delta":{{"content":"{w}"}}}}]}}"#)).collect();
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
        let providers = Arc::new(ProviderService::new(Arc::clone(&db), http.clone(), Arc::new(MemoryStore::default())));
        let input = ProviderInput {
            name: "Local".into(),
            preset: Preset::Custom,
            protocol: Protocol::OpenaiCompatible,
            base_url: "http://localhost:9/v1".into(),
            headers: Default::default(),
        };
        let provider = providers.create(&input, None).unwrap();
        let caps = ModelCapabilities { streaming: true, ..Default::default() };
        provider_store::add_manual_model(&providers.db().unwrap(), &provider.id, "m1", "M1", &caps).unwrap();
        let (tx, done) = mpsc::channel();
        let events = Arc::new(Recorder { done: Mutex::new(Some(tx)), ..Default::default() });
        let chat = ChatService::new(db, providers, events.clone());
        let model = ModelRef { provider_id: provider.id, model_id: "m1".into() };
        let conversation = chat.create("w1", Some(model)).unwrap();
        Setup { chat, http, events, done, conversation, gate: gated.then_some(gate_tx) }
    }

    fn wait(done: &mpsc::Receiver<Message>) -> Message {
        done.recv_timeout(Duration::from_secs(5)).expect("answer finished")
    }

    #[test]
    fn streams_an_answer_and_stores_it() {
        let s = setup(openai_lines(&["Hel", "lo"]), 200, false);
        let sent = s.chat.send(&s.conversation.id, "  Hi there  ", vec![]).unwrap();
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
        let file = AttachmentInput { path: "src/a.rs".into(), text: "fn a() {}".into(), size_bytes: 9, sha256: "h".into() };
        let sent = s.chat.send(&s.conversation.id, "", vec![file]).unwrap();
        assert_eq!(sent.conversation.title, "a.rs");
        wait(&s.done);
        let body = s.http.seen.lock().unwrap()[0].body.clone().unwrap();
        assert!(body.contains(r#"<file path=\"src/a.rs\">\nfn a() {}\n</file>"#), "{body}");
    }

    #[test]
    fn one_answer_at_a_time_and_cancel_keeps_partial_text() {
        let mut s = setup(openai_lines(&["Par", "tial"]), 200, true);
        let sent = s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        let busy = s.chat.send(&s.conversation.id, "Again", vec![]).unwrap_err();
        assert!(matches!(busy, AppError::Conflict(_)));
        // Wait until some text has streamed, then stop.
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.chat.messages(&s.conversation.id).unwrap()[1].content.is_empty() && Instant::now() < deadline {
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
        assert!(matches!(s.chat.send(&empty.id, "Hi", vec![]).unwrap_err(), AppError::InvalidInput(_)));
        assert!(matches!(s.chat.send(&s.conversation.id, "   ", vec![]).unwrap_err(), AppError::InvalidInput(_)));
        let provider_id = s.conversation.model.as_ref().unwrap().provider_id.clone();
        provider_store::set_enabled(&s.chat.providers.db().unwrap(), &provider_id, false).unwrap();
        assert!(matches!(s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap_err(), AppError::InvalidInput(_)));
        assert!(s.http.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn delete_stops_the_answer() {
        let mut s = setup(openai_lines(&["a", "b"]), 200, true);
        s.chat.send(&s.conversation.id, "Hi", vec![]).unwrap();
        s.chat.delete(&s.conversation.id).unwrap();
        s.gate.take().unwrap().send(()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(s.events.messages.lock().unwrap().is_empty());
        assert!(s.chat.get(&s.conversation.id).is_err());
    }
}
