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

        foreach (var child in TopNavBar.Children)
        {
            if (child is Button navBtn)
                navBtn.Classes.Set("Active", navBtn == btn);
        }

        ViewDashboard.IsVisible = tag == "Dashboard";
        ViewGames.IsVisible = tag == "Games";
        ViewMonitoring.IsVisible = tag == "Monitoring";
        ViewNodes.IsVisible = tag == "Nodes";
        ViewDiagnostics.IsVisible = tag == "Diagnostics";
        ViewHistory.IsVisible = tag == "History";
        ViewSettings.IsVisible = tag == "Settings";
    }

    private void OnCategoryClick(object? sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || btn.Tag is not string cat) return;

        foreach (var child in CategoryList.Children)
        {
            if (child is Button catBtn)
                catBtn.Classes.Set("Active", catBtn == btn);
        }

        if (DataContext is MainViewModel vm)
            vm.SetCategoryCommand.Execute(cat);
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) =>
        WindowState = WindowState.Minimized;

    private void OnCloseClick(object? sender, RoutedEventArgs e) =>
        Close();
}
