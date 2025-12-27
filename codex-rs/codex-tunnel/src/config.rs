//! Configuration generation
//!
//! Generate JSON config output and WireGuard client config.

use crate::wireguard::WireGuardConfig;

pub const WG_ADDRESS: &str = "10.100.0.1/24";
pub const WG_IP: &str = "10.100.0.1";
pub const CLIENT_ADDRESS: &str = "10.100.0.2/24";
pub const CLIENT_IP: &str = "10.100.0.2";
pub const ALLOWED_IPS: &str = "10.100.0.1/32";

/// Generate WireGuard client config string for phone
///
/// Includes PersistentKeepalive for NAT traversal.
///
/// # Arguments
/// * `wg_config` - WireGuard configuration with keypairs
/// * `server_endpoint` - Server IP address or hostname
/// * `server_pubkey_base64` - Server's public key (base64)
/// * `listen_port` - Actual listen port (may differ from wg_config if ephemeral)
pub fn generate_client_config(
    wg_config: &WireGuardConfig,
    server_endpoint: &str,
    server_pubkey_base64: &str,
    listen_port: u16,
) -> String {
    let client_privkey = wg_config.client_privkey_base64();

    format!(
        "[Interface]\n\
         PrivateKey = {client_privkey}\n\
         Address = {CLIENT_ADDRESS}\n\
         \n\
         [Peer]\n\
         PublicKey = {server_pubkey_base64}\n\
         Endpoint = {server_endpoint}:{listen_port}\n\
         AllowedIPs = {ALLOWED_IPS}\n\
         PersistentKeepalive = 25\n",
    )
}
