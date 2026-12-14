//! Command execution with classification, approval and an audit log (ADR-0004).
//!
//! `service::CommandService` is the only entry point that can start a process. The IPC layer
//! and (later) the agent engine both go through it.

pub mod audit;
pub mod classify;
pub mod parse;
pub mod policy;
pub mod redact;
pub mod runner;
pub mod service;
pub mod types;
