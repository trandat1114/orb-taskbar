namespace OrbTaskbar.Core;

// All values are physical pixels in virtual-desktop coordinates (may be negative).
public readonly record struct PointI(int X, int Y);
public readonly record struct SizeI(int Width, int Height);

public readonly record struct RectI(int X, int Y, int Width, int Height)
{
    public int Right => X + Width;
    public int Bottom => Y + Height;
    public PointI Center => new(X + Width / 2, Y + Height / 2);
    public bool Contains(PointI p) => p.X >= X && p.X < Right && p.Y >= Y && p.Y < Bottom;

    public long DistanceSquared(PointI p)
    {
        long dx = Math.Max(Math.Max(X - p.X, 0), p.X - (Right - 1));
        long dy = Math.Max(Math.Max(Y - p.Y, 0), p.Y - (Bottom - 1));
        return dx * dx + dy * dy;
    }

    public RectI ClampInto(RectI area) => this with
    {
        X = Math.Clamp(X, area.X, Math.Max(area.X, area.Right - Width)),
        Y = Math.Clamp(Y, area.Y, Math.Max(area.Y, area.Bottom - Height)),
    };
}

public sealed record MonitorArea(string Id, RectI Bounds, RectI WorkArea, bool IsPrimary, double Scale = 1.0)
{
    public static MonitorArea Nearest(IReadOnlyList<MonitorArea> monitors, PointI point) =>
        monitors.MinBy(m => m.WorkArea.DistanceSquared(point))!;
}

public static class OrbPlacement
{
    /// <summary>Keeps the orb inside the work area nearest to its center.</summary>
    public static RectI Clamp(RectI orb, IReadOnlyList<MonitorArea> monitors) =>
        monitors.Count == 0 ? orb : orb.ClampInto(MonitorArea.Nearest(monitors, orb.Center).WorkArea);

    public static RectI Snap(RectI orb, RectI area, bool edges, bool corners, int distance)
    {
        int? x = Math.Abs(orb.X - area.X) <= distance ? area.X
               : Math.Abs(area.Right - orb.Right) <= distance ? area.Right - orb.Width : null;
        int? y = Math.Abs(orb.Y - area.Y) <= distance ? area.Y
               : Math.Abs(area.Bottom - orb.Bottom) <= distance ? area.Bottom - orb.Height : null;

        if (edges) return orb with { X = x ?? orb.X, Y = y ?? orb.Y };
        if (corners && x is not null && y is not null) return orb with { X = x.Value, Y = y.Value };
        return orb;
    }
}

public enum PanelDirection { Right, Left, Below, Above }

public static class PanelPlacement
{
    public static (RectI Rect, PanelDirection Direction) Place(RectI orb, SizeI panel, RectI work, int gap)
    {
        int width = Math.Min(panel.Width, work.Width), height = Math.Min(panel.Height, work.Height);
        int right = work.Right - orb.Right - gap, left = orb.X - work.X - gap;
        int below = work.Bottom - orb.Bottom - gap, above = orb.Y - work.Y - gap;

        // Beside the orb: top-aligned, or bottom-aligned when it would fall off the screen.
        int sideY = orb.Y + height <= work.Bottom ? orb.Y : orb.Bottom - height;
        int stackX = orb.X + width <= work.Right ? orb.X : orb.Right - width;

        var (x, y, direction) =
            right >= width ? (orb.Right + gap, sideY, PanelDirection.Right) :
            left >= width ? (orb.X - gap - width, sideY, PanelDirection.Left) :
            below >= height ? (stackX, orb.Bottom + gap, PanelDirection.Below) :
            above >= height ? (stackX, orb.Y - gap - height, PanelDirection.Above) :
            right >= left ? (orb.Right + gap, sideY, PanelDirection.Right) :
                            (orb.X - gap - width, sideY, PanelDirection.Left);

        return (new RectI(x, y, width, height).ClampInto(work), direction);
    }
}

public sealed record RelativePosition(double X, double Y);

/// <summary>Remembers one orb position per monitor, relative to that monitor's work area.</summary>
public sealed class PositionBook
{
    public string? LastMonitor { get; set; }
    public Dictionary<string, RelativePosition> Monitors { get; set; } = [];

    public void Record(MonitorArea monitor, RectI orb)
    {
        static double Ratio(int offset, int span) => span <= 0 ? 0 : Math.Clamp((double)offset / span, 0, 1);
        var w = monitor.WorkArea;
        Monitors[monitor.Id] = new(Ratio(orb.X - w.X, w.Width - orb.Width), Ratio(orb.Y - w.Y, w.Height - orb.Height));
        LastMonitor = monitor.Id;
    }

    /// <summary>
    /// Last used monitor if connected; otherwise any connected monitor with a saved position;
    /// otherwise the middle of the primary monitor's right edge.
    /// </summary>
    public MonitorArea Choose(IReadOnlyList<MonitorArea> monitors) =>
        monitors.FirstOrDefault(m => m.Id == LastMonitor)
        ?? monitors.OrderByDescending(m => m.IsPrimary).FirstOrDefault(m => Monitors.ContainsKey(m.Id))
        ?? monitors.FirstOrDefault(m => m.IsPrimary)
        ?? monitors[0];

    public RectI Resolve(MonitorArea monitor, int diameter)
    {
        int size = (int)Math.Round(diameter * monitor.Scale);
        var position = Monitors.GetValueOrDefault(monitor.Id) ?? new(0.99, 0.5);
        var w = monitor.WorkArea;
        return new RectI(
            w.X + (int)Math.Round(Math.Clamp(position.X, 0, 1) * Math.Max(0, w.Width - size)),
            w.Y + (int)Math.Round(Math.Clamp(position.Y, 0, 1) * Math.Max(0, w.Height - size)),
            size, size);
    }
}
