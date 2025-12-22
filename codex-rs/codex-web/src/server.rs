//! Web server implementation

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Response, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use include_dir::{Dir, include_dir};
use tokio::net::TcpListener;

use codex_protocol::protocol::Op;
use tokio::sync::mpsc;

use crate::api::{self, AppState};
use crate::websocket::{ws_handler, WebSocketState};
use crate::{WebServerConfig, WebServerError};

/// Embedded static files
static STATIC_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/static");

/// Web server for Codex serve mode
pub struct WebServer {
    config: WebServerConfig,
    listener: TcpListener,
    ws_state: Arc<WebSocketState>,
    app_state: Arc<AppState>,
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
    pub async fn bind(
        config: WebServerConfig,
        session_id: String,
        workspace: String,
    ) -> Result<Self, WebServerError> {
        // Validate bind address (security check)
        validate_bind_address(&config)?;

        let listener = TcpListener::bind(config.bind_addr)
            .await
            .map_err(|e| WebServerError::BindFailed(e.to_string()))?;

        let ws_state = Arc::new(WebSocketState::new());
        let app_state = Arc::new(AppState::new(session_id, workspace));

        log::info!("Web server bound to {bind_addr}", bind_addr = config.bind_addr);

        Ok(Self {
            config,
            listener,
            ws_state,
            app_state,
        })
    }

    /// Create and bind a new web server with Codex integration
    ///
    /// # Arguments
    ///
    /// * `config` - Server configuration
    /// * `session_id` - Session identifier
    /// * `workspace` - Workspace directory
    /// * `op_tx` - Channel for sending operations to Codex
    ///
    /// # Errors
    ///
    /// Returns error if binding fails or address is invalid.
    pub async fn bind_with_codex(
        config: WebServerConfig,
        session_id: String,
        workspace: String,
        op_tx: mpsc::UnboundedSender<Op>,
    ) -> Result<Self, WebServerError> {
        // Validate bind address (security check)
        validate_bind_address(&config)?;

        let listener = TcpListener::bind(config.bind_addr)
            .await
            .map_err(|e| WebServerError::BindFailed(e.to_string()))?;

        let ws_state = Arc::new(WebSocketState::with_op_channel(op_tx));
        let app_state = Arc::new(AppState::new(session_id, workspace));

        log::info!(
            "Web server bound to {bind_addr} (with Codex integration)",
            bind_addr = config.bind_addr
        );

        Ok(Self {
            config,
            listener,
            ws_state,
            app_state,
        })
    }

    /// Create and bind a new web server with a shared WebSocket state
    ///
    /// This variant allows the caller to provide their own WebSocketState,
    /// enabling event broadcasting from outside the server.
    ///
    /// # Arguments
    ///
    /// * `config` - Server configuration
    /// * `session_id` - Session identifier
    /// * `workspace` - Workspace directory
    /// * `ws_state` - Shared WebSocket state for event broadcasting
    ///
    /// # Errors
    ///
    /// Returns error if binding fails or address is invalid.
    pub async fn bind_with_shared_state(
        config: WebServerConfig,
        session_id: String,
        workspace: String,
        ws_state: Arc<WebSocketState>,
    ) -> Result<Self, WebServerError> {
        // Validate bind address (security check)
        validate_bind_address(&config)?;

        let listener = TcpListener::bind(config.bind_addr)
            .await
            .map_err(|e| WebServerError::BindFailed(e.to_string()))?;

        let app_state = Arc::new(AppState::new(session_id, workspace));

        log::info!(
            "Web server bound to {bind_addr} (with shared state)",
            bind_addr = config.bind_addr
        );

        Ok(Self {
            config,
            listener,
            ws_state,
            app_state,
        })
    }

    /// Get the WebSocket state for broadcasting events
    pub fn ws_state(&self) -> Arc<WebSocketState> {
        Arc::clone(&self.ws_state)
    }

    /// Get the app state for event logging
    pub fn app_state(&self) -> Arc<AppState> {
        Arc::clone(&self.app_state)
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
        let app = create_router(self.ws_state, self.app_state);

        log::info!(
            "Starting web server on {bind_addr}",
            bind_addr = self.config.bind_addr
        );

        axum::serve(self.listener, app)
            .await
            .map_err(|e| WebServerError::ServerError(e.to_string()))?;

        Ok(())
    }
}

/// Validate that the bind address is safe
fn validate_bind_address(config: &WebServerConfig) -> Result<(), WebServerError> {
    let ip = config.bind_addr.ip();

    // Reject unspecified (0.0.0.0)
    if ip.is_unspecified() {
        return Err(WebServerError::InvalidBindAddress(
            "binding to 0.0.0.0 is not allowed (security)".to_string(),
        ));
    }

    // Allow loopback if explicitly configured
    if ip.is_loopback() {
        if config.allow_localhost {
            log::info!("Binding to localhost (local mode enabled)");
            return Ok(());
        }
        return Err(WebServerError::InvalidBindAddress(
            "binding to loopback is not allowed (use --local flag or WireGuard interface IP)"
                .to_string(),
        ));
    }

    // Warn if not a private address (unusual for WireGuard)
    if !is_private_ip(&ip) {
        log::warn!("Binding to non-private IP {ip}. Ensure this is intentional.");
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
fn create_router(ws_state: Arc<WebSocketState>, app_state: Arc<AppState>) -> Router {
    // WebSocket routes (different state type)
    let ws_routes = Router::new()
        .route("/ws", get(ws_handler))
        .with_state(ws_state);

    // API routes
    let api_routes = Router::new()
        .route("/api/input", post(api::post_input))
        .route("/api/approvals", post(api::post_approval))
        .route("/api/session", get(api::get_session))
        .route("/api/transcript", get(api::get_transcript))
        .with_state(app_state);

    // Static file routes
    let static_routes = Router::new()
        .route("/", get(serve_index))
        .route("/{*path}", get(serve_static));

    Router::new()
        .merge(ws_routes)
        .merge(api_routes)
        .merge(static_routes)
}

/// Serve index.html
async fn serve_index() -> impl IntoResponse {
    log::debug!("HTTP GET /");
    serve_file("index.html")
}

/// Serve static files
async fn serve_static(axum::extract::Path(path): axum::extract::Path<String>) -> impl IntoResponse {
    log::debug!("HTTP GET /{path}");
    serve_file(&path)
}

/// Serve a file from the embedded static directory
fn serve_file(path: &str) -> Response<Body> {
    match STATIC_DIR.get_file(path) {
        Some(file) => {
            let contents = file.contents();
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            log::debug!("Serving {path} ({} bytes, {mime})", contents.len());
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .body(Body::from(contents))
                .unwrap_or_else(|_| not_found())
        }
        None => {
            log::debug!("File not found: {path}");
            not_found()
        }
    }
}

fn not_found() -> Response<Body> {
    let mut response = Response::new(Body::from("Not Found"));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}
