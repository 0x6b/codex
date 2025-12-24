//! Event types for web server
//!
//! Wraps internal EventMsg with envelope metadata for web clients.

use codex_protocol::protocol::EventMsg;
use serde::Serialize;

/// Event envelope wrapping EventMsg with metadata
#[derive(Debug, Clone, Serialize)]
pub struct WebEventEnvelope {
    /// Monotonic sequence number for ordering
    pub seq: u64,
    /// Timestamp (milliseconds since Unix epoch)
    pub ts: u64,
    /// Session ID
    pub session_id: String,
    /// Event payload - the actual EventMsg
    #[serde(flatten)]
    pub event: EventMsg,
}

impl WebEventEnvelope {
    /// Create a new envelope wrapping an EventMsg
    pub fn new(seq: u64, session_id: String, event: EventMsg) -> Self {
        use std::time::SystemTime;
        use std::time::UNIX_EPOCH;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        Self {
            seq,
            ts,
            session_id,
            event,
        }
    }
}

/// Type alias for WebSocket broadcasting
pub type ServerEvent = WebEventEnvelope;
