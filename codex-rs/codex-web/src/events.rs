//! Server events for WebSocket streaming
//!
//! Events are broadcast to all connected WebSocket clients.

use serde::{Deserialize, Serialize};

/// Event envelope with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerEvent {
    /// Monotonic sequence number for ordering
    pub seq: u64,
    /// Timestamp (milliseconds since Unix epoch)
    pub ts: u64,
    /// Session ID
    pub session_id: String,
    /// Event payload
    #[serde(flatten)]
    pub payload: EventPayload,
}

/// Event payload types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventPayload {
    /// Session started
    SessionStarted { workspace: String },

    /// Peer joined the session
    PeerJoined { peer_id: String },

    /// Peer left the session
    PeerLeft { peer_id: String },

    /// Tool call proposed (awaiting approval)
    ToolCallProposed {
        call_id: String,
        tool_name: String,
        /// Redacted parameters (no sensitive data)
        params_summary: String,
    },

    /// Tool call approved
    ToolCallApproved { call_id: String },

    /// Tool call rejected
    ToolCallRejected {
        call_id: String,
        reason: Option<String>,
    },

    /// Tool call execution started
    ToolCallStarted { call_id: String },

    /// Tool call execution completed
    ToolCallCompleted {
        call_id: String,
        success: bool,
        /// Brief summary of result
        result_summary: Option<String>,
    },

    /// File was read
    FileRead { path: String },

    /// File was written
    FileWrite { path: String },

    /// File was edited
    FileEdit {
        path: String,
        lines_changed: u32,
    },

    /// Response chunk (streaming)
    ResponseChunk { content: String },

    /// Response complete
    ResponseComplete,

    /// Error occurred
    Error { message: String },
}

impl ServerEvent {
    /// Create a new event with the given payload
    pub fn new(seq: u64, session_id: String, payload: EventPayload) -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        Self {
            seq,
            ts,
            session_id,
            payload,
        }
    }
}
