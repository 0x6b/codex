//! LAN IP detection
//!
//! Auto-detect a reachable LAN IP for the phone to connect to.

/// Detect the default LAN IP address
///
/// Prefers non-loopback, non-link-local addresses.
/// Returns the first suitable address found.
pub fn detect_lan_ip() -> Option<String> {
    #[cfg(unix)]
    {
        detect_lan_ip_unix()
    }

    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(unix)]
fn detect_lan_ip_unix() -> Option<String> {
    use std::net::IpAddr;

    // Try to get addresses from network interfaces
    if let Ok(addrs) = nix::ifaddrs::getifaddrs() {
        for ifaddr in addrs {
            // Skip loopback interfaces
            if ifaddr.interface_name.starts_with("lo") {
                continue;
            }

            // Get the address
            if let Some(addr) = ifaddr.address {
                if let Some(sockaddr) = addr.as_sockaddr_in() {
                    let ip = IpAddr::V4(sockaddr.ip());

                    // Skip loopback and link-local
                    if ip.is_loopback() || is_link_local(&ip) {
                        continue;
                    }

                    // Prefer private addresses (192.168.x.x, 10.x.x.x, 172.16-31.x.x)
                    if is_private(&ip) {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }

    None
}

fn is_link_local(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 169 && octets[1] == 254
        }
        std::net::IpAddr::V6(v6) => {
            let segments = v6.segments();
            segments[0] == 0xfe80
        }
    }
}

fn is_private(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private(),
        std::net::IpAddr::V6(_) => false, // IPv6 private addressing is complex
    }
}

/// Resolve endpoint address
///
/// Uses the provided endpoint if given, otherwise auto-detects.
pub fn resolve_endpoint(endpoint_override: Option<&str>) -> Result<String, NetworkError> {
    if let Some(ep) = endpoint_override {
        return Ok(ep.to_string());
    }

    detect_lan_ip().ok_or(NetworkError::NoLanIpDetected)
}

/// Network detection errors
#[derive(Debug, thiserror::Error)]
pub enum NetworkError {
    #[error("could not detect LAN IP - use --endpoint to specify")]
    NoLanIpDetected,
}
