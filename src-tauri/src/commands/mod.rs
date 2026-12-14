//! IPC handlers. Keep these thin: validate input, call a domain module, map errors.

pub mod app;
pub mod exec;
pub mod workspace;
