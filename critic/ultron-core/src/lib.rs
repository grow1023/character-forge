//! ULTRON core, Phase 1: an MCP server over stdio that critiques an artifact
//! through an external critic program and records each loop in an append-only store.

pub mod artifact;
pub mod choice;
pub mod config;
pub mod critic;
pub mod engine;
pub mod export;
pub mod graph;
pub mod input;
pub mod pathguard;
pub mod procgroup;
pub mod promotion;
pub mod request;
pub mod router;
pub mod rss;
pub mod runner;
pub mod server;
pub mod settings;
pub mod shutdown;
pub mod state;
pub mod store;
pub mod taxonomy;
pub mod timeutil;
pub mod trusted;

/// Version reported by ultron_status and the export marker.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
