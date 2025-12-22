//! Network interface configuration
//!
//! Configure TUN interface with IP address and bring it up.
//! Uses absolute paths for system commands (sudo strips PATH).

/// Configure a TUN interface with IP address by name
///
/// # Arguments
///
/// * `device_name` - The TUN device name (e.g., "utun0")
/// * `address` - IP address with CIDR (e.g., "10.100.0.1/24")
///
/// # Errors
///
/// Returns error if interface configuration fails.
#[allow(unreachable_code)]
pub fn configure_interface_by_name(device_name: &str, address: &str) -> Result<(), InterfaceError> {
    #[cfg(target_os = "macos")]
    {
        return configure_macos(device_name, address);
    }

    #[cfg(target_os = "linux")]
    {
        return configure_linux(device_name, address);
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Err(InterfaceError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "macos")]
fn configure_macos(device_name: &str, address: &str) -> Result<(), InterfaceError> {
    use std::process::Command;

    // Parse address to get IP and netmask
    let parts: Vec<&str> = address.split('/').collect();
    let ip = parts.first().ok_or_else(|| InterfaceError::InvalidAddress(address.to_string()))?;
    let _cidr: u8 = parts
        .get(1)
        .unwrap_or(&"24")
        .parse()
        .map_err(|_| InterfaceError::InvalidAddress(address.to_string()))?;

    // Use absolute path - sudo strips PATH
    let status = Command::new("/sbin/ifconfig")
        .args([device_name, "inet", ip, ip, "up"])
        .status()
        .map_err(|e| InterfaceError::CommandFailed(format!("ifconfig: {}", e)))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ifconfig exited with status: {}",
            status
        )));
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn configure_linux(device_name: &str, address: &str) -> Result<(), InterfaceError> {
    use std::process::Command;

    // Try /sbin/ip first, then /usr/sbin/ip
    let ip_path = if std::path::Path::new("/sbin/ip").exists() {
        "/sbin/ip"
    } else {
        "/usr/sbin/ip"
    };

    // Add address
    let status = Command::new(ip_path)
        .args(["addr", "add", address, "dev", device_name])
        .status()
        .map_err(|e| InterfaceError::CommandFailed(format!("ip addr add: {}", e)))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ip addr add exited with status: {}",
            status
        )));
    }

    // Bring interface up
    let status = Command::new(ip_path)
        .args(["link", "set", device_name, "up"])
        .status()
        .map_err(|e| InterfaceError::CommandFailed(format!("ip link set up: {}", e)))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ip link set up exited with status: {}",
            status
        )));
    }

    Ok(())
}

/// Interface configuration errors
#[derive(Debug, thiserror::Error)]
pub enum InterfaceError {
    #[error("invalid address format: {0}")]
    InvalidAddress(String),

    #[error("command failed: {0}")]
    CommandFailed(String),

    #[error("platform not supported")]
    UnsupportedPlatform,
}
