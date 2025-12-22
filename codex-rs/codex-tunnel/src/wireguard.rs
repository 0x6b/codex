//! WireGuard tunnel setup using gotatun
//!
//! Initialize WireGuard tunnel on TUN device with ephemeral keypairs.

use gotatun::x25519::{PublicKey, StaticSecret};

use crate::tun::TunDevice;

/// WireGuard tunnel configuration
pub struct WireGuardConfig {
    /// Server's private key (ephemeral, memory-only)
    pub server_privkey: StaticSecret,

    /// Server's public key
    pub server_pubkey: PublicKey,

    /// Client's private key (for client config)
    pub client_privkey: StaticSecret,

    /// Client's public key
    pub client_pubkey: PublicKey,

    /// Listen port
    pub listen_port: u16,
}

impl WireGuardConfig {
    /// Generate new ephemeral keypairs for server and client
    pub fn generate(listen_port: u16) -> Self {
        let mut rng = rand::thread_rng();

        let server_privkey = StaticSecret::random_from_rng(&mut rng);
        let server_pubkey = PublicKey::from(&server_privkey);

        let client_privkey = StaticSecret::random_from_rng(&mut rng);
        let client_pubkey = PublicKey::from(&client_privkey);

        Self {
            server_privkey,
            server_pubkey,
            client_privkey,
            client_pubkey,
            listen_port,
        }
    }

    /// Get server public key as base64
    pub fn server_pubkey_base64(&self) -> String {
        base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            self.server_pubkey.as_bytes(),
        )
    }

    /// Get client private key as base64
    pub fn client_privkey_base64(&self) -> String {
        base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            self.client_privkey.as_bytes(),
        )
    }
}

/// WireGuard tunnel handle
pub struct WireGuardTunnel {
    // TODO: Hold DeviceHandle from gotatun
}

impl WireGuardTunnel {
    /// Start WireGuard tunnel on the given TUN device
    ///
    /// # Arguments
    ///
    /// * `device` - TUN device to use
    /// * `config` - WireGuard configuration
    ///
    /// # Errors
    ///
    /// Returns error if tunnel setup fails.
    pub async fn start(
        _device: &TunDevice,
        _config: &WireGuardConfig,
    ) -> Result<Self, WireGuardError> {
        // TODO: Implement using gotatun
        // 1. Create DeviceConfig with API server
        // 2. Create DeviceHandle::from_tun_name()
        // 3. Set private key
        // 4. Set listen port
        // 5. Add peer with client pubkey and AllowedIPs = 10.100.0.2/32

        Err(WireGuardError::NotImplemented)
    }

    /// Stop the WireGuard tunnel
    pub async fn stop(self) -> Result<(), WireGuardError> {
        // TODO: Call device.stop()
        Ok(())
    }
}

/// WireGuard tunnel errors
#[derive(Debug, thiserror::Error)]
pub enum WireGuardError {
    #[error("not yet implemented")]
    NotImplemented,

    #[error("failed to create tunnel: {0}")]
    CreateFailed(String),

    #[error("failed to configure tunnel: {0}")]
    ConfigFailed(String),
}
