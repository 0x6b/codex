//! Event types for Codex serve mode
//!
//! These events are consumed by both TUI and web interfaces.
//! They represent observable actions during Codex execution.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Event envelope with metadata for ordering and identification
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct EventEnvelope {
    /// Monotonic sequence number for ordering
    pub seq: u64,
    /// Timestamp (milliseconds since Unix epoch)
    pub ts: u64,
    /// Session ID
    pub session_id: String,
    /// Event payload
    #[serde(flatten)]
    pub payload: Event,
}

impl EventEnvelope {
    /// Create a new event envelope with the given payload
    pub fn new(seq: u64, session_id: String, payload: Event) -> Self {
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

/// Event payload types
///
/// These represent observable actions during Codex execution.
/// Note: No ThinkingChunk (raw chain-of-thought) or ActionSummary (deferred to v2)
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Session started
    SessionStarted {
        /// Workspace directory
        workspace: String,
    },

    /// Peer joined the session (for multi-client scenarios)
    PeerJoined {
        /// Peer identifier
        peer_id: String,
    },

    /// Peer left the session
    PeerLeft {
        /// Peer identifier
        peer_id: String,
    },

    /// Tool call proposed (awaiting approval)
    ToolCallProposed {
        /// Unique identifier for this tool call
        call_id: String,
        /// Tool name (e.g., "bash", "edit", "read")
        tool_name: String,
        /// Redacted parameters (no sensitive data like file contents)
        params: RedactedParams,
    },

    /// Tool call approved by user
    ToolCallApproved {
        /// Tool call identifier
        call_id: String,
    },

    /// Tool call rejected by user
    ToolCallRejected {
        /// Tool call identifier
        call_id: String,
        /// Optional reason for rejection
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },

    /// Tool call execution started
    ToolCallStarted {
        /// Tool call identifier
        call_id: String,
        /// Tool name (e.g., "bash", "apply_patch")
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_name: Option<String>,
        /// Command being executed (for bash)
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },

    /// Tool call execution completed
    ToolCallCompleted {
        /// Tool call identifier
        call_id: String,
        /// Whether execution succeeded
        success: bool,
        /// Brief summary of result (truncated if large)
        #[serde(skip_serializing_if = "Option::is_none")]
        result_summary: Option<String>,
        /// Exit code (for bash commands)
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        /// Command output (truncated)
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<String>,
    },

    /// File was read
    FileRead {
        /// File path
        path: String,
    },

    /// File was written (created or overwritten)
    FileWrite {
        /// File path
        path: String,
    },

    /// File was edited (partial modification)
    FileEdit {
        /// File path
        path: String,
        /// Number of lines changed
        lines_changed: u32,
    },

    /// Thinking/reasoning chunk (streaming)
    ThinkingChunk {
        /// Thinking text content
        content: String,
    },

    /// Response chunk (streaming assistant response)
    ResponseChunk {
        /// Text content
        content: String,
    },

    /// Response complete
    ResponseComplete,

    /// User input submitted (for syncing across interfaces)
    UserInputSubmitted {
        /// The text content submitted
        content: String,
        /// Source of the input (e.g., "tui", "web")
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },

    /// Error occurred
    Error {
        /// Error message
        message: String,
    },
}

/// Redacted tool call parameters
///
/// Contains only safe-to-display information about tool parameters.
/// Sensitive data (file contents, secrets) is not included.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct RedactedParams {
    /// Human-readable summary of the parameters
    pub summary: String,
    /// Command tokens (for bash commands) - first few tokens only
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_preview: Option<Vec<String>>,
    /// File path (for file operations)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

impl RedactedParams {
    /// Create a simple summary-only redacted params
    pub fn summary(s: impl Into<String>) -> Self {
        Self {
            summary: s.into(),
            command_preview: None,
            file_path: None,
        }
    }

    /// Create redacted params for a bash command
    pub fn bash_command(command: &[String], max_tokens: usize) -> Self {
        let preview: Vec<String> = command.iter().take(max_tokens).cloned().collect();
        let summary = if command.len() > max_tokens {
            format!("{} ...", preview.join(" "))
        } else {
            preview.join(" ")
        };
        Self {
            summary,
            command_preview: Some(preview),
            file_path: None,
        }
    }

    /// Create redacted params for a file operation
    pub fn file_op(path: impl Into<String>, operation: &str) -> Self {
        let path = path.into();
        Self {
            summary: format!("{operation} {path}"),
            command_preview: None,
            file_path: Some(path),
        }
    }
}
