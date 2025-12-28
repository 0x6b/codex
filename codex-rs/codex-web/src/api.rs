//! REST API endpoints for Codex web interface

use axum::Json;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use codex_protocol::approvals::ElicitationAction;
use codex_protocol::protocol::Op;
use codex_protocol::protocol::ReviewDecision;
use codex_protocol::user_input::UserInput;
use mcp_types::RequestId;
use serde::Deserialize;
use serde::Serialize;
use std::sync::Arc;

use crate::events::EventLog;
use crate::websocket::WebSocketState;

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
    pub proposed_amendment: Option<String>,
}

/// POST /api/elicitation request body
#[derive(Debug, Deserialize)]
pub struct ElicitationDecisionRequest {
    pub server_name: String,
    #[serde(alias = "id")]
    pub request_id: RequestId,
    pub decision: ElicitationAction,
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
    State(state): State<Arc<AppState>>,
    Json(req): Json<InputRequest>,
) -> impl IntoResponse {
    log::debug!("API: Received input: {}", req.content);

    let ws_state = match &state.ws_state {
        Some(ws) => ws,
        None => {
            log::error!("No WebSocket state available for input handling");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ApiResponse {
                    success: false,
                    message: Some("Input handling not available".to_string()),
                }),
            );
        }
    };

    let content = req.content.trim().to_string();
    if content.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: Some("Input cannot be empty".to_string()),
            }),
        );
    }

    if let Err(e) = ws_state.send_op(Op::UserInput {
        items: vec![UserInput::Text {
            text: content.clone(),
        }],
    }) {
        log::error!("Failed to send input: {e}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse {
                success: false,
                message: Some(format!("Failed to send input: {e}")),
            }),
        );
    }

    if let Err(e) = ws_state.send_op(Op::AddToHistory { text: content }) {
        log::warn!("Failed to add input to history: {e}");
    }

    (
        StatusCode::ACCEPTED,
        Json(ApiResponse {
            success: true,
            message: None,
        }),
    )
}

/// POST /api/approvals - Approve or reject a tool call
pub async fn post_approval(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ApprovalRequest>,
) -> impl IntoResponse {
    log::debug!(
        "API: Received {:?} for tool call {} (reason: {:?})",
        req.decision,
        req.tool_call_id,
        req.reason
    );

    // Get WebSocket state for approval handling
    let ws_state = match &state.ws_state {
        Some(ws) => ws,
        None => {
            log::error!("No WebSocket state available for approval handling");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ApiResponse {
                    success: false,
                    message: Some("Approval handling not available".to_string()),
                }),
            );
        }
    };

    // Look up the pending approval to determine the type
    let pending = ws_state
        .pending_approvals
        .read()
        .await
        .get(&req.tool_call_id)
        .cloned();

    let approval = match pending {
        Some(a) => a,
        None => {
            log::warn!("No pending approval found for: {}", req.tool_call_id);
            return (
                StatusCode::NOT_FOUND,
                Json(ApiResponse {
                    success: false,
                    message: Some("No pending approval found".to_string()),
                }),
            );
        }
    };

    // Build the appropriate Op based on decision
    let op = match req.decision {
        ApprovalDecision::Approve => match approval.approval_type {
            crate::websocket::ApprovalType::Exec => Op::ExecApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Approved,
            },
            crate::websocket::ApprovalType::Patch => Op::PatchApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Approved,
            },
        },
        ApprovalDecision::ApproveAlways => {
            // Parse the proposed_amendment string into a command vector
            let amendment_str = req.proposed_amendment.unwrap_or_default();
            let command_tokens: Vec<String> = amendment_str
                .split_whitespace()
                .map(str::to_string)
                .collect();
            let amendment = codex_protocol::approvals::ExecPolicyAmendment::new(command_tokens);

            match approval.approval_type {
                crate::websocket::ApprovalType::Exec => Op::ExecApproval {
                    id: req.tool_call_id.clone(),
                    decision: ReviewDecision::ApprovedExecpolicyAmendment {
                        proposed_execpolicy_amendment: amendment,
                    },
                },
                crate::websocket::ApprovalType::Patch => Op::PatchApproval {
                    id: req.tool_call_id.clone(),
                    decision: ReviewDecision::ApprovedExecpolicyAmendment {
                        proposed_execpolicy_amendment: amendment,
                    },
                },
            }
        }
        ApprovalDecision::Reject => match approval.approval_type {
            crate::websocket::ApprovalType::Exec => Op::ExecApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Denied,
            },
            crate::websocket::ApprovalType::Patch => Op::PatchApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Denied,
            },
        },
        ApprovalDecision::Abort => match approval.approval_type {
            crate::websocket::ApprovalType::Exec => Op::ExecApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Abort,
            },
            crate::websocket::ApprovalType::Patch => Op::PatchApproval {
                id: req.tool_call_id.clone(),
                decision: ReviewDecision::Abort,
            },
        },
    };

    // Send the operation to Codex
    if let Err(e) = ws_state.send_op(op) {
        log::error!("Failed to send approval: {e}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse {
                success: false,
                message: Some(format!("Failed to send approval: {e}")),
            }),
        );
    }

    // Remove from pending approvals
    ws_state
        .pending_approvals
        .write()
        .await
        .remove(&req.tool_call_id);

    (
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            message: None,
        }),
    )
}

/// POST /api/elicitation - Resolve MCP elicitation request
pub async fn post_elicitation(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ElicitationDecisionRequest>,
) -> impl IntoResponse {
    log::debug!(
        "API: Received elicitation decision {decision:?} for {server_name} ({request_id:?})",
        decision = req.decision,
        server_name = req.server_name,
        request_id = req.request_id
    );

    let ws_state = match &state.ws_state {
        Some(ws) => ws,
        None => {
            log::error!("No WebSocket state available for elicitation handling");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ApiResponse {
                    success: false,
                    message: Some("Elicitation handling not available".to_string()),
                }),
            );
        }
    };

    if let Err(e) = ws_state.send_op(Op::ResolveElicitation {
        server_name: req.server_name,
        request_id: req.request_id,
        decision: req.decision,
    }) {
        log::error!("Failed to send elicitation decision: {e}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse {
                success: false,
                message: Some(format!("Failed to send elicitation decision: {e}")),
            }),
        );
    }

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
    let events = match &state.ws_state {
        Some(ws_state) => ws_state.event_log().get_since(since_seq).await,
        None => state.event_log.get_since(since_seq).await,
    };

    Json(events)
}

/// Shared application state for API handlers
pub struct AppState {
    pub session_id: String,
    pub workspace: String,
    pub event_log: EventLog,
    /// Optional reference to WebSocket state for approval handling
    pub ws_state: Option<Arc<WebSocketState>>,
}

impl AppState {
    pub fn new(session_id: String, workspace: String) -> Self {
        Self {
            session_id,
            workspace,
            event_log: EventLog::new(1000),
            ws_state: None,
        }
    }

    /// Create app state with WebSocket state for approval handling
    pub fn with_ws_state(
        session_id: String,
        workspace: String,
        ws_state: Arc<WebSocketState>,
    ) -> Self {
        Self {
            session_id,
            workspace,
            event_log: EventLog::new(1000),
            ws_state: Some(ws_state),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_approval_decision_serialization() {
        let approve = serde_json::to_string(&ApprovalDecision::Approve).unwrap();
        eprintln!("Approve: {approve}");
        assert_eq!(approve, "\"approve\"");

        let approve_always = serde_json::to_string(&ApprovalDecision::ApproveAlways).unwrap();
        eprintln!("ApproveAlways: {approve_always}");
        assert_eq!(approve_always, "\"approve_always\"");

        let reject = serde_json::to_string(&ApprovalDecision::Reject).unwrap();
        eprintln!("Reject: {reject}");
        assert_eq!(reject, "\"reject\"");

        let abort = serde_json::to_string(&ApprovalDecision::Abort).unwrap();
        eprintln!("Abort: {abort}");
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
