//! Model providers (M3): configuration, API keys in the OS credential store, model discovery,
//! capability overrides, default models and per-protocol chat (M4).

pub mod adapters;
pub mod builtin;
pub mod chat;
pub mod http;
pub mod secrets;
pub mod service;
pub mod store;
pub mod types;
pub mod url;
