//! Serve mode implementation
//!
//! Runs Codex with a WireGuard tunnel for remote access from phone/tablet.
//! Supports local mode (--local) for testing without tunnel.
//! Supports TUI mode (--tui) to display agent activity alongside web server.

use std::io::BufRead;
use std::io::BufReader;
use std::net::SocketAddr;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;

use codex_core::AuthManager;
use codex_core::ConversationManager;
use codex_core::NewConversation;
use codex_core::config::Config;
use codex_core::protocol::EventMsg;
use codex_core::protocol::Op;
use codex_core::protocol::SessionSource;
use codex_web::ApprovalType;
use codex_web::Event;
use codex_web::EventEnvelope;
use codex_web::WebServer;
use codex_web::WebServerConfig;
use codex_web::map_event_msg;
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::ServeCommand;

/// Tunnel configuration received from codex-tunnel
#[derive(Debug, Deserialize)]
pub struct TunnelConfig {
    /// WireGuard interface IP
    pub wg_ip: String,
    /// WireGuard listen port (deserialized but not used in CLI)
    #[allow(dead_code)]
    pub listen_port: u16,
    /// Server's public key (deserialized but not used in CLI)
    #[allow(dead_code)]
    pub server_pubkey: String,
    /// Ready-to-use WireGuard client config (deserialized but not used in CLI)
    #[allow(dead_code)]
    pub client_config: String,
}

/// Active tunnel process handle
pub struct TunnelHandle {
    child: Child,
    pub config: TunnelConfig,
    /// Write end of pipe - kept open to detect parent death in tunnel
    /// When this is dropped, the tunnel will detect EOF and shut down
    #[cfg(unix)]
    _parent_pipe: std::os::unix::io::OwnedFd,
}

impl TunnelHandle {
    /// Spawn the codex-tunnel helper via sudo
    #[cfg(unix)]
    pub fn spawn(cmd: &ServeCommand) -> anyhow::Result<Self> {
        use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

        let tunnel_path = find_tunnel_binary()?;

        // Create a pipe for parent death detection
        // When the CLI dies, the write end closes, and tunnel detects EOF on read end
        let (read_fd, write_fd) = {
            let mut fds = [0i32; 2];
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                anyhow::bail!("Failed to create pipe: {}", std::io::Error::last_os_error());
            }
            unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
        };

        // Clear close-on-exec flag on read end so sudo/tunnel inherits it
        unsafe {
            let flags = libc::fcntl(read_fd.as_raw_fd(), libc::F_GETFD);
            if flags != -1 {
                libc::fcntl(read_fd.as_raw_fd(), libc::F_SETFD, flags & !libc::FD_CLOEXEC);
            }
        }

        let read_fd_num = read_fd.as_raw_fd();

        // Add spacing before password prompt for better terminal recovery
        eprintln!();
        eprintln!();
        eprintln!("Starting WireGuard tunnel (requires sudo)...");

        let mut args = vec![
            tunnel_path.to_string_lossy().to_string(),
            "up".to_string(),
            "--json".to_string(),
            "--port".to_string(),
            cmd.port.to_string(),
            "--parent-fd".to_string(),
            read_fd_num.to_string(),
        ];

        if let Some(ref endpoint) = cmd.endpoint {
            args.push("--endpoint".to_string());
            args.push(endpoint.clone());
        }

        let mut child = Command::new("sudo")
            .args(&args)
            .stdin(Stdio::inherit()) // For sudo password prompt
            .stdout(Stdio::piped()) // To read JSON config
            .stderr(Stdio::inherit()) // Pass tunnel logs through
            .spawn()
            .map_err(|e| anyhow::anyhow!("Failed to spawn sudo: {e}"))?;

        // Close read end in parent - only tunnel needs it
        drop(read_fd);

        // Read JSON config from stdout (single line)
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("Failed to capture tunnel stdout"))?;

        let mut reader = BufReader::new(stdout);
        let mut json_line = String::new();
        reader
            .read_line(&mut json_line)
            .map_err(|e| anyhow::anyhow!("Failed to read tunnel config: {e}"))?;

        if json_line.is_empty() {
            // Check if process exited
            if let Ok(Some(status)) = child.try_wait()
                && !status.success() {
                    anyhow::bail!("codex-tunnel exited with status: {status}");
                }
            anyhow::bail!("No configuration received from codex-tunnel");
        }

        let config: TunnelConfig = serde_json::from_str(&json_line).map_err(|e| {
            anyhow::anyhow!("Failed to parse tunnel config: {e}\nJSON: {json_line}")
        })?;

        eprintln!("Tunnel ready on {}", config.wg_ip);

        Ok(Self {
            child,
            config,
            _parent_pipe: write_fd,
        })
    }

    /// Spawn the codex-tunnel helper via sudo (non-unix stub)
    #[cfg(not(unix))]
    pub fn spawn(_cmd: &ServeCommand) -> anyhow::Result<Self> {
        anyhow::bail!("Tunnel mode is only supported on Unix systems")
    }

    /// Send SIGTERM to the tunnel process
    #[cfg(unix)]
    pub fn terminate(&mut self) -> anyhow::Result<()> {
        use nix::sys::signal::Signal;
        use nix::sys::signal::kill;
        use nix::unistd::Pid;

        let pid = Pid::from_raw(self.child.id() as i32);
        kill(pid, Signal::SIGTERM).map_err(|e| anyhow::anyhow!("Failed to send SIGTERM: {e}"))?;
        Ok(())
    }

    #[cfg(not(unix))]
    pub fn terminate(&mut self) -> anyhow::Result<()> {
        self.child
            .kill()
            .map_err(|e| anyhow::anyhow!("Failed to kill tunnel: {}", e))?;
        Ok(())
    }

    /// Wait for the tunnel process to exit
    pub fn wait(&mut self) -> anyhow::Result<()> {
        self.child.wait()?;
        Ok(())
    }
}

impl Drop for TunnelHandle {
    fn drop(&mut self) {
        // Best-effort cleanup
        let _ = self.terminate();
        // Give it a moment to exit gracefully
        std::thread::sleep(std::time::Duration::from_millis(100));
        // Force kill if still running
        let _ = self.child.kill();
    }
}

/// Find the codex-tunnel binary
///
/// Looks in the same directory as the current executable first,
/// then falls back to PATH.
fn find_tunnel_binary() -> anyhow::Result<std::path::PathBuf> {
    // Try same directory as current executable
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent() {
            let tunnel_path = dir.join("codex-tunnel");
            if tunnel_path.exists() {
                return Ok(tunnel_path);
            }
        }

    // Try which/where to find in PATH
    if let Ok(path) = which::which("codex-tunnel") {
        return Ok(path);
    }

    // Try common cargo target directories (for development)
    for profile in ["debug", "release"] {
        let cargo_path = std::path::Path::new("target")
            .join(profile)
            .join("codex-tunnel");
        if cargo_path.exists() {
            return Ok(std::fs::canonicalize(cargo_path)?);
        }
    }

    anyhow::bail!(
        "Could not find codex-tunnel binary.\n\
         Make sure it's installed or in the same directory as codex.\n\
         You can build it with: cargo build -p codex-tunnel"
    )
}

/// Run serve mode
///
/// This spawns the codex-tunnel helper via sudo, starts the web server,
/// and runs Codex with events streamed to connected clients.
///
/// With --local flag, skips tunnel and binds to localhost for testing.
/// With --tui flag, runs TUI alongside web server to display agent activity.
pub async fn run_serve(cmd: ServeCommand) -> anyhow::Result<()> {
    if cmd.local {
        eprintln!("Codex Serve Mode (Local Testing)");
        eprintln!("=================================");
    } else {
        eprintln!("Codex Serve Mode (Couch Mode)");
        eprintln!("==============================");
    }
    eprintln!();

    // Load configuration
    eprintln!("Loading configuration...");
    let config = Config::load_with_cli_overrides_and_harness_overrides(
        vec![],
        codex_core::config::ConfigOverrides::default(),
    )
    .await
    .map_err(|e| anyhow::anyhow!("Failed to load config: {e}"))?;

    // Create auth manager
    let auth_manager = AuthManager::shared(
        config.codex_home.clone(),
        false,
        config.cli_auth_credentials_store_mode,
    );

    // Create conversation manager
    let conversation_manager = Arc::new(ConversationManager::new(auth_manager, SessionSource::Cli));

    // Handle local vs tunnel mode
    // Note: bind_addr uses cmd.web_port (may be 0 for ephemeral), web_url is constructed after binding
    let (bind_addr, tunnel): (SocketAddr, Option<TunnelHandle>) = if cmd.local {
        // Local mode: bind to localhost
        let addr: SocketAddr = format!("127.0.0.1:{}", cmd.web_port)
            .parse()
            .map_err(|e| anyhow::anyhow!("Invalid bind address: {e}"))?;
        (addr, None)
    } else {
        // Tunnel mode: spawn WireGuard tunnel
        let tunnel = TunnelHandle::spawn(&cmd)?;
        let addr: SocketAddr = format!("{}:{}", tunnel.config.wg_ip, cmd.web_port)
            .parse()
            .map_err(|e| anyhow::anyhow!("Invalid bind address: {e}"))?;
        (addr, Some(tunnel))
    };

    // Get workspace (current directory)
    let workspace = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| ".".to_string());

    // Generate session ID
    let session_id = uuid::Uuid::new_v4().to_string();

    // Create Op channel for web -> codex communication
    let (op_tx, mut op_rx) = mpsc::unbounded_channel::<Op>();

    // Start web server with Codex integration
    eprintln!("Starting web server on {bind_addr}...");
    let web_config = if cmd.local {
        WebServerConfig::new_local(bind_addr)
    } else {
        WebServerConfig::new(bind_addr)
    };
    let web_server =
        WebServer::bind_with_codex(web_config, session_id.clone(), workspace.clone(), op_tx)
            .await?;

    // Get actual bound address (may differ if ephemeral port was used)
    let actual_addr = web_server.local_addr()?;
    let web_url = format!("http://{}", actual_addr);

    // Get references for event forwarding
    let ws_state = web_server.ws_state();
    let app_state = web_server.app_state();

    eprintln!();
    eprintln!("Web UI: {web_url}");
    if !cmd.local {
        eprintln!();
        eprintln!("Scan the QR code above with the WireGuard app on your phone.");
    }
    eprintln!("Starting Codex session...");
    eprintln!();

    // Start Codex session
    let NewConversation {
        conversation_id: _,
        conversation,
        session_configured,
    } = conversation_manager
        .new_conversation(config)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to start Codex session: {e}"))?;

    eprintln!("Codex session started. Ready for input from web UI.");
    eprintln!("Press Ctrl+C to stop.");
    eprintln!();

    // Broadcast initial SessionStarted event
    let initial_event = Event::SessionStarted {
        workspace: session_configured.cwd.display().to_string(),
    };
    let envelope = EventEnvelope::new(1, session_id.clone(), initial_event);
    ws_state.broadcast(envelope.clone());
    app_state.event_log.push(envelope);

    // Clone references for tasks
    let ws_state_for_events = ws_state.clone();
    let app_state_for_events = app_state.clone();
    let session_id_for_events = session_id.clone();
    let conversation_for_events = conversation.clone();
    let tui_mode = cmd.tui;

    // Spawn event forwarding task (Codex -> WebSocket + optional console output)
    let event_forward_handle = tokio::spawn(async move {
        let mut seq = 1u64;

        while let Ok(event) = conversation_for_events.next_event().await {
            // Display events in console if TUI mode is enabled
            if tui_mode {
                print_event_to_console(&event.msg);
            }

            // Track pending approvals for approval routing
            match &event.msg {
                EventMsg::ExecApprovalRequest(e) => {
                    ws_state_for_events
                        .add_pending_approval(e.call_id.clone(), ApprovalType::Exec)
                        .await;
                }
                EventMsg::ApplyPatchApprovalRequest(e) => {
                    ws_state_for_events
                        .add_pending_approval(e.call_id.clone(), ApprovalType::Patch)
                        .await;
                }
                _ => {}
            }

            // Map internal event to web event and broadcast
            if let Some(envelope) = map_event_msg(&event.msg, &session_id_for_events, &mut seq) {
                ws_state_for_events.broadcast(envelope.clone());
                app_state_for_events.event_log.push(envelope);
            }
        }

        eprintln!("[codex-web] Event forwarding loop ended");
    });

    // Spawn Op forwarding task (WebSocket -> Codex)
    let conversation_for_ops = conversation.clone();
    let op_forward_handle = tokio::spawn(async move {
        while let Some(op) = op_rx.recv().await {
            eprintln!("[codex-web] Forwarding op to Codex: {op:?}");
            if let Err(e) = conversation_for_ops.submit(op).await {
                eprintln!("[codex-web] Failed to submit op: {e}");
            }
        }
        eprintln!("[codex-web] Op forwarding loop ended");
    });

    // Run web server in background
    let server_handle = tokio::spawn(async move {
        if let Err(e) = web_server.run().await {
            eprintln!("Web server error: {e}");
        }
    });

    // Wait for shutdown signal
    tokio::signal::ctrl_c().await?;

    eprintln!();
    eprintln!("Shutting down...");

    // Signal Codex to shut down
    let _ = conversation.submit(Op::Shutdown).await;

    // Give a short timeout for graceful shutdown
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    // Abort tasks
    server_handle.abort();
    event_forward_handle.abort();
    op_forward_handle.abort();

    // Terminate tunnel if running
    if let Some(mut tunnel) = tunnel {
        tunnel.terminate()?;
        tunnel.wait()?;
    }

    Ok(())
}

/// Print an event to the console in a TUI-like format
fn print_event_to_console(msg: &EventMsg) {
    use std::io::Write;

    match msg {
        // User messages
        EventMsg::UserMessage(e) => {
            eprintln!("\n\x1b[34m[You]\x1b[0m {}", e.message);
        }

        // Agent thinking/reasoning
        EventMsg::AgentReasoningDelta(e) => {
            eprint!("\x1b[90m{}\x1b[0m", e.delta);
            let _ = std::io::stderr().flush();
        }

        // Agent response
        EventMsg::AgentMessageDelta(e) => {
            eprint!("\x1b[32m{}\x1b[0m", e.delta);
            let _ = std::io::stderr().flush();
        }
        EventMsg::AgentMessage(e) => {
            eprintln!("\n\x1b[32m[Claude]\x1b[0m {}", e.message);
        }

        // Command execution
        EventMsg::ExecApprovalRequest(e) => {
            eprintln!(
                "\n\x1b[33m[Pending Approval]\x1b[0m {}",
                e.command.join(" ")
            );
        }
        EventMsg::ExecCommandBegin(e) => {
            eprintln!("\n\x1b[36m[Running]\x1b[0m {}", e.command.join(" "));
        }
        EventMsg::ExecCommandEnd(e) => {
            let status = if e.exit_code == 0 {
                "\x1b[32m✓\x1b[0m"
            } else {
                "\x1b[31m✗\x1b[0m"
            };
            if !e.aggregated_output.is_empty() {
                // Truncate output for display
                let output = if e.aggregated_output.len() > 500 {
                    format!("{}...", &e.aggregated_output[..500])
                } else {
                    e.aggregated_output.clone()
                };
                eprintln!("{} Exit {}\n\x1b[90m{}\x1b[0m", status, e.exit_code, output);
            } else {
                eprintln!("{} Exit {}", status, e.exit_code);
            }
        }

        // File operations
        EventMsg::ApplyPatchApprovalRequest(e) => {
            let files: Vec<_> = e.changes.keys().take(3).collect();
            eprintln!("\n\x1b[33m[Pending Patch]\x1b[0m {files:?}");
        }
        EventMsg::PatchApplyBegin(e) => {
            eprintln!("\n\x1b[36m[Applying Patch]\x1b[0m call_id={}", e.call_id);
        }
        EventMsg::PatchApplyEnd(e) => {
            let status = if e.success { "✓" } else { "✗" };
            eprintln!("{} Patch applied to {} files", status, e.changes.len());
        }

        // Task lifecycle
        EventMsg::TaskStarted(_) => {
            eprintln!("\n\x1b[36m[Task Started]\x1b[0m");
        }
        EventMsg::TaskComplete(_) => {
            eprintln!("\n\x1b[36m[Task Complete]\x1b[0m");
        }

        // Errors
        EventMsg::Error(e) => {
            eprintln!("\n\x1b[31m[Error]\x1b[0m {}", e.message);
        }

        // Skip other events (internal events, deltas already handled, etc.)
        _ => {}
    }
}
