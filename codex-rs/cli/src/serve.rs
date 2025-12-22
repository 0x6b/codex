//! Serve mode implementation
//!
//! Runs Codex with a WireGuard tunnel for remote access from phone/tablet.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use serde::Deserialize;

use crate::ServeCommand;

/// Tunnel configuration received from codex-tunnel
#[derive(Debug, Deserialize)]
pub struct TunnelConfig {
    /// WireGuard interface IP
    pub wg_ip: String,
    /// WireGuard listen port
    pub listen_port: u16,
    /// Server's public key (base64)
    pub server_pubkey: String,
    /// Ready-to-use WireGuard client config
    pub client_config: String,
    /// Web UI URL
    pub web_url: String,
}

/// Active tunnel process handle
pub struct TunnelHandle {
    child: Child,
    pub config: TunnelConfig,
}

impl TunnelHandle {
    /// Spawn the codex-tunnel helper via sudo
    pub fn spawn(cmd: &ServeCommand) -> anyhow::Result<Self> {
        let tunnel_path = find_tunnel_binary()?;

        eprintln!("Starting WireGuard tunnel (requires sudo)...");

        let mut args = vec![
            tunnel_path.to_string_lossy().to_string(),
            "up".to_string(),
            "--json".to_string(),
            "--port".to_string(),
            cmd.port.to_string(),
            "--web-port".to_string(),
            cmd.web_port.to_string(),
        ];

        if !cmd.no_qr {
            args.push("--qr".to_string());
        }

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
            .map_err(|e| anyhow::anyhow!("Failed to spawn sudo: {}", e))?;

        // Read JSON config from stdout (single line)
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("Failed to capture tunnel stdout"))?;

        let mut reader = BufReader::new(stdout);
        let mut json_line = String::new();
        reader
            .read_line(&mut json_line)
            .map_err(|e| anyhow::anyhow!("Failed to read tunnel config: {}", e))?;

        if json_line.is_empty() {
            // Check if process exited
            if let Ok(Some(status)) = child.try_wait() {
                if !status.success() {
                    anyhow::bail!("codex-tunnel exited with status: {}", status);
                }
            }
            anyhow::bail!("No configuration received from codex-tunnel");
        }

        let config: TunnelConfig = serde_json::from_str(&json_line)
            .map_err(|e| anyhow::anyhow!("Failed to parse tunnel config: {}\nJSON: {}", e, json_line))?;

        eprintln!("Tunnel ready: {}", config.web_url);

        Ok(Self { child, config })
    }

    /// Send SIGTERM to the tunnel process
    #[cfg(unix)]
    pub fn terminate(&mut self) -> anyhow::Result<()> {
        use nix::sys::signal::{Signal, kill};
        use nix::unistd::Pid;

        let pid = Pid::from_raw(self.child.id() as i32);
        kill(pid, Signal::SIGTERM).map_err(|e| anyhow::anyhow!("Failed to send SIGTERM: {}", e))?;
        Ok(())
    }

    #[cfg(not(unix))]
    pub fn terminate(&mut self) -> anyhow::Result<()> {
        self.child.kill().map_err(|e| anyhow::anyhow!("Failed to kill tunnel: {}", e))?;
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
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(dir) = current_exe.parent() {
            let tunnel_path = dir.join("codex-tunnel");
            if tunnel_path.exists() {
                return Ok(tunnel_path);
            }
        }
    }

    // Try which/where to find in PATH
    if let Ok(path) = which::which("codex-tunnel") {
        return Ok(path);
    }

    // Try common cargo target directories (for development)
    for profile in ["debug", "release"] {
        let cargo_path = std::path::Path::new("target").join(profile).join("codex-tunnel");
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
pub async fn run_serve(cmd: ServeCommand) -> anyhow::Result<()> {
    eprintln!("Codex Serve Mode (Couch Mode)");
    eprintln!("==============================");
    eprintln!();

    // Spawn tunnel
    let mut tunnel = TunnelHandle::spawn(&cmd)?;

    eprintln!();
    eprintln!("Web UI: {}", tunnel.config.web_url);
    eprintln!();
    eprintln!("Scan the QR code above with the WireGuard app on your phone.");
    eprintln!("Press Ctrl+C to stop.");
    eprintln!();

    // TODO: Step 1040 - Implement serve mode main loop
    // 1. Start web server on wg_ip:web_port
    // 2. Run Codex with EventBus connected to web
    // 3. Handle shutdown

    // For now, just wait for Ctrl+C
    tokio::signal::ctrl_c().await?;

    eprintln!();
    eprintln!("Shutting down...");

    tunnel.terminate()?;
    tunnel.wait()?;

    Ok(())
}
