import React, { useEffect, useMemo, useState } from "react";
import {
  Activity,
  CheckCircle2,
  Cpu,
  Gamepad2,
  Globe,
  History,
  LayoutDashboard,
  Play,
  Plus,
  RefreshCw,
  Search,
  Server,
  Settings,
  Shield,
  Square,
  Stethoscope,
  Trash2,
  Zap,
} from "lucide-react";
import { api, gameIconUrl, isTauri } from "./api";
import { Sparkline } from "./components/Sparkline";
import type {
  DiagnosticsReport,
  EngineSettings,
  GameProfile,
  MultipathStrategy,
  OptimizationNode,
  SessionRecord,
  TelemetrySnapshot,
} from "./types";

type TabId =
  | "overview"
  | "games"
  | "telemetry"
  | "nodes"
  | "diagnostics"
  | "history"
  | "settings";

const DEFAULT_SETTINGS: EngineSettings = {
  auto_optimize: true,
  launch_on_startup: false,
  start_on_game_launch: true,
  preferred_region: "auto",
  multipath_strategy: "redundant_critical",
  mtu: 1420,
  dns_leak_prevention: true,
  selected_adapter: null,
  notifications_enabled: true,
  node_registry_url: null,
  game_db_update_url: null,
};

const PREVIEW_GAMES: GameProfile[] = [
  { id: "valorant", name: "Valorant", executables: ["VALORANT-Win64-Shipping.exe"], default_ports: ["7000-8500/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: true, is_running: true, install_path: null, last_played: null, custom_added: false },
  { id: "cs2", name: "Counter-Strike 2", executables: ["cs2.exe"], default_ports: ["27015-27050/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: true, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "fortnite", name: "Fortnite", executables: ["FortniteClient-Win64-Shipping.exe"], default_ports: ["9000-9100/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: true, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "apex-legends", name: "Apex Legends", executables: ["r5apex.exe"], default_ports: ["37000-39000/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "league-of-legends", name: "League of Legends", executables: ["League of Legends.exe"], default_ports: ["5000-5500/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "single_best", auto_optimize: true, is_installed: true, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "warzone", name: "Warzone", executables: ["cod.exe"], default_ports: ["3074/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "minecraft", name: "Minecraft", executables: ["javaw.exe"], default_ports: ["25565/tcp", "19132/udp"], traffic_class: "GameHybrid", preferred_region: null, multipath_strategy: "single_best", auto_optimize: true, is_installed: true, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "roblox", name: "Roblox", executables: ["RobloxPlayerBeta.exe"], default_ports: ["49152-65535/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "single_best", auto_optimize: true, is_installed: true, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "overwatch-2", name: "Overwatch 2", executables: ["Overwatch.exe"], default_ports: ["26503-37240/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "rocket-league", name: "Rocket League", executables: ["RocketLeague.exe"], default_ports: ["7000-9000/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "rainbow-six-siege", name: "Rainbow Six Siege", executables: ["RainbowSix.exe"], default_ports: ["6015/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "pubg", name: "PUBG", executables: ["TslGame.exe"], default_ports: ["7000-7999/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "gta-v", name: "GTA V", executables: ["GTA5.exe"], default_ports: ["6672/udp"], traffic_class: "GamePeerAndRelay", preferred_region: null, multipath_strategy: "single_best", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
  { id: "call-of-duty", name: "Call of Duty", executables: ["cod.exe"], default_ports: ["3074/udp"], traffic_class: "GameRealtimeUDP", preferred_region: null, multipath_strategy: "redundant_critical", auto_optimize: true, is_installed: false, is_running: false, install_path: null, last_played: null, custom_added: false },
];

export default function App() {
  const [tab, setTab] = useState<TabId>("overview");
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot | null>(null);
  const [games, setGames] = useState<GameProfile[]>([]);
  const [nodes, setNodes] = useState<OptimizationNode[]>([]);
  const [sessions, setSessions] = useState<SessionRecord[]>([]);
  const [settings, setSettings] = useState<EngineSettings>(DEFAULT_SETTINGS);
  const [logs, setLogs] = useState<string[]>([]);
  const [diag, setDiag] = useState<DiagnosticsReport | null>(null);

  const [latSeries, setLatSeries] = useState<number[]>([]);
  const [jitSeries, setJitSeries] = useState<number[]>([]);
  const [lossSeries, setLossSeries] = useState<number[]>([]);
  const [stabSeries, setStabSeries] = useState<number[]>([]);
  const [downSeries, setDownSeries] = useState<number[]>([]);

  const [gameQuery, setGameQuery] = useState("");
  const [gameFilter, setGameFilter] = useState<"all" | "installed" | "running">("all");
  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [showAddGame, setShowAddGame] = useState(false);
  const [newGameName, setNewGameName] = useState("");
  const [newGameExe, setNewGameExe] = useState("");
  const [newGamePorts, setNewGamePorts] = useState("");

  const [newNodeName, setNewNodeName] = useState("");
  const [newNodeRegion, setNewNodeRegion] = useState("us-east");
  const [newNodeHost, setNewNodeHost] = useState("");
  const [newNodePort, setNewNodePort] = useState("41820");
  const [newNodeKey, setNewNodeKey] = useState("");

  const [diagTarget, setDiagTarget] = useState("1.1.1.1");
  const [diagLoading, setDiagLoading] = useState(false);
  const [tweakMsg, setTweakMsg] = useState("Ready — click Apply Windows Boost to disable Nagle & Network Throttling.");
  const [toast, setToast] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const notify = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 3200);
  };

  const pushSeries = (snap: TelemetrySnapshot) => {
    const cap = (arr: number[], v: number) => [...arr.slice(-59), v];
    setLatSeries((p) => cap(p, snap.latency_ms));
    setJitSeries((p) => cap(p, snap.jitter_ms));
    setLossSeries((p) => cap(p, snap.packet_loss_pct));
    setStabSeries((p) => cap(p, snap.stability_score));
    setDownSeries((p) => cap(p, snap.download_kbps));
  };

  useEffect(() => {
    if (!isTauri()) {
      // Clean interactive preview when rendered outside Tauri
      setGames(PREVIEW_GAMES);
      setSelectedGameId("valorant");
      const previewSnap: TelemetrySnapshot = {
        timestamp: new Date().toISOString(),
        mode: "tunneled_optimization",
        status_message: "Free Cloudflare WARP WireGuard active (18.4 ms edge) • WinDivert kernel split-tunnel active",
        public_ip: "203.0.113.42",
        active_game_id: "valorant",
        active_game_name: "Valorant",
        selected_region: "auto",
        active_node_id: "warp-cloudflare",
        active_node_name: "Cloudflare WARP (162.159.192.1)",
        latency_ms: 18.4,
        baseline_latency_ms: 34.2,
        jitter_ms: 0.9,
        packet_loss_pct: 0.0,
        stability_score: 97.2,
        download_kbps: 412.6,
        upload_kbps: 148.2,
        route_switches: 0,
        packets_tunneled: 18420,
        packets_deduplicated: 12,
        discovered_endpoints: ["162.249.72.10:7005"],
        routes: [
          { route_id: "warp:cloudflare", label: "Cloudflare WARP (162.159.192.1)", node_id: "warp-cloudflare", region: "global-anycast", rtt_ms: 18.4, min_rtt_ms: 17.8, p95_rtt_ms: 19.6, jitter_ms: 0.9, packet_loss_pct: 0.0, stability_score: 97.2, is_active: true, is_degraded: false, is_tunneled: true },
          { route_id: "direct", label: "Direct ISP Route", node_id: null, region: "local", rtt_ms: 34.2, min_rtt_ms: 29.1, p95_rtt_ms: 48.5, jitter_ms: 4.8, packet_loss_pct: 1.2, stability_score: 71.4, is_active: false, is_degraded: false, is_tunneled: false },
        ],
      };
      setTelemetry(previewSnap);
      setLatSeries([34, 33, 35, 32, 22, 19, 18.6, 18.2, 18.8, 18.4, 18.1, 18.5, 18.4]);
      setJitSeries([4.8, 5.1, 4.4, 3.9, 1.4, 1.1, 0.9, 1.0, 0.8, 0.9, 1.0, 0.9, 0.9]);
      setLossSeries([1.2, 1.5, 0.8, 0.5, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
      setStabSeries([71, 70, 72, 74, 94, 96, 97, 97, 98, 97, 97, 97, 97.2]);
      setDownSeries([120, 180, 260, 310, 390, 410, 385, 420, 405, 412]);
      return;
    }

    let alive = true;
    const bootstrap = async () => {
      try {
        const [g, n, s, h, l, st] = await Promise.all([
          api.getGames(),
          api.getNodes(),
          api.getSettings(),
          api.getSessionHistory(50),
          api.getLogs(120),
          api.getStatus(),
        ]);
        if (!alive) return;
        const deduped = Array.from(new Map(g.map((x) => [x.id, x])).values()).sort((a, b) =>
          a.name.localeCompare(b.name)
        );
        setGames(deduped);
        if (deduped.length > 0) setSelectedGameId((prev) => prev ?? deduped[0].id);
        setNodes(n);
        setSettings(s);
        setSessions(h);
        setLogs(l);
        setTelemetry(st);
        pushSeries(st);
      } catch (e) {
        console.error(e);
      }
    };
    bootstrap();

    const timer = setInterval(async () => {
      try {
        const st = await api.getStatus();
        if (!alive) return;
        setTelemetry(st);
        pushSeries(st);
      } catch {
        // transient
      }
    }, 2000);

    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);

  const filteredGames = useMemo(() => {
    const q = gameQuery.trim().toLowerCase();
    return games.filter((g) => {
      if (gameFilter === "installed" && !g.is_installed) return false;
      if (gameFilter === "running" && !g.is_running) return false;
      if (q && !g.name.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [games, gameQuery, gameFilter]);

  const selectedGame = useMemo(
    () => games.find((g) => g.id === selectedGameId) ?? filteredGames[0] ?? null,
    [games, filteredGames, selectedGameId]
  );

  const isOptimizing = telemetry != null && telemetry.mode !== "idle";

  const handleToggleOptimization = async (gameOverride?: GameProfile) => {
    if (!isTauri()) {
      notify("Preview mode — run the Windows app to connect live tunnels.");
      return;
    }
    setBusy(true);
    try {
      const targetGame = gameOverride ?? selectedGame;
      const snap =
        isOptimizing && !gameOverride
          ? await api.stopOptimization()
          : await api.startOptimization(
              targetGame?.id ?? null,
              targetGame?.preferred_region ?? (settings.preferred_region === "auto" ? null : settings.preferred_region)
            );
      setTelemetry(snap);
      pushSeries(snap);
      setSessions(await api.getSessionHistory(50));
      notify(snap.mode === "idle" ? "Optimization stopped." : "Optimization active.");
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to toggle optimization");
    } finally {
      setBusy(false);
    }
  };

  const handleWindowsBoost = async () => {
    if (!isTauri()) {
      setTweakMsg("Preview: Windows NetworkThrottlingIndex & Nagle (TCPNoDelay) enabled.");
      return;
    }
    try {
      const rep = await api.applyLocalTweaks();
      setTweakMsg(rep.detail);
      notify(rep.applied ? "Windows network tweaks applied!" : "Run as Administrator to apply tweaks.");
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to apply tweaks");
    }
  };

  const handleScanGames = async () => {
    if (!isTauri()) return;
    const g = await api.scanGames();
    setGames(Array.from(new Map(g.map((x) => [x.id, x])).values()).sort((a, b) => a.name.localeCompare(b.name)));
    notify("Scanned installed & running games.");
  };

  const handleAddGame = async () => {
    if (!newGameName.trim() || !newGameExe.trim() || !isTauri()) return;
    const ports = newGamePorts
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const g = await api.addCustomGame(newGameName.trim(), newGameExe.trim(), ports);
    setGames(Array.from(new Map(g.map((x) => [x.id, x])).values()).sort((a, b) => a.name.localeCompare(b.name)));
    setNewGameName("");
    setNewGameExe("");
    setNewGamePorts("");
    setShowAddGame(false);
    notify("Custom game added.");
  };

  const handleSaveGameProfile = async (g: GameProfile) => {
    if (!isTauri()) return;
    const updated = await api.updateGameProfile(
      g.id,
      g.preferred_region,
      g.multipath_strategy,
      g.auto_optimize
    );
    setGames(Array.from(new Map(updated.map((x) => [x.id, x])).values()).sort((a, b) => a.name.localeCompare(b.name)));
    notify(`Saved profile for ${g.name}.`);
  };

  const handleAddNode = async () => {
    if (!newNodeName.trim() || !newNodeHost.trim() || !isTauri()) return;
    const list = await api.addCustomNode(
      newNodeName.trim(),
      newNodeRegion.trim() || "auto",
      newNodeHost.trim(),
      Number(newNodePort) || 41820,
      newNodeKey.trim()
    );
    setNodes(list);
    setNewNodeName("");
    setNewNodeHost("");
    setNewNodeKey("");
    notify("Relay node added and probed.");
  };

  const handleRemoveNode = async (id: string) => {
    if (!isTauri()) return;
    setNodes(await api.removeNode(id));
    notify("Relay node removed.");
  };

  const handleRunDiagnostics = async () => {
    if (!isTauri()) return;
    setDiagLoading(true);
    try {
      const rep = await api.runDiagnostics(diagTarget.trim() || "1.1.1.1");
      setDiag(rep);
    } finally {
      setDiagLoading(false);
    }
  };

  const handleSaveSettings = async () => {
    if (!isTauri()) return;
    const s = await api.updateSettings(settings);
    setSettings(s);
    notify("Settings saved.");
  };

  const navItems: { id: TabId; label: string; icon: React.ReactNode }[] = [
    { id: "overview", label: "Overview", icon: <LayoutDashboard className="w-4 h-4" /> },
    { id: "games", label: "Games", icon: <Gamepad2 className="w-4 h-4" /> },
    { id: "telemetry", label: "Live Telemetry", icon: <Activity className="w-4 h-4" /> },
    { id: "nodes", label: "Relay Network", icon: <Globe className="w-4 h-4" /> },
    { id: "diagnostics", label: "Diagnostics", icon: <Stethoscope className="w-4 h-4" /> },
    { id: "history", label: "Sessions", icon: <History className="w-4 h-4" /> },
    { id: "settings", label: "Settings", icon: <Settings className="w-4 h-4" /> },
  ];

  const updateSelectedGameLocal = (patch: Partial<GameProfile>) => {
    if (!selectedGame) return;
    setGames((prev) => prev.map((g) => (g.id === selectedGame.id ? { ...g, ...patch } : g)));
  };

  return (
    <div className="h-screen w-screen flex bg-[#09090B] text-zinc-100 overflow-hidden">
      {/* LEFT SIDEBAR */}
      <aside className="w-60 shrink-0 bg-[#0C0D12] border-r border-white/[0.06] flex flex-col justify-between p-4">
        <div>
          <div className="flex items-center gap-3 px-2 pt-1 pb-6">
            <div className="w-9 h-9 rounded-xl bg-gradient-to-br from-indigo-500 to-sky-500 flex items-center justify-center shadow-lg shadow-indigo-500/20">
              <Zap className="w-5 h-5 text-white" />
            </div>
            <div>
              <div className="font-semibold text-[15px] tracking-tight text-white">Phantom</div>
              <div className="text-[11px] text-zinc-500">Free Network Optimizer</div>
            </div>
          </div>

          <nav className="space-y-1">
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setTab(item.id)}
                  className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-lg text-[13px] font-medium transition-colors cursor-pointer ${
                    active
                      ? "bg-indigo-500/15 text-white border border-indigo-500/25"
                      : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04] border border-transparent"
                  }`}
                >
                  <span className={active ? "text-indigo-400" : "text-zinc-500"}>{item.icon}</span>
                  <span>{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom Status Pill */}
        <div className="rounded-xl bg-white/[0.03] border border-white/[0.06] p-3.5 space-y-2">
          <div className="flex items-center gap-2">
            <span
              className={`w-2 h-2 rounded-full ${
                telemetry?.mode === "tunneled_optimization"
                  ? "bg-emerald-400 shadow-[0_0_8px_#34d399]"
                  : telemetry?.mode === "local_diagnostics"
                  ? "bg-amber-400"
                  : "bg-zinc-500"
              }`}
            />
            <span className="text-xs font-semibold text-zinc-200 truncate">
              {telemetry?.mode === "tunneled_optimization"
                ? "Tunnel Active"
                : telemetry?.mode === "local_diagnostics"
                ? "Local Diagnostics"
                : "Standby"}
            </span>
          </div>
          <div className="text-[11px] text-zinc-500 truncate">
            {telemetry?.active_node_name ?? "Cloudflare WARP Ready"}
          </div>
          <div className="text-[11px] text-zinc-600 font-mono truncate">
            IP: {telemetry?.public_ip ?? "Detecting..."}
          </div>
        </div>
      </aside>

      {/* MAIN CONTENT */}
      <main className="flex-1 flex flex-col min-w-0 overflow-hidden">
        {/* Top Bar */}
        <header className="h-14 shrink-0 border-b border-white/[0.06] px-6 flex items-center justify-between bg-[#09090B]/80 backdrop-blur">
          <div className="flex items-center gap-3">
            <h1 className="text-sm font-semibold text-zinc-200 capitalize">
              {navItems.find((n) => n.id === tab)?.label}
            </h1>
            {telemetry?.active_game_name && isOptimizing && (
              <span className="text-[11px] px-2.5 py-0.5 rounded-full bg-indigo-500/15 text-indigo-300 border border-indigo-500/25">
                {telemetry.active_game_name}
              </span>
            )}
          </div>
          <div className="flex items-center gap-2.5">
            {toast && (
              <span className="text-xs px-3 py-1 rounded-lg bg-emerald-500/15 text-emerald-300 border border-emerald-500/25">
                {toast}
              </span>
            )}
            <button
              disabled={busy}
              onClick={() => handleToggleOptimization()}
              className={`flex items-center gap-2 px-4 py-1.5 rounded-lg text-xs font-semibold transition-all cursor-pointer ${
                isOptimizing
                  ? "bg-rose-500/15 text-rose-300 border border-rose-500/30 hover:bg-rose-500/25"
                  : "bg-indigo-600 text-white hover:bg-indigo-500 shadow-lg shadow-indigo-600/20"
              }`}
            >
              {isOptimizing ? <Square className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5" />}
              {busy ? "Working..." : isOptimizing ? "Stop Optimization" : "Start Optimization"}
            </button>
          </div>
        </header>

        {/* Scrollable Workspace */}
        <div className="flex-1 overflow-y-auto p-6">
          {/* OVERVIEW */}
          {tab === "overview" && (
            <div className="max-w-6xl mx-auto space-y-5">
              {/* Hero Status Card */}
              <div className="rounded-2xl bg-gradient-to-br from-[#12141D] to-[#0D0E14] border border-white/[0.07] p-6 flex flex-col md:flex-row md:items-center justify-between gap-4">
                <div className="space-y-2">
                  <div className="flex items-center gap-2.5">
                    <span className="text-xl font-bold text-white">
                      {telemetry?.mode === "tunneled_optimization"
                        ? "Game Traffic Optimized"
                        : isOptimizing
                        ? "Local Diagnostics Active"
                        : "Ready to Optimize"}
                    </span>
                    <span className="text-[11px] font-medium px-2.5 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/25">
                      Free Cloudflare WARP WireGuard Built-In
                    </span>
                  </div>
                  <p className="text-xs text-zinc-400">
                    {telemetry?.status_message ??
                      "Select a game and click Start Optimization to route UDP game traffic over Cloudflare's free WireGuard backbone."}
                  </p>
                  <div className="flex flex-wrap gap-4 pt-1 text-xs text-zinc-400">
                    <span>
                      Game: <strong className="text-zinc-200">{telemetry?.active_game_name ?? selectedGame?.name ?? "None"}</strong>
                    </span>
                    <span>
                      Backbone: <strong className="text-zinc-200">{telemetry?.active_node_name ?? "Cloudflare WARP (Auto)"}</strong>
                    </span>
                    <span>
                      Tunneled Packets: <strong className="text-zinc-200 tabular-nums">{(telemetry?.packets_tunneled ?? 0).toLocaleString()}</strong>
                    </span>
                  </div>
                </div>
                <div className="flex items-center gap-2.5 shrink-0">
                  <button
                    onClick={handleWindowsBoost}
                    className="px-4 py-2.5 rounded-xl bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-xs font-medium text-zinc-200 transition cursor-pointer flex items-center gap-2"
                  >
                    <Cpu className="w-4 h-4 text-sky-400" />
                    Windows Boost
                  </button>
                  <button
                    disabled={busy}
                    onClick={() => handleToggleOptimization()}
                    className="px-5 py-2.5 rounded-xl bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white shadow-lg shadow-indigo-600/25 transition cursor-pointer"
                  >
                    {isOptimizing ? "Stop" : "Optimize Now"}
                  </button>
                </div>
              </div>

              {/* 4 KPI Cards */}
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
                {[
                  { label: "Ping", val: `${(telemetry?.latency_ms ?? 0).toFixed(1)} ms`, color: "#6366F1", data: latSeries },
                  { label: "Jitter", val: `${(telemetry?.jitter_ms ?? 0).toFixed(1)} ms`, color: "#F59E0B", data: jitSeries },
                  { label: "Packet Loss", val: `${(telemetry?.packet_loss_pct ?? 0).toFixed(1)}%`, color: "#F43F5E", data: lossSeries },
                  { label: "Stability", val: `${(telemetry?.stability_score ?? 0).toFixed(0)} / 100`, color: "#10B981", data: stabSeries },
                ].map((k) => (
                  <div key={k.label} className="rounded-xl bg-[#111218] border border-white/[0.06] p-4 space-y-2">
                    <div className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">{k.label}</div>
                    <div className="text-2xl font-bold tabular-nums text-white">{k.val}</div>
                    <Sparkline values={k.data} color={k.color} height={42} />
                  </div>
                ))}
              </div>

              {/* 2-Column Details */}
              <div className="grid grid-cols-1 lg:grid-cols-5 gap-4">
                <div className="lg:col-span-3 rounded-xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-semibold text-zinc-100">Evaluated Routes</h2>
                    <span className="text-[11px] text-zinc-500">Live stability comparison</span>
                  </div>
                  <div className="divide-y divide-white/[0.05]">
                    {(telemetry?.routes ?? []).length === 0 ? (
                      <div className="py-8 text-center text-xs text-zinc-500">
                        Start optimization to compare Cloudflare WARP & relay routes against your Direct ISP path.
                      </div>
                    ) : (
                      telemetry!.routes.map((r) => (
                        <div key={r.route_id} className="py-3 flex items-center justify-between gap-4 text-xs">
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="font-medium text-zinc-100 truncate">{r.label}</span>
                              {r.is_active && (
                                <span className="text-[10px] px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300">
                                  Active
                                </span>
                              )}
                            </div>
                            <div className="text-[11px] text-zinc-500">{r.region}</div>
                          </div>
                          <div className="flex items-center gap-5 tabular-nums shrink-0">
                            <span className="text-zinc-200 font-mono">{r.rtt_ms.toFixed(1)} ms</span>
                            <span className="text-zinc-400 font-mono">±{r.jitter_ms.toFixed(1)}</span>
                            <span className="text-zinc-400 font-mono">{r.packet_loss_pct.toFixed(1)}%</span>
                            <span className="font-semibold text-emerald-400 w-14 text-right">
                              {r.stability_score.toFixed(0)}/100
                            </span>
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                </div>

                <div className="lg:col-span-2 rounded-xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                  <h2 className="text-sm font-semibold text-zinc-100">Optimization Stack</h2>
                  <p className="text-xs text-zinc-400 leading-relaxed">{tweakMsg}</p>
                  <div className="space-y-2 pt-1 text-xs text-zinc-300">
                    <div className="flex items-center gap-2">
                      <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                      <span>Free Cloudflare WARP WireGuard (300+ PoPs)</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                      <span>WinDivert 2.2 Per-Game UDP Split Tunnel</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                      <span>Windows Nagle (TCPNoDelay) & Throttling Fix</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <Shield className="w-4 h-4 text-indigo-400 shrink-0" />
                      <span>Optional Self-Hosted / Oracle Free VPS Nodes</span>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          )}

          {/* GAMES */}
          {tab === "games" && (
            <div className="max-w-6xl mx-auto grid grid-cols-1 lg:grid-cols-12 gap-5">
              <div className="lg:col-span-8 space-y-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-1.5 bg-[#111218] p-1 rounded-xl border border-white/[0.06]">
                    {(["all", "installed", "running"] as const).map((f) => (
                      <button
                        key={f}
                        onClick={() => setGameFilter(f)}
                        className={`px-3 py-1.5 rounded-lg text-xs font-medium capitalize transition cursor-pointer ${
                          gameFilter === f ? "bg-indigo-600 text-white" : "text-zinc-400 hover:text-white"
                        }`}
                      >
                        {f}
                      </button>
                    ))}
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={handleScanGames}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.07] text-xs text-zinc-200 cursor-pointer"
                    >
                      <RefreshCw className="w-3.5 h-3.5" /> Scan PC
                    </button>
                    <button
                      onClick={() => setShowAddGame((v) => !v)}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.07] text-xs text-zinc-200 cursor-pointer"
                    >
                      <Plus className="w-3.5 h-3.5" /> Add Game
                    </button>
                  </div>
                </div>

                <div className="relative">
                  <Search className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2" />
                  <input
                    value={gameQuery}
                    onChange={(e) => setGameQuery(e.target.value)}
                    placeholder="Search supported games..."
                    className="w-full pl-10 pr-4 py-2.5 rounded-xl bg-[#111218] border border-white/[0.07] text-sm text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:border-indigo-500"
                  />
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  {filteredGames.map((g) => {
                    const active = selectedGame?.id === g.id;
                    return (
                      <div
                        key={g.id}
                        onClick={() => setSelectedGameId(g.id)}
                        className={`group flex items-center gap-3.5 p-3 rounded-xl border transition cursor-pointer ${
                          active
                            ? "bg-indigo-500/10 border-indigo-500/40"
                            : "bg-[#111218] border-white/[0.06] hover:border-white/[0.15]"
                        }`}
                      >
                        <img
                          src={gameIconUrl(g.id)}
                          alt={g.name}
                          className="w-12 h-12 rounded-xl object-cover shrink-0 ring-1 ring-white/10"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span className="font-semibold text-sm text-zinc-100 truncate">{g.name}</span>
                            {g.is_running && (
                              <span className="w-2 h-2 rounded-full bg-emerald-400 shrink-0" title="Running" />
                            )}
                          </div>
                          <div className="flex items-center gap-2 mt-0.5">
                            <span className="text-[11px] text-zinc-500 truncate">{g.traffic_class}</span>
                            {g.is_installed && (
                              <span className="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-400">
                                Installed
                              </span>
                            )}
                          </div>
                        </div>
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            handleToggleOptimization(g);
                          }}
                          className="px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-indigo-600 text-xs font-medium text-zinc-200 hover:text-white transition cursor-pointer shrink-0"
                        >
                          Boost
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Right Inspector */}
              <div className="lg:col-span-4 space-y-4">
                {selectedGame && (
                  <div className="rounded-2xl bg-[#111218] border border-white/[0.07] p-5 space-y-4">
                    <div className="flex items-center gap-3.5">
                      <img
                        src={gameIconUrl(selectedGame.id)}
                        alt={selectedGame.name}
                        className="w-14 h-14 rounded-xl object-cover ring-1 ring-white/15"
                      />
                      <div>
                        <div className="text-base font-bold text-white">{selectedGame.name}</div>
                        <div className="text-xs text-zinc-500">{selectedGame.default_ports.join(", ")}</div>
                      </div>
                    </div>

                    <div className="space-y-3 pt-2 border-t border-white/[0.06]">
                      <div>
                        <label className="block text-[11px] text-zinc-400 mb-1">Preferred Region</label>
                        <input
                          value={selectedGame.preferred_region ?? ""}
                          onChange={(e) =>
                            updateSelectedGameLocal({ preferred_region: e.target.value || null })
                          }
                          placeholder="auto (Cloudflare WARP / nearest)"
                          className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs text-zinc-100 focus:outline-none focus:border-indigo-500"
                        />
                      </div>

                      <div>
                        <label className="block text-[11px] text-zinc-400 mb-1">Multipath Strategy</label>
                        <select
                          value={selectedGame.multipath_strategy}
                          onChange={(e) =>
                            updateSelectedGameLocal({
                              multipath_strategy: e.target.value as MultipathStrategy,
                            })
                          }
                          className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs text-zinc-100 focus:outline-none focus:border-indigo-500"
                        >
                          <option value="single_best">Single Best Route</option>
                          <option value="redundant_critical">Redundant Critical Packets</option>
                          <option value="adaptive_split">Adaptive Multipath Split</option>
                        </select>
                      </div>

                      <label className="flex items-center gap-2.5 text-xs text-zinc-300 cursor-pointer pt-1">
                        <input
                          type="checkbox"
                          checked={selectedGame.auto_optimize}
                          onChange={(e) => updateSelectedGameLocal({ auto_optimize: e.target.checked })}
                          className="accent-indigo-500"
                        />
                        Auto-optimize when game launches
                      </label>

                      <div className="flex gap-2 pt-2">
                        <button
                          onClick={() => handleToggleOptimization(selectedGame)}
                          className="flex-1 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer"
                        >
                          Optimize Game
                        </button>
                        <button
                          onClick={() => handleSaveGameProfile(selectedGame)}
                          className="px-4 py-2 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] text-xs font-medium text-zinc-200 cursor-pointer"
                        >
                          Save
                        </button>
                      </div>
                    </div>
                  </div>
                )}

                {showAddGame && (
                  <div className="rounded-2xl bg-[#111218] border border-white/[0.07] p-5 space-y-3">
                    <div className="text-sm font-semibold text-white">Add Custom Game</div>
                    <input
                      value={newGameName}
                      onChange={(e) => setNewGameName(e.target.value)}
                      placeholder="Game Name"
                      className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                    />
                    <input
                      value={newGameExe}
                      onChange={(e) => setNewGameExe(e.target.value)}
                      placeholder="Executable (e.g. game.exe)"
                      className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                    />
                    <input
                      value={newGamePorts}
                      onChange={(e) => setNewGamePorts(e.target.value)}
                      placeholder="UDP Ports (e.g. 27015-27050/udp)"
                      className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                    />
                    <button
                      onClick={handleAddGame}
                      className="w-full py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer"
                    >
                      Add to Library
                    </button>
                  </div>
                )}
              </div>
            </div>
          )}

          {/* LIVE TELEMETRY */}
          {tab === "telemetry" && (
            <div className="max-w-6xl mx-auto grid grid-cols-1 md:grid-cols-2 gap-4">
              {[
                { title: "Latency (Ping)", unit: `${(telemetry?.latency_ms ?? 0).toFixed(1)} ms`, color: "#6366F1", data: latSeries },
                { title: "Jitter", unit: `${(telemetry?.jitter_ms ?? 0).toFixed(1)} ms`, color: "#F59E0B", data: jitSeries },
                { title: "Packet Loss", unit: `${(telemetry?.packet_loss_pct ?? 0).toFixed(1)}%`, color: "#F43F5E", data: lossSeries },
                { title: "Throughput (Down)", unit: `${(telemetry?.download_kbps ?? 0).toFixed(0)} kbps`, color: "#10B981", data: downSeries },
              ].map((c) => (
                <div key={c.title} className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                  <div className="flex items-center justify-between">
                    <span className="text-sm font-semibold text-zinc-200">{c.title}</span>
                    <span className="text-sm font-mono font-semibold text-white tabular-nums">{c.unit}</span>
                  </div>
                  <Sparkline values={c.data} color={c.color} height={150} />
                </div>
              ))}
            </div>
          )}

          {/* RELAY NODES */}
          {tab === "nodes" && (
            <div className="max-w-5xl mx-auto space-y-5">
              <div className="rounded-2xl bg-gradient-to-r from-indigo-500/10 to-sky-500/10 border border-indigo-500/25 p-5 flex items-center justify-between gap-4">
                <div className="space-y-1">
                  <div className="flex items-center gap-2 text-sm font-semibold text-white">
                    <Globe className="w-4 h-4 text-sky-400" />
                    Built-In Free Backbone: Cloudflare WARP (WireGuard)
                  </div>
                  <p className="text-xs text-zinc-400">
                    Active automatically with zero setup whenever no custom relay node is added. You can also add free Oracle Cloud or community phantom-node servers below for custom regions.
                  </p>
                </div>
                <span className="text-xs px-3 py-1 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/25 shrink-0">
                  Enabled
                </span>
              </div>

              <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-4">
                <div className="flex items-center justify-between">
                  <h2 className="text-sm font-semibold text-white">Add Custom / Community Relay Node</h2>
                  <button
                    onClick={async () => {
                      if (!isTauri()) return;
                      setNodes(await api.probeNodes());
                      notify("Probed all relay nodes.");
                    }}
                    className="px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] text-xs text-zinc-200 cursor-pointer"
                  >
                    Probe All
                  </button>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <input value={newNodeName} onChange={(e) => setNewNodeName(e.target.value)} placeholder="Name (e.g. Oracle-US-East)" className="px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs" />
                  <input value={newNodeRegion} onChange={(e) => setNewNodeRegion(e.target.value)} placeholder="Region (us-east)" className="px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs" />
                  <input value={newNodeHost} onChange={(e) => setNewNodeHost(e.target.value)} placeholder="Host / IP" className="px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs" />
                  <input value={newNodePort} onChange={(e) => setNewNodePort(e.target.value)} placeholder="UDP Port (41820)" className="px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs" />
                  <input value={newNodeKey} onChange={(e) => setNewNodeKey(e.target.value)} placeholder="X25519 Public Key (base64)" className="px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs" />
                  <button onClick={handleAddNode} className="py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer">
                    Add Relay Node
                  </button>
                </div>
              </div>

              <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                <h2 className="text-sm font-semibold text-white">Custom Relay Nodes</h2>
                {nodes.length === 0 ? (
                  <div className="py-6 text-center text-xs text-zinc-500">
                    No custom nodes configured — Phantom automatically uses Cloudflare WARP WireGuard.
                  </div>
                ) : (
                  <div className="divide-y divide-white/[0.05]">
                    {nodes.map((n) => (
                      <div key={n.id} className="py-3 flex items-center justify-between text-xs">
                        <div className="flex items-center gap-3">
                          <Server className="w-4 h-4 text-indigo-400" />
                          <div>
                            <div className="font-semibold text-zinc-100">{n.name}</div>
                            <div className="text-[11px] text-zinc-500">{n.host}:{n.port} • {n.region}</div>
                          </div>
                        </div>
                        <div className="flex items-center gap-4">
                          <span className="font-mono text-zinc-200">{n.rtt_ms != null ? `${n.rtt_ms.toFixed(1)} ms` : "—"}</span>
                          <span className={n.healthy ? "text-emerald-400" : "text-rose-400"}>{n.healthy ? "Healthy" : "Offline"}</span>
                          <button onClick={() => handleRemoveNode(n.id)} className="p-1.5 rounded hover:bg-white/10 text-zinc-400 hover:text-rose-400 cursor-pointer">
                            <Trash2 className="w-4 h-4" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {/* DIAGNOSTICS */}
          {tab === "diagnostics" && (
            <div className="max-w-5xl mx-auto space-y-5">
              <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 flex gap-3">
                <input
                  value={diagTarget}
                  onChange={(e) => setDiagTarget(e.target.value)}
                  placeholder="Target host or IP (e.g. 1.1.1.1)"
                  className="flex-1 px-3.5 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                />
                <button
                  disabled={diagLoading}
                  onClick={handleRunDiagnostics}
                  className="px-5 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer"
                >
                  {diagLoading ? "Running..." : "Run Full Diagnostics"}
                </button>
              </div>

              {diag && (
                <>
                  <div className="rounded-xl bg-white/[0.03] border border-white/[0.07] p-4 text-xs text-zinc-200">
                    {diag.summary}
                  </div>
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                    <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                      <h3 className="text-sm font-semibold text-white">DNS Benchmark</h3>
                      {diag.dns_results.map((d) => (
                        <div key={d.resolver_ip} className="flex items-center justify-between text-xs py-1.5 border-b border-white/[0.04]">
                          <div>
                            <div className="font-medium text-zinc-200">{d.resolver_name}</div>
                            <div className="text-[11px] text-zinc-500 font-mono">{d.resolver_ip}</div>
                          </div>
                          <span className="font-mono text-emerald-400">
                            {d.latency_ms != null ? `${d.latency_ms.toFixed(1)} ms` : "Timeout"}
                          </span>
                        </div>
                      ))}
                    </div>
                    <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-2">
                      <h3 className="text-sm font-semibold text-white">ISP Traceroute</h3>
                      {diag.isp_hops.map((h) => (
                        <div key={h.hop} className="flex items-center justify-between text-xs py-1 font-mono border-b border-white/[0.04]">
                          <span className="text-zinc-500 w-8">#{h.hop}</span>
                          <span className="text-zinc-200 flex-1">{h.ip ?? "*"}</span>
                          <span className="text-zinc-400">{h.rtt_ms != null ? `${h.rtt_ms.toFixed(1)} ms` : "—"}</span>
                        </div>
                      ))}
                    </div>
                  </div>
                </>
              )}
            </div>
          )}

          {/* HISTORY */}
          {tab === "history" && (
            <div className="max-w-5xl mx-auto rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
              <h2 className="text-sm font-semibold text-white">Session History</h2>
              {sessions.length === 0 ? (
                <div className="py-8 text-center text-xs text-zinc-500">No recorded sessions yet.</div>
              ) : (
                <div className="divide-y divide-white/[0.05]">
                  {sessions.map((s) => (
                    <div key={s.id} className="py-3 grid grid-cols-5 text-xs items-center">
                      <span className="font-semibold text-zinc-100">{s.game_name}</span>
                      <span className="text-zinc-400">{s.node_name ?? s.mode}</span>
                      <span className="font-mono text-zinc-400">Base {s.baseline_rtt_ms.toFixed(1)} ms</span>
                      <span className="font-mono text-emerald-400">Active {s.optimized_rtt_ms.toFixed(1)} ms</span>
                      <span className="font-mono text-zinc-400 text-right">{s.packet_loss_pct.toFixed(1)}% loss</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* SETTINGS */}
          {tab === "settings" && (
            <div className="max-w-4xl mx-auto space-y-5">
              <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-6 space-y-4">
                <h2 className="text-sm font-semibold text-white">Engine & Tunnel Settings</h2>
                <div className="space-y-2.5 text-xs text-zinc-300">
                  {[
                    ["auto_optimize", "Enable automatic route optimization"],
                    ["launch_on_startup", "Launch Phantom Network on Windows startup"],
                    ["start_on_game_launch", "Auto-start optimization when a supported game launches"],
                    ["dns_leak_prevention", "Prevent DNS leaks inside tunnel"],
                    ["notifications_enabled", "Enable desktop notifications"],
                  ].map(([key, label]) => (
                    <label key={key} className="flex items-center gap-3 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={Boolean(settings[key as keyof EngineSettings])}
                        onChange={(e) => setSettings({ ...settings, [key]: e.target.checked })}
                        className="accent-indigo-500"
                      />
                      <span>{label}</span>
                    </label>
                  ))}
                </div>

                <div className="grid grid-cols-2 gap-4 pt-2">
                  <div>
                    <label className="block text-[11px] text-zinc-400 mb-1">Preferred Region</label>
                    <input
                      value={settings.preferred_region}
                      onChange={(e) => setSettings({ ...settings, preferred_region: e.target.value })}
                      className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                    />
                  </div>
                  <div>
                    <label className="block text-[11px] text-zinc-400 mb-1">Tunnel MTU</label>
                    <input
                      type="number"
                      value={settings.mtu}
                      onChange={(e) => setSettings({ ...settings, mtu: Number(e.target.value) || 1420 })}
                      className="w-full px-3 py-2 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs"
                    />
                  </div>
                </div>

                <button
                  onClick={handleSaveSettings}
                  className="px-5 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-semibold text-white cursor-pointer"
                >
                  Save Settings
                </button>
              </div>

              <div className="rounded-2xl bg-[#111218] border border-white/[0.06] p-5 space-y-3">
                <div className="flex items-center justify-between">
                  <h3 className="text-sm font-semibold text-white">Engine Logs</h3>
                  <button
                    onClick={async () => isTauri() && setLogs(await api.getLogs(150))}
                    className="px-3 py-1 rounded bg-white/[0.05] text-xs text-zinc-300 cursor-pointer"
                  >
                    Refresh
                  </button>
                </div>
                <div className="bg-[#09090B] rounded-xl p-3 max-h-48 overflow-y-auto font-mono text-[11px] text-zinc-400 space-y-1">
                  {logs.length === 0 ? (
                    <div className="text-zinc-600">No logs yet.</div>
                  ) : (
                    logs.map((line, i) => <div key={i}>{line}</div>)
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </main>
    </div>
  );
}
