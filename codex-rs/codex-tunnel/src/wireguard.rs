//! WireGuard tunnel setup using gotatun
//!
//! Initialize WireGuard tunnel on TUN device with ephemeral keypairs.

use std::net::IpAddr;

#[cfg(not(target_os = "macos"))]
use gotatun::device::DefaultDeviceTransports;
use gotatun::device::DeviceConfig;
use gotatun::device::DeviceHandle;
use gotatun::device::api::ApiClient;
use gotatun::device::api::ApiServer;
use gotatun::device::peer::AllowedIP;
#[cfg(not(target_os = "macos"))]
use gotatun::tun::tun_async_device::TunDevice;
use gotatun::udp::socket::UdpSocketFactory;
use gotatun::x25519::PublicKey;
use gotatun::x25519::StaticSecret;
use tun::AbstractDevice;

#[cfg(target_os = "macos")]
use crate::macos_tun::MacOsTunDevice;

/// Platform-specific device transports type
#[cfg(target_os = "macos")]
type PlatformDeviceTransports = (UdpSocketFactory, MacOsTunDevice);

#[cfg(not(target_os = "macos"))]
type PlatformDeviceTransports = DefaultDeviceTransports;

/// WireGuard tunnel configuration (keypairs and port)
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

/// Active WireGuard tunnel
pub struct WireGuardTunnel {
    /// Device handle (keeps the tunnel running)
    _device: DeviceHandle<PlatformDeviceTransports>,

    /// API client for runtime configuration and status queries
    api: ApiClient,

    /// TUN device name
    pub device_name: String,
}

impl WireGuardTunnel {
    /// Create and start a WireGuard tunnel
    ///
    /// # Arguments
    ///
    /// * `config` - WireGuard keypairs and port
    /// * `client_allowed_ip` - IP address to allow for the client peer (e.g., "10.100.0.2")
    ///
    /// # Errors
    ///
    /// Returns error if tunnel setup fails.
    pub async fn start(
        config: &WireGuardConfig,
        client_allowed_ip: &str,
    ) -> Result<Self, WireGuardError> {
        // Parse client IP to get the server IP (replace last octet with 1)
        let client_ip: std::net::Ipv4Addr = client_allowed_ip
            .parse()
            .map_err(|e| WireGuardError::ConfigFailed(format!("invalid client IP: {e}")))?;
        let octets = client_ip.octets();
        let server_ip = std::net::Ipv4Addr::new(octets[0], octets[1], octets[2], 1);

        // 1. Create TUN device using the tun crate
        // Note: Do NOT set tun_name for auto-assignment on macOS
        // Setting tun_name("utun") fails because it tries to parse "utun"[4..] as u32
        let mut tun_config = tun::Configuration::default();

        // Set the address so the tun crate doesn't use defaults
        tun_config
            .address(server_ip)
            .destination(client_ip)
            .netmask((255, 255, 255, 0));

        // gotatun expects raw IP packets without BSD loopback header
        #[cfg(target_os = "macos")]
        tun_config.platform_config(|p| {
            p.packet_information(false);
        });

        tun_config.up();

        let async_device = tun::create_as_async(&tun_config)
            .map_err(|e| WireGuardError::TunCreationFailed(e.to_string()))?;

        // Get the actual assigned device name
        let device_name = async_device
            .tun_name()
            .map_err(|e| WireGuardError::TunCreationFailed(format!("failed to get name: {e}")))?;

        log::info!("Created TUN device: {device_name}");

        // 2. Wrap in platform-specific TUN device wrapper
        // On macOS, we need to handle the 4-byte AF header that utun adds/expects
        #[cfg(target_os = "macos")]
        let tun_device = MacOsTunDevice::new(async_device)
            .map_err(|e| WireGuardError::TunCreationFailed(e.to_string()))?;

        #[cfg(not(target_os = "macos"))]
        let tun_device = TunDevice::from_tun_device(async_device)
            .map_err(|e| WireGuardError::TunCreationFailed(e.to_string()))?;

        // 3. Create the in-process API channel
        let (api_client, api_server) = ApiServer::new();

        let device_config = DeviceConfig {
            api: Some(api_server),
        };

        // 4. Create the WireGuard device handle
        let device: DeviceHandle<PlatformDeviceTransports> = DeviceHandle::new(
            UdpSocketFactory,
            tun_device.clone(),
            tun_device,
            device_config,
        )
        .await;

        // 5. Configure WireGuard: set private key and listen port
        let set_cmd = gotatun::device::api::command::Set::builder()
            .private_key(config.server_privkey.to_bytes())
            .listen_port(config.listen_port)
            .build();

        let response = api_client
            .send(set_cmd)
            .await
            .map_err(|e| WireGuardError::ConfigFailed(format!("set key/port: {e}")))?;

        if let gotatun::device::api::command::Response::Set(set_response) = response
            && set_response.errno != 0
        {
            let errno = set_response.errno;
            return Err(WireGuardError::ConfigFailed(format!(
                "set key/port failed with errno {errno}"
            )));
        }

        let listen_port = config.listen_port;
        let server_pubkey = config.server_pubkey_base64();
        log::info!("WireGuard configured: port={listen_port}, pubkey={server_pubkey}");

        // 6. Add the client peer with restricted AllowedIPs
        let allowed_ip = AllowedIP {
            addr: IpAddr::V4(client_ip),
            cidr: 32, // Single IP only
        };

        let peer = gotatun::device::api::command::Peer::builder()
            .public_key(config.client_pubkey.to_bytes())
            .allowed_ip(vec![allowed_ip])
            .persistent_keepalive_interval(0u16) // Client sends keepalives, not server
            .build();

        let set_peer = gotatun::device::api::command::SetPeer::builder()
            .peer(peer)
            .replace_allowed_ips()
            .build();

        let set_cmd = gotatun::device::api::command::Set::builder()
            .build()
            .peer(set_peer);

        let response = api_client
            .send(set_cmd)
            .await
            .map_err(|e| WireGuardError::ConfigFailed(format!("add peer: {e}")))?;

        if let gotatun::device::api::command::Response::Set(set_response) = response
            && set_response.errno != 0
        {
            let errno = set_response.errno;
            return Err(WireGuardError::ConfigFailed(format!(
                "add peer failed with errno {errno}"
            )));
        }

        log::info!("Added peer: allowed_ip={client_allowed_ip}/32");

        Ok(WireGuardTunnel {
            _device: device,
            api: api_client,
            device_name,
        })
    }

    /// Get the TUN device name
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Get the actual listen port (useful when port 0 was used for ephemeral binding)
    pub async fn get_listen_port(&self) -> Result<u16, WireGuardError> {
        let response = self
            .api
            .send(gotatun::device::api::command::Get::default())
            .await
            .map_err(|e| WireGuardError::ConfigFailed(format!("get status: {e}")))?;

        if let gotatun::device::api::command::Response::Get(get_response) = response {
            return get_response
                .listen_port
                .ok_or_else(|| WireGuardError::ConfigFailed("no listen port in response".into()));
        }

        Err(WireGuardError::ConfigFailed(
            "unexpected response type".into(),
        ))
    }

    /// Get peer status (for monitoring connections)
    pub async fn get_peer_status(&self) -> Result<Option<PeerStatus>, WireGuardError> {
        let response = self
            .api
            .send(gotatun::device::api::command::Get::default())
            .await
            .map_err(|e| WireGuardError::ConfigFailed(format!("get status: {e}")))?;

        if let gotatun::device::api::command::Response::Get(get_response) = response
            && let Some(peer) = get_response.peers.first()
        {
            return Ok(Some(PeerStatus {
                last_handshake_secs: peer.last_handshake_time_sec,
                rx_bytes: peer.rx_bytes.unwrap_or(0),
                tx_bytes: peer.tx_bytes.unwrap_or(0),
            }));
        }

        Ok(None)
    }
}

/// Peer connection status
#[derive(Debug, Clone)]
pub struct PeerStatus {
    /// Seconds since last handshake (None if never)
    pub last_handshake_secs: Option<u64>,
    /// Bytes received
    pub rx_bytes: u64,
    /// Bytes transmitted
    pub tx_bytes: u64,
}

/// WireGuard tunnel errors
#[derive(Debug, thiserror::Error)]
pub enum WireGuardError {
    #[error("failed to create TUN device: {0}")]
    TunCreationFailed(String),

    #[error("failed to configure tunnel: {0}")]
    ConfigFailed(String),
}
