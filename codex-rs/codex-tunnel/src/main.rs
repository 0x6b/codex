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

mod tun;
mod interface;
mod wireguard;
mod network;
mod config;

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

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Command::Up {
            json,
            port,
            address,
            endpoint,
            web_port,
        } => {
            // Must be root
            #[cfg(unix)]
            {
                if !nix::unistd::geteuid().is_root() {
                    eprintln!("codex-tunnel: must run as root (use sudo)");
                    std::process::exit(1);
                }
            }

            eprintln!("codex-tunnel: starting tunnel...");
            eprintln!("codex-tunnel: port={}, address={}", port, address);

            if let Some(ref ep) = endpoint {
                eprintln!("codex-tunnel: endpoint={}", ep);
            } else {
                eprintln!("codex-tunnel: endpoint=auto-detect");
            }

            // TODO: Implement tunnel creation
            // 1. Create TUN device
            // 2. Configure interface
            // 3. Start WireGuard with gotatun
            // 4. Generate keypairs
            // 5. Output config
            // 6. Block until shutdown

            if json {
                // Placeholder config - will be replaced with real implementation
                let config = TunnelConfig {
                    wg_ip: "10.100.0.1".to_string(),
                    listen_port: port,
                    server_pubkey: "PLACEHOLDER".to_string(),
                    client_config: "[Interface]\nPrivateKey = PLACEHOLDER\n".to_string(),
                    web_url: format!("http://10.100.0.1:{}", web_port),
                };

                // JSON to stdout (single line)
                println!("{}", serde_json::to_string(&config).unwrap_or_default());
            }

            eprintln!("codex-tunnel: ready, waiting for shutdown...");

            // TODO: Block until shutdown signal
            // For now, just exit
            eprintln!("codex-tunnel: (not yet implemented - exiting)");
        }

        Command::Down => {
            eprintln!("codex-tunnel: down command (usually not needed - just kill the process)");
        }
    }
}
