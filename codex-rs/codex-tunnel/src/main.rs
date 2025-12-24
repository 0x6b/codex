//! Codex Tunnel - Privileged WireGuard tunnel helper
//!
//! This binary creates and manages a WireGuard tunnel for Codex serve mode.
//! It must be run with root/sudo privileges to create TUN devices.
//!
//! ## Usage
//!
//! ```bash
//! # Start tunnel, output JSON config to stdout
//! sudo codex-tunnel up --json
//!
//! # Start tunnel with custom endpoint
//! sudo codex-tunnel up --json --endpoint 192.168.1.100
//!
//! # Tear down (optional - process exit handles cleanup)
//! codex-tunnel down
//! ```
//!
//! ## Security Model
//!
//! - Creates a single-peer WireGuard tunnel
//! - Generates ephemeral keypairs (not persisted)
//! - Restricts peer to single IP (10.100.0.2/32)
//! - Drops privileges after tunnel setup (Linux)

use clap::Parser;
use clap::Subcommand;
use serde::Serialize;

mod config;
mod interface;
#[cfg(target_os = "macos")]
mod macos_tun;
mod network;
mod qr;
mod wireguard;

use config::generate_client_config;
use interface::configure_interface_by_name;
use network::resolve_endpoint;
use wireguard::WireGuardConfig;
use wireguard::WireGuardTunnel;

/// Codex Tunnel - Privileged WireGuard tunnel helper
#[derive(Parser)]
#[command(name = "codex-tunnel")]
#[command(about = "WireGuard tunnel helper for Codex serve mode")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Bring up WireGuard tunnel, print config as JSON, block until killed
    Up {
        /// Output configuration as JSON (single line to stdout)
        #[arg(long)]
        json: bool,

        /// Display QR code for easy phone setup
        #[arg(long)]
        qr: bool,

        /// WireGuard listen port (0 = ephemeral)
        #[arg(long, default_value = "0")]
        port: u16,

        /// WireGuard interface IP address
        #[arg(long, default_value = "10.100.0.1/24")]
        address: String,

        /// Reachable endpoint for clients (auto-detected if not specified)
        #[arg(long)]
        endpoint: Option<String>,

        /// Web server port (for constructing web_url in config)
        #[arg(long, default_value = "8080")]
        web_port: u16,

        /// File descriptor to monitor for parent process death
        /// When this FD becomes readable (EOF), the tunnel shuts down
        #[arg(long)]
        parent_fd: Option<i32>,
    },

    /// Tear down tunnel (optional - usually just kill the process)
    Down,
}

/// Configuration output for the parent process
#[derive(Serialize)]
struct TunnelConfig {
    /// WireGuard interface IP
    wg_ip: String,

    /// WireGuard listen port
    listen_port: u16,

    /// Server's public key (base64)
    server_pubkey: String,

    /// Ready-to-use WireGuard client config (for phone)
    client_config: String,

    /// Web UI URL
    web_url: String,
}

#[tokio::main]
async fn main() {
    // Initialize logging to stderr
    // Filter out noisy gotatun keepalive warnings that interfere with TUI
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .filter_module("gotatun", log::LevelFilter::Error)
        .target(env_logger::Target::Stderr)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Command::Up {
            json,
            qr,
            port,
            address,
            endpoint,
            web_port,
            parent_fd,
        } => {
            if let Err(e) =
                run_tunnel(json, qr, port, &address, endpoint.as_deref(), web_port, parent_fd).await
            {
                eprintln!("codex-tunnel: error: {e}");
                std::process::exit(1);
            }
        }

        Command::Down => {
            eprintln!("codex-tunnel: down command (usually not needed - just kill the process)");
        }
    }
}

async fn run_tunnel(
    json: bool,
    show_qr: bool,
    port: u16,
    address: &str,
    endpoint: Option<&str>,
    web_port: u16,
    parent_fd: Option<i32>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Must be root
    #[cfg(unix)]
    {
        if !nix::unistd::geteuid().is_root() {
            return Err("must run as root (use sudo)".into());
        }
    }

    log::info!("Starting tunnel: port={port}, address={address}");

    // Resolve endpoint (auto-detect LAN IP if not specified)
    let server_endpoint = resolve_endpoint(endpoint)?;
    log::info!("Endpoint: {server_endpoint}");

    // Parse address to extract IP (without CIDR) and client IP
    let wg_ip = address
        .split('/')
        .next()
        .ok_or("invalid address format")?
        .to_string();

    // Client IP is .2 in the same subnet (hardcoded for now)
    let client_ip = "10.100.0.2";

    // 1. Generate WireGuard keypairs
    let wg_config = WireGuardConfig::generate(port);
    log::info!("Generated ephemeral keypairs");

    // 2. Create and start WireGuard tunnel (creates TUN device internally)
    log::info!("Creating WireGuard tunnel...");
    let tunnel = WireGuardTunnel::start(&wg_config, client_ip).await?;
    let device_name = tunnel.device_name();
    log::info!("WireGuard tunnel created on device: {device_name}");

    // 3. Get actual listen port (may differ if ephemeral port was requested)
    let actual_port = tunnel.get_listen_port().await?;
    if port == 0 {
        log::info!("Ephemeral port assigned: {actual_port}");
    }

    // 4. Configure interface with IP address
    log::info!("Configuring interface...");
    configure_interface_by_name(device_name, address)?;
    log::info!("Interface configured with {address}");

    // 5. Generate client config with actual port
    let client_config = generate_client_config(
        &wg_config,
        &server_endpoint,
        &wg_config.server_pubkey_base64(),
        actual_port,
    );

    // 6. Output configuration as JSON (if requested)
    if json {
        let config = TunnelConfig {
            wg_ip: wg_ip.clone(),
            listen_port: actual_port,
            server_pubkey: wg_config.server_pubkey_base64(),
            client_config: client_config.clone(),
            web_url: format!("http://{wg_ip}:{web_port}"),
        };

        // JSON to stdout (single line) - only JSON goes to stdout
        let config_json = serde_json::to_string(&config)
            .map_err(|e| format!("JSON serialization failed: {e}"))?;
        println!("{config_json}");
    }

    // 6. Display QR codes (if requested)
    if show_qr {
        // WireGuard config QR (for setting up tunnel)
        if let Err(e) = qr::print_qr_code(&client_config) {
            log::warn!("Failed to print WireGuard QR code: {e}");
        }

        // Web URL QR (for opening in browser after tunnel is connected)
        let web_url = format!("http://{wg_ip}:{web_port}");
        if let Err(e) = qr::print_qr_code_with_header(&web_url, "Scan this QR code to open Web UI:")
        {
            log::warn!("Failed to print Web URL QR code: {e}");
        }
    }

    log::info!("Tunnel ready, waiting for connections...");

    // 7. Monitor connection status while waiting for shutdown
    monitor_and_wait(&tunnel, parent_fd).await;

    log::info!("Shutting down...");

    // Tunnel cleanup happens automatically via Drop
    Ok(())
}

/// Monitor peer connection status while waiting for shutdown signal
async fn monitor_and_wait(tunnel: &WireGuardTunnel, parent_fd: Option<i32>) {
    use std::time::Duration;
    use tokio::time::interval;

    let mut check_interval = interval(Duration::from_secs(5));
    let mut connected = false;
    let mut last_rx_bytes = 0u64;
    let mut last_tx_bytes = 0u64;

    // Set up parent death detection if FD was provided
    #[cfg(unix)]
    let parent_pipe = parent_fd.map(|fd| {
        use std::os::unix::io::FromRawFd;
        // Safety: fd is passed from parent and should be valid
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        tokio::io::unix::AsyncFd::new(file)
    });

    loop {
        tokio::select! {
            _ = shutdown_signal() => {
                break;
            }
            // Monitor parent pipe for EOF (parent process died)
            result = async {
                #[cfg(unix)]
                if let Some(Ok(ref async_fd)) = parent_pipe {
                    // Wait for readable (EOF when parent dies)
                    let _ = async_fd.readable().await;
                    return true;
                }
                // No parent_fd or not unix - never triggers
                std::future::pending::<bool>().await
            } => {
                if result {
                    log::info!("Parent process died (pipe closed), shutting down...");
                    break;
                }
            }
            _ = check_interval.tick() => {
                match tunnel.get_peer_status().await {
                    Ok(Some(status)) => {
                        if status.last_handshake_secs.is_some() && !connected {
                            connected = true;
                            log::info!("Peer connected! Handshake established.");
                        }

                        // Log traffic if there's activity
                        if connected {
                            let rx = status.rx_bytes;
                            let tx = status.tx_bytes;
                            let rx_delta = rx.saturating_sub(last_rx_bytes);
                            let tx_delta = tx.saturating_sub(last_tx_bytes);

                            if rx_delta > 0 || tx_delta > 0 {
                                log::debug!(
                                    "Traffic: rx={rx} bytes (+{rx_delta}), tx={tx} bytes (+{tx_delta})"
                                );
                            }

                            last_rx_bytes = rx;
                            last_tx_bytes = tx;
                        }
                    }
                    Ok(None) => {
                        // No peer configured (shouldn't happen)
                    }
                    Err(e) => {
                        log::warn!("Failed to get peer status: {e}");
                    }
                }
            }
        }
    }
}

/// Returns when a shutdown signal is received
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::SignalKind;
        use tokio::signal::unix::signal;

        let sigterm = signal(SignalKind::terminate());
        let sigint = signal(SignalKind::interrupt());

        match (sigterm, sigint) {
            (Ok(mut sigterm), Ok(mut sigint)) => {
                tokio::select! {
                    _ = sigterm.recv() => {
                        eprintln!("codex-tunnel: received SIGTERM");
                    }
                    _ = sigint.recv() => {
                        eprintln!("codex-tunnel: received SIGINT");
                    }
                }
            }
            (Ok(mut sigterm), Err(err)) => {
                log::warn!("Failed to install SIGINT handler: {err}");
                tokio::select! {
                    _ = sigterm.recv() => {
                        eprintln!("codex-tunnel: received SIGTERM");
                    }
                    _ = tokio::signal::ctrl_c() => {
                        eprintln!("codex-tunnel: received Ctrl+C");
                    }
                }
            }
            (Err(err), Ok(mut sigint)) => {
                log::warn!("Failed to install SIGTERM handler: {err}");
                tokio::select! {
                    _ = sigint.recv() => {
                        eprintln!("codex-tunnel: received SIGINT");
                    }
                    _ = tokio::signal::ctrl_c() => {
                        eprintln!("codex-tunnel: received Ctrl+C");
                    }
                }
            }
            (Err(sigterm_err), Err(sigint_err)) => {
                log::warn!("Failed to install SIGTERM handler: {sigterm_err}");
                log::warn!("Failed to install SIGINT handler: {sigint_err}");
                if let Err(err) = tokio::signal::ctrl_c().await {
                    log::warn!("Failed to install Ctrl+C handler: {err}");
                } else {
                    eprintln!("codex-tunnel: received Ctrl+C");
                }
            }
        }
    }

    #[cfg(not(unix))]
    {
        if let Err(err) = tokio::signal::ctrl_c().await {
            log::warn!("Failed to install Ctrl+C handler: {err}");
        } else {
            eprintln!("codex-tunnel: received Ctrl+C");
        }
    }
}
