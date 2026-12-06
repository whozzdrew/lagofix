using Avalonia.Controls;
using Avalonia.Input;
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

    private void OnTitleBarPointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (e.GetCurrentPoint(this).Properties.IsLeftButtonPressed)
            BeginMoveDrag(e);
    }

    private void OnNavClick(object? sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || btn.Tag is not string tag) return;

        foreach (var child in SideNavPanel.Children)
        {
            if (child is Button navBtn)
                navBtn.Classes.Set("Active", (navBtn.Tag as string) == tag);
        }

        PageHeaderTitle.Text = tag switch
        {
            "Overview" => "Overview",
            "Games" => "Games Library",
            "Telemetry" => "Live Telemetry",
            "Nodes" => "Relay Nodes",
            "Diagnostics" => "Network Diagnostics",
            "Sessions" => "Session History",
            "Settings" => "Settings",
            _ => "Phantom Network"
        };

        ViewOverview.IsVisible = tag == "Overview";
        ViewGames.IsVisible = tag == "Games";
        ViewTelemetry.IsVisible = tag == "Telemetry";
        ViewNodes.IsVisible = tag == "Nodes";
        ViewDiagnostics.IsVisible = tag == "Diagnostics";
        ViewSessions.IsVisible = tag == "Sessions";
        ViewSettings.IsVisible = tag == "Settings";
    }

    private void OnGameFilterClick(object? sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || btn.Tag is not string mode) return;

        foreach (var child in GameFilterPills.Children)
        {
            if (child is Button pill)
                pill.Classes.Set("Active", pill == btn);
        }

        if (DataContext is MainViewModel vm)
            vm.SetGameFilterModeCommand.Execute(mode);
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) =>
        WindowState = WindowState.Minimized;

    private void OnCloseClick(object? sender, RoutedEventArgs e) =>
        Close();
}
