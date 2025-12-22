//! TUN device creation
//!
//! Platform-specific TUN device creation:
//! - macOS: utun via SYSPROTO_CONTROL socket
//! - Linux: /dev/net/tun with TUNSETIFF ioctl

/// TUN device handle
pub struct TunDevice {
    /// Device name (e.g., "utun0" on macOS, "tun0" on Linux)
    pub name: String,

    /// File descriptor (for platform-specific operations)
    #[cfg(unix)]
    #[allow(dead_code)]
    pub fd: std::os::unix::io::RawFd,
}

impl TunDevice {
    /// Create a new TUN device
    ///
    /// # Errors
    ///
    /// Returns error if:
    /// - Not running as root/sudo
    /// - No available TUN slots
    /// - Platform not supported
    #[allow(unreachable_code)]
    pub fn create() -> Result<Self, TunError> {
        #[cfg(target_os = "macos")]
        {
            return create_utun_macos();
        }

        #[cfg(target_os = "linux")]
        {
            return create_tun_linux();
        }

        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Err(TunError::UnsupportedPlatform)
        }
    }
}

/// TUN device creation errors
#[derive(Debug, thiserror::Error)]
pub enum TunError {
    #[error("permission denied - must run as root/sudo")]
    PermissionDenied,

    #[error("no available TUN device slots")]
    NoAvailableSlots,

    #[error("platform not supported")]
    UnsupportedPlatform,

    #[error("system error: {0}")]
    SystemError(String),
}

// Platform-specific implementations

#[cfg(target_os = "macos")]
fn create_utun_macos() -> Result<TunDevice, TunError> {
    // TODO: Implement macOS utun creation
    // 1. Create socket with SYSPROTO_CONTROL
    // 2. Connect to "com.apple.net.utun_control"
    // 3. Get device name from socket
    Err(TunError::SystemError("macOS utun not yet implemented".to_string()))
}

#[cfg(target_os = "linux")]
fn create_tun_linux() -> Result<TunDevice, TunError> {
    // TODO: Implement Linux tun creation
    // 1. Open /dev/net/tun
    // 2. TUNSETIFF ioctl with IFF_TUN | IFF_NO_PI
    // 3. Get device name from ioctl
    Err(TunError::SystemError("Linux tun not yet implemented".to_string()))
}
