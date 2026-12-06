using System.Text.Json;
using System.Text.Json.Serialization;

namespace Phantom.Core.Models;

public sealed class SnakeCaseEnumConverter<T> : JsonStringEnumConverter<T> where T : struct, Enum
{
    public SnakeCaseEnumConverter() : base(JsonNamingPolicy.SnakeCaseLower) { }
}

[JsonConverter(typeof(SnakeCaseEnumConverter<OptimizationMode>))]
public enum OptimizationMode
{
    Idle,
    LocalDiagnostics,
    TunneledOptimization
}

[JsonConverter(typeof(SnakeCaseEnumConverter<MultipathStrategy>))]
public enum MultipathStrategy
{
    SingleBest,
    RedundantCritical,
    AdaptiveSplit
}

public sealed class RouteMetrics
{
    [JsonPropertyName("route_id")] public string RouteId { get; set; } = "";
    [JsonPropertyName("label")] public string Label { get; set; } = "";
    [JsonPropertyName("node_id")] public string? NodeId { get; set; }
    [JsonPropertyName("region")] public string Region { get; set; } = "";
    [JsonPropertyName("rtt_ms")] public double RttMs { get; set; }
    [JsonPropertyName("min_rtt_ms")] public double MinRttMs { get; set; }
    [JsonPropertyName("p95_rtt_ms")] public double P95RttMs { get; set; }
    [JsonPropertyName("jitter_ms")] public double JitterMs { get; set; }
    [JsonPropertyName("packet_loss_pct")] public double PacketLossPct { get; set; }
    [JsonPropertyName("stability_score")] public double StabilityScore { get; set; }
    [JsonPropertyName("is_active")] public bool IsActive { get; set; }
    [JsonPropertyName("is_degraded")] public bool IsDegraded { get; set; }
    [JsonPropertyName("is_tunneled")] public bool IsTunneled { get; set; }
}

public sealed class TelemetrySnapshot
{
    [JsonPropertyName("timestamp")] public DateTimeOffset Timestamp { get; set; }
    [JsonPropertyName("mode")] public OptimizationMode Mode { get; set; }
    [JsonPropertyName("status_message")] public string StatusMessage { get; set; } = "";
    [JsonPropertyName("public_ip")] public string? PublicIp { get; set; }
    [JsonPropertyName("active_game_id")] public string? ActiveGameId { get; set; }
    [JsonPropertyName("active_game_name")] public string? ActiveGameName { get; set; }
    [JsonPropertyName("selected_region")] public string SelectedRegion { get; set; } = "auto";
    [JsonPropertyName("active_node_id")] public string? ActiveNodeId { get; set; }
    [JsonPropertyName("active_node_name")] public string? ActiveNodeName { get; set; }
    [JsonPropertyName("latency_ms")] public double LatencyMs { get; set; }
    [JsonPropertyName("baseline_latency_ms")] public double? BaselineLatencyMs { get; set; }
    [JsonPropertyName("jitter_ms")] public double JitterMs { get; set; }
    [JsonPropertyName("packet_loss_pct")] public double PacketLossPct { get; set; }
    [JsonPropertyName("stability_score")] public double StabilityScore { get; set; }
    [JsonPropertyName("download_kbps")] public double DownloadKbps { get; set; }
    [JsonPropertyName("upload_kbps")] public double UploadKbps { get; set; }
    [JsonPropertyName("route_switches")] public ulong RouteSwitches { get; set; }
    [JsonPropertyName("packets_tunneled")] public ulong PacketsTunneled { get; set; }
    [JsonPropertyName("packets_deduplicated")] public ulong PacketsDeduplicated { get; set; }
    [JsonPropertyName("discovered_endpoints")] public List<string> DiscoveredEndpoints { get; set; } = new();
    [JsonPropertyName("routes")] public List<RouteMetrics> Routes { get; set; } = new();
}

public sealed class GameProfile
{
    [JsonPropertyName("id")] public string Id { get; set; } = "";
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("executables")] public List<string> Executables { get; set; } = new();
    [JsonPropertyName("default_ports")] public List<string> DefaultPorts { get; set; } = new();
    [JsonPropertyName("traffic_class")] public string TrafficClass { get; set; } = "";
    [JsonPropertyName("preferred_region")] public string? PreferredRegion { get; set; }
    [JsonPropertyName("multipath_strategy")] public MultipathStrategy MultipathStrategy { get; set; }
    [JsonPropertyName("auto_optimize")] public bool AutoOptimize { get; set; } = true;
    [JsonPropertyName("is_installed")] public bool IsInstalled { get; set; }
    [JsonPropertyName("is_running")] public bool IsRunning { get; set; }
    [JsonPropertyName("install_path")] public string? InstallPath { get; set; }
    [JsonPropertyName("last_played")] public DateTimeOffset? LastPlayed { get; set; }
    [JsonPropertyName("custom_added")] public bool CustomAdded { get; set; }

    [JsonIgnore]
    public string Category => TrafficClass switch
    {
        "Voice" => "Voice",
        "Browser" => "Browser",
        "Launcher" => "Launcher",
        _ => "Games"
    };

    [JsonIgnore]
    public string BadgeText => Id switch
    {
        "cs2" => "CS2",
        "valorant" => "VAL",
        "league-of-legends" => "LoL",
        "warzone" => "WZ",
        "call-of-duty" => "COD",
        "fortnite" => "FN",
        "apex-legends" => "APEX",
        "pubg" => "PUBG",
        "rainbow-six-siege" => "R6",
        "overwatch-2" => "OW2",
        "minecraft" => "MC",
        "roblox" => "RBX",
        "gta-v" => "GTAV",
        "rocket-league" => "RL",
        _ => Name.Length >= 2 ? Name[..2].ToUpperInvariant() : Name.ToUpperInvariant()
    };

    [JsonIgnore]
    public string BadgeColor => Id switch
    {
        "cs2" => "#D97706",
        "valorant" => "#E11D48",
        "league-of-legends" => "#0284C7",
        "warzone" or "call-of-duty" => "#374151",
        "fortnite" => "#2563EB",
        "apex-legends" => "#DC2626",
        "pubg" => "#B45309",
        "rainbow-six-siege" => "#334155",
        "overwatch-2" => "#EA580C",
        "minecraft" => "#16A34A",
        "roblox" => "#475569",
        "gta-v" => "#15803D",
        "rocket-league" => "#1D4ED8",
        _ => "#4F46E5"
    };
}

public sealed class OptimizationNode
{
    [JsonPropertyName("id")] public string Id { get; set; } = "";
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("region")] public string Region { get; set; } = "";
    [JsonPropertyName("country")] public string Country { get; set; } = "";
    [JsonPropertyName("host")] public string Host { get; set; } = "";
    [JsonPropertyName("port")] public ushort Port { get; set; }
    [JsonPropertyName("public_key_b64")] public string PublicKeyB64 { get; set; } = "";
    [JsonPropertyName("rtt_ms")] public double? RttMs { get; set; }
    [JsonPropertyName("jitter_ms")] public double? JitterMs { get; set; }
    [JsonPropertyName("packet_loss_pct")] public double? PacketLossPct { get; set; }
    [JsonPropertyName("load_pct")] public byte LoadPct { get; set; }
    [JsonPropertyName("active_sessions")] public ushort ActiveSessions { get; set; }
    [JsonPropertyName("capacity")] public ushort Capacity { get; set; }
    [JsonPropertyName("healthy")] public bool Healthy { get; set; }
    [JsonPropertyName("community_node")] public bool CommunityNode { get; set; }
}

public sealed class EngineSettings
{
    [JsonPropertyName("auto_optimize")] public bool AutoOptimize { get; set; } = true;
    [JsonPropertyName("launch_on_startup")] public bool LaunchOnStartup { get; set; }
    [JsonPropertyName("start_on_game_launch")] public bool StartOnGameLaunch { get; set; } = true;
    [JsonPropertyName("preferred_region")] public string PreferredRegion { get; set; } = "auto";
    [JsonPropertyName("multipath_strategy")] public MultipathStrategy MultipathStrategy { get; set; } = MultipathStrategy.RedundantCritical;
    [JsonPropertyName("mtu")] public ushort Mtu { get; set; } = 1420;
    [JsonPropertyName("dns_leak_prevention")] public bool DnsLeakPrevention { get; set; } = true;
    [JsonPropertyName("selected_adapter")] public string? SelectedAdapter { get; set; }
    [JsonPropertyName("notifications_enabled")] public bool NotificationsEnabled { get; set; } = true;
    [JsonPropertyName("node_registry_url")] public string? NodeRegistryUrl { get; set; }
    [JsonPropertyName("game_db_update_url")] public string? GameDbUpdateUrl { get; set; }
}

public sealed class TracerouteHop
{
    [JsonPropertyName("hop")] public byte Hop { get; set; }
    [JsonPropertyName("ip")] public string? Ip { get; set; }
    [JsonPropertyName("hostname")] public string? Hostname { get; set; }
    [JsonPropertyName("rtt_ms")] public double? RttMs { get; set; }
    [JsonPropertyName("loss_pct")] public double LossPct { get; set; }
}

public sealed class DnsBenchmarkResult
{
    [JsonPropertyName("resolver_name")] public string ResolverName { get; set; } = "";
    [JsonPropertyName("resolver_ip")] public string ResolverIp { get; set; } = "";
    [JsonPropertyName("query_domain")] public string QueryDomain { get; set; } = "";
    [JsonPropertyName("latency_ms")] public double? LatencyMs { get; set; }
    [JsonPropertyName("success")] public bool Success { get; set; }
    [JsonPropertyName("error")] public string? Error { get; set; }
}

public sealed class DiagnosticsReport
{
    [JsonPropertyName("generated_at")] public DateTimeOffset GeneratedAt { get; set; }
    [JsonPropertyName("target")] public string Target { get; set; } = "";
    [JsonPropertyName("public_ip")] public string? PublicIp { get; set; }
    [JsonPropertyName("isp_hops")] public List<TracerouteHop> IspHops { get; set; } = new();
    [JsonPropertyName("dns_results")] public List<DnsBenchmarkResult> DnsResults { get; set; } = new();
    [JsonPropertyName("burst_loss_pct")] public double BurstLossPct { get; set; }
    [JsonPropertyName("burst_avg_rtt_ms")] public double BurstAvgRttMs { get; set; }
    [JsonPropertyName("burst_jitter_ms")] public double BurstJitterMs { get; set; }
    [JsonPropertyName("summary")] public string Summary { get; set; } = "";
}

public sealed class SessionRecord
{
    [JsonPropertyName("id")] public string Id { get; set; } = "";
    [JsonPropertyName("started_at")] public DateTimeOffset StartedAt { get; set; }
    [JsonPropertyName("ended_at")] public DateTimeOffset? EndedAt { get; set; }
    [JsonPropertyName("game_name")] public string GameName { get; set; } = "";
    [JsonPropertyName("mode")] public OptimizationMode Mode { get; set; }
    [JsonPropertyName("node_name")] public string? NodeName { get; set; }
    [JsonPropertyName("baseline_rtt_ms")] public double BaselineRttMs { get; set; }
    [JsonPropertyName("optimized_rtt_ms")] public double OptimizedRttMs { get; set; }
    [JsonPropertyName("avg_jitter_ms")] public double AvgJitterMs { get; set; }
    [JsonPropertyName("packet_loss_pct")] public double PacketLossPct { get; set; }
    [JsonPropertyName("route_switches")] public ulong RouteSwitches { get; set; }
}

public sealed class NetworkAdapterInfo
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("description")] public string Description { get; set; } = "";
    [JsonPropertyName("ips")] public List<string> Ips { get; set; } = new();
    [JsonPropertyName("is_up")] public bool IsUp { get; set; }
}

public sealed class IpcResponse
{
    [JsonPropertyName("id")] public ulong Id { get; set; }
    [JsonPropertyName("ok")] public bool Ok { get; set; }
    [JsonPropertyName("error")] public string? Error { get; set; }
    [JsonPropertyName("data")] public JsonElement? Data { get; set; }
}

public sealed class LocalOptimizationReport
{
    [JsonPropertyName("supported")] public bool Supported { get; set; }
    [JsonPropertyName("applied")] public bool Applied { get; set; }
    [JsonPropertyName("network_throttling_disabled")] public bool NetworkThrottlingDisabled { get; set; }
    [JsonPropertyName("nagle_disabled_interfaces")] public int NagleDisabledInterfaces { get; set; }
    [JsonPropertyName("detail")] public string Detail { get; set; } = "";
}
