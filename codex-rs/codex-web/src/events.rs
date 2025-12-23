//! Re-export event types from protocol crate
//!
//! This module re-exports the canonical event types for convenience.

pub use codex_protocol::events::Event;
pub use codex_protocol::events::EventEnvelope;
pub use codex_protocol::events::RedactedParams;

/// Type alias for backward compatibility
pub type ServerEvent = EventEnvelope;
