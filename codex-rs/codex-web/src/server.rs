//! Web server implementation

use std::net::SocketAddr;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::Response;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::routing::post;
use include_dir::Dir;
use include_dir::include_dir;
use tokio::net::TcpListener;

use codex_protocol::protocol::Op;
use tokio::sync::mpsc;

use crate::WebServerConfig;
use crate::WebServerError;
use crate::api::AppState;
use crate::api::{self};
use crate::websocket::WebSocketState;
use crate::websocket::ws_handler;

/// Embedded static files
static STATIC_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/static");

/// Path to static files directory (for local development mode)
/// This is set at compile time and used when allow_localhost is true
static STATIC_DIR_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/static");

/// State for static file serving
#[derive(Clone)]
pub struct StaticFileState {
    /// Whether to serve from filesystem (true) or embedded (false)
    pub use_filesystem: bool,
    /// Path to static files directory (only used when use_filesystem is true)
    pub static_dir_path: PathBuf,
}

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
        let app_state = Arc::new(AppState::with_ws_state(
            session_id,
            workspace,
            Arc::clone(&ws_state),
        ));

        log::info!(
            "Web server bound to {bind_addr}",
            bind_addr = config.bind_addr
        );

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
        let app_state = Arc::new(AppState::with_ws_state(
            session_id,
            workspace,
            Arc::clone(&ws_state),
        ));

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

        let app_state = Arc::new(AppState::with_ws_state(
            session_id,
            workspace,
            Arc::clone(&ws_state),
        ));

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
        // Determine if we should serve from filesystem (localhost mode for dev iteration)
        let use_filesystem = self.config.allow_localhost;
        if use_filesystem {
            log::info!("Local mode: serving static files from filesystem at {STATIC_DIR_PATH}");
        }

        let static_state = StaticFileState {
            use_filesystem,
            static_dir_path: PathBuf::from(STATIC_DIR_PATH),
        };

        let app = create_router(self.ws_state, self.app_state, static_state);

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

    // Allow unspecified (0.0.0.0) only in tunnel mode where WireGuard provides security
    if ip.is_unspecified() {
        if config.allow_unspecified {
            log::info!("Binding to 0.0.0.0 (tunnel mode - WireGuard provides security)");
            return Ok(());
        }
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
fn create_router(
    ws_state: Arc<WebSocketState>,
    app_state: Arc<AppState>,
    static_state: StaticFileState,
) -> Router {
    // WebSocket routes (different state type)
    let ws_routes = Router::new()
        .route("/ws", get(ws_handler))
        .with_state(Arc::clone(&ws_state));

    // API routes
    let api_routes = Router::new()
        .route("/api/input", post(api::post_input))
        .route("/api/approvals", post(api::post_approval))
        .route("/api/elicitation", post(api::post_elicitation))
        .route("/api/session", get(api::get_session))
        .route("/api/transcript", get(api::get_transcript))
        .with_state(app_state);

    // Static file routes
    let static_routes = Router::new()
        .route("/", get(serve_index))
        .route("/{*path}", get(serve_static))
        .with_state(static_state);

    Router::new()
        .merge(ws_routes)
        .merge(api_routes)
        .merge(static_routes)
}

/// Serve index.html
async fn serve_index(State(state): State<StaticFileState>) -> impl IntoResponse {
    log::info!("HTTP GET /");
    serve_file("index.html", &state)
}

/// Serve static files
async fn serve_static(
    State(state): State<StaticFileState>,
    axum::extract::Path(path): axum::extract::Path<String>,
) -> impl IntoResponse {
    log::info!("HTTP GET /{path}");
    serve_file(&path, &state)
}

/// Serve a file from embedded or filesystem depending on mode
fn serve_file(path: &str, state: &StaticFileState) -> Response<Body> {
    if state.use_filesystem {
        let response = serve_file_from_filesystem(path, &state.static_dir_path);
        if response.status() != StatusCode::NOT_FOUND {
            return response;
        }
    }
    serve_file_from_embedded(path)
}

/// Serve a file from the filesystem (local development mode)
fn serve_file_from_filesystem(path: &str, base_dir: &Path) -> Response<Body> {
    let file_path = base_dir.join(path);

    // Security: ensure path doesn't escape the static directory
    let canonical_base = match base_dir.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            log::error!("Static dir not found: {}", base_dir.display());
            return not_found();
        }
    };

    match file_path.canonicalize() {
        Ok(canonical) => {
            if !canonical.starts_with(&canonical_base) {
                log::warn!("Path escape attempt: {path}");
                return not_found();
            }

            match std::fs::read(&canonical) {
                Ok(contents) => {
                    let mime = mime_guess::from_path(path).first_or_octet_stream();
                    log::debug!(
                        "Serving {path} from filesystem ({} bytes, {mime})",
                        contents.len()
                    );
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, mime.as_ref())
                        .header(header::CACHE_CONTROL, "no-cache") // Disable caching for dev
                        .body(Body::from(contents))
                        .unwrap_or_else(|_| not_found())
                }
                Err(e) => {
                    log::debug!("Failed to read file {path}: {e}");
                    not_found()
                }
            }
        }
        Err(_) => {
            log::debug!("File not found: {path}");
            not_found()
        }
    }
}

/// Serve a file from the embedded static directory
fn serve_file_from_embedded(path: &str) -> Response<Body> {
    match STATIC_DIR.get_file(path) {
        Some(file) => {
            let contents = file.contents();
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            log::debug!(
                "Serving {path} from embedded ({} bytes, {mime})",
                contents.len()
            );
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .body(Body::from(contents))
                .unwrap_or_else(|_| not_found())
        }
        None => {
            log::debug!("File not found in embedded: {path}");
            not_found()
        }
    }
}

fn not_found() -> Response<Body> {
    let mut response = Response::new(Body::from("Not Found"));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;
    use std::net::Ipv4Addr;
    use std::net::Ipv6Addr;

    // Tests for is_private_ip()
    mod is_private_ip_tests {
        use super::*;

        #[test]
        fn test_private_10_network() {
            // 10.0.0.0/8 range (includes WireGuard default)
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(10, 255, 255, 254))));
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(10, 13, 13, 1)))); // WireGuard typical
        }

        #[test]
        fn test_private_172_network() {
            // 172.16.0.0/12 range
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1))));
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(172, 31, 255, 254))));
        }

        #[test]
        fn test_private_192_network() {
            // 192.168.0.0/16 range
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1))));
            assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(
                192, 168, 255, 254
            ))));
        }

        #[test]
        fn test_public_ips() {
            // Public IPs should not be considered private
            assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))); // Google DNS
            assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)))); // Cloudflare DNS
            assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(44, 55, 66, 77)))); // Random public
        }

        #[test]
        fn test_loopback_not_private() {
            // Loopback is not considered private by this function
            assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        }

        #[test]
        fn test_ipv6_not_private() {
            // IPv6 addresses are not handled (returns false)
            assert!(!is_private_ip(&IpAddr::V6(Ipv6Addr::new(
                0xfe80, 0, 0, 0, 0, 0, 0, 1
            ))));
            assert!(!is_private_ip(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
        }
    }

    // Tests for validate_bind_address()
    mod validate_bind_address_tests {
        use super::*;

        #[test]
        fn test_reject_unspecified_ipv4() {
            // 0.0.0.0 should always be rejected
            let config =
                WebServerConfig::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_err());
            assert!(matches!(result, Err(WebServerError::InvalidBindAddress(_))));
            if let Err(WebServerError::InvalidBindAddress(msg)) = result {
                assert!(msg.contains("0.0.0.0"));
                assert!(msg.contains("security"));
            }
        }

        #[test]
        fn test_reject_unspecified_ipv6() {
            // :: should always be rejected
            let config =
                WebServerConfig::new(SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_err());
            assert!(matches!(result, Err(WebServerError::InvalidBindAddress(_))));
        }

        #[test]
        fn test_reject_loopback_without_flag() {
            // 127.0.0.1 should be rejected without allow_localhost
            let config =
                WebServerConfig::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_err());
            assert!(matches!(result, Err(WebServerError::InvalidBindAddress(_))));
            if let Err(WebServerError::InvalidBindAddress(msg)) = result {
                assert!(msg.contains("loopback"));
                assert!(msg.contains("--local"));
            }
        }

        #[test]
        fn test_allow_loopback_with_flag() {
            // 127.0.0.1 should be accepted with allow_localhost
            let config =
                WebServerConfig::new_local(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }

        #[test]
        fn test_allow_loopback_ipv6_with_flag() {
            // ::1 should be accepted with allow_localhost
            let config =
                WebServerConfig::new_local(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }

        #[test]
        fn test_allow_private_ip_10_network() {
            // 10.x.x.x should be accepted (WireGuard typical)
            let config = WebServerConfig::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(10, 13, 13, 1)),
                8080,
            ));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }

        #[test]
        fn test_allow_private_ip_172_network() {
            // 172.16.x.x should be accepted
            let config = WebServerConfig::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
                8080,
            ));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }

        #[test]
        fn test_allow_private_ip_192_network() {
            // 192.168.x.x should be accepted
            let config = WebServerConfig::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
                8080,
            ));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }

        #[test]
        fn test_allow_public_ip_with_warning() {
            // Public IPs should be allowed but logged as a warning
            // (we can't test the log output here, just that it succeeds)
            let config =
                WebServerConfig::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 8080));
            let result = validate_bind_address(&config);
            assert!(result.is_ok());
        }
    }

    // Integration-style tests for server creation
    mod server_tests {
        use super::*;

        #[tokio::test]
        async fn test_bind_rejects_invalid_address() {
            let config = WebServerConfig::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                0, // use port 0 for OS to assign
            ));
            let result =
                WebServer::bind(config, "test-session".to_string(), "/tmp".to_string()).await;
            assert!(result.is_err());
        }

        #[tokio::test]
        async fn test_bind_succeeds_with_localhost_flag() {
            let config = WebServerConfig::new_local(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                0, // use port 0 for OS to assign
            ));
            let result =
                WebServer::bind(config, "test-session".to_string(), "/tmp".to_string()).await;
            assert!(result.is_ok());

            // Verify we can get the bound address
            if let Ok(server) = result {
                let addr = server.local_addr();
                assert!(addr.is_ok());
            }
        }

        #[tokio::test]
        async fn test_bind_succeeds_with_private_ip() {
            // Try to bind to 127.0.0.1 with allow_localhost for testing
            // (we can't test actual private IPs without network setup)
            let config =
                WebServerConfig::new_local(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
            let result =
                WebServer::bind(config, "test-session".to_string(), "/tmp".to_string()).await;
            assert!(result.is_ok());
        }

        #[tokio::test]
        async fn test_ws_state_accessible() {
            let config =
                WebServerConfig::new_local(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
            let server = WebServer::bind(config, "test-session".to_string(), "/tmp".to_string())
                .await
                .expect("Failed to create server");

            // Verify we can access the WebSocket state
            let ws_state = server.ws_state();
            assert!(Arc::strong_count(&ws_state) >= 2); // At least server + our clone
        }

        #[tokio::test]
        async fn test_app_state_accessible() {
            let config =
                WebServerConfig::new_local(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
            let server = WebServer::bind(config, "test-session".to_string(), "/tmp".to_string())
                .await
                .expect("Failed to create server");

            // Verify we can access the app state
            let app_state = server.app_state();
            assert!(Arc::strong_count(&app_state) >= 2); // At least server + our clone
        }
    }
}
