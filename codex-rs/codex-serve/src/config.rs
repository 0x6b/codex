//! Configuration and error types for the serve session

use codex_protocol::protocol::Op;
use std::net::SocketAddr;
use thiserror::Error;
use tokio::sync::mpsc;

/// Configuration for starting a serve session
#[derive(Debug, Clone)]
pub struct ServeConfig {
    /// Address to bind the web server to
    pub bind_addr: SocketAddr,
    /// Allow binding to localhost (for local development)
    pub allow_localhost: bool,
    /// Session identifier
    pub session_id: String,
    /// Workspace directory path
    pub workspace: String,
    /// Channel for sending operations to Codex
    pub op_tx: mpsc::UnboundedSender<Op>,
}

impl ServeConfig {
    /// Create a new serve configuration
    pub fn new(
        bind_addr: SocketAddr,
        allow_localhost: bool,
        session_id: String,
        workspace: String,
        op_tx: mpsc::UnboundedSender<Op>,
    ) -> Self {
        Self {
            bind_addr,
            allow_localhost,
            session_id,
            workspace,
            op_tx,
        }
    }

    /// Create a configuration for local serving (localhost)
    pub fn new_local(
        bind_addr: SocketAddr,
        session_id: String,
        workspace: String,
        op_tx: mpsc::UnboundedSender<Op>,
    ) -> Self {
        Self::new(bind_addr, true, session_id, workspace, op_tx)
    }

    /// Create a configuration for tunnel serving (WireGuard interface)
    pub fn new_tunnel(
        bind_addr: SocketAddr,
        session_id: String,
        workspace: String,
        op_tx: mpsc::UnboundedSender<Op>,
    ) -> Self {
        Self::new(bind_addr, false, session_id, workspace, op_tx)
    }
}

/// Errors that can occur during serve session operations
#[derive(Debug, Error)]
pub enum ServeError {
    /// Failed to start web server
    #[error("failed to start web server: {0}")]
    StartFailed(String),

    /// Web server error
    #[error("web server error: {0}")]
    WebServerError(#[from] codex_web::WebServerError),

    /// Invalid configuration
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Session already running
    #[error("serve session is already running")]
    AlreadyRunning,
}
