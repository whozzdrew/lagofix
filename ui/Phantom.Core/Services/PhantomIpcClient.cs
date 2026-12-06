using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using Phantom.Core.Models;

namespace Phantom.Core.Services;

public sealed class PhantomIpcClient : IDisposable
{
    private readonly string _host;
    private readonly int _port;
    private readonly SemaphoreSlim _lock = new(1, 1);
    private TcpClient? _client;
    private StreamReader? _reader;
    private StreamWriter? _writer;
    private ulong _nextId = 1;

    public PhantomIpcClient(string host = "127.0.0.1", int port = 41821)
    {
        _host = host;
        _port = port;
    }

    public bool IsConnected => _client?.Connected == true;

    private async Task EnsureConnectedAsync(CancellationToken ct)
    {
        if (_client?.Connected == true && _reader != null && _writer != null)
            return;

        _client?.Dispose();
        _client = new TcpClient();
        using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeoutCts.CancelAfter(TimeSpan.FromSeconds(2));
        await _client.ConnectAsync(_host, _port, timeoutCts.Token);
        var stream = _client.GetStream();
        _reader = new StreamReader(stream, Encoding.UTF8, leaveOpen: true);
        _writer = new StreamWriter(stream, new UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
    }

    public async Task<T?> SendCommandAsync<T>(string commandType, object? payload = null, CancellationToken ct = default)
    {
        await _lock.WaitAsync(ct);
        try
        {
            await EnsureConnectedAsync(ct);
            var id = _nextId++;
            var reqObj = payload is null
                ? new Dictionary<string, object?> { ["id"] = id, ["command"] = new { type = commandType } }
                : new Dictionary<string, object?> { ["id"] = id, ["command"] = new { type = commandType, payload } };

            var json = JsonSerializer.Serialize(reqObj);
            await _writer!.WriteLineAsync(json.AsMemory(), ct);

            var line = await _reader!.ReadLineAsync(ct);
            if (string.IsNullOrWhiteSpace(line))
                throw new IOException("Empty IPC response from Phantom Engine");

            var resp = JsonSerializer.Deserialize<IpcResponse>(line)
                ?? throw new InvalidDataException("Invalid IPC response JSON");

            if (!resp.Ok)
                throw new InvalidOperationException(resp.Error ?? "Engine returned error");

            if (resp.Data is null)
                return default;

            return resp.Data.Value.Deserialize<T>();
        }
        catch
        {
            _client?.Dispose();
            _client = null;
            _reader = null;
            _writer = null;
            throw;
        }
        finally
        {
            _lock.Release();
        }
    }

    public Task<TelemetrySnapshot?> GetStatusAsync(CancellationToken ct = default) =>
        SendCommandAsync<TelemetrySnapshot>("get_status", null, ct);

    public Task<TelemetrySnapshot?> StartOptimizationAsync(string? gameId, string? region, CancellationToken ct = default) =>
        SendCommandAsync<TelemetrySnapshot>("start_optimization", new { game_id = gameId, region }, ct);

    public Task<TelemetrySnapshot?> StopOptimizationAsync(CancellationToken ct = default) =>
        SendCommandAsync<TelemetrySnapshot>("stop_optimization", null, ct);

    public Task<List<GameProfile>?> GetGamesAsync(CancellationToken ct = default) =>
        SendCommandAsync<List<GameProfile>>("get_games", null, ct);

    public Task<List<GameProfile>?> ScanGamesAsync(CancellationToken ct = default) =>
        SendCommandAsync<List<GameProfile>>("scan_games", null, ct);

    public Task<List<GameProfile>?> AddCustomGameAsync(string name, string executable, List<string> ports, CancellationToken ct = default) =>
        SendCommandAsync<List<GameProfile>>("add_custom_game", new { name, executable, ports }, ct);

    public Task<List<GameProfile>?> UpdateGameProfileAsync(string gameId, string? preferredRegion, MultipathStrategy strategy, bool autoOptimize, CancellationToken ct = default) =>
        SendCommandAsync<List<GameProfile>>("update_game_profile", new
        {
            game_id = gameId,
            preferred_region = preferredRegion,
            multipath_strategy = strategy,
            auto_optimize = autoOptimize
        }, ct);

    public Task<List<OptimizationNode>?> GetNodesAsync(CancellationToken ct = default) =>
        SendCommandAsync<List<OptimizationNode>>("get_nodes", null, ct);

    public Task<List<OptimizationNode>?> ProbeNodesAsync(CancellationToken ct = default) =>
        SendCommandAsync<List<OptimizationNode>>("probe_nodes", null, ct);

    public Task<List<OptimizationNode>?> AddCustomNodeAsync(string name, string region, string host, ushort port, string publicKeyB64, CancellationToken ct = default) =>
        SendCommandAsync<List<OptimizationNode>>("add_custom_node", new
        {
            name,
            region,
            host,
            port,
            public_key_b64 = publicKeyB64
        }, ct);

    public Task<List<OptimizationNode>?> RemoveNodeAsync(string nodeId, CancellationToken ct = default) =>
        SendCommandAsync<List<OptimizationNode>>("remove_node", new { node_id = nodeId }, ct);

    public Task<EngineSettings?> GetSettingsAsync(CancellationToken ct = default) =>
        SendCommandAsync<EngineSettings>("get_settings", null, ct);

    public Task<EngineSettings?> UpdateSettingsAsync(EngineSettings settings, CancellationToken ct = default) =>
        SendCommandAsync<EngineSettings>("update_settings", settings, ct);

    public Task<List<NetworkAdapterInfo>?> GetAdaptersAsync(CancellationToken ct = default) =>
        SendCommandAsync<List<NetworkAdapterInfo>>("get_adapters", null, ct);

    public Task<DiagnosticsReport?> RunDiagnosticsAsync(string target, CancellationToken ct = default) =>
        SendCommandAsync<DiagnosticsReport>("run_diagnostics", new { target }, ct);

    public Task<List<SessionRecord>?> GetSessionHistoryAsync(int limit = 50, CancellationToken ct = default) =>
        SendCommandAsync<List<SessionRecord>>("get_session_history", new { limit }, ct);

    public Task<JsonElement> ExportReportAsync(string outputPath, CancellationToken ct = default) =>
        SendCommandAsync<JsonElement>("export_report", new { output_path = outputPath }, ct);

    public Task<List<string>?> GetLogsAsync(int limit = 100, CancellationToken ct = default) =>
        SendCommandAsync<List<string>>("get_logs", new { limit }, ct);

    public Task<LocalOptimizationReport?> ApplyLocalTweaksAsync(CancellationToken ct = default) =>
        SendCommandAsync<LocalOptimizationReport>("apply_local_tweaks", null, ct);

    public void Dispose()
    {
        _client?.Dispose();
        _lock.Dispose();
    }
}
