using System.Windows.Threading;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

/// <summary>
/// Detects a protected fullscreen application from foreground/location events. A slow timer runs
/// only while something is protected, to catch exits that raise no event.
/// </summary>
internal sealed class GameGuard : IDisposable
{
    private readonly Func<OrbSettings> _settings;
    private readonly Func<string?> _orbMonitor;
    private readonly DispatcherTimer _debounce = new() { Interval = TimeSpan.FromMilliseconds(250) };
    private readonly DispatcherTimer _settle = new() { Interval = TimeSpan.FromSeconds(1.5) };
    private readonly DispatcherTimer _exitWatch = new() { Interval = TimeSpan.FromSeconds(2) };
    private WinEventHook? _location;
    private IntPtr _foreground, _game;
    private bool _hidden;

    public event Action<bool>? Changed;

    public GameGuard(Func<OrbSettings> settings, Func<string?> orbMonitor)
    {
        _settings = settings;
        _orbMonitor = orbMonitor;
        _debounce.Tick += (_, _) => { _debounce.Stop(); Evaluate(); };
        _settle.Tick += (_, _) => { _settle.Stop(); Evaluate(); };
        _exitWatch.Tick += (_, _) => Evaluate();
    }

    public void ForegroundChanged(IntPtr hwnd)
    {
        _foreground = hwnd;
        _location?.Dispose();
        Native.GetWindowThreadProcessId(hwnd, out var pid);
        // Scoped to the foreground process so cursor and caret noise from the rest is never delivered.
        _location = pid == 0 || pid == Environment.ProcessId ? null : new WinEventHook(
            Native.EVENT_OBJECT_LOCATIONCHANGE, Native.EVENT_OBJECT_LOCATIONCHANGE,
            (_, window, idObject) =>
            {
                if (window == _foreground && idObject == 0 && !_debounce.IsEnabled) _debounce.Start();
            }, pid);
        Evaluate();
        _settle.Stop();
        _settle.Start(); // some games switch to fullscreen shortly after taking focus
    }

    public void Evaluate()
    {
        var settings = _settings();
        var foreground = Native.GetForegroundWindow();
        var isProtected = settings.Gaming == GamingBehavior.HideCompletely && IsProtected(foreground, settings);
        if (isProtected) _game = foreground;

        var gameStill = !isProtected && _game != IntPtr.Zero && settings.Gaming == GamingBehavior.HideCompletely
            && Native.IsWindow(_game) && Native.IsWindowVisible(_game) && !Native.IsIconic(_game) && Covers(_game);
        if (!isProtected && !gameStill) _game = IntPtr.Zero;

        var gameMonitor = gameStill ? Displays.OfWindow(_game)?.Id : null;
        var hide = GamePolicy.ShouldHide(isProtected, gameStill,
            gameMonitor is not null && gameMonitor == _orbMonitor(),
            gameStill && Displays.OfWindow(foreground)?.Id == gameMonitor);

        if (hide) _exitWatch.Start();
        else if (_game == IntPtr.Zero) _exitWatch.Stop();
        if (hide == _hidden) return;
        _hidden = hide;
        Changed?.Invoke(hide);
    }

    private static bool Covers(IntPtr hwnd)
    {
        if (Displays.OfWindow(hwnd) is not { } monitor || !Native.GetWindowRect(hwnd, out var rect)) return false;
        var r = rect.ToRectI();
        var m = monitor.Bounds;
        return r.X <= m.X && r.Y <= m.Y && r.Right >= m.Right && r.Bottom >= m.Bottom;
    }

    private static bool IsProtected(IntPtr hwnd, OrbSettings settings)
    {
        if (hwnd == IntPtr.Zero) return false;
        Native.GetWindowThreadProcessId(hwnd, out var pid);
        if (pid == Environment.ProcessId) return false;
        var process = System.IO.Path.GetFileNameWithoutExtension(Native.ProcessPath(pid) ?? "");
        var exclusive = Native.SHQueryUserNotificationState(out var state) == 0 && state == 3 /* D3D fullscreen */;
        var framed = Native.IsZoomed(hwnd)
            && ((long)Native.GetWindowLongPtr(hwnd, Native.GWL_STYLE) & Native.WS_CAPTION) == Native.WS_CAPTION;
        return GamePolicy.IsProtected(
            new(Covers(hwnd), framed, AppWindows.IsShellWindow(hwnd), process, exclusive), settings);
    }

    public void Dispose()
    {
        _debounce.Stop();
        _settle.Stop();
        _exitWatch.Stop();
        _location?.Dispose();
    }
}
