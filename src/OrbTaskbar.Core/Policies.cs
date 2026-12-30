namespace OrbTaskbar.Core;

public enum WindowAction { Restore, Activate, Minimize, Cycle, None }

public static class ActivationPolicy
{
    // No outcome closes or terminates anything.
    public static WindowAction Decide(bool isMinimized, bool isActive, int windowCount, ActiveClickBehavior behavior)
    {
        if (isMinimized) return WindowAction.Restore;
        if (!isActive) return WindowAction.Activate;
        return behavior switch
        {
            ActiveClickBehavior.Minimize => WindowAction.Minimize,
            ActiveClickBehavior.CycleWindows when windowCount > 1 => WindowAction.Cycle,
            _ => WindowAction.None,
        };
    }
}

public sealed record ForegroundInfo(
    bool CoversMonitor, bool IsMaximizedFrame, bool IsShell, string ProcessName, bool ExclusiveFullscreen);

public static class GamePolicy
{
    private static readonly string[] SystemSurfaces =
    [
        "explorer", "SearchHost", "SearchApp", "StartMenuExperienceHost", "ShellExperienceHost",
        "LockApp", "ScreenClippingHost", "TextInputHost",
    ];

    public static bool IsProtected(ForegroundInfo info, OrbSettings settings)
    {
        if (info.IsShell || Listed(SystemSurfaces, info.ProcessName) || Listed(settings.IgnoredProcesses, info.ProcessName))
            return false;
        if (info.ExclusiveFullscreen) return true;
        if (!info.CoversMonitor) return false;
        if (Listed(settings.GameProcesses, info.ProcessName)) return true;
        // A maximized window with a title bar is not fullscreen, even if the taskbar auto-hides.
        return settings.Detection == FullscreenDetection.AnyFullscreen && !info.IsMaximizedFrame;
    }

    private static bool Listed(IEnumerable<string> list, string process) => list.Any(entry =>
        string.Equals(Path.GetFileNameWithoutExtension(entry.Trim()), process, StringComparison.OrdinalIgnoreCase)
        || string.Equals(entry.Trim(), process, StringComparison.OrdinalIgnoreCase));

    /// <summary>
    /// Hide while a game is in front, and also while one is still visible under the orb because
    /// focus moved to a different monitor.
    /// </summary>
    public static bool ShouldHide(bool foregroundIsProtected, bool trackedGameStillFullscreen,
        bool orbOnGameMonitor, bool foregroundOnGameMonitor) =>
        foregroundIsProtected || (trackedGameStillFullscreen && orbOnGameMonitor && !foregroundOnGameMonitor);
}

public sealed record RecentApp(string Key, string Name, string LaunchTarget);

public sealed class RecentList
{
    public const int Capacity = 8;
    public List<RecentApp> Items { get; set; } = [];

    public void Touch(RecentApp app)
    {
        Items.RemoveAll(x => string.Equals(x.Key, app.Key, StringComparison.OrdinalIgnoreCase));
        Items.Insert(0, app);
        if (Items.Count > Capacity) Items.RemoveRange(Capacity, Items.Count - Capacity);
    }
}
