using Avalonia.Controls;
using Avalonia.Interactivity;
using Phantom.Core.ViewModels;

namespace Phantom.Desktop;

public partial class MainWindow : Window
{
    public MainWindow()
    {
        InitializeComponent();
        Opened += (_, _) =>
        {
            if (DataContext is MainViewModel vm)
                vm.StartPolling();
        };
    }

    private void OnNavClick(object? sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || btn.Tag is not string tag) return;

        ViewDashboard.IsVisible = tag == "Dashboard";
        ViewGames.IsVisible = tag == "Games";
        ViewMonitoring.IsVisible = tag == "Monitoring";
        ViewNodes.IsVisible = tag == "Nodes";
        ViewDiagnostics.IsVisible = tag == "Diagnostics";
        ViewHistory.IsVisible = tag == "History";
        ViewSettings.IsVisible = tag == "Settings";
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) =>
        WindowState = WindowState.Minimized;

    private void OnCloseClick(object? sender, RoutedEventArgs e) =>
        Close();
}
