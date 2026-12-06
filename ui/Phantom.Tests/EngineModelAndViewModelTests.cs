using System.Text.Json;
using Phantom.Core.Models;
using Phantom.Core.ViewModels;
using Xunit;

namespace Phantom.Tests;

public class EngineModelAndViewModelTests
{
    [Fact]
    public void DeserializesRustTelemetrySnapshot()
    {
        const string json = """
        {
          "timestamp": "2026-12-05T18:00:00Z",
          "mode": "tunneled_optimization",
          "status_message": "Encrypted tunnel active",
          "public_ip": "203.0.113.5",
          "active_game_id": "valorant",
          "active_game_name": "Valorant",
          "selected_region": "us-west",
          "active_node_id": "node-1",
          "active_node_name": "US-West-01",
          "latency_ms": 24.5,
          "baseline_latency_ms": 38.0,
          "jitter_ms": 1.2,
          "packet_loss_pct": 0.0,
          "stability_score": 96.4,
          "download_kbps": 420.5,
          "upload_kbps": 180.0,
          "route_switches": 1,
          "packets_tunneled": 1200,
          "packets_deduplicated": 4,
          "discovered_endpoints": ["192.0.2.10:7000"],
          "routes": []
        }
        """;

        var snap = JsonSerializer.Deserialize<TelemetrySnapshot>(json);
        Assert.NotNull(snap);
        Assert.Equal(OptimizationMode.TunneledOptimization, snap!.Mode);
        Assert.Equal("Valorant", snap.ActiveGameName);
        Assert.Equal(24.5, snap.LatencyMs);
        Assert.Equal(96.4, snap.StabilityScore);
    }

    [Fact]
    public void ViewModelApplyTelemetryUpdatesSeriesAndCapsAt60()
    {
        using var vm = new MainViewModel();
        for (int i = 0; i < 75; i++)
        {
            vm.ApplyTelemetry(new TelemetrySnapshot
            {
                Mode = OptimizationMode.LocalDiagnostics,
                StatusMessage = "Monitoring",
                LatencyMs = 20 + i,
                JitterMs = 1.5,
                PacketLossPct = 0.0,
                StabilityScore = 92.0
            });
        }

        Assert.Equal(60, vm.LatencySeries.Count);
        Assert.Equal(94.0, vm.LatencySeries[^1]);
        Assert.True(vm.IsOptimizing);
        Assert.Equal("Stop Optimization", vm.OptimizeButtonText);
    }
}
