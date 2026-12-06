import { invoke } from "@tauri-apps/api/core";
import type {
  DiagnosticsReport,
  EngineSettings,
  GameProfile,
  LocalOptimizationReport,
  MultipathStrategy,
  OptimizationNode,
  SessionRecord,
  TelemetrySnapshot,
} from "./types";

interface IpcResponse<T> {
  id: number;
  ok: boolean;
  error: string | null;
  data: T;
}

export const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function callEngine<T>(type: string, payload?: unknown): Promise<T> {
  if (!isTauri()) {
    throw new Error("PREVIEW_MODE");
  }
  const command = payload === undefined ? { type } : { type, payload };
  const resp = await invoke<IpcResponse<T>>("engine_cmd", { command });
  if (!resp.ok) {
    throw new Error(resp.error ?? "Engine command failed");
  }
  return resp.data;
}

export const api = {
  getStatus: () => callEngine<TelemetrySnapshot>("get_status"),
  startOptimization: (game_id: string | null, region: string | null) =>
    callEngine<TelemetrySnapshot>("start_optimization", { game_id, region }),
  stopOptimization: () => callEngine<TelemetrySnapshot>("stop_optimization"),
  getGames: () => callEngine<GameProfile[]>("get_games"),
  scanGames: () => callEngine<GameProfile[]>("scan_games"),
  addCustomGame: (name: string, executable: string, ports: string[]) =>
    callEngine<GameProfile[]>("add_custom_game", { name, executable, ports }),
  updateGameProfile: (
    game_id: string,
    preferred_region: string | null,
    multipath_strategy: MultipathStrategy,
    auto_optimize: boolean
  ) =>
    callEngine<GameProfile[]>("update_game_profile", {
      game_id,
      preferred_region,
      multipath_strategy,
      auto_optimize,
    }),
  getNodes: () => callEngine<OptimizationNode[]>("get_nodes"),
  probeNodes: () => callEngine<OptimizationNode[]>("probe_nodes"),
  addCustomNode: (
    name: string,
    region: string,
    host: string,
    port: number,
    public_key_b64: string
  ) =>
    callEngine<OptimizationNode[]>("add_custom_node", {
      name,
      region,
      host,
      port,
      public_key_b64,
    }),
  removeNode: (node_id: string) =>
    callEngine<OptimizationNode[]>("remove_node", { node_id }),
  getSettings: () => callEngine<EngineSettings>("get_settings"),
  updateSettings: (settings: EngineSettings) =>
    callEngine<EngineSettings>("update_settings", settings),
  runDiagnostics: (target: string) =>
    callEngine<DiagnosticsReport>("run_diagnostics", { target }),
  getSessionHistory: (limit = 50) =>
    callEngine<SessionRecord[]>("get_session_history", { limit }),
  getLogs: (limit = 150) => callEngine<string[]>("get_logs", { limit }),
  applyLocalTweaks: () =>
    callEngine<LocalOptimizationReport>("apply_local_tweaks"),
};

export function gameIconUrl(id: string): string {
  const known = new Set([
    "apex-legends",
    "call-of-duty",
    "cs2",
    "fortnite",
    "gta-v",
    "league-of-legends",
    "minecraft",
    "overwatch-2",
    "pubg",
    "rainbow-six-siege",
    "roblox",
    "rocket-league",
    "valorant",
    "warzone",
  ]);
  return known.has(id) ? `/games/${id}.png` : "/games/default.png";
}
