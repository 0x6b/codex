//! Configuration generation
//!
//! Generate JSON config output and WireGuard client config.

use crate::wireguard::WireGuardConfig;

/// Generate WireGuard client config string for phone
///
/// Includes PersistentKeepalive for NAT traversal.
pub fn generate_client_config(
    wg_config: &WireGuardConfig,
    server_endpoint: &str,
    server_pubkey_base64: &str,
) -> String {
    let client_privkey = wg_config.client_privkey_base64();
    let listen_port = wg_config.listen_port;

    format!(
        "[Interface]\n\
         PrivateKey = {client_privkey}\n\
         Address = 10.100.0.2/24\n\
         \n\
         [Peer]\n\
         PublicKey = {server_pubkey_base64}\n\
         Endpoint = {server_endpoint}:{listen_port}\n\
         AllowedIPs = 10.100.0.1/32\n\
         PersistentKeepalive = 25\n",
    )
}
