# Phantom Network

A free, open-source, production-grade Windows network optimization and routing analysis application. No subscriptions, no ads, no artificial restrictions.

## Features

- **Real Encrypted Tunneling (`phantom-proto` + `phantom-node`)**: X25519 key exchange + ChaCha20-Poly1305 AEAD over UDP with replay protection, NAT keepalives, and MTU clamping.
- **Intelligent Route Optimization**: Composite stability scoring (packet loss, RFC 3550 jitter, p95 latency spread, and mean RTT) with hysteresis switching and automatic failover.
- **Multipath Routing**: Configurable `SingleBest`, `RedundantCritical` (small-packet redundancy under loss/jitter), and `AdaptiveSplit` with receiver-side sequence reordering & deduplication.
- **Game Detection & Dynamic Endpoint Discovery**: Supports Fortnite, Valorant, Counter-Strike 2, Roblox, Minecraft, Apex Legends, Rocket League, Overwatch 2, League of Legends, GTA V, Call of Duty, Rainbow Six Siege, PUBG, and Warzone via modular `data/games.json`.
- **Network Diagnostics & History**: Real UDP DNS benchmarking, socket burst loss/jitter testing, traceroute analysis, SQLite session history, and Markdown report export.
- **Community-Hostable Relay Nodes**: Deploy your own optimization node anywhere with `phantom-node`.

## Building & Testing

### Rust Engine & Relay Node
```bash
cargo test --workspace
cargo build --release --bin phantom-cli --bin phantom-node
```

### Desktop UI (.NET 8 / Avalonia)
```bash
dotnet test ui/Phantom.sln
dotnet build ui/Phantom.sln -c Release
```

### Windows Production Package
Run on Windows PowerShell:
```powershell
.\scripts\build-windows.ps1
```
