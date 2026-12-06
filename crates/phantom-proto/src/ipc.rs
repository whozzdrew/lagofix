use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationMode {
    /// Engine is idle; no monitoring or tunneling active.
    Idle,
    /// Measuring local routes, direct latency, and game traffic without an active relay tunnel.
    LocalDiagnostics,
    /// Traffic is genuinely encrypted and routed through an optimization node (single or multipath).
    TunneledOptimization,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultipathStrategy {
    /// Use the highest-scoring stable route with automatic hot-standby failover.
    SingleBest,
    /// Duplicate small/critical packets (<256B) across top 2 routes when loss exceeds threshold.
    RedundantCritical,
    /// Weighted adaptive packet distribution across top healthy routes with sequence reordering.
    AdaptiveSplit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteMetrics {
    pub route_id: String,
    pub label: String,
    pub node_id: Option<String>,
    pub region: String,
    pub rtt_ms: f64,
    pub min_rtt_ms: f64,
    pub p95_rtt_ms: f64,
    pub jitter_ms: f64,
    pub packet_loss_pct: f64,
    pub stability_score: f64,
    pub is_active: bool,
    pub is_degraded: bool,
    pub is_tunneled: bool,
    pub last_updated: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub timestamp: DateTime<Utc>,
    pub mode: OptimizationMode,
    pub status_message: String,
    pub public_ip: Option<String>,
    pub active_game_id: Option<String>,
    pub active_game_name: Option<String>,
    pub selected_region: String,
    pub active_node_id: Option<String>,
    pub active_node_name: Option<String>,
    pub latency_ms: f64,
    pub baseline_latency_ms: Option<f64>,
    pub jitter_ms: f64,
    pub packet_loss_pct: f64,
    pub stability_score: f64,
    pub download_kbps: f64,
    pub upload_kbps: f64,
    pub route_switches: u64,
    pub packets_tunneled: u64,
    pub packets_deduplicated: u64,
    pub discovered_endpoints: Vec<String>,
    pub routes: Vec<RouteMetrics>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub executables: Vec<String>,
    pub default_ports: Vec<String>,
    pub traffic_class: String,
    pub preferred_region: Option<String>,
    pub multipath_strategy: MultipathStrategy,
    pub auto_optimize: bool,
    pub is_installed: bool,
    pub is_running: bool,
    pub install_path: Option<String>,
    pub last_played: Option<DateTime<Utc>>,
    pub custom_added: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationNode {
    pub id: String,
    pub name: String,
    pub region: String,
    pub country: String,
    pub host: String,
    pub port: u16,
    pub public_key_b64: String,
    pub rtt_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub packet_loss_pct: Option<f64>,
    pub load_pct: u8,
    pub active_sessions: u16,
    pub capacity: u16,
    pub healthy: bool,
    pub community_node: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSettings {
    pub auto_optimize: bool,
    pub launch_on_startup: bool,
    pub start_on_game_launch: bool,
    pub preferred_region: String,
    pub multipath_strategy: MultipathStrategy,
    pub mtu: u16,
    pub dns_leak_prevention: bool,
    pub selected_adapter: Option<String>,
    pub notifications_enabled: bool,
    pub node_registry_url: Option<String>,
    pub game_db_update_url: Option<String>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            auto_optimize: true,
            launch_on_startup: false,
            start_on_game_launch: true,
            preferred_region: "auto".to_string(),
            multipath_strategy: MultipathStrategy::RedundantCritical,
            mtu: 1420,
            dns_leak_prevention: true,
            selected_adapter: None,
            notifications_enabled: true,
            node_registry_url: None,
            game_db_update_url: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracerouteHop {
    pub hop: u8,
    pub ip: Option<String>,
    pub hostname: Option<String>,
    pub rtt_ms: Option<f64>,
    pub loss_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsBenchmarkResult {
    pub resolver_name: String,
    pub resolver_ip: String,
    pub query_domain: String,
    pub latency_ms: Option<f64>,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsReport {
    pub generated_at: DateTime<Utc>,
    pub target: String,
    pub public_ip: Option<String>,
    pub isp_hops: Vec<TracerouteHop>,
    pub dns_results: Vec<DnsBenchmarkResult>,
    pub burst_loss_pct: f64,
    pub burst_avg_rtt_ms: f64,
    pub burst_jitter_ms: f64,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub game_name: String,
    pub mode: OptimizationMode,
    pub node_name: Option<String>,
    pub baseline_rtt_ms: f64,
    pub optimized_rtt_ms: f64,
    pub avg_jitter_ms: f64,
    pub packet_loss_pct: f64,
    pub route_switches: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAdapterInfo {
    pub name: String,
    pub description: String,
    pub ips: Vec<String>,
    pub is_up: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcRequest {
    pub id: u64,
    pub command: IpcCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum IpcCommand {
    GetStatus,
    StartOptimization {
        game_id: Option<String>,
        region: Option<String>,
    },
    StopOptimization,
    GetGames,
    ScanGames,
    AddCustomGame {
        name: String,
        executable: String,
        ports: Vec<String>,
    },
    UpdateGameProfile {
        game_id: String,
        preferred_region: Option<String>,
        multipath_strategy: MultipathStrategy,
        auto_optimize: bool,
    },
    GetNodes,
    AddCustomNode {
        name: String,
        region: String,
        host: String,
        port: u16,
        public_key_b64: String,
    },
    RemoveNode {
        node_id: String,
    },
    ProbeNodes,
    GetSettings,
    UpdateSettings(EngineSettings),
    GetAdapters,
    RunDiagnostics {
        target: String,
    },
    GetSessionHistory {
        limit: usize,
    },
    ExportReport {
        output_path: String,
    },
    GetLogs {
        limit: usize,
    },
    ApplyLocalTweaks,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub id: u64,
    pub ok: bool,
    pub error: Option<String>,
    pub data: Option<serde_json::Value>,
}
