use crate::diagnostics::{export_report_markdown, run_burst_test, run_full_diagnostics};
use crate::game_db::GameDatabase;
use crate::game_detector::GameDetector;
use crate::monitor::{detect_public_ip, list_network_adapters, BandwidthMonitor};
use crate::multipath::{MultipathScheduler, ReorderBuffer};
use crate::node_manager::NodeManager;
use crate::platform::windows_divert::{
    build_windivert_filter, check_redirector_capability, set_launch_on_startup, ActiveRedirector,
};
use crate::platform::windows_tweaks::apply_windows_network_tweaks;
use crate::route_optimizer::RouteOptimizer;
use crate::storage::Storage;
use crate::tunnel::TunnelSession;
use crate::warp::{register_warp_account, WarpCredentials, WarpTunnel};
use anyhow::{anyhow, Result};
use chrono::Utc;
use phantom_proto::{
    DiagnosticsReport, EngineSettings, GameProfile, IpcCommand, IpcResponse, MultipathStrategy,
    NetworkAdapterInfo, OptimizationMode, OptimizationNode, SessionRecord, TelemetrySnapshot,
};
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::lookup_host;
use tokio::sync::RwLock;
use tracing::{info, warn};
use uuid::Uuid;

const MAX_LOG_LINES: usize = 250;

pub struct EngineState {
    pub settings: EngineSettings,
    pub mode: OptimizationMode,
    pub status_message: String,
    pub public_ip: Option<String>,
    pub active_game_id: Option<String>,
    pub active_game_name: Option<String>,
    pub selected_region: String,
    pub games: Vec<GameProfile>,
    pub discovered_endpoints: Vec<String>,
    pub route_optimizer: RouteOptimizer,
    pub multipath: MultipathScheduler,
    pub reorder_buffer: ReorderBuffer,
    pub active_tunnels: HashMap<String, Arc<TunnelSession>>,
    pub active_warp: Option<Arc<WarpTunnel>>,
    pub active_redirector: Option<Arc<ActiveRedirector>>,
    pub active_session_record: Option<SessionRecord>,
    pub last_diagnostics: Option<DiagnosticsReport>,
    pub baseline_latency_ms: Option<f64>,
    pub logs: VecDeque<String>,
}

pub struct PhantomEngine {
    pub storage: Arc<Storage>,
    pub nodes: Arc<RwLock<NodeManager>>,
    pub state: Arc<RwLock<EngineState>>,
    pub detector: Arc<RwLock<GameDetector>>,
    pub bandwidth: Arc<RwLock<BandwidthMonitor>>,
}

impl PhantomEngine {
    pub async fn new(db_path: Option<&Path>, games_json_path: Option<&Path>) -> Result<Arc<Self>> {
        let storage = match db_path {
            Some(p) => Arc::new(Storage::open(p)?),
            None => Arc::new(Storage::open_in_memory()?),
        };

        let settings = storage.load_settings()?;
        let saved_nodes = storage.list_nodes()?;
        let node_manager = NodeManager::new(saved_nodes);

        let game_db = GameDatabase::load(games_json_path)?;
        let mut games = game_db.to_profiles();

        // Merge custom games from SQLite
        for (id, name, executables, default_ports) in storage.load_custom_games()? {
            games.push(GameProfile {
                id,
                name,
                executables,
                default_ports,
                traffic_class: "CustomGame".into(),
                preferred_region: None,
                multipath_strategy: MultipathStrategy::SingleBest,
                auto_optimize: true,
                is_installed: true,
                is_running: false,
                install_path: None,
                last_played: None,
                custom_added: true,
            });
        }

        // Merge per-game profiles from SQLite
        for (gid, pref_region, strat, auto_opt, last_played) in storage.load_game_profiles()? {
            if let Some(g) = games.iter_mut().find(|g| g.id == gid) {
                g.preferred_region = pref_region;
                g.multipath_strategy = strat;
                g.auto_optimize = auto_opt;
                g.last_played = last_played;
            }
        }

        let detector = GameDetector::new();
        let installed_map = detector.scan_installed(&game_db.entries);
        for g in &mut games {
            if let Some(path) = installed_map.get(&g.id) {
                g.is_installed = true;
                g.install_path = Some(path.to_string_lossy().to_string());
            }
        }

        let mut route_optimizer = RouteOptimizer::new();
        route_optimizer.register_route("direct", "Direct ISP Route", None, "local", false);

        let selected_region = settings.preferred_region.clone();
        let mut logs = VecDeque::with_capacity(MAX_LOG_LINES);
        logs.push_back(format!(
            "[{}] Phantom Engine initialized ({} games loaded, {} nodes configured)",
            Utc::now().format("%H:%M:%S"),
            games.len(),
            node_manager.list().len()
        ));

        let cap = check_redirector_capability();
        logs.push_back(format!("[{}] {}", Utc::now().format("%H:%M:%S"), cap.detail));

        let engine = Arc::new(Self {
            storage,
            nodes: Arc::new(RwLock::new(node_manager)),
            state: Arc::new(RwLock::new(EngineState {
                settings,
                mode: OptimizationMode::Idle,
                status_message: "Ready".into(),
                public_ip: None,
                active_game_id: None,
                active_game_name: None,
                selected_region,
                games,
                discovered_endpoints: Vec::new(),
                route_optimizer,
                multipath: MultipathScheduler::new(),
                reorder_buffer: ReorderBuffer::new(Duration::from_millis(25)),
                active_tunnels: HashMap::new(),
                active_warp: None,
                active_redirector: None,
                active_session_record: None,
                last_diagnostics: None,
                baseline_latency_ms: None,
                logs,
            })),
            detector: Arc::new(RwLock::new(detector)),
            bandwidth: Arc::new(RwLock::new(BandwidthMonitor::new())),
        });

        // Background public IP discovery
        let eng_ip = engine.clone();
        tokio::spawn(async move {
            if let Some(ip) = detect_public_ip().await {
                eng_ip.state.write().await.public_ip = Some(ip);
            }
        });

        Ok(engine)
    }

    pub fn start_background_loops(self: &Arc<Self>) {
        let eng = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            loop {
                interval.tick().await;
                eng.tick().await;
            }
        });
    }

    async fn log_msg(&self, msg: String) {
        info!("{}", msg);
        let mut st = self.state.write().await;
        if st.logs.len() >= MAX_LOG_LINES {
            st.logs.pop_front();
        }
        st.logs
            .push_back(format!("[{}] {}", Utc::now().format("%H:%M:%S"), msg));
    }

    pub async fn tick(&self) {
        // 1. Scan running games & auto-start/stop if enabled
        let (games_snapshot, start_on_launch, auto_opt_active, current_mode, current_game) = {
            let st = self.state.read().await;
            (
                st.games.clone(),
                st.settings.start_on_game_launch,
                st.settings.auto_optimize,
                st.mode,
                st.active_game_id.clone(),
            )
        };

        let running_map = {
            let mut det = self.detector.write().await;
            det.scan_running(&games_snapshot)
        };

        let mut auto_start_target: Option<String> = None;
        let mut auto_stop = false;

        {
            let mut st = self.state.write().await;
            let active_gid = st.active_game_id.clone();
            let mut updated_eps: Option<Vec<String>> = None;
            for g in &mut st.games {
                let was_running = g.is_running;
                if let Some(det) = running_map.get(&g.id) {
                    g.is_running = true;
                    g.last_played = Some(Utc::now());
                    if !was_running && start_on_launch && auto_opt_active && current_mode == OptimizationMode::Idle && g.auto_optimize {
                        auto_start_target = Some(g.id.clone());
                    }
                    if active_gid.as_deref() == Some(&g.id) {
                        updated_eps = Some(det.endpoints.iter().map(|e| e.to_string()).collect());
                    }
                } else {
                    g.is_running = false;
                    if was_running && current_game.as_deref() == Some(&g.id) && current_mode != OptimizationMode::Idle {
                        auto_stop = true;
                    }
                }
            }
            if let Some(eps) = updated_eps {
                st.discovered_endpoints = eps;
            }
        }

        if let Some(gid) = auto_start_target {
            let _ = self.start_optimization(Some(gid), None).await;
        } else if auto_stop {
            let _ = self.stop_optimization().await;
        }

        // 2. If active, probe direct baseline + all nodes & update RouteOptimizer
        let mode_now = self.state.read().await.mode;
        if mode_now != OptimizationMode::Idle {
            let _ = self.nodes.write().await.probe_all().await;

            // Probe direct ISP baseline (lightweight connect to 1.1.1.1:443 or first discovered endpoint)
            let target_ep = {
                let st = self.state.read().await;
                st.discovered_endpoints
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "1.1.1.1:443".to_string())
            };
            let (loss, avg_rtt, _jit) = run_burst_test(&target_ep, 443, 2).await;

            let node_list = self.nodes.read().await.list();
            let mut st = self.state.write().await;
            if loss < 100.0 && avg_rtt > 0.0 {
                st.route_optimizer.record_sample("direct", Some(avg_rtt));
                if st.baseline_latency_ms.is_none() {
                    st.baseline_latency_ms = Some(avg_rtt);
                }
            } else {
                st.route_optimizer.record_sample("direct", None);
            }

            for n in &node_list {
                let rid = format!("node:{}", n.id);
                st.route_optimizer.register_route(
                    rid.clone(),
                    format!("{} ({})", n.name, n.region),
                    Some(n.id.clone()),
                    n.region.clone(),
                    n.healthy,
                );
                if n.healthy {
                    st.route_optimizer.record_sample(&rid, n.rtt_ms);
                } else {
                    st.route_optimizer.record_sample(&rid, None);
                }
            }

            let pref = st.selected_region.clone();
            if let Some(new_route) = st.route_optimizer.evaluate_and_select(Some(&pref)) {
                let switches = st.route_optimizer.route_switches;
                if let Some(rec) = &mut st.active_session_record {
                    rec.route_switches = switches;
                }
                drop(st);
                self.log_msg(format!("Route switched to {}", new_route)).await;
            }
        }
    }

    pub async fn start_optimization(
        &self,
        game_id: Option<String>,
        region_override: Option<String>,
    ) -> Result<TelemetrySnapshot> {
        let _ = self.nodes.write().await.probe_all().await;

        let (game_name, region, mtu, dns_leak_prev, game_ports, discovered_eps, healthy_nodes) = {
            let st = self.state.read().await;
            let game_ref = game_id
                .as_ref()
                .and_then(|id| st.games.iter().find(|g| &g.id == id));
            let gname = game_ref
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "General Traffic".to_string());
            let gports = game_ref
                .map(|g| g.default_ports.clone())
                .unwrap_or_default();
            let reg = region_override
                .clone()
                .or_else(|| game_ref.and_then(|g| g.preferred_region.clone()))
                .unwrap_or_else(|| st.settings.preferred_region.clone());
            let eps: Vec<SocketAddr> = st
                .discovered_endpoints
                .iter()
                .filter_map(|s| s.parse().ok())
                .collect();
            let healthy = self.nodes.read().await.healthy_nodes(Some(&reg));
            (
                gname,
                reg,
                st.settings.mtu,
                st.settings.dns_leak_prevention,
                gports,
                eps,
                healthy,
            )
        };

        let mut connected_tunnels = HashMap::new();
        let mut tunnel_receivers = Vec::new();
        let mut relay_addrs = Vec::new();
        let mut active_node_id = None;
        let mut active_node_name = None;

        // Connect up to 2 healthy nodes for multipath redundancy / failover
        for (idx, node) in healthy_nodes.iter().take(2).enumerate() {
            if let Some(addr) = lookup_host((node.host.as_str(), node.port))
                .await
                .ok()
                .and_then(|mut it| it.next())
            {
                match TunnelSession::connect(
                    node.id.clone(),
                    addr,
                    Some(node.public_key_b64.as_str()),
                    idx as u8,
                    mtu,
                )
                .await
                {
                    Ok((sess, rx)) => {
                        if active_node_id.is_none() {
                            active_node_id = Some(node.id.clone());
                            active_node_name = Some(node.name.clone());
                        }
                        relay_addrs.push(addr);
                        connected_tunnels.insert(node.id.clone(), Arc::new(sess));
                        tunnel_receivers.push(rx);
                    }
                    Err(e) => {
                        warn!("Failed to connect tunnel to {}: {}", node.name, e);
                    }
                }
            }
        }

        // If no custom phantom-node relays are configured/reachable, automatically connect
        // the built-in FREE Cloudflare WARP (WireGuard) backbone!
        let mut active_warp: Option<Arc<WarpTunnel>> = None;
        let mut warp_rtt_opt: Option<f64> = None;

        if connected_tunnels.is_empty() {
            let cached_creds: Option<WarpCredentials> = self
                .storage
                .load_kv("warp_credentials")
                .ok()
                .flatten()
                .and_then(|s| serde_json::from_str(&s).ok());

            let creds_res = match cached_creds {
                Some(c) => Ok(c),
                None => match register_warp_account().await {
                    Ok(c) => {
                        if let Ok(json) = serde_json::to_string(&c) {
                            let _ = self.storage.save_kv("warp_credentials", &json);
                        }
                        Ok(c)
                    }
                    Err(e) => Err(e),
                },
            };

            match creds_res {
                Ok(creds) => match WarpTunnel::connect(&creds).await {
                    Ok((warp, rx)) => {
                        relay_addrs.push(warp.endpoint);
                        warp_rtt_opt = Some(warp.handshake_rtt_ms);
                        active_node_id = Some("warp-cloudflare".into());
                        active_node_name = Some(format!(
                            "Cloudflare WARP ({})",
                            warp.endpoint.ip()
                        ));
                        active_warp = Some(warp);
                        tunnel_receivers.push(rx);
                    }
                    Err(e) => {
                        warn!("Cloudflare WARP WireGuard connect failed: {}", e);
                    }
                },
                Err(e) => {
                    warn!("Cloudflare WARP registration failed: {}", e);
                }
            }
        }

        let has_tunnel = !connected_tunnels.is_empty() || active_warp.is_some();

        // Start WinDivert live packet interception on Windows when any tunnel is active
        let mut active_redirector: Option<Arc<ActiveRedirector>> = None;
        let mut redirector_note = String::new();

        if has_tunnel {
            let filter = build_windivert_filter(
                &discovered_eps,
                &game_ports,
                &relay_addrs,
                dns_leak_prev,
            );
            if filter != "false" {
                match ActiveRedirector::start(&filter) {
                    Ok((redir, mut cap_rx)) => {
                        let state_tx = self.state.clone();
                        tokio::spawn(async move {
                            while let Some(pkt) = cap_rx.recv().await {
                                let _ = forward_captured_udp(
                                    &state_tx,
                                    pkt.remote_addr,
                                    pkt.local_port,
                                    &pkt.payload,
                                )
                                .await;
                            }
                        });

                        for mut rx in tunnel_receivers {
                            let redir_in = redir.clone();
                            tokio::spawn(async move {
                                while let Some(reply) = rx.recv().await {
                                    let _ = redir_in.inject_inbound(
                                        reply.remote_addr,
                                        reply.local_port,
                                        &reply.payload,
                                    );
                                }
                            });
                        }

                        active_redirector = Some(redir);
                        redirector_note = " • WinDivert kernel split-tunnel active".into();
                    }
                    Err(e) => {
                        redirector_note = format!(" • Packet capture inactive ({})", e);
                    }
                }
            }
        }

        let (mode, status_message) = if !connected_tunnels.is_empty() {
            (
                OptimizationMode::TunneledOptimization,
                format!(
                    "Encrypted tunnel active via {} ({} path{}){}",
                    active_node_name.as_deref().unwrap_or("Node"),
                    connected_tunnels.len(),
                    if connected_tunnels.len() > 1 { "s" } else { "" },
                    redirector_note
                ),
            )
        } else if active_warp.is_some() {
            (
                OptimizationMode::TunneledOptimization,
                format!(
                    "Free Cloudflare WARP WireGuard active ({:.1} ms edge){}",
                    warp_rtt_opt.unwrap_or(0.0),
                    redirector_note
                ),
            )
        } else {
            (
                OptimizationMode::LocalDiagnostics,
                "Local Diagnostics Mode: Relay & WARP edge unreachable. Monitoring direct ISP route.".into(),
            )
        };

        {
            let mut st = self.state.write().await;
            if let Some(prev) = st.active_redirector.take() {
                prev.stop();
            }
            if let Some(prev_w) = st.active_warp.take() {
                prev_w.disconnect();
            }
            if let Some(rtt) = warp_rtt_opt {
                st.route_optimizer.register_route(
                    "warp:cloudflare",
                    active_node_name
                        .clone()
                        .unwrap_or_else(|| "Cloudflare WARP".into()),
                    Some("warp-cloudflare".into()),
                    "global-anycast",
                    true,
                );
                st.route_optimizer.record_sample("warp:cloudflare", Some(rtt));
                st.route_optimizer.evaluate_and_select(None);
            }
            st.mode = mode;
            st.status_message = status_message.clone();
            st.active_game_id = game_id;
            st.active_game_name = Some(game_name.clone());
            st.selected_region = region;
            st.active_tunnels = connected_tunnels;
            st.active_warp = active_warp;
            st.active_redirector = active_redirector;
            st.active_session_record = Some(SessionRecord {
                id: Uuid::new_v4().to_string(),
                started_at: Utc::now(),
                ended_at: None,
                game_name,
                mode,
                node_name: active_node_name,
                baseline_rtt_ms: st.baseline_latency_ms.unwrap_or(0.0),
                optimized_rtt_ms: warp_rtt_opt.unwrap_or(0.0),
                avg_jitter_ms: 0.0,
                packet_loss_pct: 0.0,
                route_switches: 0,
            });
        }

        self.log_msg(status_message).await;
        Ok(self.telemetry_snapshot().await)
    }

    pub async fn stop_optimization(&self) -> Result<TelemetrySnapshot> {
        let finished_rec = {
            let mut st = self.state.write().await;
            if let Some(redir) = st.active_redirector.take() {
                redir.stop();
            }
            if let Some(warp) = st.active_warp.take() {
                warp.disconnect();
            }
            for (_, t) in st.active_tunnels.drain() {
                t.disconnect();
            }
            let active_metrics = st.route_optimizer.active_route();
            let mut rec = st.active_session_record.take();
            if let Some(r) = &mut rec {
                r.ended_at = Some(Utc::now());
                if let Some(m) = active_metrics {
                    r.optimized_rtt_ms = m.rtt_ms;
                    r.avg_jitter_ms = m.jitter_ms;
                    r.packet_loss_pct = m.packet_loss_pct;
                }
                r.route_switches = st.route_optimizer.route_switches;
            }
            st.mode = OptimizationMode::Idle;
            st.status_message = "Optimization stopped".into();
            st.active_game_id = None;
            st.active_game_name = None;
            rec
        };

        if let Some(rec) = finished_rec {
            let _ = self.storage.insert_session(&rec);
        }
        self.log_msg("Optimization session stopped".into()).await;
        Ok(self.telemetry_snapshot().await)
    }

    pub async fn telemetry_snapshot(&self) -> TelemetrySnapshot {
        let (down_kbps, up_kbps) = {
            let sel = self.state.read().await.settings.selected_adapter.clone();
            let mut bw = self.bandwidth.write().await;
            bw.sample_kbps(sel.as_deref())
        };

        let st = self.state.read().await;
        let active_route = st.route_optimizer.active_route();
        let warp_pkts = st
            .active_warp
            .as_ref()
            .map(|w| w.packets_sent.load(std::sync::atomic::Ordering::Relaxed))
            .unwrap_or(0);
        let packets_tunneled: u64 = st
            .active_tunnels
            .values()
            .map(|t| t.packets_sent.load(std::sync::atomic::Ordering::Relaxed))
            .sum::<u64>()
            + warp_pkts;

        let (active_node_id, active_node_name) = match &active_route {
            Some(r) if r.is_tunneled => (r.node_id.clone(), Some(r.label.clone())),
            _ => (None, None),
        };

        TelemetrySnapshot {
            timestamp: Utc::now(),
            mode: st.mode,
            status_message: st.status_message.clone(),
            public_ip: st.public_ip.clone(),
            active_game_id: st.active_game_id.clone(),
            active_game_name: st.active_game_name.clone(),
            selected_region: st.selected_region.clone(),
            active_node_id,
            active_node_name,
            latency_ms: active_route.as_ref().map(|r| r.rtt_ms).unwrap_or(0.0),
            baseline_latency_ms: st.baseline_latency_ms,
            jitter_ms: active_route.as_ref().map(|r| r.jitter_ms).unwrap_or(0.0),
            packet_loss_pct: active_route.as_ref().map(|r| r.packet_loss_pct).unwrap_or(0.0),
            stability_score: active_route.as_ref().map(|r| r.stability_score).unwrap_or(0.0),
            download_kbps: down_kbps,
            upload_kbps: up_kbps,
            route_switches: st.route_optimizer.route_switches,
            packets_tunneled,
            packets_deduplicated: st.reorder_buffer.deduplicated_count,
            discovered_endpoints: st.discovered_endpoints.clone(),
            routes: st.route_optimizer.all_metrics(),
        }
    }

    pub async fn handle_ipc(&self, cmd: IpcCommand) -> IpcResponse {
        match self.handle_ipc_inner(cmd).await {
            Ok(data) => IpcResponse {
                id: 0,
                ok: true,
                error: None,
                data: Some(data),
            },
            Err(e) => IpcResponse {
                id: 0,
                ok: false,
                error: Some(e.to_string()),
                data: None,
            },
        }
    }

    async fn handle_ipc_inner(&self, cmd: IpcCommand) -> Result<serde_json::Value> {
        match cmd {
            IpcCommand::GetStatus => Ok(serde_json::to_value(self.telemetry_snapshot().await).unwrap()),
            IpcCommand::StartOptimization { game_id, region } => {
                self.start_optimization(game_id, region)
                    .await
                    .map(|s| serde_json::to_value(s).unwrap())
            }
            IpcCommand::StopOptimization => self
                .stop_optimization()
                .await
                .map(|s| serde_json::to_value(s).unwrap()),
            IpcCommand::GetGames => {
                let st = self.state.read().await;
                Ok(serde_json::to_value(&st.games).unwrap())
            }
            IpcCommand::ScanGames => {
                let games = self.state.read().await.games.clone();
                let running = self.detector.write().await.scan_running(&games);
                let mut st = self.state.write().await;
                for g in &mut st.games {
                    g.is_running = running.contains_key(&g.id);
                }
                Ok(serde_json::to_value(&st.games).unwrap())
            }
            IpcCommand::AddCustomGame {
                name,
                executable,
                ports,
            } => {
                let id = format!("custom-{}", Uuid::new_v4().simple());
                let exes = vec![executable];
                self.storage.save_custom_game(&id, &name, &exes, &ports)?;
                let mut st = self.state.write().await;
                st.games.push(GameProfile {
                    id,
                    name,
                    executables: exes,
                    default_ports: ports,
                    traffic_class: "CustomGame".into(),
                    preferred_region: None,
                    multipath_strategy: MultipathStrategy::SingleBest,
                    auto_optimize: true,
                    is_installed: true,
                    is_running: false,
                    install_path: None,
                    last_played: None,
                    custom_added: true,
                });
                Ok(serde_json::to_value(&st.games).unwrap())
            }
            IpcCommand::UpdateGameProfile {
                game_id,
                preferred_region,
                multipath_strategy,
                auto_optimize,
            } => {
                self.storage.save_game_profile(
                    &game_id,
                    preferred_region.as_deref(),
                    multipath_strategy,
                    auto_optimize,
                    None,
                )?;
                let mut st = self.state.write().await;
                if let Some(g) = st.games.iter_mut().find(|g| g.id == game_id) {
                    g.preferred_region = preferred_region;
                    g.multipath_strategy = multipath_strategy;
                    g.auto_optimize = auto_optimize;
                }
                Ok(serde_json::to_value(&st.games).unwrap())
            }
            IpcCommand::GetNodes => Ok(serde_json::to_value(self.nodes.read().await.list()).unwrap()),
            IpcCommand::AddCustomNode {
                name,
                region,
                host,
                port,
                public_key_b64,
            } => {
                let node = OptimizationNode {
                    id: format!("node-{}", Uuid::new_v4().simple()),
                    name,
                    region,
                    country: "Custom".into(),
                    host,
                    port,
                    public_key_b64,
                    rtt_ms: None,
                    jitter_ms: None,
                    packet_loss_pct: None,
                    load_pct: 0,
                    active_sessions: 0,
                    capacity: 1024,
                    healthy: false,
                    community_node: true,
                };
                self.storage.upsert_node(&node)?;
                self.nodes.write().await.upsert(node);
                let _ = self.nodes.write().await.probe_all().await;
                Ok(serde_json::to_value(self.nodes.read().await.list()).unwrap())
            }
            IpcCommand::RemoveNode { node_id } => {
                self.storage.delete_node(&node_id)?;
                self.nodes.write().await.remove(&node_id);
                self.state
                    .write()
                    .await
                    .route_optimizer
                    .remove_route(&format!("node:{}", node_id));
                Ok(serde_json::to_value(self.nodes.read().await.list()).unwrap())
            }
            IpcCommand::ProbeNodes => {
                self.nodes.write().await.probe_all().await?;
                Ok(serde_json::to_value(self.nodes.read().await.list()).unwrap())
            }
            IpcCommand::GetSettings => {
                Ok(serde_json::to_value(&self.state.read().await.settings).unwrap())
            }
            IpcCommand::UpdateSettings(new_settings) => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = set_launch_on_startup(
                        new_settings.launch_on_startup,
                        &exe.to_string_lossy(),
                    );
                }
                self.storage.save_settings(&new_settings)?;
                let mut st = self.state.write().await;
                st.selected_region = new_settings.preferred_region.clone();
                st.settings = new_settings.clone();
                Ok(serde_json::to_value(new_settings).unwrap())
            }
            IpcCommand::GetAdapters => {
                let adapters: Vec<NetworkAdapterInfo> = list_network_adapters();
                Ok(serde_json::to_value(adapters).unwrap())
            }
            IpcCommand::RunDiagnostics { target } => {
                let pub_ip = self.state.read().await.public_ip.clone();
                let report = run_full_diagnostics(&target, pub_ip).await;
                self.state.write().await.last_diagnostics = Some(report.clone());
                Ok(serde_json::to_value(report).unwrap())
            }
            IpcCommand::GetSessionHistory { limit } => {
                let list = self.storage.list_sessions(limit)?;
                Ok(serde_json::to_value(list).unwrap())
            }
            IpcCommand::ExportReport { output_path } => {
                let sessions = self.storage.list_sessions(50)?;
                let last_diag = self.state.read().await.last_diagnostics.clone();
                let md = export_report_markdown(last_diag.as_ref(), &sessions)?;
                std::fs::write(&output_path, &md)?;
                Ok(serde_json::json!({ "exported_to": output_path, "bytes": md.len() }))
            }
            IpcCommand::GetLogs { limit } => {
                let st = self.state.read().await;
                let lines: Vec<String> = st.logs.iter().rev().take(limit).cloned().collect();
                Ok(serde_json::to_value(lines).unwrap())
            }
            IpcCommand::ApplyLocalTweaks => {
                let report = apply_windows_network_tweaks();
                self.log_msg(report.detail.clone()).await;
                Ok(serde_json::to_value(report).unwrap())
            }
        }
    }

    /// Sends a UDP packet through the best/multipath active tunnel(s), if connected.
    pub async fn send_tunneled_udp(
        &self,
        remote_addr: SocketAddr,
        local_port: u16,
        payload: &[u8],
    ) -> Result<()> {
        forward_captured_udp(&self.state, remote_addr, local_port, payload).await
    }
}

async fn forward_captured_udp(
    state: &Arc<RwLock<EngineState>>,
    remote_addr: SocketAddr,
    local_port: u16,
    payload: &[u8],
) -> Result<()> {
    let (strategy, routes, tunnels, warp_opt) = {
        let st = state.read().await;
        let strat = st
            .active_game_id
            .as_ref()
            .and_then(|id| st.games.iter().find(|g| &g.id == id))
            .map(|g| g.multipath_strategy)
            .unwrap_or(st.settings.multipath_strategy);
        (
            strat,
            st.route_optimizer.all_metrics(),
            st.active_tunnels.clone(),
            st.active_warp.clone(),
        )
    };

    if tunnels.is_empty() {
        if let Some(warp) = warp_opt {
            return warp.send_udp(remote_addr, local_port, payload).await;
        }
        return Err(anyhow!("no active tunnels connected"));
    }

    let sends = {
        let mut st = state.write().await;
        st.multipath.schedule(strategy, &routes, payload.len())
    };

    if sends.is_empty() {
        // Fallback before first route_optimizer tick completes: send on primary connected tunnel
        if let Some(tunnel) = tunnels.values().next() {
            tunnel
                .send_packet(
                    phantom_proto::TransportProto::Udp,
                    remote_addr,
                    local_port,
                    0,
                    payload,
                )
                .await?;
            return Ok(());
        }
        return Err(anyhow!("no healthy tunneled routes available"));
    }

    for s in sends {
        if let Some(node_id) = s.route_id.strip_prefix("node:") {
            if let Some(tunnel) = tunnels.get(node_id) {
                tunnel
                    .send_packet(
                        phantom_proto::TransportProto::Udp,
                        remote_addr,
                        local_port,
                        s.mp_seq,
                        payload,
                    )
                    .await?;
            }
        }
    }
    Ok(())
}
