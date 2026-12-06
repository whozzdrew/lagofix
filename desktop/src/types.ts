export type OptimizationMode = "idle" | "local_diagnostics" | "tunneled_optimization";
export type MultipathStrategy = "single_best" | "redundant_critical" | "adaptive_split";

export interface RouteMetrics {
  route_id: string;
  label: string;
  node_id: string | null;
  region: string;
  rtt_ms: number;
  min_rtt_ms: number;
  p95_rtt_ms: number;
  jitter_ms: number;
  packet_loss_pct: number;
  stability_score: number;
  is_active: boolean;
  is_degraded: boolean;
  is_tunneled: boolean;
}

export interface TelemetrySnapshot {
  timestamp: string;
  mode: OptimizationMode;
  status_message: string;
  public_ip: string | null;
  active_game_id: string | null;
  active_game_name: string | null;
  selected_region: string;
  active_node_id: string | null;
  active_node_name: string | null;
  latency_ms: number;
  baseline_latency_ms: number | null;
  jitter_ms: number;
  packet_loss_pct: number;
  stability_score: number;
  download_kbps: number;
  upload_kbps: number;
  route_switches: number;
  packets_tunneled: number;
  packets_deduplicated: number;
  discovered_endpoints: string[];
  routes: RouteMetrics[];
}

export interface GameProfile {
  id: string;
  name: string;
  executables: string[];
  default_ports: string[];
  traffic_class: string;
  preferred_region: string | null;
  multipath_strategy: MultipathStrategy;
  auto_optimize: boolean;
  is_installed: boolean;
  is_running: boolean;
  install_path: string | null;
  last_played: string | null;
  custom_added: boolean;
}

export interface OptimizationNode {
  id: string;
  name: string;
  region: string;
  country: string;
  host: string;
  port: number;
  public_key_b64: string;
  rtt_ms: number | null;
  jitter_ms: number | null;
  packet_loss_pct: number | null;
  load_pct: number;
  active_sessions: number;
  capacity: number;
  healthy: boolean;
  community_node: boolean;
}

export interface EngineSettings {
  auto_optimize: boolean;
  launch_on_startup: boolean;
  start_on_game_launch: boolean;
  preferred_region: string;
  multipath_strategy: MultipathStrategy;
  mtu: number;
  dns_leak_prevention: boolean;
  selected_adapter: string | null;
  notifications_enabled: boolean;
  node_registry_url: string | null;
  game_db_update_url: string | null;
}

export interface TracerouteHop {
  hop: number;
  ip: string | null;
  hostname: string | null;
  rtt_ms: number | null;
  loss_pct: number;
}

export interface DnsBenchmarkResult {
  resolver_name: string;
  resolver_ip: string;
  query_domain: string;
  latency_ms: number | null;
  success: boolean;
  error: string | null;
}

export interface DiagnosticsReport {
  generated_at: string;
  target: string;
  public_ip: string | null;
  isp_hops: TracerouteHop[];
  dns_results: DnsBenchmarkResult[];
  burst_loss_pct: number;
  burst_avg_rtt_ms: number;
  burst_jitter_ms: number;
  summary: string;
}

export interface SessionRecord {
  id: string;
  started_at: string;
  ended_at: string | null;
  game_name: string;
  mode: OptimizationMode;
  node_name: string | null;
  baseline_rtt_ms: number;
  optimized_rtt_ms: number;
  avg_jitter_ms: number;
  packet_loss_pct: number;
  route_switches: number;
}

export interface LocalOptimizationReport {
  supported: boolean;
  applied: boolean;
  network_throttling_disabled: boolean;
  nagle_disabled_interfaces: number;
  detail: string;
}
