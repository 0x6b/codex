//! Codex Serve - Web server orchestration for remote Codex access
//!
//! This crate provides high-level abstractions for managing web server
//! sessions that allow remote clients (e.g., mobile devices) to interact
//! with a running Codex instance.
//!
//! ## Overview
//!
//! The main abstraction is `ServeSession`, which encapsulates:
//! - Web server lifecycle management
//! - WebSocket state for real-time event broadcasting
//! - Event sequence numbering
//! - Integration with Codex via operation channels
//!
//! ## Example
//!
//! ```no_run
//! use codex_serve::{ServeSession, ServeConfig};
//! use std::net::SocketAddr;
//! use tokio::sync::mpsc;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let (op_tx, _op_rx) = mpsc::unbounded_channel();
//!
//! let config = ServeConfig::new_local(
//!     "127.0.0.1:8080".parse::<SocketAddr>()?,
//!     "session-123".to_string(),
//!     "/workspace".to_string(),
//!     op_tx,
//! );
//!
//! let session = ServeSession::start(config).await?;
//! println!("Server running at {}", session.bound_addr());
//!
//! // Broadcast events to clients
//! // session.broadcast_event(&event, "session-123");
//!
//! // Stop when done
//! session.stop().await;
//! # Ok(())
//! # }
//! ```

mod config;
mod session;

pub use config::ServeConfig;
pub use config::ServeError;
pub use session::ServeSession;

// Re-export commonly used types from codex-web for convenience
pub use codex_web::Event;
pub use codex_web::EventEnvelope;
pub use codex_web::WebSocketState;
