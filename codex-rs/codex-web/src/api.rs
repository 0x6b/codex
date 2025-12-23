//! REST API endpoints for Codex web interface

use axum::Json;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde::Serialize;
use std::sync::Arc;

use crate::events::ServerEvent;

/// POST /api/input request body
#[derive(Debug, Deserialize)]
pub struct InputRequest {
    pub content: String,
}

/// POST /api/approvals request body
#[derive(Debug, Deserialize)]
pub struct ApprovalRequest {
    pub tool_call_id: String,
    pub decision: ApprovalDecision,
    #[serde(default)]
    pub reason: Option<String>,
    /// Optional proposed amendment for ApproveAlways decision
    #[serde(default)]
    #[allow(dead_code)] // TODO: Wire this up when REST API approval handler is implemented
    pub proposed_amendment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    Approve,
    ApproveAlways,
    Reject,
    Abort,
}

/// GET /api/session response
#[derive(Debug, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub workspace: String,
    pub peers: Vec<String>,
}

/// GET /api/transcript query params
#[derive(Debug, Deserialize)]
pub struct TranscriptQuery {
    #[serde(default)]
    pub since_seq: Option<u64>,
}

/// Generic API response
#[derive(Debug, Serialize)]
pub struct ApiResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// POST /api/input - Send input to Codex
pub async fn post_input(
    State(_state): State<Arc<AppState>>,
    Json(req): Json<InputRequest>,
) -> impl IntoResponse {
    log::debug!("API: Received input: {}", req.content);

    // TODO: Route to Codex input handler
    // For now, just acknowledge receipt

    (
        StatusCode::ACCEPTED,
        Json(ApiResponse {
            success: true,
            message: Some("Input received".to_string()),
        }),
    )
}

/// POST /api/approvals - Approve or reject a tool call
pub async fn post_approval(
    State(_state): State<Arc<AppState>>,
    Json(req): Json<ApprovalRequest>,
) -> impl IntoResponse {
    let decision = if req.decision == ApprovalDecision::Approve {
        "approval"
    } else {
        "rejection"
    };
    let reason = req.reason.as_deref();
    log::debug!(
        "API: Received {decision} for tool call {} (reason: {reason:?})",
        req.tool_call_id
    );

    // TODO: Route to approval handler
    // TODO: Return 404 if tool_call_id not found
    // TODO: Return 409 if already decided

    (
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            message: None,
        }),
    )
}

/// GET /api/session - Get session info
pub async fn get_session(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let info = SessionInfo {
        id: state.session_id.clone(),
        workspace: state.workspace.clone(),
        peers: vec![], // TODO: Track connected peers
    };

    Json(info)
}

/// GET /api/transcript - Get event history
pub async fn get_transcript(
    State(state): State<Arc<AppState>>,
    Query(query): Query<TranscriptQuery>,
) -> impl IntoResponse {
    let since_seq = query.since_seq.unwrap_or(0);

    // Get events from the event log
    let events = state.event_log.get_since(since_seq);

    Json(events)
}

/// Shared application state for API handlers
pub struct AppState {
    pub session_id: String,
    pub workspace: String,
    pub event_log: EventLog,
}

impl AppState {
    pub fn new(session_id: String, workspace: String) -> Self {
        Self {
            session_id,
            workspace,
            event_log: EventLog::new(1000),
        }
    }
}

/// Simple ring buffer for event storage
pub struct EventLog {
    events: std::sync::RwLock<Vec<ServerEvent>>,
    capacity: usize,
}

impl EventLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            events: std::sync::RwLock::new(Vec::with_capacity(capacity)),
            capacity,
        }
    }

    /// Add an event to the log
    pub fn push(&self, event: ServerEvent) {
        let mut events = self.events.write().unwrap_or_else(|err| {
            log::warn!("Event log lock poisoned: {err:?}");
            err.into_inner()
        });
        if events.len() >= self.capacity {
            events.remove(0);
        }
        events.push(event);
    }

    /// Get all events since a given sequence number
    pub fn get_since(&self, since_seq: u64) -> Vec<ServerEvent> {
        let events = self.events.read().unwrap_or_else(|err| {
            log::warn!("Event log lock poisoned: {err:?}");
            err.into_inner()
        });
        events
            .iter()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_approval_decision_serialization() {
        let approve = serde_json::to_string(&ApprovalDecision::Approve).unwrap();
        eprintln!("Approve: {}", approve);
        assert_eq!(approve, "\"approve\"");

        let approve_always = serde_json::to_string(&ApprovalDecision::ApproveAlways).unwrap();
        eprintln!("ApproveAlways: {}", approve_always);
        assert_eq!(approve_always, "\"approve_always\"");

        let reject = serde_json::to_string(&ApprovalDecision::Reject).unwrap();
        eprintln!("Reject: {}", reject);
        assert_eq!(reject, "\"reject\"");

        let abort = serde_json::to_string(&ApprovalDecision::Abort).unwrap();
        eprintln!("Abort: {}", abort);
        assert_eq!(abort, "\"abort\"");
    }

    #[test]
    fn test_approval_decision_deserialization() {
        let approve: ApprovalDecision = serde_json::from_str("\"approve\"").unwrap();
        assert_eq!(approve, ApprovalDecision::Approve);

        let approve_always: ApprovalDecision = serde_json::from_str("\"approve_always\"").unwrap();
        assert_eq!(approve_always, ApprovalDecision::ApproveAlways);

        let reject: ApprovalDecision = serde_json::from_str("\"reject\"").unwrap();
        assert_eq!(reject, ApprovalDecision::Reject);

        let abort: ApprovalDecision = serde_json::from_str("\"abort\"").unwrap();
        assert_eq!(abort, ApprovalDecision::Abort);
    }
}
