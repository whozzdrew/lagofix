//! Built-in Free Cloudflare WARP (WireGuard) Per-Game Split Tunnel.
//!
//! Automatically registers a free Cloudflare WARP WireGuard keypair once, persists it in SQLite,
//! probes Cloudflare's Anycast WireGuard edge endpoints to pick the lowest-latency route, and
//! tunnels selected game UDP traffic through Cloudflare's private global backbone using `boringtun`.

use crate::platform::ipv4_udp::{build_ipv4_udp, parse_ipv4_udp};
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use boringtun::noise::{Tunn, TunnResult};
use chrono::Utc;
use phantom_proto::{InnerDataPacket, TransportProto};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};
use x25519_dalek::{PublicKey, StaticSecret};

const WARP_REG_URL: &str = "https://api.cloudflareclient.com/v0a2158/reg";
const DEFAULT_WARP_PEER_PUBKEY: &str = "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=";
const WARP_CANDIDATE_ENDPOINTS: &[&str] = &[
    "162.159.192.1:2408",
    "162.159.193.1:2408",
    "162.159.195.1:2408",
    "162.159.192.8:2408",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpCredentials {
    pub private_key_b64: String,
    pub peer_public_key_b64: String,
    pub client_ipv4: Ipv4Addr,
    pub endpoint: String,
}

#[derive(Deserialize)]
struct WarpRegResponse {
    config: Option<WarpConfigBlock>,
}

#[derive(Deserialize)]
struct WarpConfigBlock {
    peers: Option<Vec<WarpPeerBlock>>,
    interface: Option<WarpInterfaceBlock>,
}

#[derive(Deserialize)]
struct WarpPeerBlock {
    public_key: Option<String>,
    endpoint: Option<WarpEndpointBlock>,
}

#[derive(Deserialize)]
struct WarpEndpointBlock {
    v4: Option<String>,
}

#[derive(Deserialize)]
struct WarpInterfaceBlock {
    addresses: Option<WarpAddressesBlock>,
}

#[derive(Deserialize)]
struct WarpAddressesBlock {
    v4: Option<String>,
}

/// Registers a free Cloudflare WARP WireGuard device keypair (no account or payment needed).
pub async fn register_warp_account() -> Result<WarpCredentials> {
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = PublicKey::from(&secret);
    let pub_b64 = B64.encode(public.as_bytes());
    let priv_b64 = B64.encode(secret.to_bytes());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("okhttp/3.12.1")
        .build()?;

    let payload = serde_json::json!({
        "key": pub_b64,
        "install_id": "",
        "fcm_token": "",
        "tos": Utc::now().format("%Y-%m-%dT%H:%M:%S.000Z").to_string(),
        "model": "PC",
        "type": "Android",
        "locale": "en_US"
    });

    let resp = client
        .post(WARP_REG_URL)
        .header("CF-Client-Version", "a-6.11-2223")
        .json(&payload)
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(anyhow!("WARP registration HTTP {}", resp.status()));
    }

    let body: WarpRegResponse = resp.json().await?;
    let cfg = body
        .config
        .ok_or_else(|| anyhow!("WARP response missing config"))?;

    let peer_pk = cfg
        .peers
        .as_ref()
        .and_then(|p| p.first())
        .and_then(|p| p.public_key.clone())
        .unwrap_or_else(|| DEFAULT_WARP_PEER_PUBKEY.to_string());

    let endpoint = cfg
        .peers
        .as_ref()
        .and_then(|p| p.first())
        .and_then(|p| p.endpoint.as_ref())
        .and_then(|e| e.v4.clone())
        .unwrap_or_else(|| "162.159.192.1:2408".to_string());

    let client_ip_str = cfg
        .interface
        .as_ref()
        .and_then(|i| i.addresses.as_ref())
        .and_then(|a| a.v4.clone())
        .unwrap_or_else(|| "172.16.0.2".to_string());

    let client_ipv4: Ipv4Addr = client_ip_str
        .split('/')
        .next()
        .unwrap_or("172.16.0.2")
        .parse()
        .unwrap_or(Ipv4Addr::new(172, 16, 0, 2));

    info!(
        "Registered free Cloudflare WARP WireGuard keypair (client_ip={}, endpoint={})",
        client_ipv4, endpoint
    );

    Ok(WarpCredentials {
        private_key_b64: priv_b64,
        peer_public_key_b64: peer_pk,
        client_ipv4,
        endpoint,
    })
}

fn decode_key_32(b64: &str) -> Result<[u8; 32]> {
    let raw = B64.decode(b64.trim())?;
    if raw.len() != 32 {
        return Err(anyhow!("invalid WireGuard key length: {}", raw.len()));
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&raw);
    Ok(arr)
}

/// Real userspace WireGuard tunnel to Cloudflare WARP's global backbone.
pub struct WarpTunnel {
    pub endpoint: SocketAddr,
    pub client_ipv4: Ipv4Addr,
    pub handshake_rtt_ms: f64,
    socket: Arc<UdpSocket>,
    tunn: Arc<Mutex<Tunn>>,
    connected: Arc<AtomicBool>,
    pub packets_sent: Arc<AtomicU64>,
}

impl WarpTunnel {
    pub async fn connect(creds: &WarpCredentials) -> Result<(Arc<Self>, mpsc::Receiver<InnerDataPacket>)> {
        let priv_bytes = decode_key_32(&creds.private_key_b64)?;
        let peer_bytes = decode_key_32(&creds.peer_public_key_b64)?;

        let mut candidates: Vec<SocketAddr> = Vec::new();
        if let Ok(addr) = creds.endpoint.parse::<SocketAddr>() {
            candidates.push(addr);
        }
        for ep in WARP_CANDIDATE_ENDPOINTS {
            if let Ok(addr) = ep.parse::<SocketAddr>() {
                if !candidates.contains(&addr) {
                    candidates.push(addr);
                }
            }
        }

        // Probe candidates by performing a real WireGuard handshake initiation and picking the fastest responder
        let mut best: Option<(SocketAddr, Arc<UdpSocket>, Tunn, f64)> = None;

        for ep in candidates.into_iter().take(4) {
            let secret = StaticSecret::from(priv_bytes);
            let peer_pk = PublicKey::from(peer_bytes);
            let mut tunn = Tunn::new(secret, peer_pk, None, Some(25), 0, None);

            let sock = UdpSocket::bind("0.0.0.0:0").await?;
            sock.connect(ep).await?;

            let mut dst = vec![0u8; 2048];
            let init_pkt = match tunn.format_handshake_initiation(&mut dst, false) {
                TunnResult::WriteToNetwork(data) => data.to_vec(),
                _ => continue,
            };

            let start = Instant::now();
            if sock.send(&init_pkt).await.is_err() {
                continue;
            }

            let mut rbuf = [0u8; 2048];
            let recv_res = tokio::time::timeout(Duration::from_millis(1200), sock.recv(&mut rbuf)).await;
            let Ok(Ok(n)) = recv_res else {
                continue;
            };
            let rtt_ms = start.elapsed().as_secs_f64() * 1000.0;

            let mut out_buf = [0u8; 2048];
            match tunn.decapsulate(None, &rbuf[..n], &mut out_buf) {
                TunnResult::WriteToNetwork(keepalive_pkt) => {
                    let _ = sock.send(keepalive_pkt).await;
                    let is_better = best
                        .as_ref()
                        .map(|(_, _, _, best_rtt)| rtt_ms < *best_rtt)
                        .unwrap_or(true);
                    if is_better {
                        best = Some((ep, Arc::new(sock), tunn, rtt_ms));
                    }
                }
                TunnResult::Done => {
                    let is_better = best
                        .as_ref()
                        .map(|(_, _, _, best_rtt)| rtt_ms < *best_rtt)
                        .unwrap_or(true);
                    if is_better {
                        best = Some((ep, Arc::new(sock), tunn, rtt_ms));
                    }
                }
                _ => {}
            }
        }

        let (endpoint, socket, tunn, handshake_rtt_ms) =
            best.ok_or_else(|| anyhow!("Unable to complete WireGuard handshake with Cloudflare WARP edge"))?;

        info!(
            "Cloudflare WARP WireGuard tunnel established to {} (RTT {:.1} ms)",
            endpoint, handshake_rtt_ms
        );

        let tunn = Arc::new(Mutex::new(tunn));
        let connected = Arc::new(AtomicBool::new(true));
        let packets_sent = Arc::new(AtomicU64::new(0));
        let (rx_tx, rx_rx) = mpsc::channel::<InnerDataPacket>(1024);

        // Receiver loop: decapsulate incoming WireGuard frames -> parse inner IPv4+UDP -> yield replies
        let sock_rx = socket.clone();
        let tunn_rx = tunn.clone();
        let conn_rx = connected.clone();
        tokio::spawn(async move {
            let mut rbuf = vec![0u8; 2048];
            let mut dec_buf = vec![0u8; 2048];
            while conn_rx.load(Ordering::Relaxed) {
                let n = match sock_rx.recv(&mut rbuf).await {
                    Ok(n) => n,
                    Err(e) => {
                        warn!("WARP WireGuard recv error: {}", e);
                        break;
                    }
                };
                let action = {
                    let mut t = tunn_rx.lock().unwrap();
                    match t.decapsulate(None, &rbuf[..n], &mut dec_buf) {
                        TunnResult::WriteToTunnelV4(ip_pkt, _) => Some((None, Some(ip_pkt.to_vec()))),
                        TunnResult::WriteToNetwork(net_pkt) => Some((Some(net_pkt.to_vec()), None)),
                        _ => None,
                    }
                };
                if let Some((net_out, tun_in)) = action {
                    if let Some(pkt) = net_out {
                        let _ = sock_rx.send(&pkt).await;
                    }
                    if let Some(ip_pkt) = tun_in {
                        if let Some(parsed) = parse_ipv4_udp(&ip_pkt) {
                            let inner = InnerDataPacket {
                                proto: TransportProto::Udp,
                                remote_addr: SocketAddr::V4(parsed.src),
                                local_port: parsed.dst.port(),
                                payload: parsed.payload,
                            };
                            if rx_tx.send(inner).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            conn_rx.store(false, Ordering::Relaxed);
        });

        // WireGuard timer tick loop (keepalives + rekeying every 250ms)
        let sock_tm = socket.clone();
        let tunn_tm = tunn.clone();
        let conn_tm = connected.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(250));
            let mut out_buf = vec![0u8; 2048];
            while conn_tm.load(Ordering::Relaxed) {
                interval.tick().await;
                let maybe_pkt = {
                    let mut t = tunn_tm.lock().unwrap();
                    match t.update_timers(&mut out_buf) {
                        TunnResult::WriteToNetwork(pkt) => Some(pkt.to_vec()),
                        _ => None,
                    }
                };
                if let Some(pkt) = maybe_pkt {
                    if sock_tm.send(&pkt).await.is_err() {
                        debug!("WARP timer packet send failed");
                        break;
                    }
                }
            }
        });

        Ok((
            Arc::new(Self {
                endpoint,
                client_ipv4: creds.client_ipv4,
                handshake_rtt_ms: (handshake_rtt_ms * 100.0).round() / 100.0,
                socket,
                tunn,
                connected,
                packets_sent,
            }),
            rx_rx,
        ))
    }

    pub async fn send_udp(
        &self,
        remote_addr: SocketAddr,
        local_port: u16,
        payload: &[u8],
    ) -> Result<()> {
        if !self.connected.load(Ordering::Relaxed) {
            return Err(anyhow!("WARP tunnel disconnected"));
        }
        let SocketAddr::V4(remote_v4) = remote_addr else {
            return Ok(());
        };

        let inner_ip = build_ipv4_udp(
            self.client_ipv4,
            local_port,
            *remote_v4.ip(),
            remote_v4.port(),
            payload,
        );

        let encrypted = {
            let mut out_buf = vec![0u8; inner_ip.len() + 148];
            let mut t = self.tunn.lock().unwrap();
            match t.encapsulate(&inner_ip, &mut out_buf) {
                TunnResult::WriteToNetwork(pkt) => Some(pkt.to_vec()),
                _ => None,
            }
        };

        if let Some(pkt) = encrypted {
            self.socket.send(&pkt).await?;
            self.packets_sent.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn disconnect(&self) {
        self.connected.store(false, Ordering::Relaxed);
    }
}
