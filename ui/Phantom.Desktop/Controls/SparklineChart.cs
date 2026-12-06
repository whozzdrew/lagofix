using System.Collections.Specialized;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;

namespace Phantom.Desktop.Controls;

/// <summary>
/// Minimalist, hardware-accelerated real-time line + subtle area chart for network telemetry.
/// </summary>
public class SparklineChart : Control
{
    public static readonly StyledProperty<IEnumerable<double>?> ValuesProperty =
        AvaloniaProperty.Register<SparklineChart, IEnumerable<double>?>(nameof(Values));

    public static readonly StyledProperty<IBrush> StrokeBrushProperty =
        AvaloniaProperty.Register<SparklineChart, IBrush>(nameof(StrokeBrush), new SolidColorBrush(Color.Parse("#3B82F6")));

    public static readonly StyledProperty<double> MinFloorProperty =
        AvaloniaProperty.Register<SparklineChart, double>(nameof(MinFloor), 0.0);

    private INotifyCollectionChanged? _subscribed;

    public IEnumerable<double>? Values
    {
        get => GetValue(ValuesProperty);
        set => SetValue(ValuesProperty, value);
    }

    public IBrush StrokeBrush
    {
        get => GetValue(StrokeBrushProperty);
        set => SetValue(StrokeBrushProperty, value);
    }

    public double MinFloor
    {
        get => GetValue(MinFloorProperty);
        set => SetValue(MinFloorProperty, value);
    }

    protected override void OnPropertyChanged(AvaloniaPropertyChangedEventArgs change)
    {
        base.OnPropertyChanged(change);
        if (change.Property == ValuesProperty)
        {
            if (_subscribed != null)
                _subscribed.CollectionChanged -= OnCollectionChanged;

            if (change.NewValue is INotifyCollectionChanged ncc)
            {
                _subscribed = ncc;
                _subscribed.CollectionChanged += OnCollectionChanged;
            }
            InvalidateVisual();
        }
    }

    private void OnCollectionChanged(object? sender, NotifyCollectionChangedEventArgs e)
    {
        Avalonia.Threading.Dispatcher.UIThread.Post(InvalidateVisual);
    }

    public override void Render(DrawingContext context)
    {
        base.Render(context);

        var rect = Bounds;
        if (rect.Width < 4 || rect.Height < 4) return;

        // Subtle baseline grid lines
        var gridPen = new Pen(new SolidColorBrush(Color.Parse("#1C2129")), 1);
        context.DrawLine(gridPen, new Point(0, rect.Height * 0.5), new Point(rect.Width, rect.Height * 0.5));
        context.DrawLine(gridPen, new Point(0, rect.Height - 1), new Point(rect.Width, rect.Height - 1));

        var pts = Values?.ToList();
        if (pts == null || pts.Count < 2) return;

        var min = Math.Min(MinFloor, pts.Min());
        var max = Math.Max(pts.Max(), min + 1.0);
        var span = max - min;

        var geo = new StreamGeometry();
        var fillGeo = new StreamGeometry();

        double StepX(int i) => (i / (double)(pts.Count - 1)) * rect.Width;
        double MapY(double v) => rect.Height - 4 - (((v - min) / span) * (rect.Height - 8));

        using (var ctx = geo.Open())
        using (var fctx = fillGeo.Open())
        {
            var p0 = new Point(StepX(0), MapY(pts[0]));
            ctx.BeginFigure(p0, false);
            fctx.BeginFigure(new Point(0, rect.Height), true);
            fctx.LineTo(p0);

            for (int i = 1; i < pts.Count; i++)
            {
                var p = new Point(StepX(i), MapY(pts[i]));
                ctx.LineTo(p);
                fctx.LineTo(p);
            }
            fctx.LineTo(new Point(rect.Width, rect.Height));
            fctx.EndFigure(true);
            ctx.EndFigure(false);
        }

        if (StrokeBrush is ISolidColorBrush scb)
        {
            var fillColor = Color.FromArgb(32, scb.Color.R, scb.Color.G, scb.Color.B);
            context.DrawGeometry(new SolidColorBrush(fillColor), null, fillGeo);
        }

        context.DrawGeometry(null, new Pen(StrokeBrush, 1.75), geo);
    }
}
