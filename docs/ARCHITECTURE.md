# Phantom Network — Architecture & Protocol

## Overview

Phantom Network is a free, open-source Windows network optimization and routing diagnostics suite. It separates the **real-time networking engine** (Rust) from the **native desktop interface** (C# / .NET 8 / Avalonia) over a typed local JSON-RPC IPC channel (`127.0.0.1:41821`).

## Modules

| Component | Crate / Project | Responsibility |
|---|---|---|
| Wire Protocol & Crypto | `phantom-proto` | X25519 key exchange, ChaCha20-Poly1305 AEAD, 64-bit replay window, binary tunnel framing, IPC schema |
| Core Engine | `phantom-engine` | `RouteOptimizer`, `MultipathScheduler`, `ReorderBuffer`, `TunnelSession`, `GameDatabase`, `GameDetector`, `NodeManager`, `DiagnosticsEngine`, `BandwidthMonitor`, `Storage` (SQLite) |
| Optimization Relay | `phantom-node` | Standalone UDP relay server supporting `ProbeReq`/`ProbeResp`, encrypted sessions, multipath deduplication, and outbound game-server forwarding |
| Engine CLI / Daemon | `phantom-cli` | Headless service host and CLI diagnostic runner |
| Desktop UI | `Phantom.Core` + `Phantom.Desktop` | Native dark-mode desktop client with real-time Skia sparkline charts, game library, node manager, diagnostics, and session history |

## Honest Diagnostics vs. Tunneled Optimization

Local software cannot bypass ISP routing without external relay infrastructure. Phantom Network explicitly distinguishes:

- **Local Diagnostics Mode (`local_diagnostics`)**: Active when no external `phantom-node` relays are configured or reachable. Measures real direct RTT, jitter, packet loss, DNS latency, traceroute hops, and active game endpoints.
- **Tunneled Optimization Mode (`tunneled_optimization`)**: Active when one or more `phantom-node` relays are connected via an X25519 + ChaCha20-Poly1305 encrypted UDP tunnel. Supports `SingleBest`, `RedundantCritical` (duplicating small <=256B frames during loss/jitter), and `AdaptiveSplit` multipath strategies.

## Windows Packet Interception

On Windows 10/11, `phantom-engine/src/platform/windows_divert.rs` integrates with WinDivert (`WinDivert.dll` + `WinDivert64.sys`) to filter outbound UDP traffic matching dynamically discovered game server endpoints (`GetExtendedTcpTable` / socket inspection) and redirect it into the active tunnel, with optional DNS leak prevention (`udp.DstPort == 53`).
