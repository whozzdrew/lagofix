use phantom_proto::NetworkAdapterInfo;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use sysinfo::Networks;

pub fn list_network_adapters() -> Vec<NetworkAdapterInfo> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };

    let mut grouped: HashMap<String, Vec<String>> = HashMap::new();
    for iface in addrs {
        grouped
            .entry(iface.name.clone())
            .or_default()
            .push(iface.addr.ip().to_string());
    }

    let mut out: Vec<NetworkAdapterInfo> = grouped
        .into_iter()
        .map(|(name, ips)| {
            let is_up = ips.iter().any(|ip| ip != "127.0.0.1" && ip != "::1");
            NetworkAdapterInfo {
                description: name.clone(),
                name,
                ips,
                is_up,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub struct BandwidthMonitor {
    networks: Networks,
    last_tick: Instant,
}

impl BandwidthMonitor {
    pub fn new() -> Self {
        Self {
            networks: Networks::new_with_refreshed_list(),
            last_tick: Instant::now(),
        }
    }

    /// Returns `(download_kbps, upload_kbps)` since last sample.
    pub fn sample_kbps(&mut self, selected_adapter: Option<&str>) -> (f64, f64) {
        self.networks.refresh();
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).max(Duration::from_millis(50));
        self.last_tick = now;

        let mut rx_bytes = 0u64;
        let mut tx_bytes = 0u64;

        for (name, data) in self.networks.list() {
            if let Some(sel) = selected_adapter {
                if !sel.is_empty() && name != sel {
                    continue;
                }
            }
            if name == "lo" || name.starts_with("Loopback") {
                continue;
            }
            rx_bytes += data.received();
            tx_bytes += data.transmitted();
        }

        let secs = elapsed.as_secs_f64();
        let down_kbps = (rx_bytes as f64 * 8.0) / 1000.0 / secs;
        let up_kbps = (tx_bytes as f64 * 8.0) / 1000.0 / secs;
        ((down_kbps * 10.0).round() / 10.0, (up_kbps * 10.0).round() / 10.0)
    }
}

impl Default for BandwidthMonitor {
    fn default() -> Self {
        Self::new()
    }
}

/// Discovers public IP via lightweight DNS-over-UDP TXT query to OpenDNS (`myip.opendns.com` @ `208.67.222.222`).
/// Falls back cleanly to `None` if offline or blocked.
pub async fn detect_public_ip() -> Option<String> {
    use tokio::net::UdpSocket;
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let addr: std::net::SocketAddr = "208.67.222.222:53".parse().ok()?;

    // DNS query for myip.opendns.com (TYPE A = 1)
    let mut pkt = vec![0xAB, 0xCD, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    for label in ["myip", "opendns", "com"] {
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x01]);

    sock.send_to(&pkt, addr).await.ok()?;
    let mut buf = [0u8; 512];
    let n = tokio::time::timeout(Duration::from_millis(1200), sock.recv(&mut buf))
        .await
        .ok()?
        .ok()?;
    if n < 16 {
        return None;
    }
    // Answer RDATA for A record is the last 4 bytes when ANCOUNT >= 1 and RDLENGTH == 4
    let ancount = u16::from_be_bytes([buf[6], buf[7]]);
    if ancount >= 1 && n >= 4 {
        let ip = std::net::Ipv4Addr::new(buf[n - 4], buf[n - 3], buf[n - 2], buf[n - 1]);
        return Some(ip.to_string());
    }
    None
}
