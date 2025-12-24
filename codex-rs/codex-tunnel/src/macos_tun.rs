//! macOS TUN device wrapper
//!
//! On macOS, the utun device always adds/expects a 4-byte address family header,
//! but gotatun expects raw IP packets. This wrapper handles the translation.

use std::io;
use std::iter;
use std::sync::Arc;
use tokio::sync::watch;

use gotatun::packet::Ip;
use gotatun::packet::Packet;
use gotatun::packet::PacketBufPool;
use gotatun::tun::IpRecv;
use gotatun::tun::IpSend;
use gotatun::tun::MtuWatcher;
use tun::AbstractDevice;

/// 4-byte address family header length
const AF_HEADER_LEN: usize = 4;

/// AF_INET value on macOS (in network byte order for the header)
const AF_INET_HEADER: [u8; 4] = [0, 0, 0, 2]; // AF_INET = 2

/// AF_INET6 value on macOS (in network byte order for the header)
const AF_INET6_HEADER: [u8; 4] = [0, 0, 0, 30]; // AF_INET6 = 30

/// Wrapper for macOS utun that strips/adds the 4-byte AF header
/// Implements gotatun's IpSend and IpRecv traits
#[derive(Clone)]
pub struct MacOsTunDevice {
    inner: Arc<tun::AsyncDevice>,
    mtu: MtuWatcher,
}

impl MacOsTunDevice {
    /// Create a new wrapper around an AsyncDevice
    pub fn new(device: tun::AsyncDevice) -> io::Result<Self> {
        let mtu = device.mtu().map_err(|e| io::Error::other(e.to_string()))?;
        let (tx, rx) = watch::channel(mtu);

        let inner = Arc::new(device);
        let inner_weak = Arc::downgrade(&inner);

        // Poll for MTU changes
        tokio::spawn(async move {
            let mut current_mtu = mtu;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let Some(dev) = inner_weak.upgrade() else {
                    break;
                };
                if let Ok(new_mtu) = dev.mtu()
                    && new_mtu != current_mtu
                {
                    current_mtu = new_mtu;
                    let _ = tx.send(current_mtu);
                }
            }
        });

        Ok(Self {
            inner,
            mtu: rx.into(),
        })
    }
}

impl IpSend for MacOsTunDevice {
    async fn send(&mut self, packet: Packet<Ip>) -> io::Result<()> {
        let buf = packet.into_bytes();

        if buf.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Empty packet"));
        }

        // Determine if IPv4 or IPv6 from the version nibble
        let version = buf[0] >> 4;
        let header = match version {
            4 => AF_INET_HEADER,
            6 => AF_INET6_HEADER,
            v => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Unknown IP version: {v}"),
                ));
            }
        };

        // Log packet info for debugging
        if buf.len() >= 20 && version == 4 {
            let src_ip = format!("{}.{}.{}.{}", buf[12], buf[13], buf[14], buf[15]);
            let dst_ip = format!("{}.{}.{}.{}", buf[16], buf[17], buf[18], buf[19]);
            let protocol = buf[9];
            log::debug!(
                "TUN send: {} -> {} (proto={}, {} bytes)",
                src_ip,
                dst_ip,
                protocol,
                buf.len()
            );
        }

        // Prepend the AF header
        let mut full_buf = Vec::with_capacity(AF_HEADER_LEN + buf.len());
        full_buf.extend_from_slice(&header);
        full_buf.extend_from_slice(&buf);

        // Send to the device
        self.inner.send(&full_buf).await?;
        Ok(())
    }
}

impl IpRecv for MacOsTunDevice {
    async fn recv<'a>(
        &'a mut self,
        pool: &mut PacketBufPool,
    ) -> io::Result<impl Iterator<Item = Packet<Ip>> + Send + 'a> {
        let mut packet = pool.get();

        // We need extra space for the AF header
        let max_size = packet.len();
        let mut full_buf = vec![0u8; max_size + AF_HEADER_LEN];

        // Read from the device (includes AF header)
        let n = self.inner.recv(&mut full_buf).await?;

        if n < AF_HEADER_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Packet too short: {n} bytes"),
            ));
        }

        // Skip the 4-byte header and copy the IP packet
        let ip_len = n - AF_HEADER_LEN;
        packet[..ip_len].copy_from_slice(&full_buf[AF_HEADER_LEN..n]);
        packet.truncate(ip_len);

        // Log packet info for debugging
        if ip_len >= 20 {
            let buf = &full_buf[AF_HEADER_LEN..n];
            let version = buf[0] >> 4;
            if version == 4 {
                let src_ip = format!("{}.{}.{}.{}", buf[12], buf[13], buf[14], buf[15]);
                let dst_ip = format!("{}.{}.{}.{}", buf[16], buf[17], buf[18], buf[19]);
                let protocol = buf[9];
                log::debug!(
                    "TUN recv: {} -> {} (proto={}, {} bytes)",
                    src_ip,
                    dst_ip,
                    protocol,
                    ip_len
                );
            }
        }

        match packet.try_into_ip() {
            Ok(ip_packet) => Ok(iter::once(ip_packet)),
            Err(e) => Err(io::Error::other(e.to_string())),
        }
    }

    fn mtu(&self) -> MtuWatcher {
        self.mtu.clone()
    }
}
