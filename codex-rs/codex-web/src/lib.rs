//! Codex Web Server for Serve Mode (Couch Mode)
//!
//! Provides a web interface for watching and interacting with Codex remotely.
//! Designed to be accessed over a WireGuard tunnel from a phone or tablet.
//!
//! ## Features
//!
//! - WebSocket event streaming for real-time updates
//! - REST API for input and approvals
//! - Mobile-friendly web UI
//! - Binds only to WireGuard interface (security)

use std::net::SocketAddr;
use std::sync::Once;

use thiserror::Error;

static INIT_LOGGING: Once = Once::new();

/// Initialize file logging for the web server (writes to /tmp/codex-web.log)
pub fn init_file_logging() {
    INIT_LOGGING.call_once(|| {
        if let Ok(log_file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/codex-web.log")
        {
            let _ = env_logger::Builder::new()
                .filter_level(log::LevelFilter::Debug)
                .target(env_logger::Target::Pipe(Box::new(log_file)))
                .format(|buf, record| {
                    use std::io::Write;
                    writeln!(
                        buf,
                        "{} [{}] {}",
                        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                        record.level(),
                        record.args()
                    )
                })
                .try_init();
        }
    });
}

mod api;
pub mod event_mapper;
pub mod events;
mod server;
mod websocket;

pub use api::AppState;
pub use api::EventLog;
pub use event_mapper::map_event_msg;
pub use events::Event;
pub use events::EventEnvelope;
pub use events::RedactedParams;
pub use events::ServerEvent;
pub use server::WebServer;
pub use websocket::ApprovalType;
pub use websocket::PendingApproval;
pub use websocket::WebSocketState;

/// Web server configuration
#[derive(Debug, Clone)]
pub struct WebServerConfig {
    /// Address to bind to (must be WireGuard interface IP unless allow_localhost is true)
    pub bind_addr: SocketAddr,
    /// Allow binding to localhost (for testing/development)
    pub allow_localhost: bool,
    /// Allow binding to 0.0.0.0 (for tunnel mode where WireGuard provides security)
    pub allow_unspecified: bool,
}

impl WebServerConfig {
    /// Create a new config with the given bind address
    pub fn new(bind_addr: SocketAddr) -> Self {
        Self {
            bind_addr,
            allow_localhost: false,
            allow_unspecified: false,
        }
    }

    /// Create a new config allowing localhost binding
    pub fn new_local(bind_addr: SocketAddr) -> Self {
        Self {
            bind_addr,
            allow_localhost: true,
            allow_unspecified: false,
        }
    }

    /// Create a new config for tunnel mode (allows 0.0.0.0 since WireGuard provides security)
    pub fn new_tunnel(bind_addr: SocketAddr) -> Self {
        Self {
            bind_addr,
            allow_localhost: false,
            allow_unspecified: true,
        }
    }
}

/// Web server errors
#[derive(Debug, Error)]
pub enum WebServerError {
    #[error("invalid bind address: {0}")]
    InvalidBindAddress(String),

    #[error("failed to bind: {0}")]
    BindFailed(String),

    #[error("server error: {0}")]
    ServerError(String),
}
