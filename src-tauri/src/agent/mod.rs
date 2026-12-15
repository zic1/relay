//! Agent mode: the OpenCode engine as a sidecar, with Relay deciding what it may do
//! (ADR-0008).

pub mod config;
pub mod engine;
pub mod mcp;
pub mod permissions;
pub mod service;
pub mod store;
pub mod transcript;
pub mod types;
