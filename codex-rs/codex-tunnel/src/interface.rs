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
        configure_macos(device_name, address)
    }

    #[cfg(target_os = "linux")]
    {
        configure_linux(device_name, address)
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
    let ip = parts
        .first()
        .ok_or_else(|| InterfaceError::InvalidAddress(address.to_string()))?;
    let cidr: u8 = parts
        .get(1)
        .unwrap_or(&"24")
        .parse()
        .map_err(|_| InterfaceError::InvalidAddress(address.to_string()))?;

    // Convert CIDR to netmask (e.g., 24 -> 255.255.255.0)
    let netmask = cidr_to_netmask(cidr);

    // For macOS TUN (point-to-point), we set: local_ip dest_ip netmask
    // The dest IP is the client (10.100.0.2 for our case)
    let client_ip = "10.100.0.2";

    eprintln!(
        "Configuring interface: ifconfig {device_name} inet {ip} {client_ip} netmask {netmask} up"
    );

    // Configure interface with proper netmask
    // Use absolute path - sudo strips PATH
    let status = Command::new("/sbin/ifconfig")
        .args([device_name, "inet", ip, client_ip, "netmask", &netmask, "up"])
        .status()
        .map_err(|e| InterfaceError::CommandFailed(format!("ifconfig: {e}")))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ifconfig exited with status: {status}"
        )));
    }

    // Add route for the WireGuard subnet
    // Calculate network address from IP and CIDR
    let network = calculate_network(ip, cidr)?;

    eprintln!(
        "Adding route: route -n add -net {network}/{cidr} -interface {device_name}"
    );

    // macOS route syntax: route -n add -net <network>/<cidr> -interface <dev>
    let output = Command::new("/sbin/route")
        .args([
            "-n",
            "add",
            "-net",
            &format!("{network}/{cidr}"),
            "-interface",
            device_name,
        ])
        .output()
        .map_err(|e| InterfaceError::CommandFailed(format!("route add: {e}")))?;

    if !output.status.success() {
        let status = output.status;
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!(
            "Route command failed (status {status}): {stderr}"
        );

        // Try alternative syntax without CIDR
        eprintln!(
            "Trying alternative: route -n add -net {network} -netmask {netmask} -interface {device_name}"
        );

        let output2 = Command::new("/sbin/route")
            .args([
                "-n",
                "add",
                "-net",
                &network,
                "-netmask",
                &netmask,
                "-interface",
                device_name,
            ])
            .output();

        if let Ok(o) = output2 {
            if !o.status.success() {
                let stderr = String::from_utf8_lossy(&o.stderr);
                eprintln!(
                    "Alternative route also failed: {stderr}"
                );
            } else {
                eprintln!("Alternative route succeeded");
            }
        }
    } else {
        eprintln!("Route added successfully");
    }

    Ok(())
}

/// Convert CIDR prefix length to dotted-decimal netmask
fn cidr_to_netmask(cidr: u8) -> String {
    let mask: u32 = if cidr == 0 {
        0
    } else {
        !0u32 << (32 - cidr)
    };
    let octet1 = (mask >> 24) & 0xFF;
    let octet2 = (mask >> 16) & 0xFF;
    let octet3 = (mask >> 8) & 0xFF;
    let octet4 = mask & 0xFF;
    format!(
        "{octet1}.{octet2}.{octet3}.{octet4}"
    )
}

/// Calculate network address from IP and CIDR
fn calculate_network(ip: &str, cidr: u8) -> Result<String, InterfaceError> {
    let octets: Vec<u8> = ip
        .split('.')
        .map(|s| {
            s.parse::<u8>()
                .map_err(|_| InterfaceError::InvalidAddress(ip.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;

    if octets.len() != 4 {
        return Err(InterfaceError::InvalidAddress(ip.to_string()));
    }

    let ip_u32 =
        ((octets[0] as u32) << 24) | ((octets[1] as u32) << 16) | ((octets[2] as u32) << 8) | (octets[3] as u32);

    let mask: u32 = if cidr == 0 {
        0
    } else {
        !0u32 << (32 - cidr)
    };
    let network = ip_u32 & mask;
    let octet1 = (network >> 24) & 0xFF;
    let octet2 = (network >> 16) & 0xFF;
    let octet3 = (network >> 8) & 0xFF;
    let octet4 = network & 0xFF;

    Ok(format!(
        "{octet1}.{octet2}.{octet3}.{octet4}"
    ))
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
        .map_err(|e| InterfaceError::CommandFailed(format!("ip addr add: {e}")))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ip addr add exited with status: {status}"
        )));
    }

    // Bring interface up
    let status = Command::new(ip_path)
        .args(["link", "set", device_name, "up"])
        .status()
        .map_err(|e| InterfaceError::CommandFailed(format!("ip link set up: {e}")))?;

    if !status.success() {
        return Err(InterfaceError::CommandFailed(format!(
            "ip link set up exited with status: {status}"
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

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    #[error("platform not supported")]
    UnsupportedPlatform,
}
