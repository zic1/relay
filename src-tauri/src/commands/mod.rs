//! IPC handlers. Keep these thin: validate input, call a domain module, map errors.

pub mod app;
pub mod chat;
pub mod exec;
pub mod providers;
pub mod workspace;
