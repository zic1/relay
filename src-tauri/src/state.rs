use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

use crate::agent::service::AgentService;
use crate::chat::service::ChatService;
use crate::exec::service::CommandService;
use crate::providers::service::ProviderService;
use crate::review::ReviewService;
use crate::terminal::service::TerminalService;
use crate::workspace::scope::Scope;
use crate::workspace::watcher::WorkspaceWatcher;
use crate::AppError;

pub struct OpenWorkspace {
    pub scope: Arc<Scope>,
    _watcher: WorkspaceWatcher,
}

impl OpenWorkspace {
    pub fn new(scope: Arc<Scope>, watcher: WorkspaceWatcher) -> Self {
        Self {
            scope,
            _watcher: watcher,
        }
    }
}

pub struct AppState {
    db: Arc<Mutex<Connection>>,
    /// The only way to start a process (ADR-0004).
    pub commands: Arc<CommandService>,
    /// Providers, models and the API keys in the OS credential store.
    pub providers: Arc<ProviderService>,
    /// Conversations and the answers streaming into them.
    pub chat: Arc<ChatService>,
    /// Agent sessions and their engines (one per open workspace).
    pub agent: Arc<AgentService>,
    /// Interactive terminals (user-started shells on PTYs).
    pub terminals: Arc<TerminalService>,
    /// Change review: undo backups of discards.
    pub review: ReviewService,
    /// An editor in the WebView has unsaved changes.
    unsaved: AtomicBool,
    /// Workspaces opened in this run. File commands only work on these.
    open: Mutex<HashMap<String, OpenWorkspace>>,
}

impl AppState {
    pub fn new(
        db: Arc<Mutex<Connection>>,
        commands: Arc<CommandService>,
        providers: Arc<ProviderService>,
        chat: Arc<ChatService>,
        agent: Arc<AgentService>,
        terminals: Arc<TerminalService>,
    ) -> Self {
        Self {
            db,
            commands,
            providers,
            chat,
            agent,
            terminals,
            review: ReviewService::new(),
            unsaved: AtomicBool::new(false),
            open: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_unsaved(&self, unsaved: bool) {
        self.unsaved.store(unsaved, Ordering::SeqCst);
    }

    pub fn has_unsaved(&self) -> bool {
        self.unsaved.load(Ordering::SeqCst)
    }

    pub fn db(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.db
            .lock()
            .map_err(|_| AppError::Internal("database lock poisoned".into()))
    }

    pub fn open_workspaces(
        &self,
    ) -> Result<MutexGuard<'_, HashMap<String, OpenWorkspace>>, AppError> {
        self.open
            .lock()
            .map_err(|_| AppError::Internal("workspace lock poisoned".into()))
    }

    pub fn scope(&self, workspace_id: &str) -> Result<Arc<Scope>, AppError> {
        self.open_workspaces()?
            .get(workspace_id)
            .map(|w| Arc::clone(&w.scope))
            .ok_or_else(|| AppError::WorkspaceNotOpen(workspace_id.to_string()))
    }
}
