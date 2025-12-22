//! Web server implementation

use std::net::SocketAddr;
use std::sync::Arc;

use axum::routing::get;
use axum::Router;
use tokio::net::TcpListener;

use crate::websocket::{ws_handler, WebSocketState};
use crate::{WebServerConfig, WebServerError};

/// Web server for Codex serve mode
pub struct WebServer {
    config: WebServerConfig,
    listener: TcpListener,
    ws_state: Arc<WebSocketState>,
}

impl WebServer {
    /// Create and bind a new web server
    ///
    /// # Arguments
    ///
    /// * `config` - Server configuration
    ///
    /// # Errors
    ///
    /// Returns error if binding fails or address is invalid.
    pub async fn bind(config: WebServerConfig) -> Result<Self, WebServerError> {
        // Validate bind address (security: only allow WireGuard interface)
        validate_bind_address(&config.bind_addr)?;

        let listener = TcpListener::bind(config.bind_addr)
            .await
            .map_err(|e| WebServerError::BindFailed(e.to_string()))?;

        let ws_state = Arc::new(WebSocketState::new());

        log::info!("Web server bound to {}", config.bind_addr);

        Ok(Self {
            config,
            listener,
            ws_state,
        })
    }

    /// Get the WebSocket state for broadcasting events
    pub fn ws_state(&self) -> Arc<WebSocketState> {
        Arc::clone(&self.ws_state)
    }

    /// Get the local address the server is bound to
    pub fn local_addr(&self) -> Result<SocketAddr, WebServerError> {
        self.listener
            .local_addr()
            .map_err(|e| WebServerError::ServerError(e.to_string()))
    }

    /// Run the web server
    ///
    /// This method blocks until the server is shut down.
    pub async fn run(self) -> Result<(), WebServerError> {
        let app = create_router(self.ws_state);

        log::info!("Starting web server on {}", self.config.bind_addr);

        axum::serve(self.listener, app)
            .await
            .map_err(|e| WebServerError::ServerError(e.to_string()))?;

        Ok(())
    }
}

/// Validate that the bind address is safe (WireGuard interface only)
fn validate_bind_address(addr: &SocketAddr) -> Result<(), WebServerError> {
    let ip = addr.ip();

    // Reject unspecified (0.0.0.0)
    if ip.is_unspecified() {
        return Err(WebServerError::InvalidBindAddress(
            "binding to 0.0.0.0 is not allowed (security)".to_string(),
        ));
    }

    // Reject loopback (127.0.0.1)
    if ip.is_loopback() {
        return Err(WebServerError::InvalidBindAddress(
            "binding to loopback is not allowed (use WireGuard interface IP)".to_string(),
        ));
    }

    // Warn if not a private address (unusual for WireGuard)
    if !is_private_ip(&ip) {
        log::warn!(
            "Binding to non-private IP {}. Ensure this is intentional.",
            ip
        );
    }

    Ok(())
}

/// Check if an IP is in a private range
fn is_private_ip(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ipv4) => {
            ipv4.is_private() || ipv4.octets()[0] == 10 // 10.x.x.x (includes WG default)
        }
        std::net::IpAddr::V6(_) => false, // Not handling IPv6 for now
    }
}

/// Create the axum router with all routes
fn create_router(ws_state: Arc<WebSocketState>) -> Router {
    // TODO: Add routes in subsequent steps
    // - POST /api/input - Send input
    // - POST /api/approvals - Approve/reject tool calls
    // - GET /api/session - Session info
    // - GET /api/transcript - Event history
    // - GET / - Static web UI

    Router::new()
        .route("/ws", get(ws_handler))
        .with_state(ws_state)
}
