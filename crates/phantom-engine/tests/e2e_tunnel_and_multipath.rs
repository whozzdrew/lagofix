use phantom_engine::tunnel::{probe_node, TunnelSession};
use phantom_engine::PhantomEngine;
use phantom_node::{start_node, RelayConfig};
use phantom_proto::{IpcCommand, KeyPair, OptimizationMode, TransportProto};
use std::time::Duration;
use tokio::net::UdpSocket;

#[tokio::test]
async fn end_to_end_encrypted_tunnel_and_engine_ipc() {
    // 1. Start a mock UDP "game server" that echoes payloads
    let game_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let game_addr = game_sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        while let Ok((n, peer)) = game_sock.recv_from(&mut buf).await {
            let mut reply = b"ECHO:".to_vec();
            reply.extend_from_slice(&buf[..n]);
            let _ = game_sock.send_to(&reply, peer).await;
        }
    });

    // 2. Start a real Phantom Node relay server
    let node = start_node(RelayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        max_sessions: 64,
        keypair: KeyPair::generate(),
    })
    .await
    .unwrap();
    let node_addr = node.local_addr;
    let node_pk = node.public_key_b64.clone();

    // 3. Probe the node directly
    let probe = probe_node(node_addr, 1, Duration::from_secs(2))
        .await
        .unwrap();
    assert!(probe.rtt_ms >= 0.0);

    // 4. Connect an encrypted TunnelSession and exchange packets with the game server
    let (tunnel, mut rx) = TunnelSession::connect(
        "test-node".into(),
        node_addr,
        Some(&node_pk),
        0,
        1420,
    )
    .await
    .unwrap();

    tunnel
        .send_packet(TransportProto::Udp, game_addr, 50001, 1, b"ping-frame")
        .await
        .unwrap();

    let reply = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.payload, b"ECHO:ping-frame");
    assert_eq!(reply.local_port, 50001);

    tunnel.disconnect();

    // 5. Test full PhantomEngine with node registration + optimization start/stop
    let engine = PhantomEngine::new(None, None).await.unwrap();
    let add_resp = engine
        .handle_ipc(IpcCommand::AddCustomNode {
            name: "Local-Test-Node".into(),
            region: "us-west".into(),
            host: node_addr.ip().to_string(),
            port: node_addr.port(),
            public_key_b64: node_pk,
        })
        .await;
    assert!(add_resp.ok);

    let start_resp = engine
        .handle_ipc(IpcCommand::StartOptimization {
            game_id: Some("valorant".into()),
            region: Some("us-west".into()),
        })
        .await;
    assert!(start_resp.ok);
    let snap: phantom_proto::TelemetrySnapshot =
        serde_json::from_value(start_resp.data.unwrap()).unwrap();
    assert_eq!(snap.mode, OptimizationMode::TunneledOptimization);
    assert_eq!(snap.active_game_name.as_deref(), Some("Valorant"));

    let stop_resp = engine.handle_ipc(IpcCommand::StopOptimization).await;
    assert!(stop_resp.ok);

    node.shutdown();
}
