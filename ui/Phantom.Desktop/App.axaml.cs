using System.Diagnostics;
using System.Net.Sockets;
using Avalonia;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Markup.Xaml;
using Phantom.Core.ViewModels;

namespace Phantom.Desktop;

public partial class App : Application
{
    private Process? _engineProcess;

    public override void Initialize()
    {
        AvaloniaXamlLoader.Load(this);
    }

    public override void OnFrameworkInitializationCompleted()
    {
        if (ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop)
        {
            TryStartBundledEngine();

            var vm = new MainViewModel(dispatchToUi: action => Avalonia.Threading.Dispatcher.UIThread.Post(action));
            desktop.MainWindow = new MainWindow
            {
                DataContext = vm
            };
            desktop.Exit += (_, _) =>
            {
                vm.Dispose();
                try
                {
                    if (_engineProcess is { HasExited: false })
                        _engineProcess.Kill(entireProcessTree: true);
                }
                catch
                {
                    // Ignore cleanup errors on exit
                }
            };
        }

        base.OnFrameworkInitializationCompleted();
    }

    private void TryStartBundledEngine()
    {
        try
        {
            using var probe = new TcpClient();
            if (probe.ConnectAsync("127.0.0.1", 41821).Wait(150))
                return; // Engine daemon already running
        }
        catch
        {
            // Not running yet
        }

        try
        {
            var baseDir = AppContext.BaseDirectory;
            var exeName = OperatingSystem.IsWindows() ? "phantom-cli.exe" : "phantom-cli";
            var enginePath = Path.Combine(baseDir, exeName);
            if (!File.Exists(enginePath))
                return;

            var gamesJson = Path.Combine(baseDir, "data", "games.json");
            var args = File.Exists(gamesJson)
                ? $"--games-json \"{gamesJson}\" daemon"
                : "daemon";

            _engineProcess = Process.Start(new ProcessStartInfo
            {
                FileName = enginePath,
                Arguments = args,
                WorkingDirectory = baseDir,
                UseShellExecute = false,
                CreateNoWindow = true
            });
        }
        catch
        {
            // UI still launches cleanly if engine is external or unavailable
        }
    }
}
