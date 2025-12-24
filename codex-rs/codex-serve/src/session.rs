//! Serve session orchestration and lifecycle management

use codex_protocol::protocol::EventMsg;
use codex_web::WebServer;
use codex_web::WebServerConfig;
use codex_web::WebSocketState;
use codex_web::map_event_msg;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use tokio::task::JoinHandle;

use crate::config::ServeConfig;
use crate::config::ServeError;

/// A running serve session that manages the web server lifecycle
/// and event broadcasting to connected clients
pub struct ServeSession {
    /// Shared WebSocket state for event broadcasting
    ws_state: Arc<WebSocketState>,
    /// Handle to the running web server task
    server_handle: JoinHandle<()>,
    /// Sequence counter for web events
    event_seq: AtomicU64,
    /// Bound address of the server (for logging/display)
    bound_addr: std::net::SocketAddr,
}

impl ServeSession {
    /// Start a new serve session with the given configuration
    ///
    /// This will:
    /// - Create a shared WebSocket state with the provided op channel
    /// - Spawn a web server in the background
    /// - Return a ServeSession for managing the session lifecycle
    ///
    /// # Errors
    ///
    /// Returns `ServeError` if the web server fails to bind or start
    pub async fn start(config: ServeConfig) -> Result<Self, ServeError> {
        // Initialize file logging for web server (/tmp/codex-web.log)
        codex_web::init_file_logging();

        tracing::info!(
            "Starting serve session: session_id={}, workspace={}, bind_addr={}",
            config.session_id,
            config.workspace,
            config.bind_addr
        );

        // Create shared WebSocket state with the op channel
        let ws_state = Arc::new(WebSocketState::with_op_channel(config.op_tx));

        // Create web server configuration
        let web_config = if config.allow_localhost {
            WebServerConfig::new_local(config.bind_addr)
        } else if config.allow_unspecified {
            WebServerConfig::new_tunnel(config.bind_addr)
        } else {
            WebServerConfig::new(config.bind_addr)
        };

        // Bind the web server
        let server = WebServer::bind_with_shared_state(
            web_config,
            config.session_id.clone(),
            config.workspace.clone(),
            Arc::clone(&ws_state),
        )
        .await?;

        let bound_addr = server.local_addr().unwrap_or(config.bind_addr);

        tracing::info!("Web server bound to {}", bound_addr);

        // Spawn the server in the background
        let server_handle = tokio::spawn(async move {
            if let Err(e) = server.run().await {
                tracing::error!("Web server error: {}", e);
            }
        });

        Ok(Self {
            ws_state,
            server_handle,
            event_seq: AtomicU64::new(0),
            bound_addr,
        })
    }

    /// Get the WebSocket state for direct access if needed
    pub fn ws_state(&self) -> Arc<WebSocketState> {
        Arc::clone(&self.ws_state)
    }

    /// Get the bound address of the web server
    pub fn bound_addr(&self) -> std::net::SocketAddr {
        self.bound_addr
    }

    /// Broadcast a Codex event to all connected web clients
    ///
    /// This will:
    /// - Map the EventMsg to a web-compatible event envelope
    /// - Assign a sequence number
    /// - Broadcast to all connected WebSocket clients
    pub fn broadcast_event(&self, msg: &EventMsg, session_id: &str) {
        let mut seq = self.event_seq.load(Ordering::Relaxed);

        if let Some(envelope) = map_event_msg(msg, session_id, &mut seq) {
            self.event_seq.store(seq, Ordering::Relaxed);
            self.ws_state.broadcast(envelope);
        }
    }

    /// Stop the serve session
    ///
    /// This will abort the web server task and clean up resources.
    /// Note: This method consumes self, ensuring the session cannot be used after stopping.
    pub async fn stop(mut self) {
        tracing::info!("Stopping serve session at {}", self.bound_addr);
        self.server_handle.abort();

        // Wait for the server to finish shutting down
        // We need to use &mut self.server_handle to avoid moving out of self
        let _ = (&mut self.server_handle).await;

        tracing::info!("Serve session stopped");
    }

    /// Check if the server task is still running
    pub fn is_running(&self) -> bool {
        !self.server_handle.is_finished()
    }
}

impl Drop for ServeSession {
    fn drop(&mut self) {
        // Ensure the server is stopped when the session is dropped
        if !self.server_handle.is_finished() {
            tracing::debug!("ServeSession dropped, aborting web server task");
            self.server_handle.abort();
        }
    }
}

impl std::fmt::Debug for ServeSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServeSession")
            .field("bound_addr", &self.bound_addr)
            .field("event_seq", &self.event_seq)
            .field("is_running", &self.is_running())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_protocol::protocol::Op;
    use std::net::IpAddr;
    use std::net::Ipv4Addr;
    use std::net::SocketAddr;
    use tokio::sync::mpsc;

    /// Test that ServeSession can be started with local configuration
    #[tokio::test]
    async fn test_serve_session_start_local() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0), // Port 0 = OS assigns
            "test-session-123".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config).await;
        assert!(
            session.is_ok(),
            "Failed to start serve session: {:?}",
            session.err()
        );

        let session = session.unwrap();
        assert!(session.is_running(), "Server should be running after start");
        assert_eq!(session.bound_addr().ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));

        // Clean up
        session.stop().await;
    }

    /// Test that ServeSession properly stops and cleans up
    #[tokio::test]
    async fn test_serve_session_stop() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-stop".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");
        assert!(session.is_running());

        // Stop the session
        session.stop().await;

        // Note: We can't check is_running() after stop() because stop() consumes self.
        // The fact that stop() completes without panic is the success criteria.
    }

    /// Test that ServeSession is_running reflects server state
    #[tokio::test]
    async fn test_serve_session_is_running() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-running".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");

        // Should be running immediately after start
        assert!(session.is_running());

        session.stop().await;
    }

    /// Test that bound_addr returns the correct address
    #[tokio::test]
    async fn test_serve_session_bound_addr() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-addr".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");

        // Bound address should have localhost IP
        let addr = session.bound_addr();
        assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        // Port should be non-zero (OS assigned)
        assert!(addr.port() > 0);

        session.stop().await;
    }

    /// Test that ws_state can be accessed
    #[tokio::test]
    async fn test_serve_session_ws_state() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-ws".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");

        // Should be able to get ws_state
        let ws_state = session.ws_state();
        assert!(Arc::strong_count(&ws_state) >= 2); // At least session + our clone

        session.stop().await;
    }

    /// Test event broadcasting with sequence numbering
    #[tokio::test]
    async fn test_serve_session_broadcast_event() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let session_id = "test-session-broadcast".to_string();
        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            session_id.clone(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");

        // Create a test event using the EventMsg enum
        use codex_protocol::protocol::EventMsg;
        use codex_protocol::protocol::UserMessageEvent;
        let event = EventMsg::UserMessage(UserMessageEvent {
            message: "Test message".to_string(),
            images: None,
        });

        // Broadcast should not panic
        session.broadcast_event(&event, &session_id);

        // Broadcast multiple events to test sequence numbering
        session.broadcast_event(&event, &session_id);
        session.broadcast_event(&event, &session_id);

        session.stop().await;
    }

    /// Test that ServeSession can be created with tunnel configuration
    #[tokio::test]
    async fn test_serve_session_tunnel_config() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        // Use localhost for testing (tunnel mode would normally use WireGuard IP)
        let config = ServeConfig::new_tunnel(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-tunnel".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        // This will fail because tunnel mode doesn't allow localhost without the flag
        // That's the expected behavior - we're testing the config constructor exists
        assert!(!config.allow_localhost);
    }

    /// Test ServeSession Debug implementation
    #[tokio::test]
    async fn test_serve_session_debug() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-debug".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");

        // Debug formatting should work
        let debug_str = format!("{session:?}");
        assert!(debug_str.contains("ServeSession"));
        assert!(debug_str.contains("bound_addr"));
        assert!(debug_str.contains("is_running"));

        session.stop().await;
    }

    /// Test that Drop trait properly cleans up the server
    #[tokio::test]
    async fn test_serve_session_drop_cleanup() {
        let (op_tx, _op_rx) = mpsc::unbounded_channel::<Op>();

        let config = ServeConfig::new_local(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            "test-session-drop".to_string(),
            "/tmp/workspace".to_string(),
            op_tx,
        );

        let session = ServeSession::start(config)
            .await
            .expect("Failed to start session");
        assert!(session.is_running());

        // Drop the session (simulates going out of scope)
        drop(session);

        // Give a moment for cleanup
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        // Test passes if no panic occurs during drop
    }
}
