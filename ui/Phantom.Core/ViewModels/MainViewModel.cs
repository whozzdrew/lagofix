using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Phantom.Core.Models;
using Phantom.Core.Services;

namespace Phantom.Core.ViewModels;

public partial class MainViewModel : ObservableObject, IDisposable
{
    private readonly PhantomIpcClient _ipc;
    private readonly Action<Action> _dispatch;
    private readonly CancellationTokenSource _cts = new();
    private const int HistoryCapacity = 60;

    [ObservableProperty] private bool _engineConnected;
    [ObservableProperty] private string _connectionBadge = "Connecting...";
    [ObservableProperty] private OptimizationMode _mode = OptimizationMode.Idle;
    [ObservableProperty] private string _statusMessage = "Connecting to Phantom Network engine...";
    [ObservableProperty] private string _publicIp = "—";
    [ObservableProperty] private string _currentGameName = "None";
    [ObservableProperty] private string _selectedRegion = "auto";
    [ObservableProperty] private string _activeNodeName = "Direct ISP";
    [ObservableProperty] private double _latencyMs;
    [ObservableProperty] private double _jitterMs;
    [ObservableProperty] private double _packetLossPct;
    [ObservableProperty] private double _stabilityScore;
    [ObservableProperty] private double _downloadKbps;
    [ObservableProperty] private double _uploadKbps;
    [ObservableProperty] private ulong _routeSwitches;
    [ObservableProperty] private ulong _packetsTunneled;
    [ObservableProperty] private bool _isOptimizing;
    [ObservableProperty] private string _optimizeButtonText = "Start Optimization";
    [ObservableProperty] private bool _hasRelayNodes;
    [ObservableProperty] private bool _noRelayNodesWarning = true;
    [ObservableProperty] private string _localTweaksStatus = "Not applied yet — click 'Apply Windows Boost' to disable Nagle & Network Throttling.";
    [ObservableProperty] private bool _localTweaksApplied;

    // Game library & add custom game fields
    [ObservableProperty] private string _gameSearchQuery = "";
    [ObservableProperty] private string _gameFilterMode = "All"; // All | Installed | Running
    [ObservableProperty] private bool _isAddGamePanelOpen;
    [ObservableProperty] private GameProfile? _selectedGame;
    [ObservableProperty] private string _newGameName = "";
    [ObservableProperty] private string _newGameExe = "";
    [ObservableProperty] private string _newGamePorts = "";
    [ObservableProperty] private string _profileSaveStatus = "";

    // Node addition fields
    [ObservableProperty] private string _newNodeName = "";
    [ObservableProperty] private string _newNodeRegion = "us-east";
    [ObservableProperty] private string _newNodeHost = "";
    [ObservableProperty] private string _newNodePort = "41820";
    [ObservableProperty] private string _newNodePubKey = "";

    // Diagnostics fields
    [ObservableProperty] private string _diagTarget = "1.1.1.1";
    [ObservableProperty] private bool _isRunningDiagnostics;
    [ObservableProperty] private DiagnosticsReport? _diagnosticsReport;
    [ObservableProperty] private string _diagnosticsSummary = "Run diagnostics to measure DNS latency, packet loss burst, and ISP traceroute hops.";

    // Settings
    [ObservableProperty] private EngineSettings _settings = new();
    [ObservableProperty] private string _settingsStatus = "";

    public ObservableCollection<GameProfile> Games { get; } = new();
    public ObservableCollection<GameProfile> FilteredGames { get; } = new();
    public ObservableCollection<OptimizationNode> Nodes { get; } = new();
    public ObservableCollection<RouteMetrics> Routes { get; } = new();
    public ObservableCollection<SessionRecord> Sessions { get; } = new();
    public ObservableCollection<NetworkAdapterInfo> Adapters { get; } = new();
    public ObservableCollection<string> Logs { get; } = new();

    // Real-time chart series
    public ObservableCollection<double> LatencySeries { get; } = new();
    public ObservableCollection<double> JitterSeries { get; } = new();
    public ObservableCollection<double> LossSeries { get; } = new();
    public ObservableCollection<double> DownloadSeries { get; } = new();
    public ObservableCollection<double> UploadSeries { get; } = new();
    public ObservableCollection<double> StabilitySeries { get; } = new();

    public MainViewModel(PhantomIpcClient? ipc = null, Action<Action>? dispatchToUi = null)
    {
        _ipc = ipc ?? new PhantomIpcClient();
        _dispatch = dispatchToUi ?? (action => action());
    }

    public void StartPolling()
    {
        _ = Task.Run(async () =>
        {
            await RefreshInitialDataAsync();
            using var timer = new PeriodicTimer(TimeSpan.FromSeconds(2));
            while (await timer.WaitForNextTickAsync(_cts.Token))
            {
                await PollTelemetryAsync();
            }
        }, _cts.Token);
    }

    public async Task RefreshInitialDataAsync()
    {
        try
        {
            var games = await _ipc.GetGamesAsync(_cts.Token);
            var nodes = await _ipc.GetNodesAsync(_cts.Token);
            var settings = await _ipc.GetSettingsAsync(_cts.Token);
            var adapters = await _ipc.GetAdaptersAsync(_cts.Token);
            var history = await _ipc.GetSessionHistoryAsync(50, _cts.Token);
            var logs = await _ipc.GetLogsAsync(100, _cts.Token);

            _dispatch(() =>
            {
                if (games != null) ReplaceGamesCore(games);
                if (nodes != null)
                {
                    ReplaceCollectionCore(Nodes, nodes);
                    HasRelayNodes = Nodes.Count > 0;
                    NoRelayNodesWarning = Nodes.Count == 0;
                }
                if (settings != null) Settings = settings;
                if (adapters != null) ReplaceCollectionCore(Adapters, adapters);
                if (history != null) ReplaceCollectionCore(Sessions, history);
                if (logs != null) ReplaceCollectionCore(Logs, logs);
            });

            await PollTelemetryAsync();
        }
        catch (Exception ex)
        {
            _dispatch(() =>
            {
                EngineConnected = false;
                ConnectionBadge = "Engine Offline";
                StatusMessage = $"Waiting for Phantom Engine ({ex.Message})";
            });
        }
    }

    public async Task PollTelemetryAsync()
    {
        try
        {
            var snap = await _ipc.GetStatusAsync(_cts.Token);
            if (snap == null) return;

            _dispatch(() =>
            {
                ApplyTelemetryCore(snap);
                EngineConnected = true;
            });
        }
        catch
        {
            _dispatch(() =>
            {
                EngineConnected = false;
                ConnectionBadge = "Engine Offline";
            });
        }
    }

    public void ApplyTelemetry(TelemetrySnapshot snap) => _dispatch(() => ApplyTelemetryCore(snap));

    private void ApplyTelemetryCore(TelemetrySnapshot snap)
    {
        Mode = snap.Mode;
        StatusMessage = snap.StatusMessage;
        PublicIp = string.IsNullOrWhiteSpace(snap.PublicIp) ? "Detecting..." : snap.PublicIp!;
        CurrentGameName = snap.ActiveGameName ?? "None selected";
        SelectedRegion = snap.SelectedRegion;
        ActiveNodeName = snap.ActiveNodeName ?? (snap.Mode == OptimizationMode.LocalDiagnostics ? "Direct ISP (No Relay)" : "Direct ISP");
        LatencyMs = snap.LatencyMs;
        JitterMs = snap.JitterMs;
        PacketLossPct = snap.PacketLossPct;
        StabilityScore = snap.StabilityScore;
        DownloadKbps = snap.DownloadKbps;
        UploadKbps = snap.UploadKbps;
        RouteSwitches = snap.RouteSwitches;
        PacketsTunneled = snap.PacketsTunneled;

        IsOptimizing = snap.Mode != OptimizationMode.Idle;
        OptimizeButtonText = IsOptimizing ? "Stop Optimization" : "Start Optimization";
        ConnectionBadge = snap.Mode switch
        {
            OptimizationMode.TunneledOptimization => "Relay Tunnel Active",
            OptimizationMode.LocalDiagnostics => "Local Diagnostics Mode",
            _ => "Standby"
        };

        AppendSample(LatencySeries, snap.LatencyMs);
        AppendSample(JitterSeries, snap.JitterMs);
        AppendSample(LossSeries, snap.PacketLossPct);
        AppendSample(DownloadSeries, snap.DownloadKbps);
        AppendSample(UploadSeries, snap.UploadKbps);
        AppendSample(StabilitySeries, snap.StabilityScore);

        ReplaceCollectionCore(Routes, snap.Routes);
    }

    private static void AppendSample(ObservableCollection<double> series, double val)
    {
        series.Add(val);
        while (series.Count > HistoryCapacity)
            series.RemoveAt(0);
    }

    private void ReplaceGamesCore(List<GameProfile> items)
    {
        var deduped = items
            .GroupBy(g => g.Id, StringComparer.OrdinalIgnoreCase)
            .Select(g => g.First())
            .OrderBy(g => g.Name, StringComparer.OrdinalIgnoreCase)
            .ToList();

        var selectedId = SelectedGame?.Id;
        ReplaceCollectionCore(Games, deduped);
        ApplyGameFilterCore();

        if (selectedId != null)
            SelectedGame = Games.FirstOrDefault(g => g.Id == selectedId);
        else if (SelectedGame == null && FilteredGames.Count > 0)
            SelectedGame = FilteredGames[0];
    }

    partial void OnGameSearchQueryChanged(string value) => _dispatch(ApplyGameFilterCore);
    partial void OnGameFilterModeChanged(string value) => _dispatch(ApplyGameFilterCore);

    private void ApplyGameFilterCore()
    {
        var q = GameSearchQuery?.Trim() ?? "";
        var list = Games.Where(g =>
        {
            if (GameFilterMode == "Installed" && !g.IsInstalled) return false;
            if (GameFilterMode == "Running" && !g.IsRunning) return false;
            if (!string.IsNullOrEmpty(q) && !g.Name.Contains(q, StringComparison.OrdinalIgnoreCase)) return false;
            return true;
        }).ToList();

        ReplaceCollectionCore(FilteredGames, list);
    }

    private static void ReplaceCollectionCore<T>(ObservableCollection<T> target, IEnumerable<T> items)
    {
        target.Clear();
        foreach (var item in items)
            target.Add(item);
    }

    [RelayCommand]
    private void SetGameFilterMode(string mode) => GameFilterMode = mode;

    [RelayCommand]
    private void SelectGame(GameProfile? game)
    {
        SelectedGame = game;
        ProfileSaveStatus = "";
    }

    [RelayCommand]
    private void ToggleAddGamePanel() => IsAddGamePanelOpen = !IsAddGamePanelOpen;

    [RelayCommand]
    private async Task ApplyLocalTweaksAsync()
    {
        try
        {
            var report = await _ipc.ApplyLocalTweaksAsync(_cts.Token);
            if (report != null)
            {
                _dispatch(() =>
                {
                    LocalTweaksApplied = report.Applied;
                    LocalTweaksStatus = report.Detail;
                });
            }
        }
        catch (Exception ex)
        {
            _dispatch(() => LocalTweaksStatus = $"Failed: {ex.Message}");
        }
    }

    [RelayCommand]
    private async Task OptimizeGameAsync(GameProfile? game)
    {
        if (game != null) SelectedGame = game;
        try
        {
            var snap = await _ipc.StartOptimizationAsync(
                SelectedGame?.Id,
                SelectedGame?.PreferredRegion ?? (SelectedRegion == "auto" ? null : SelectedRegion),
                _cts.Token);
            if (snap != null) _dispatch(() => ApplyTelemetryCore(snap));
        }
        catch (Exception ex)
        {
            _dispatch(() => StatusMessage = $"Optimization error: {ex.Message}");
        }
    }

    [RelayCommand]
    private async Task ToggleOptimizationAsync()
    {
        try
        {
            TelemetrySnapshot? snap = IsOptimizing
                ? await _ipc.StopOptimizationAsync(_cts.Token)
                : await _ipc.StartOptimizationAsync(SelectedGame?.Id, SelectedRegion == "auto" ? null : SelectedRegion, _cts.Token);

            var history = await _ipc.GetSessionHistoryAsync(50, _cts.Token);
            _dispatch(() =>
            {
                if (snap != null) ApplyTelemetryCore(snap);
                if (history != null) ReplaceCollectionCore(Sessions, history);
            });
        }
        catch (Exception ex)
        {
            _dispatch(() => StatusMessage = $"Operation failed: {ex.Message}");
        }
    }

    [RelayCommand]
    private async Task ScanGamesAsync()
    {
        try
        {
            var games = await _ipc.ScanGamesAsync(_cts.Token);
            if (games != null) _dispatch(() => ReplaceGamesCore(games));
        }
        catch (Exception ex)
        {
            _dispatch(() => StatusMessage = $"Game scan failed: {ex.Message}");
        }
    }

    [RelayCommand]
    private async Task AddCustomGameAsync()
    {
        if (string.IsNullOrWhiteSpace(NewGameName) || string.IsNullOrWhiteSpace(NewGameExe))
            return;

        var ports = NewGamePorts
            .Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .ToList();

        var games = await _ipc.AddCustomGameAsync(NewGameName.Trim(), NewGameExe.Trim(), ports, _cts.Token);
        _dispatch(() =>
        {
            if (games != null) ReplaceGamesCore(games);
            NewGameName = "";
            NewGameExe = "";
            NewGamePorts = "";
            IsAddGamePanelOpen = false;
        });
    }

    [RelayCommand]
    private async Task SaveSelectedGameProfileAsync()
    {
        if (SelectedGame == null) return;
        var games = await _ipc.UpdateGameProfileAsync(
            SelectedGame.Id,
            SelectedGame.PreferredRegion,
            SelectedGame.MultipathStrategy,
            SelectedGame.AutoOptimize,
            _cts.Token);
        _dispatch(() =>
        {
            if (games != null) ReplaceGamesCore(games);
            ProfileSaveStatus = "Saved profile.";
        });
    }

    [RelayCommand]
    private async Task ProbeNodesAsync()
    {
        var nodes = await _ipc.ProbeNodesAsync(_cts.Token);
        if (nodes != null)
        {
            _dispatch(() =>
            {
                ReplaceCollectionCore(Nodes, nodes);
                HasRelayNodes = Nodes.Count > 0;
                NoRelayNodesWarning = Nodes.Count == 0;
            });
        }
    }

    [RelayCommand]
    private async Task AddCustomNodeAsync()
    {
        if (string.IsNullOrWhiteSpace(NewNodeName) || string.IsNullOrWhiteSpace(NewNodeHost))
            return;
        if (!ushort.TryParse(NewNodePort, out var port)) port = 41820;

        var nodes = await _ipc.AddCustomNodeAsync(
            NewNodeName.Trim(),
            NewNodeRegion.Trim(),
            NewNodeHost.Trim(),
            port,
            NewNodePubKey.Trim(),
            _cts.Token);

        _dispatch(() =>
        {
            if (nodes != null)
            {
                ReplaceCollectionCore(Nodes, nodes);
                HasRelayNodes = Nodes.Count > 0;
                NoRelayNodesWarning = Nodes.Count == 0;
            }
            NewNodeName = "";
            NewNodeHost = "";
            NewNodePubKey = "";
        });
    }

    [RelayCommand]
    private async Task RemoveNodeAsync(string nodeId)
    {
        var nodes = await _ipc.RemoveNodeAsync(nodeId, _cts.Token);
        if (nodes != null)
        {
            _dispatch(() =>
            {
                ReplaceCollectionCore(Nodes, nodes);
                HasRelayNodes = Nodes.Count > 0;
                NoRelayNodesWarning = Nodes.Count == 0;
            });
        }
    }

    [RelayCommand]
    private async Task RunDiagnosticsAsync()
    {
        if (IsRunningDiagnostics) return;
        _dispatch(() =>
        {
            IsRunningDiagnostics = true;
            DiagnosticsSummary = $"Running DNS benchmark, burst loss test, and traceroute to {DiagTarget}...";
        });
        try
        {
            var report = await _ipc.RunDiagnosticsAsync(DiagTarget.Trim(), _cts.Token);
            _dispatch(() =>
            {
                if (report != null)
                {
                    DiagnosticsReport = report;
                    DiagnosticsSummary = report.Summary;
                }
            });
        }
        catch (Exception ex)
        {
            _dispatch(() => DiagnosticsSummary = $"Diagnostics failed: {ex.Message}");
        }
        finally
        {
            _dispatch(() => IsRunningDiagnostics = false);
        }
    }

    [RelayCommand]
    private async Task SaveSettingsAsync()
    {
        try
        {
            var updated = await _ipc.UpdateSettingsAsync(Settings, _cts.Token);
            _dispatch(() =>
            {
                if (updated != null) Settings = updated;
                SettingsStatus = "Settings saved.";
            });
        }
        catch (Exception ex)
        {
            _dispatch(() => SettingsStatus = $"Failed to save: {ex.Message}");
        }
    }

    [RelayCommand]
    private async Task RefreshLogsAsync()
    {
        var logs = await _ipc.GetLogsAsync(150, _cts.Token);
        if (logs != null) _dispatch(() => ReplaceCollectionCore(Logs, logs));
    }

    [RelayCommand]
    private async Task ExportReportAsync()
    {
        var path = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
            $"phantom-report-{DateTime.Now:yyyyMMdd-HHmmss}.md");
        await _ipc.ExportReportAsync(path, _cts.Token);
        _dispatch(() => DiagnosticsSummary = $"Exported diagnostic report to {path}");
    }

    public void Dispose()
    {
        _cts.Cancel();
        _cts.Dispose();
        _ipc.Dispose();
    }
}
