//! WebSocket handler for real-time event streaming

use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use codex_protocol::client_message::{ClientMessage, ClientMessageResponse};
use codex_protocol::protocol::{Op, ReviewDecision};
use codex_protocol::user_input::UserInput;
use futures::{SinkExt, StreamExt};
use tokio::sync::{broadcast, mpsc, RwLock};

use crate::events::ServerEvent;

/// Type of pending approval
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalType {
    /// Command execution approval
    Exec,
    /// Patch application approval
    Patch,
}

/// Pending approval entry
#[derive(Debug, Clone)]
pub struct PendingApproval {
    /// Type of approval
    pub approval_type: ApprovalType,
    /// Call ID for correlation
    pub call_id: String,
}

/// Shared state for WebSocket connections
pub struct WebSocketState {
    /// Broadcast channel for server events
    pub event_tx: broadcast::Sender<ServerEvent>,
    /// Optional channel for sending operations to Codex
    pub op_tx: Option<mpsc::UnboundedSender<Op>>,
    /// Pending approvals awaiting user decision
    pub pending_approvals: Arc<RwLock<HashMap<String, PendingApproval>>>,
}

impl WebSocketState {
    /// Create a new WebSocket state with event broadcast channel
    pub fn new() -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self {
            event_tx,
            op_tx: None,
            pending_approvals: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Create WebSocket state with Op channel for Codex integration
    pub fn with_op_channel(op_tx: mpsc::UnboundedSender<Op>) -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self {
            event_tx,
            op_tx: Some(op_tx),
            pending_approvals: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Get a receiver for server events
    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.event_tx.subscribe()
    }

    /// Broadcast an event to all connected clients
    pub fn broadcast(&self, event: ServerEvent) {
        eprintln!("[codex-web] Broadcasting event: {:?}", event.payload);
        // Ignore send errors (no receivers)
        let _ = self.event_tx.send(event);
    }

    /// Register a pending approval
    pub async fn add_pending_approval(&self, call_id: String, approval_type: ApprovalType) {
        self.pending_approvals.write().await.insert(
            call_id.clone(),
            PendingApproval {
                approval_type,
                call_id,
            },
        );
    }

    /// Send an operation to Codex
    pub fn send_op(&self, op: Op) -> Result<(), String> {
        if let Some(ref tx) = self.op_tx {
            tx.send(op).map_err(|e| format!("Failed to send op: {}", e))
        } else {
            Err("No Codex session connected".to_string())
        }
    }
}

impl Default for WebSocketState {
    fn default() -> Self {
        Self::new()
    }
}

/// WebSocket upgrade handler
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<WebSocketState>>,
) -> impl IntoResponse {
    eprintln!("[codex-web] WebSocket upgrade request");
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

/// Handle a WebSocket connection
async fn handle_socket(socket: WebSocket, state: Arc<WebSocketState>) {
    eprintln!("[codex-web] WebSocket connection established");
    let (mut sender, mut receiver) = socket.split();
    let mut event_rx = state.subscribe();

    // Spawn task to forward events to client
    let send_task = tokio::spawn(async move {
        while let Ok(event) = event_rx.recv().await {
            let json = match serde_json::to_string(&event) {
                Ok(j) => j,
                Err(e) => {
                    eprintln!("[codex-web] Failed to serialize event: {}", e);
                    continue;
                }
            };

            if sender.send(Message::Text(json.into())).await.is_err() {
                break;
            }
        }
    });

    // Handle incoming messages from client
    let state_for_recv = Arc::clone(&state);
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(text) => {
                    if let Err(e) = handle_client_message(&text, &state_for_recv).await {
                        eprintln!("[codex-web] Failed to handle client message: {}", e);
                    }
                }
                Message::Binary(_) => {
                    eprintln!("[codex-web] Received binary message, ignoring");
                }
                Message::Ping(_) | Message::Pong(_) => {
                    // Handled automatically by axum
                }
                Message::Close(_) => {
                    break;
                }
            }
        }
    });

    // Wait for either task to finish
    tokio::select! {
        _ = send_task => {}
        _ = recv_task => {}
    }

    eprintln!("[codex-web] WebSocket connection closed");
}

/// Handle a client message
async fn handle_client_message(
    text: &str,
    state: &Arc<WebSocketState>,
) -> Result<ClientMessageResponse, String> {
    let msg: ClientMessage =
        serde_json::from_str(text).map_err(|e| format!("Invalid JSON: {}", e))?;

    match msg {
        ClientMessage::Input { content } => {
            eprintln!("[codex-web] Received input from client: {}", content);

            let op = Op::UserInput {
                items: vec![UserInput::Text { text: content }],
            };

            if let Err(e) = state.send_op(op) {
                eprintln!("[codex-web] Failed to send input: {}", e);
                return Err(e);
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Approve { tool_call_id } => {
            eprintln!("[codex-web] Received approval for tool call: {}", tool_call_id);

            // Look up the pending approval to determine the type
            let pending = state.pending_approvals.read().await.get(&tool_call_id).cloned();

            if let Some(approval) = pending {
                let op = match approval.approval_type {
                    ApprovalType::Exec => Op::ExecApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Approved,
                    },
                    ApprovalType::Patch => Op::PatchApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Approved,
                    },
                };

                if let Err(e) = state.send_op(op) {
                    eprintln!("[codex-web] Failed to send approval: {}", e);
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                eprintln!("[codex-web] No pending approval found for: {}", tool_call_id);
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Reject {
            tool_call_id,
            reason,
        } => {
            eprintln!(
                "[codex-web] Received rejection for tool call: {} (reason: {:?})",
                tool_call_id, reason
            );

            // Look up the pending approval to determine the type
            let pending = state.pending_approvals.read().await.get(&tool_call_id).cloned();

            if let Some(approval) = pending {
                let op = match approval.approval_type {
                    ApprovalType::Exec => Op::ExecApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Denied,
                    },
                    ApprovalType::Patch => Op::PatchApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Denied,
                    },
                };

                if let Err(e) = state.send_op(op) {
                    eprintln!("[codex-web] Failed to send rejection: {}", e);
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                eprintln!("[codex-web] No pending approval found for: {}", tool_call_id);
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Ping => Ok(ClientMessageResponse::Pong),
    }
}
