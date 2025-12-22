//! Gotatun API Spike
//!
//! This is a compile-only validation of the gotatun API.
//! It does NOT require root/TUN/privileges - pure API shape validation.
//!
//! Run with: cargo check -p gotatun-spike
//!
//! ## Findings
//!
//! After investigation of the gotatun repository:
//!
//! ### Key Types
//! - `DeviceHandle<T>` - Main tunnel device, generic over transport types
//! - `DeviceConfig` - Configuration containing API server
//! - `UdpSocketFactory` - Concrete type implementing UDP transport
//! - `DefaultDeviceTransports` - Default transport type alias
//!
//! ### Creation Pattern (from CLI)
//! ```ignore
//! let config = DeviceConfig { api_server: Some(api_server) };
//! let device: DeviceHandle<DefaultDeviceTransports> =
//!     DeviceHandle::from_tun_name(UdpSocketFactory, tun_name, config).await?;
//! ```
//!
//! ### Key Types (x25519)
//! gotatun re-exports from x25519_dalek:
//! - `StaticSecret` - Private key (use `random_from_rng(rng)` to generate)
//! - `PublicKey` - Public key
//! - `EphemeralSecret` - Ephemeral private key
//!
//! ### Configuration
//! Uses WireGuard text protocol via API server (Unix socket).
//! Methods available on DeviceHandle:
//! - `set_key()` - Set private key
//! - `set_port()` - Set listen port
//! - `update_peer()` - Add/modify peers
//! - `clear_peers()` - Remove all peers
//! - `stop()` - Shutdown
//!
//! ### TUN Device
//! TUN device must be created EXTERNALLY and its name passed to gotatun.
//! gotatun does NOT create the TUN device itself.
//!
//! ### Required Features
//! - `device` - Enables DeviceHandle and related types
//! - `tun` - Enables TUN device integration

// Validate x25519 key types are accessible
use gotatun::x25519::{PublicKey, StaticSecret};

// Validate we can use the key types without privileges
fn validate_key_types() {
    // Generate a static secret (private key) using thread_rng
    // Note: Must use rand 0.8 API to match x25519-dalek's rand_core 0.6 requirement
    let mut rng = rand::thread_rng();
    let secret = StaticSecret::random_from_rng(&mut rng);

    // Derive public key from secret
    let public = PublicKey::from(&secret);

    // Validate we can access the bytes
    let _secret_bytes: &[u8; 32] = secret.as_bytes();
    let _public_bytes: [u8; 32] = public.to_bytes();

    println!("Key generation works!");
    println!("Public key: {:?}", _public_bytes);
}

// Note: We cannot validate DeviceHandle creation without TUN privileges.
// The following would require root:
//
// use gotatun::device::{DeviceHandle, DeviceConfig, DefaultDeviceTransports};
// use gotatun::udp::UdpSocketFactory;
//
// async fn create_device(tun_name: &str) -> DeviceHandle<DefaultDeviceTransports> {
//     let config = DeviceConfig::default();
//     DeviceHandle::from_tun_name(UdpSocketFactory, tun_name, config).await.unwrap()
// }

fn main() {
    println!("=== Gotatun API Spike ===\n");

    // Validate key types work
    validate_key_types();

    println!("\n=== Spike Complete ===");
    println!("\nFindings:");
    println!("1. x25519 key types are re-exported and usable");
    println!("2. Key generation: StaticSecret::random_from_rng(&mut rng)");
    println!("3. PublicKey can be derived from StaticSecret");
    println!("4. DeviceHandle requires TUN device name (external creation)");
    println!("5. Configuration via WireGuard text protocol (API server)");
    println!("6. IMPORTANT: Must use rand 0.8 (not 0.9) to match x25519-dalek's rand_core 0.6");
    println!("\nBlockers: None identified");
    println!("Pinned revision: 67532654eeb89253de732001438d1c2554b2ac04");
}
