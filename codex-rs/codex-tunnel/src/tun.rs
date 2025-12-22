//! TUN device creation
//!
//! Platform-specific TUN device creation:
//! - macOS: utun via SYSPROTO_CONTROL socket
//! - Linux: /dev/net/tun with TUNSETIFF ioctl

use std::os::unix::io::RawFd;

/// TUN device handle
pub struct TunDevice {
    /// Device name (e.g., "utun0" on macOS, "tun0" on Linux)
    pub name: String,

    /// File descriptor (for platform-specific operations)
    #[cfg(unix)]
    pub fd: RawFd,
}

impl Drop for TunDevice {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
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

    #[error("io error: {0}")]
    IoError(#[from] std::io::Error),
}

// ============================================================================
// macOS implementation
// ============================================================================

#[cfg(target_os = "macos")]
mod macos_constants {
    use libc::{c_char, c_int, c_uint};

    // From sys/sys_domain.h
    pub const SYSPROTO_CONTROL: c_int = 2;
    pub const AF_SYS_CONTROL: u16 = 2;

    // From sys/kern_control.h
    pub const CTLIOCGINFO: libc::c_ulong = 0xc0644e03; // _IOWR('N', 3, struct ctl_info)
    pub const MAX_KCTL_NAME: usize = 96;

    // From net/if_utun.h
    pub const UTUN_CONTROL_NAME: &str = "com.apple.net.utun_control";
    pub const UTUN_OPT_IFNAME: c_int = 2;

    /// struct ctl_info from sys/kern_control.h
    #[repr(C)]
    pub struct ctl_info {
        pub ctl_id: c_uint,
        pub ctl_name: [c_char; MAX_KCTL_NAME],
    }

    /// struct sockaddr_ctl from sys/kern_control.h
    #[repr(C)]
    pub struct sockaddr_ctl {
        pub sc_len: u8,
        pub sc_family: u8,
        pub ss_sysaddr: u16,
        pub sc_id: c_uint,
        pub sc_unit: c_uint,
        pub sc_reserved: [c_uint; 5],
    }
}

#[cfg(target_os = "macos")]
fn create_utun_macos() -> Result<TunDevice, TunError> {
    use macos_constants::*;
    use std::ffi::CStr;
    use std::mem;

    // 1. Create socket with PF_SYSTEM, SOCK_DGRAM, SYSPROTO_CONTROL
    let fd = unsafe { libc::socket(libc::PF_SYSTEM, libc::SOCK_DGRAM, SYSPROTO_CONTROL) };

    if fd < 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EPERM) {
            return Err(TunError::PermissionDenied);
        }
        return Err(TunError::SystemError(format!("socket() failed: {}", err)));
    }

    // 2. Get control ID for utun
    let mut ctl_info = ctl_info {
        ctl_id: 0,
        ctl_name: [0; MAX_KCTL_NAME],
    };

    // Copy control name
    let name_bytes = UTUN_CONTROL_NAME.as_bytes();
    for (i, &b) in name_bytes.iter().enumerate() {
        if i >= MAX_KCTL_NAME - 1 {
            break;
        }
        ctl_info.ctl_name[i] = b as libc::c_char;
    }

    let ret = unsafe { libc::ioctl(fd, CTLIOCGINFO, &mut ctl_info) };
    if ret < 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(TunError::SystemError(format!("ioctl(CTLIOCGINFO) failed: {}", err)));
    }

    // 3. Connect to create the utun device
    // sc_unit = 0 means auto-assign
    let sc = sockaddr_ctl {
        sc_len: mem::size_of::<sockaddr_ctl>() as u8,
        sc_family: libc::AF_SYSTEM as u8,
        ss_sysaddr: AF_SYS_CONTROL,
        sc_id: ctl_info.ctl_id,
        sc_unit: 0, // 0 = auto-assign, N = utun(N-1)
        sc_reserved: [0; 5],
    };

    let ret = unsafe {
        libc::connect(
            fd,
            &sc as *const sockaddr_ctl as *const libc::sockaddr,
            mem::size_of::<sockaddr_ctl>() as libc::socklen_t,
        )
    };

    if ret < 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        if err.raw_os_error() == Some(libc::EBUSY) {
            return Err(TunError::NoAvailableSlots);
        }
        return Err(TunError::SystemError(format!("connect() failed: {}", err)));
    }

    // 4. Get the interface name
    let mut ifname = [0u8; libc::IFNAMSIZ];
    let mut ifname_len = ifname.len() as libc::socklen_t;

    let ret = unsafe {
        libc::getsockopt(
            fd,
            SYSPROTO_CONTROL,
            UTUN_OPT_IFNAME,
            ifname.as_mut_ptr() as *mut libc::c_void,
            &mut ifname_len,
        )
    };

    if ret < 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(TunError::SystemError(format!("getsockopt(UTUN_OPT_IFNAME) failed: {}", err)));
    }

    // Convert to string
    let name = unsafe { CStr::from_ptr(ifname.as_ptr() as *const libc::c_char) }
        .to_string_lossy()
        .into_owned();

    eprintln!("codex-tunnel: created TUN device: {}", name);

    Ok(TunDevice { name, fd })
}

// ============================================================================
// Linux implementation (stub for now)
// ============================================================================

#[cfg(target_os = "linux")]
fn create_tun_linux() -> Result<TunDevice, TunError> {
    // TODO: Implement Linux tun creation
    // 1. Open /dev/net/tun
    // 2. TUNSETIFF ioctl with IFF_TUN | IFF_NO_PI
    // 3. Get device name from ioctl
    Err(TunError::SystemError("Linux tun not yet implemented".to_string()))
}
