//! Event types for Codex serve mode
//!
//! These events are consumed by both TUI and web interfaces.
//! They represent observable actions during Codex execution.

use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::approvals::ExecPolicyAmendment;

/// Tool type for structured rendering in UI
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ToolType {
    /// Shell command execution
    Shell,
    /// File search (grep, rg, find)
    Search,
    /// Directory listing
    List,
    /// File read operation
    Read,
    /// File edit/patch operation
    Edit,
    /// Build command (cargo, npm, etc.)
    Build,
    /// Version control (git)
    Git,
    /// Other/unknown tool
    Other,
}

impl Default for ToolType {
    fn default() -> Self {
        Self::Other
    }
}

/// Summary of a file change for edit operations
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct FileChangeSummary {
    /// File path (relative if possible)
    pub path: String,
    /// Number of lines added
    pub lines_added: u32,
    /// Number of lines removed
    pub lines_removed: u32,
}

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
        /// Proposed exec policy amendment (for bash commands)
        #[serde(skip_serializing_if = "Option::is_none")]
        proposed_execpolicy_amendment: Option<ExecPolicyAmendment>,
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
        /// Tool type for structured rendering
        tool_type: ToolType,
        /// Human-readable label (e.g., "Search", "Edit", "List")
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Tool name (e.g., "bash", "apply_patch")
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_name: Option<String>,
        /// Command being executed (for bash) - cleaned, no shell wrapper
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },

    /// Tool call execution completed
    ToolCallCompleted {
        /// Tool call identifier
        call_id: String,
        /// Tool type for structured rendering
        tool_type: ToolType,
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
        /// File changes for edit operations
        #[serde(skip_serializing_if = "Option::is_none")]
        file_changes: Option<Vec<FileChangeSummary>>,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper to test serialization round-trip for any Event variant
    fn assert_roundtrip(event: Event) {
        let json = serde_json::to_string(&event).expect("Failed to serialize");
        let deserialized: Event = serde_json::from_str(&json).expect("Failed to deserialize");

        // Compare debug representations since Event doesn't derive PartialEq
        let original_debug = format!("{:?}", event);
        let deserialized_debug = format!("{:?}", deserialized);
        assert_eq!(original_debug, deserialized_debug);
    }

    #[test]
    fn test_event_session_started_roundtrip() {
        assert_roundtrip(Event::SessionStarted {
            workspace: "/path/to/workspace".to_string(),
        });
    }

    #[test]
    fn test_event_peer_joined_roundtrip() {
        assert_roundtrip(Event::PeerJoined {
            peer_id: "peer123".to_string(),
        });
    }

    #[test]
    fn test_event_peer_left_roundtrip() {
        assert_roundtrip(Event::PeerLeft {
            peer_id: "peer456".to_string(),
        });
    }

    #[test]
    fn test_event_tool_call_proposed_roundtrip() {
        assert_roundtrip(Event::ToolCallProposed {
            call_id: "call123".to_string(),
            tool_name: "bash".to_string(),
            params: RedactedParams::summary("ls -la"),
            proposed_execpolicy_amendment: None,
        });
    }

    #[test]
    fn test_event_tool_call_approved_roundtrip() {
        assert_roundtrip(Event::ToolCallApproved {
            call_id: "call123".to_string(),
        });
    }

    #[test]
    fn test_event_tool_call_rejected_roundtrip() {
        assert_roundtrip(Event::ToolCallRejected {
            call_id: "call123".to_string(),
            reason: Some("User denied permission".to_string()),
        });
    }

    #[test]
    fn test_event_tool_call_started_roundtrip() {
        assert_roundtrip(Event::ToolCallStarted {
            call_id: "call123".to_string(),
            tool_type: ToolType::Build,
            label: Some("npm".to_string()),
            tool_name: Some("bash".to_string()),
            command: Some("npm install".to_string()),
        });
    }

    #[test]
    fn test_event_tool_call_completed_roundtrip() {
        assert_roundtrip(Event::ToolCallCompleted {
            call_id: "call123".to_string(),
            tool_type: ToolType::Build,
            success: true,
            result_summary: Some("Command executed successfully".to_string()),
            exit_code: Some(0),
            output: Some("Package installed".to_string()),
            file_changes: None,
        });
    }

    #[test]
    fn test_event_file_read_roundtrip() {
        assert_roundtrip(Event::FileRead {
            path: "/path/to/file.rs".to_string(),
        });
    }

    #[test]
    fn test_event_file_write_roundtrip() {
        assert_roundtrip(Event::FileWrite {
            path: "/path/to/output.txt".to_string(),
        });
    }

    #[test]
    fn test_event_file_edit_roundtrip() {
        assert_roundtrip(Event::FileEdit {
            path: "/path/to/source.rs".to_string(),
            lines_changed: 42,
        });
    }

    #[test]
    fn test_event_thinking_chunk_roundtrip() {
        assert_roundtrip(Event::ThinkingChunk {
            content: "Analyzing the code structure...".to_string(),
        });
    }

    #[test]
    fn test_event_response_chunk_roundtrip() {
        assert_roundtrip(Event::ResponseChunk {
            content: "Here is my response".to_string(),
        });
    }

    #[test]
    fn test_event_response_complete_roundtrip() {
        assert_roundtrip(Event::ResponseComplete);
    }

    #[test]
    fn test_event_user_input_submitted_roundtrip() {
        assert_roundtrip(Event::UserInputSubmitted {
            content: "What is the weather today?".to_string(),
            source: Some("web".to_string()),
        });
    }

    #[test]
    fn test_event_error_roundtrip() {
        assert_roundtrip(Event::Error {
            message: "Connection timeout".to_string(),
        });
    }

    #[test]
    fn test_redacted_params_summary() {
        let params = RedactedParams::summary("Simple summary text");
        assert_eq!(params.summary, "Simple summary text");
        assert!(params.command_preview.is_none());
        assert!(params.file_path.is_none());
    }

    #[test]
    fn test_redacted_params_bash_command_short() {
        let command = vec!["ls".to_string(), "-la".to_string()];
        let params = RedactedParams::bash_command(&command, 5);

        assert_eq!(params.summary, "ls -la");
        assert_eq!(
            params.command_preview,
            Some(vec!["ls".to_string(), "-la".to_string()])
        );
        assert!(params.file_path.is_none());
    }

    #[test]
    fn test_redacted_params_bash_command_truncated() {
        let command = vec![
            "cargo".to_string(),
            "test".to_string(),
            "--verbose".to_string(),
            "--all".to_string(),
            "--features".to_string(),
            "foo".to_string(),
        ];
        let params = RedactedParams::bash_command(&command, 3);

        assert_eq!(params.summary, "cargo test --verbose ...");
        assert_eq!(
            params.command_preview,
            Some(vec![
                "cargo".to_string(),
                "test".to_string(),
                "--verbose".to_string()
            ])
        );
        assert!(params.file_path.is_none());
    }

    #[test]
    fn test_redacted_params_file_op() {
        let params = RedactedParams::file_op("/path/to/file.rs", "read");

        assert_eq!(params.summary, "read /path/to/file.rs");
        assert!(params.command_preview.is_none());
        assert_eq!(params.file_path, Some("/path/to/file.rs".to_string()));
    }

    #[test]
    fn test_event_envelope_creation() {
        let event = Event::SessionStarted {
            workspace: "/workspace".to_string(),
        };

        let envelope = EventEnvelope::new(1, "session123".to_string(), event);

        assert_eq!(envelope.seq, 1);
        assert_eq!(envelope.session_id, "session123");
        assert!(envelope.ts > 0); // Timestamp should be set

        // Verify payload matches
        match &envelope.payload {
            Event::SessionStarted { workspace } => {
                assert_eq!(workspace, "/workspace");
            }
            _ => panic!("Expected SessionStarted event"),
        }
    }

    #[test]
    fn test_event_envelope_serialization() {
        let event = Event::ResponseComplete;
        let envelope = EventEnvelope::new(42, "sess456".to_string(), event);

        let json = serde_json::to_string(&envelope).expect("Failed to serialize envelope");
        let deserialized: EventEnvelope =
            serde_json::from_str(&json).expect("Failed to deserialize envelope");

        assert_eq!(envelope.seq, deserialized.seq);
        assert_eq!(envelope.session_id, deserialized.session_id);
        assert_eq!(envelope.ts, deserialized.ts);

        // Verify both are ResponseComplete
        match (&envelope.payload, &deserialized.payload) {
            (Event::ResponseComplete, Event::ResponseComplete) => {}
            _ => panic!("Expected ResponseComplete events"),
        }
    }

    #[test]
    fn test_tool_call_proposed_with_execpolicy_amendment() {
        let event = Event::ToolCallProposed {
            call_id: "call123".to_string(),
            tool_name: "bash".to_string(),
            params: RedactedParams::summary("cargo test"),
            proposed_execpolicy_amendment: Some(ExecPolicyAmendment::new(vec![
                "cargo".to_string(),
                "test".to_string(),
            ])),
        };

        let json = serde_json::to_string_pretty(&event).expect("Failed to serialize");

        assert!(
            json.contains("proposed_execpolicy_amendment"),
            "JSON should contain proposed_execpolicy_amendment field when Some"
        );
        assert!(
            json.contains("cargo"),
            "JSON should contain the command from the amendment"
        );

        let deserialized: Event = serde_json::from_str(&json).expect("Failed to deserialize");
        match deserialized {
            Event::ToolCallProposed {
                proposed_execpolicy_amendment: Some(amendment),
                ..
            } => {
                assert_eq!(amendment.command(), &["cargo", "test"]);
            }
            _ => panic!("Expected ToolCallProposed with Some amendment"),
        }
    }

    #[test]
    fn test_tool_call_proposed_without_execpolicy_amendment() {
        let event = Event::ToolCallProposed {
            call_id: "call123".to_string(),
            tool_name: "bash".to_string(),
            params: RedactedParams::summary("ls -la"),
            proposed_execpolicy_amendment: None,
        };

        let json = serde_json::to_string_pretty(&event).expect("Failed to serialize");

        assert!(
            !json.contains("proposed_execpolicy_amendment"),
            "JSON should omit proposed_execpolicy_amendment field when None (skip_serializing_if)"
        );

        let deserialized: Event = serde_json::from_str(&json).expect("Failed to deserialize");
        match deserialized {
            Event::ToolCallProposed {
                proposed_execpolicy_amendment: None,
                ..
            } => {}
            _ => panic!("Expected ToolCallProposed with None amendment"),
        }
    }
}
