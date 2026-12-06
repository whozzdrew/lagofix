using System.Globalization;
using Avalonia.Data.Converters;
using Avalonia.Media.Imaging;
using Avalonia.Platform;

namespace Phantom.Desktop.Converters;

public sealed class GameIconConverter : IValueConverter
{
    public static readonly GameIconConverter Instance = new();
    private static readonly Dictionary<string, Bitmap> Cache = new(StringComparer.OrdinalIgnoreCase);

    public object? Convert(object? value, Type targetType, object? parameter, CultureInfo culture)
    {
        var id = value as string;
        if (string.IsNullOrWhiteSpace(id)) id = "default";

        if (Cache.TryGetValue(id, out var cached))
            return cached;

        var uri = new Uri($"avares://Phantom.Desktop/Assets/Games/{id}.png");
        if (!AssetLoader.Exists(uri))
            uri = new Uri("avares://Phantom.Desktop/Assets/Games/default.png");

        using var stream = AssetLoader.Open(uri);
        var bmp = new Bitmap(stream);
        Cache[id] = bmp;
        return bmp;
    }

    public object? ConvertBack(object? value, Type targetType, object? parameter, CultureInfo culture) =>
        throw new NotSupportedException();
}
