use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use bytes::BytesMut;
use phantom_proto::{
    InnerDataPacket, KeyPair, PacketType, ProbePacket, TransportProto, TunnelCipher, TunnelHeader,
    HEADER_LEN, PROTO_VERSION,
};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, warn};

const MAX_RECV_SIZE: usize = 2048;

#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub rtt_ms: f64,
    pub node_load_pct: u8,
    pub active_sessions: u16,
}

/// Sends a single lightweight UDP probe to a `phantom-node` and measures RTT + node load.
pub async fn probe_node(node_addr: SocketAddr, seq: u32, timeout: Duration) -> Result<ProbeOutcome> {
    let bind_addr = if node_addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let sock = UdpSocket::bind(bind_addr).await?;
    sock.connect(node_addr).await?;

    let ts_us = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64;

    let probe = ProbePacket {
        seq,
        client_ts_us: ts_us,
        node_load_pct: 0,
        active_sessions: 0,
    };

    let hdr = TunnelHeader {
        version: PROTO_VERSION,
        packet_type: PacketType::ProbeReq,
        path_id: 0,
        session_id: 0,
        mp_seq: seq,
        counter: 0,
    };

    let mut out = BytesMut::with_capacity(HEADER_LEN + ProbePacket::LEN);
    hdr.encode(&mut out);
    out.extend_from_slice(&probe.encode());

    let start = Instant::now();
    sock.send(&out).await?;

    let mut buf = [0u8; 256];
    let n = tokio::time::timeout(timeout, sock.recv(&mut buf)).await??;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    let resp_hdr = TunnelHeader::decode(&buf[..n])?;
    if resp_hdr.packet_type != PacketType::ProbeResp {
        return Err(anyhow!("unexpected packet type in probe response"));
    }
    let resp_probe = ProbePacket::decode(&buf[HEADER_LEN..n])?;
    if resp_probe.seq != seq {
        return Err(anyhow!("mismatched probe sequence number"));
    }

    Ok(ProbeOutcome {
        rtt_ms: elapsed_ms,
        node_load_pct: resp_probe.node_load_pct,
        active_sessions: resp_probe.active_sessions,
    })
}

pub struct TunnelSession {
    pub node_id: String,
    pub node_addr: SocketAddr,
    pub session_id: u32,
    pub path_id: u8,
    pub mtu: u16,
    socket: Arc<UdpSocket>,
    cipher: Arc<Mutex<TunnelCipher>>,
    connected: Arc<AtomicBool>,
    pub packets_sent: Arc<AtomicU64>,
    pub bytes_sent: Arc<AtomicU64>,
    pub bytes_received: Arc<AtomicU64>,
}

impl TunnelSession {
    pub async fn connect(
        node_id: String,
        node_addr: SocketAddr,
        node_pubkey_b64: Option<&str>,
        path_id: u8,
        mtu: u16,
    ) -> Result<(Self, mpsc::Receiver<InnerDataPacket>)> {
        let bind_addr = if node_addr.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = Arc::new(UdpSocket::bind(bind_addr).await?);
        socket.connect(node_addr).await?;

        let client_kp = KeyPair::generate();
        let init_hdr = TunnelHeader {
            version: PROTO_VERSION,
            packet_type: PacketType::HandshakeInit,
            path_id,
            session_id: 0,
            mp_seq: 0,
            counter: 0,
        };
        let mut init_buf = BytesMut::with_capacity(HEADER_LEN + 32);
        init_hdr.encode(&mut init_buf);
        init_buf.extend_from_slice(client_kp.public.as_bytes());

        socket.send(&init_buf).await?;

        let mut resp_buf = [0u8; 256];
        let n = tokio::time::timeout(Duration::from_secs(3), socket.recv(&mut resp_buf))
            .await
            .map_err(|_| anyhow!("tunnel handshake timed out"))??;

        let resp_hdr = TunnelHeader::decode(&resp_buf[..n])?;
        if resp_hdr.packet_type != PacketType::HandshakeResp || n < HEADER_LEN + 32 {
            return Err(anyhow!("invalid handshake response from node"));
        }

        let mut server_pk = [0u8; 32];
        server_pk.copy_from_slice(&resp_buf[HEADER_LEN..HEADER_LEN + 32]);

        // Verify node public key if pinned
        if let Some(expected_b64) = node_pubkey_b64 {
            if !expected_b64.is_empty() {
                let expected = B64.decode(expected_b64)?;
                if expected.len() == 32 && expected.as_slice() != server_pk {
                    return Err(anyhow!("node public key mismatch (MITM check failed)"));
                }
            }
        }

        let session_id = resp_hdr.session_id;
        let keys = client_kp.derive_session_keys(&server_pk, true);
        let cipher = Arc::new(Mutex::new(TunnelCipher::new(&keys)));
        let connected = Arc::new(AtomicBool::new(true));
        let packets_sent = Arc::new(AtomicU64::new(0));
        let bytes_sent = Arc::new(AtomicU64::new(0));
        let bytes_received = Arc::new(AtomicU64::new(0));

        let (rx_tx, rx_rx) = mpsc::channel::<InnerDataPacket>(512);

        // Spawn receiver loop
        let sock_rx = socket.clone();
        let cipher_rx = cipher.clone();
        let conn_rx = connected.clone();
        let bytes_rx = bytes_received.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; MAX_RECV_SIZE];
            while conn_rx.load(Ordering::Relaxed) {
                let len = match sock_rx.recv(&mut buf).await {
                    Ok(n) => n,
                    Err(e) => {
                        warn!("Tunnel recv error: {}", e);
                        break;
                    }
                };
                bytes_rx.fetch_add(len as u64, Ordering::Relaxed);
                let pkt = &buf[..len];
                let hdr = match TunnelHeader::decode(pkt) {
                    Ok(h) => h,
                    Err(_) => continue,
                };
                if hdr.packet_type != PacketType::Data || hdr.session_id != session_id {
                    continue;
                }
                let aad = hdr.aad_bytes();
                let plaintext = {
                    let mut c = cipher_rx.lock().await;
                    match c.decrypt(hdr.counter, &aad, &pkt[HEADER_LEN..]) {
                        Ok(pt) => pt,
                        Err(_) => continue,
                    }
                };
                if let Ok(inner) = InnerDataPacket::decode(&plaintext) {
                    if rx_tx.send(inner).await.is_err() {
                        break;
                    }
                }
            }
            conn_rx.store(false, Ordering::Relaxed);
        });

        // Spawn NAT keepalive loop (every 15s)
        let sock_ka = socket.clone();
        let cipher_ka = cipher.clone();
        let conn_ka = connected.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.tick().await;
            while conn_ka.load(Ordering::Relaxed) {
                interval.tick().await;
                let mut hdr = TunnelHeader {
                    version: PROTO_VERSION,
                    packet_type: PacketType::Keepalive,
                    path_id,
                    session_id,
                    mp_seq: 0,
                    counter: 0,
                };
                let aad = hdr.aad_bytes();
                let (ctr, ct) = {
                    let mut c = cipher_ka.lock().await;
                    match c.encrypt(&aad, b"ka") {
                        Ok(v) => v,
                        Err(_) => continue,
                    }
                };
                hdr.counter = ctr;
                let mut out = BytesMut::with_capacity(HEADER_LEN + ct.len());
                hdr.encode(&mut out);
                out.extend_from_slice(&ct);
                if sock_ka.send(&out).await.is_err() {
                    debug!("Keepalive send failed");
                    break;
                }
            }
        });

        Ok((
            Self {
                node_id,
                node_addr,
                session_id,
                path_id,
                mtu,
                socket,
                cipher,
                connected,
                packets_sent,
                bytes_sent,
                bytes_received,
            },
            rx_rx,
        ))
    }

    pub async fn send_packet(
        &self,
        proto: TransportProto,
        remote_addr: SocketAddr,
        local_port: u16,
        mp_seq: u32,
        payload: &[u8],
    ) -> Result<()> {
        if !self.connected.load(Ordering::Relaxed) {
            return Err(anyhow!("tunnel disconnected"));
        }
        // MTU check (leave headroom for outer UDP/IP + tunnel header + AEAD tag)
        let max_inner = self.mtu.saturating_sub(64) as usize;
        if payload.len() > max_inner {
            return Err(anyhow!(
                "payload {} bytes exceeds tunnel MTU budget {} bytes",
                payload.len(),
                max_inner
            ));
        }

        let inner = InnerDataPacket {
            proto,
            remote_addr,
            local_port,
            payload: payload.to_vec(),
        };
        let encoded_inner = inner.encode();

        let mut hdr = TunnelHeader {
            version: PROTO_VERSION,
            packet_type: PacketType::Data,
            path_id: self.path_id,
            session_id: self.session_id,
            mp_seq,
            counter: 0,
        };
        let aad = hdr.aad_bytes();
        let (ctr, ct) = {
            let mut c = self.cipher.lock().await;
            c.encrypt(&aad, &encoded_inner)?
        };
        hdr.counter = ctr;

        let mut out = BytesMut::with_capacity(HEADER_LEN + ct.len());
        hdr.encode(&mut out);
        out.extend_from_slice(&ct);

        let sent = self.socket.send(&out).await?;
        self.packets_sent.fetch_add(1, Ordering::Relaxed);
        self.bytes_sent.fetch_add(sent as u64, Ordering::Relaxed);
        Ok(())
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn disconnect(&self) {
        self.connected.store(false, Ordering::Relaxed);
    }
}
