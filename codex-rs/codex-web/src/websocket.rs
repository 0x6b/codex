//! WebSocket handler for real-time event streaming

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use axum::extract::ws::Message;
use axum::extract::ws::WebSocket;
use axum::extract::ws::WebSocketUpgrade;
use axum::response::IntoResponse;
use codex_protocol::protocol::Op;
use codex_protocol::protocol::ReviewDecision;
use codex_protocol::user_input::UserInput;
use futures::SinkExt;
use futures::StreamExt;
use tokio::sync::RwLock;
use tokio::sync::broadcast;
use tokio::sync::mpsc;

use crate::client_message::ClientMessage;
use crate::client_message::ClientMessageResponse;
use crate::events::EventLog;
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
    /// Event log for transcript replay
    event_log: EventLog,
}

impl WebSocketState {
    /// Create a new WebSocket state with event broadcast channel
    pub fn new() -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self {
            event_tx,
            op_tx: None,
            pending_approvals: Arc::new(RwLock::new(HashMap::new())),
            event_log: EventLog::new(1000),
        }
    }

    /// Create WebSocket state with Op channel for Codex integration
    pub fn with_op_channel(op_tx: mpsc::UnboundedSender<Op>) -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self {
            event_tx,
            op_tx: Some(op_tx),
            pending_approvals: Arc::new(RwLock::new(HashMap::new())),
            event_log: EventLog::new(1000),
        }
    }

    /// Get a receiver for server events
    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.event_tx.subscribe()
    }

    /// Broadcast an event to all connected clients
    pub fn broadcast(&self, event: ServerEvent) {
        self.register_pending_approval(&event);
        // Send to broadcast channel immediately (sync)
        // Ignore send errors (no receivers)
        let _ = self.event_tx.send(event.clone());

        // Push to event log asynchronously (for transcript replay)
        let event_log = self.event_log.clone();
        tokio::spawn(async move {
            event_log.push(event).await;
        });
    }

    /// Get the event log for transcript queries
    pub fn event_log(&self) -> &EventLog {
        &self.event_log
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

    fn register_pending_approval(&self, event: &ServerEvent) {
        let (call_id, approval_type) = match &event.event {
            codex_protocol::protocol::EventMsg::ExecApprovalRequest(ev) => {
                (ev.call_id.clone(), ApprovalType::Exec)
            }
            codex_protocol::protocol::EventMsg::ApplyPatchApprovalRequest(ev) => {
                (ev.call_id.clone(), ApprovalType::Patch)
            }
            _ => return,
        };

        if let Ok(mut approvals) = self.pending_approvals.try_write() {
            approvals.insert(
                call_id.clone(),
                PendingApproval {
                    approval_type,
                    call_id,
                },
            );
        } else {
            let approvals = Arc::clone(&self.pending_approvals);
            tokio::spawn(async move {
                approvals.write().await.insert(
                    call_id.clone(),
                    PendingApproval {
                        approval_type,
                        call_id,
                    },
                );
            });
        }
    }

    /// Send an operation to Codex
    pub fn send_op(&self, op: Op) -> Result<(), String> {
        if let Some(ref tx) = self.op_tx {
            tx.send(op).map_err(|e| format!("Failed to send op: {e}"))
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
    log::debug!("WebSocket upgrade request");
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

/// Handle a WebSocket connection
async fn handle_socket(socket: WebSocket, state: Arc<WebSocketState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut event_rx = state.subscribe();

    // Spawn task to forward events to client
    let send_task = tokio::spawn(async move {
        while let Ok(event) = event_rx.recv().await {
            let json = match serde_json::to_string(&event) {
                Ok(j) => j,
                Err(e) => {
                    log::error!("Failed to serialize event: {e}");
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
                        log::error!("Failed to handle client message: {e}");
                    }
                }
                Message::Binary(_) => {
                    log::debug!("Received binary message, ignoring");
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

    log::info!("WebSocket connection closed");
}

/// Handle a client message
async fn handle_client_message(
    text: &str,
    state: &Arc<WebSocketState>,
) -> Result<ClientMessageResponse, String> {
    log::info!("Received WebSocket message: {} bytes", text.len());
    log::debug!("Message content: {text}");

    let msg: ClientMessage =
        serde_json::from_str(text).map_err(|e| format!("Invalid JSON: {e}"))?;

    match msg {
        ClientMessage::Input { content } => {
            log::debug!("Received input from client: {content}");

            let op = Op::UserInput {
                items: vec![UserInput::Text { text: content }],
            };

            if let Err(e) = state.send_op(op) {
                log::error!("Failed to send input: {e}");
                return Err(e);
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Interrupt => {
            log::debug!("Received interrupt from client");

            if let Err(e) = state.send_op(Op::Interrupt) {
                log::error!("Failed to send interrupt: {e}");
                return Err(e);
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Approve { tool_call_id } => {
            log::debug!("Received approval for tool call: {tool_call_id}");

            // Look up the pending approval to determine the type
            let pending = state
                .pending_approvals
                .read()
                .await
                .get(&tool_call_id)
                .cloned();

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
                    log::error!("Failed to send approval: {e}");
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                log::warn!("No pending approval found for: {tool_call_id}");
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Reject {
            tool_call_id,
            reason,
        } => {
            log::debug!("Received rejection for tool call: {tool_call_id} (reason: {reason:?})");

            // Look up the pending approval to determine the type
            let pending = state
                .pending_approvals
                .read()
                .await
                .get(&tool_call_id)
                .cloned();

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
                    log::error!("Failed to send rejection: {e}");
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                log::warn!("No pending approval found for: {tool_call_id}");
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::ApproveWithPolicy {
            tool_call_id,
            proposed_amendment,
        } => {
            log::debug!(
                "Received approve-with-policy for tool call: {tool_call_id} (amendment: {proposed_amendment})"
            );

            // Look up the pending approval to determine the type
            let pending = state
                .pending_approvals
                .read()
                .await
                .get(&tool_call_id)
                .cloned();

            if let Some(approval) = pending {
                // Parse the proposed_amendment string into a command vector
                // The string should be space-separated command tokens
                let command_tokens: Vec<String> = proposed_amendment
                    .split_whitespace()
                    .map(str::to_string)
                    .collect();

                let amendment = codex_protocol::approvals::ExecPolicyAmendment::new(command_tokens);

                let op = match approval.approval_type {
                    ApprovalType::Exec => Op::ExecApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::ApprovedExecpolicyAmendment {
                            proposed_execpolicy_amendment: amendment,
                        },
                    },
                    ApprovalType::Patch => Op::PatchApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::ApprovedExecpolicyAmendment {
                            proposed_execpolicy_amendment: amendment,
                        },
                    },
                };

                if let Err(e) = state.send_op(op) {
                    log::error!("Failed to send approve-with-policy: {e}");
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                log::warn!("No pending approval found for: {tool_call_id}");
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Abort {
            tool_call_id,
            reason,
        } => {
            log::debug!("Received abort for tool call: {tool_call_id} (reason: {reason:?})");

            // Look up the pending approval to determine the type
            let pending = state
                .pending_approvals
                .read()
                .await
                .get(&tool_call_id)
                .cloned();

            if let Some(approval) = pending {
                let op = match approval.approval_type {
                    ApprovalType::Exec => Op::ExecApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Abort,
                    },
                    ApprovalType::Patch => Op::PatchApproval {
                        id: tool_call_id.clone(),
                        decision: ReviewDecision::Abort,
                    },
                };

                if let Err(e) = state.send_op(op) {
                    log::error!("Failed to send abort: {e}");
                    return Err(e);
                }

                // Remove from pending
                state.pending_approvals.write().await.remove(&tool_call_id);
            } else {
                log::warn!("No pending approval found for: {tool_call_id}");
            }

            Ok(ClientMessageResponse::Accepted { id: None })
        }

        ClientMessage::Ping => Ok(ClientMessageResponse::Pong),
    }
}
