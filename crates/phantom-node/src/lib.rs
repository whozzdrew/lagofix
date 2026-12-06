use anyhow::Result;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use bytes::BytesMut;
use phantom_proto::{
    InnerDataPacket, KeyPair, PacketType, ProbePacket, ReplayWindow, TransportProto, TunnelCipher,
    TunnelHeader, HEADER_LEN, PROTO_VERSION,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, RwLock};
use tracing::{debug, info, warn};

const MAX_PACKET_SIZE: usize = 2048;
const SESSION_TIMEOUT: Duration = Duration::from_secs(120);

struct ClientSession {
    session_id: u32,
    client_addr: SocketAddr,
    cipher: TunnelCipher,
    mp_dedup: ReplayWindow,
    last_seen: Instant,
    /// Map of (local_port, remote_addr) -> sender to outbound forwarder task
    flows: HashMap<(u16, SocketAddr), mpsc::Sender<Vec<u8>>>,
}

pub struct RelayConfig {
    pub bind_addr: SocketAddr,
    pub max_sessions: u16,
    pub keypair: KeyPair,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:41820".parse().unwrap(),
            max_sessions: 1024,
            keypair: KeyPair::generate(),
        }
    }
}

pub struct RunningNode {
    pub local_addr: SocketAddr,
    pub public_key_b64: String,
    pub packets_forwarded: Arc<AtomicU64>,
    pub packets_deduplicated: Arc<AtomicU64>,
    shutdown_tx: tokio::sync::oneshot::Sender<()>,
}

impl RunningNode {
    pub fn shutdown(self) {
        let _ = self.shutdown_tx.send(());
    }
}

pub async fn start_node(config: RelayConfig) -> Result<RunningNode> {
    let socket = Arc::new(UdpSocket::bind(config.bind_addr).await?);
    let local_addr = socket.local_addr()?;
    let public_key_b64 = B64.encode(config.keypair.public.as_bytes());
    let static_secret_bytes = config.keypair.secret.to_bytes();

    info!(
        "Phantom Node listening on {} | pubkey={}",
        local_addr, public_key_b64
    );

    let sessions: Arc<RwLock<HashMap<u32, Arc<RwLock<ClientSession>>>>> =
        Arc::new(RwLock::new(HashMap::new()));
    let packets_forwarded = Arc::new(AtomicU64::new(0));
    let packets_deduplicated = Arc::new(AtomicU64::new(0));
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    let sessions_gc = sessions.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            let mut map = sessions_gc.write().await;
            let now = Instant::now();
            map.retain(|sid, sess| {
                if let Ok(guard) = sess.try_read() {
                    let keep = now.duration_since(guard.last_seen) < SESSION_TIMEOUT;
                    if !keep {
                        debug!("Evicting idle session {}", sid);
                    }
                    keep
                } else {
                    true
                }
            });
        }
    });

    let sock_loop = socket.clone();
    let fwd_counter = packets_forwarded.clone();
    let dedup_counter = packets_deduplicated.clone();
    let max_sessions = config.max_sessions;

    tokio::spawn(async move {
        let mut buf = vec![0u8; MAX_PACKET_SIZE];
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    info!("Phantom Node shutting down");
                    break;
                }
                recv_res = sock_loop.recv_from(&mut buf) => {
                    let (len, peer_addr) = match recv_res {
                        Ok(r) => r,
                        Err(e) => {
                            warn!("UDP recv error: {}", e);
                            continue;
                        }
                    };
                    let pkt = &buf[..len];
                    let hdr = match TunnelHeader::decode(pkt) {
                        Ok(h) => h,
                        Err(_) => continue,
                    };
                    let payload = &pkt[HEADER_LEN..];

                    match hdr.packet_type {
                        PacketType::ProbeReq => {
                            if let Ok(mut probe) = ProbePacket::decode(payload) {
                                let active = sessions.read().await.len() as u16;
                                probe.active_sessions = active;
                                probe.node_load_pct = ((active as u32 * 100) / (max_sessions.max(1) as u32)).min(100) as u8;
                                let resp_hdr = TunnelHeader {
                                    version: PROTO_VERSION,
                                    packet_type: PacketType::ProbeResp,
                                    path_id: hdr.path_id,
                                    session_id: hdr.session_id,
                                    mp_seq: hdr.mp_seq,
                                    counter: hdr.counter,
                                };
                                let mut out = BytesMut::with_capacity(HEADER_LEN + ProbePacket::LEN);
                                resp_hdr.encode(&mut out);
                                out.extend_from_slice(&probe.encode());
                                let _ = sock_loop.send_to(&out, peer_addr).await;
                            }
                        }
                        PacketType::HandshakeInit => {
                            if payload.len() < 32 {
                                continue;
                            }
                            let mut client_pk = [0u8; 32];
                            client_pk.copy_from_slice(&payload[..32]);

                            let active_count = sessions.read().await.len();
                            if active_count >= max_sessions as usize {
                                warn!("Max sessions reached ({}), rejecting handshake", max_sessions);
                                continue;
                            }

                            let node_kp = KeyPair::from_secret_bytes(static_secret_bytes);
                            let keys = node_kp.derive_session_keys(&client_pk, false);
                            let session_id: u32 = rand::random();
                            let cipher = TunnelCipher::new(&keys);

                            let session = Arc::new(RwLock::new(ClientSession {
                                session_id,
                                client_addr: peer_addr,
                                cipher,
                                mp_dedup: ReplayWindow::new(),
                                last_seen: Instant::now(),
                                flows: HashMap::new(),
                            }));

                            sessions.write().await.insert(session_id, session);
                            debug!("New session {} from {}", session_id, peer_addr);

                            let resp_hdr = TunnelHeader {
                                version: PROTO_VERSION,
                                packet_type: PacketType::HandshakeResp,
                                path_id: hdr.path_id,
                                session_id,
                                mp_seq: 0,
                                counter: 0,
                            };
                            let mut out = BytesMut::with_capacity(HEADER_LEN + 32);
                            resp_hdr.encode(&mut out);
                            out.extend_from_slice(node_kp.public.as_bytes());
                            let _ = sock_loop.send_to(&out, peer_addr).await;
                        }
                        PacketType::Keepalive => {
                            if let Some(sess_arc) = sessions.read().await.get(&hdr.session_id).cloned() {
                                let mut sess = sess_arc.write().await;
                                let aad = hdr.aad_bytes();
                                if sess.cipher.decrypt(hdr.counter, &aad, payload).is_ok() {
                                    sess.client_addr = peer_addr;
                                    sess.last_seen = Instant::now();
                                }
                            }
                        }
                        PacketType::Data => {
                            let sess_arc = match sessions.read().await.get(&hdr.session_id).cloned() {
                                Some(s) => s,
                                None => continue,
                            };

                            let aad = hdr.aad_bytes();
                            let plaintext = {
                                let mut sess = sess_arc.write().await;
                                sess.client_addr = peer_addr;
                                sess.last_seen = Instant::now();
                                match sess.cipher.decrypt(hdr.counter, &aad, payload) {
                                    Ok(pt) => pt,
                                    Err(_) => continue,
                                }
                            };

                            // Multipath deduplication on mp_seq (when mp_seq > 0)
                            if hdr.mp_seq > 0 {
                                let mut sess = sess_arc.write().await;
                                if sess.mp_dedup.check_and_update(hdr.mp_seq as u64).is_err() {
                                    dedup_counter.fetch_add(1, Ordering::Relaxed);
                                    continue;
                                }
                            }

                            let inner = match InnerDataPacket::decode(&plaintext) {
                                Ok(i) => i,
                                Err(_) => continue,
                            };

                            if inner.proto != TransportProto::Udp {
                                continue;
                            }

                            let flow_key = (inner.local_port, inner.remote_addr);
                            let tx_opt = {
                                let sess = sess_arc.read().await;
                                sess.flows.get(&flow_key).cloned()
                            };

                            let tx = if let Some(tx) = tx_opt {
                                tx
                            } else {
                                let (flow_tx, mut flow_rx) = mpsc::channel::<Vec<u8>>(256);
                                let bind_ip = if inner.remote_addr.is_ipv4() {
                                    "0.0.0.0:0"
                                } else {
                                    "[::]:0"
                                };
                                let outbound = match UdpSocket::bind(bind_ip).await {
                                    Ok(s) => Arc::new(s),
                                    Err(e) => {
                                        warn!("Failed to bind outbound UDP socket: {}", e);
                                        continue;
                                    }
                                };
                                let remote_addr = inner.remote_addr;
                                let local_port = inner.local_port;
                                let session_id = hdr.session_id;
                                let sess_clone = sess_arc.clone();
                                let sock_reply = sock_loop.clone();
                                let fwd_c = fwd_counter.clone();

                                tokio::spawn(async move {
                                    let mut rbuf = vec![0u8; MAX_PACKET_SIZE];
                                    loop {
                                        tokio::select! {
                                            Some(pkt_out) = flow_rx.recv() => {
                                                if outbound.send_to(&pkt_out, remote_addr).await.is_ok() {
                                                    fwd_c.fetch_add(1, Ordering::Relaxed);
                                                }
                                            }
                                            res = outbound.recv_from(&mut rbuf) => {
                                                let (n, src) = match res {
                                                    Ok(r) => r,
                                                    Err(_) => break,
                                                };
                                                let reply_inner = InnerDataPacket {
                                                    proto: TransportProto::Udp,
                                                    remote_addr: src,
                                                    local_port,
                                                    payload: rbuf[..n].to_vec(),
                                                };
                                                let encoded_inner = reply_inner.encode();
                                                let (client_addr, packet_bytes) = {
                                                    let mut sess = sess_clone.write().await;
                                                    let mut final_hdr = TunnelHeader {
                                                        version: PROTO_VERSION,
                                                        packet_type: PacketType::Data,
                                                        path_id: 0,
                                                        session_id,
                                                        mp_seq: 0,
                                                        counter: 0,
                                                    };
                                                    let aad = final_hdr.aad_bytes();
                                                    let (ctr, ct) = match sess.cipher.encrypt(&aad, &encoded_inner) {
                                                        Ok(v) => v,
                                                        Err(_) => continue,
                                                    };
                                                    final_hdr.counter = ctr;
                                                    let mut final_buf = BytesMut::with_capacity(HEADER_LEN + ct.len());
                                                    final_hdr.encode(&mut final_buf);
                                                    final_buf.extend_from_slice(&ct);
                                                    (sess.client_addr, final_buf)
                                                };
                                                let _ = sock_reply.send_to(&packet_bytes, client_addr).await;
                                            }
                                        }
                                    }
                                });

                                sess_arc.write().await.flows.insert(flow_key, flow_tx.clone());
                                flow_tx
                            };

                            let _ = tx.try_send(inner.payload);
                        }
                        _ => {}
                    }
                }
            }
        }
    });

    Ok(RunningNode {
        local_addr,
        public_key_b64,
        packets_forwarded,
        packets_deduplicated,
        shutdown_tx,
    })
}
