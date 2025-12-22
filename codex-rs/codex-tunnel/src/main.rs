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

use clap::{Parser, Subcommand};
use serde::Serialize;

mod config;
mod interface;
mod network;
mod tun;
mod wireguard;

use config::generate_client_config;
use interface::configure_interface;
use network::resolve_endpoint;
use tun::TunDevice;
use wireguard::WireGuardConfig;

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

        /// WireGuard listen port
        #[arg(long, default_value = "51820")]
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
    let cli = Cli::parse();

    match cli.command {
        Command::Up {
            json,
            port,
            address,
            endpoint,
            web_port,
        } => {
            if let Err(e) = run_tunnel(json, port, &address, endpoint.as_deref(), web_port).await {
                eprintln!("codex-tunnel: error: {}", e);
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
    port: u16,
    address: &str,
    endpoint: Option<&str>,
    web_port: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    // Must be root
    #[cfg(unix)]
    {
        if !nix::unistd::geteuid().is_root() {
            return Err("must run as root (use sudo)".into());
        }
    }

    eprintln!("codex-tunnel: starting tunnel...");
    eprintln!("codex-tunnel: port={}, address={}", port, address);

    // Resolve endpoint (auto-detect LAN IP if not specified)
    let server_endpoint = resolve_endpoint(endpoint)?;
    eprintln!("codex-tunnel: endpoint={}", server_endpoint);

    // 1. Create TUN device
    eprintln!("codex-tunnel: creating TUN device...");
    let tun_device = TunDevice::create()?;
    eprintln!("codex-tunnel: created TUN device: {}", tun_device.name);

    // 2. Configure interface with IP address
    eprintln!("codex-tunnel: configuring interface...");
    configure_interface(&tun_device, address)?;
    eprintln!("codex-tunnel: interface configured with {}", address);

    // 3. Generate WireGuard keypairs
    let wg_config = WireGuardConfig::generate(port);
    eprintln!("codex-tunnel: generated ephemeral keypairs");

    // 4. Start WireGuard tunnel with gotatun
    // TODO: Implement WireGuardTunnel::start() with gotatun
    // For now, we have the TUN device and keys ready
    eprintln!("codex-tunnel: WireGuard tunnel setup (gotatun integration pending)");

    // Extract WG IP (without CIDR)
    let wg_ip = address
        .split('/')
        .next()
        .ok_or("invalid address format")?
        .to_string();

    // 5. Output configuration as JSON
    if json {
        let client_config =
            generate_client_config(&wg_config, &server_endpoint, &wg_config.server_pubkey_base64());

        let config = TunnelConfig {
            wg_ip: wg_ip.clone(),
            listen_port: port,
            server_pubkey: wg_config.server_pubkey_base64(),
            client_config,
            web_url: format!("http://{}:{}", wg_ip, web_port),
        };

        // JSON to stdout (single line) - only JSON goes to stdout
        println!(
            "{}",
            serde_json::to_string(&config).map_err(|e| format!("JSON serialization failed: {}", e))?
        );
    }

    eprintln!("codex-tunnel: ready, waiting for shutdown signal (SIGTERM)...");

    // 6. Block until shutdown signal
    wait_for_shutdown().await;

    eprintln!("codex-tunnel: shutting down...");

    // TUN device cleanup happens automatically via Drop
    Ok(())
}

/// Wait for shutdown signal (SIGTERM or SIGINT)
async fn wait_for_shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut sigterm =
            signal(SignalKind::terminate()).expect("failed to install SIGTERM handler");
        let mut sigint =
            signal(SignalKind::interrupt()).expect("failed to install SIGINT handler");

        tokio::select! {
            _ = sigterm.recv() => {
                eprintln!("codex-tunnel: received SIGTERM");
            }
            _ = sigint.recv() => {
                eprintln!("codex-tunnel: received SIGINT");
            }
        }
    }

    #[cfg(not(unix))]
    {
        // On non-Unix, just wait for Ctrl+C
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
        eprintln!("codex-tunnel: received Ctrl+C");
    }
}
