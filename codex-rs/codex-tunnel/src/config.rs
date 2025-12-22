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
    format!(
        "[Interface]\n\
         PrivateKey = {}\n\
         Address = 10.100.0.2/24\n\
         \n\
         [Peer]\n\
         PublicKey = {}\n\
         Endpoint = {}:{}\n\
         AllowedIPs = 10.100.0.1/32\n\
         PersistentKeepalive = 25\n",
        wg_config.client_privkey_base64(),
        server_pubkey_base64,
        server_endpoint,
        wg_config.listen_port,
    )
}
