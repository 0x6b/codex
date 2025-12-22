//! WebSocket handler for real-time event streaming

use std::sync::Arc;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use codex_protocol::client_message::{ClientMessage, ClientMessageResponse};
use futures::{SinkExt, StreamExt};
use tokio::sync::broadcast;

use crate::events::ServerEvent;

/// Shared state for WebSocket connections
#[derive(Clone)]
pub struct WebSocketState {
    /// Broadcast channel for server events
    pub event_tx: broadcast::Sender<ServerEvent>,
}

impl WebSocketState {
    /// Create a new WebSocket state with event broadcast channel
    pub fn new() -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self { event_tx }
    }

    /// Get a receiver for server events
    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.event_tx.subscribe()
    }

    /// Broadcast an event to all connected clients
    pub fn broadcast(&self, event: ServerEvent) {
        log::debug!("Broadcasting event: {:?}", event);
        // Ignore send errors (no receivers)
        let _ = self.event_tx.send(event);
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
                    log::error!("Failed to serialize event: {}", e);
                    continue;
                }
            };

            if sender.send(Message::Text(json.into())).await.is_err() {
                break;
            }
        }
    });

    // Handle incoming messages from client
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(text) => {
                    if let Err(e) = handle_client_message(&text).await {
                        log::warn!("Failed to handle client message: {}", e);
                    }
                }
                Message::Binary(_) => {
                    log::warn!("Received binary message, ignoring");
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
async fn handle_client_message(text: &str) -> Result<ClientMessageResponse, String> {
    let msg: ClientMessage =
        serde_json::from_str(text).map_err(|e| format!("Invalid JSON: {}", e))?;

    match msg {
        ClientMessage::Input { content } => {
            log::info!("Received input from client: {}", content);
            // TODO: Route to Codex input handler
            Ok(ClientMessageResponse::Accepted { id: None })
        }
        ClientMessage::Approve { tool_call_id } => {
            log::info!("Received approval for tool call: {}", tool_call_id);
            // TODO: Route to approval handler
            Ok(ClientMessageResponse::Accepted { id: None })
        }
        ClientMessage::Reject {
            tool_call_id,
            reason,
        } => {
            log::info!(
                "Received rejection for tool call: {} (reason: {:?})",
                tool_call_id,
                reason
            );
            // TODO: Route to rejection handler
            Ok(ClientMessageResponse::Accepted { id: None })
        }
        ClientMessage::Ping => Ok(ClientMessageResponse::Pong),
    }
}
