//! Serve mode extension for ChatWidget.
//!
//! This module encapsulates all serve-related state and logic to minimize
//! touch points with the upstream ChatWidget code, making rebasing easier.

use std::net::SocketAddr;

use codex_serve::ServeConfig;
use codex_serve::ServeSession;
use tokio::sync::mpsc::UnboundedSender;

use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::TunnelConfigView;
use codex_core::protocol::EventMsg;
use codex_core::protocol::Op;

/// Encapsulates all serve-related state.
#[derive(Default)]
pub(crate) struct ServeState {
    /// Last locally submitted message (for deduplication when syncing with web UI)
    last_local_submission: Option<String>,
    /// Active serve session (None if not serving)
    session: Option<ServeSession>,
    /// Pending tunnel info: (client_config, wg_ip) for showing popup after web server binds
    pending_tunnel_config: Option<(String, String)>,
    /// Active tunnel info: (client_config, web_url) for re-displaying the connection dialog
    active_tunnel_info: Option<(String, String)>,
}

impl ServeState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Check if a message is a duplicate of the last locally submitted message.
    pub fn is_duplicate(&self, message: &str) -> bool {
        self.last_local_submission
            .as_ref()
            .is_some_and(|last| last.trim() == message.trim())
    }

    /// Track a locally submitted message for deduplication.
    pub fn track_submission(&mut self, text: &str) {
        self.last_local_submission = Some(text.to_string());
    }

    /// Clear dedup tracking after processing.
    pub fn clear_submission_tracking(&mut self) {
        self.last_local_submission = None;
    }

    /// Broadcast an event to web clients if session is active.
    pub fn broadcast_event(&self, msg: &EventMsg, session_id: &str) {
        if let Some(ref session) = self.session {
            session.broadcast_event(msg, session_id);
        }
    }

    /// Check if serve session is active.
    pub fn is_active(&self) -> bool {
        self.session.is_some()
    }

    /// Get the bound address if session is active.
    pub fn bound_addr(&self) -> Option<SocketAddr> {
        self.session.as_ref().map(|s| s.bound_addr())
    }

    /// Store pending tunnel config while waiting for web server to bind.
    pub fn set_pending_tunnel(&mut self, client_config: String, wg_ip: String) {
        self.pending_tunnel_config = Some((client_config, wg_ip));
    }

    /// Clear pending tunnel config on failure.
    pub fn clear_pending_tunnel(&mut self) {
        self.pending_tunnel_config = None;
    }

    /// Get active tunnel info for re-displaying connection dialog.
    pub fn active_tunnel(&self) -> Option<&(String, String)> {
        self.active_tunnel_info.as_ref()
    }

    /// Handle successful session start, returns (info_message, Option<TunnelConfigView>).
    pub fn on_session_started(
        &mut self,
        session: ServeSession,
    ) -> (String, Option<TunnelConfigView>) {
        let bound_addr = session.bound_addr();
        tracing::info!("Serve session stored, bound to {bound_addr}");

        let result = if let Some((client_config, wg_ip)) = self.pending_tunnel_config.take() {
            let web_url = format!("http://{}:{}", wg_ip, bound_addr.port());
            self.active_tunnel_info = Some((client_config.clone(), web_url.clone()));
            let view = TunnelConfigView::new(client_config, web_url);
            ("Tunnel ready".to_string(), Some(view))
        } else {
            (format!("Web server ready: http://{bound_addr}"), None)
        };

        self.session = Some(session);
        result
    }

    /// Start the web server asynchronously.
    pub fn start_server(
        &self,
        app_event_tx: AppEventSender,
        codex_op_tx: UnboundedSender<Op>,
        addr: SocketAddr,
        is_local: bool,
        session_id: String,
        workspace: String,
    ) {
        let config = if is_local {
            ServeConfig::new_local(addr, session_id, workspace, codex_op_tx)
        } else {
            ServeConfig::new_tunnel(addr, session_id, workspace, codex_op_tx)
        };

        let addr_for_error = addr.to_string();
        tokio::spawn(async move {
            match ServeSession::start(config).await {
                Ok(session) => {
                    let bound_addr = session.bound_addr();
                    tracing::info!("Serve session started at {bound_addr}");
                    app_event_tx.send(AppEvent::ServeSessionStarted { session });
                }
                Err(e) => {
                    tracing::error!("Failed to start serve session: {e}");
                    app_event_tx.send(AppEvent::TunnelFailed {
                        error: format!("Failed to bind web server to {addr_for_error}: {e}"),
                    });
                }
            }
        });
    }
}
