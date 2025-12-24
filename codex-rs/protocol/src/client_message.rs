//! Client messages for Codex web/WebSocket API
//!
//! These are messages sent from remote clients (phone, tablet) to the Codex server.

use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Messages sent from a remote client to the Codex server
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Send text input to Codex
    Input {
        /// The text content to send
        content: String,
    },

    /// Interrupt the current task
    Interrupt,

    /// Approve a pending tool call
    Approve {
        /// The tool call ID to approve
        tool_call_id: String,
    },

    /// Reject a pending tool call
    Reject {
        /// The tool call ID to reject
        tool_call_id: String,
        /// Optional reason for rejection
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },

    /// Approve a pending tool call and create an exec policy amendment
    ApproveWithPolicy {
        /// The tool call ID to approve
        tool_call_id: String,
        /// The exec policy amendment text to add
        proposed_amendment: String,
    },

    /// Abort a pending tool call and provide feedback
    Abort {
        /// The tool call ID to abort
        tool_call_id: String,
        /// Optional feedback from user
        #[serde(default)]
        reason: Option<String>,
    },

    /// Ping to keep connection alive
    Ping,
}

/// Response to a client message
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessageResponse {
    /// Message was accepted
    Accepted {
        /// Optional message ID for tracking
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },

    /// Pong response to ping
    Pong,

    /// Error occurred
    Error {
        /// Error message
        message: String,
    },
}
