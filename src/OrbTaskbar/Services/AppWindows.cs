using System.Diagnostics;
using System.IO;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

internal sealed record WindowInfo(IntPtr Handle, string Title, string AppKey, string AppName, string? ExePath,
    string? AppId, bool IsMinimized);

internal static class AppWindows
{
    private static readonly uint OwnProcess = (uint)Environment.ProcessId;
    private static readonly Dictionary<string, string> Names = new(StringComparer.OrdinalIgnoreCase);

    public static bool IsShellWindow(IntPtr hwnd) => Native.ClassName(hwnd) is
        "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd";

    /// <summary>The same windows the native taskbar would show a button for (current desktop).</summary>
    public static bool IsTaskbarWindow(IntPtr hwnd)
    {
        if (!Native.IsWindowVisible(hwnd) || IsShellWindow(hwnd)) return false;
        var ex = (long)Native.GetWindowLongPtr(hwnd, Native.GWL_EXSTYLE);
        var appWindow = (ex & Native.WS_EX_APPWINDOW) != 0;
        if (!appWindow && ((ex & Native.WS_EX_TOOLWINDOW) != 0 || Native.GetWindow(hwnd, 4 /* owner */) != IntPtr.Zero))
            return false;
        if (Native.DwmGetWindowAttribute(hwnd, 14 /* cloaked */, out var cloaked, sizeof(int)) == 0 && cloaked != 0)
            return false;
        Native.GetWindowThreadProcessId(hwnd, out var pid);
        return pid != OwnProcess && Native.Title(hwnd).Length > 0;
    }

    public static WindowInfo? Describe(IntPtr hwnd)
    {
        if (!IsTaskbarWindow(hwnd)) return null;
        Native.GetWindowThreadProcessId(hwnd, out var pid);
        var exe = Native.ProcessPath(pid);
        var appId = Native.GetWindowAppId(hwnd);
        var key = appId ?? exe ?? $"pid:{pid}";
        return new(hwnd, Native.Title(hwnd), key, NameOf(exe, hwnd), exe, appId, Native.IsIconic(hwnd));
    }

    /// <summary>Z-order, so the first window of each app is its most recently used one.</summary>
    public static List<WindowInfo> Enumerate()
    {
        var result = new List<WindowInfo>();
        Native.EnumWindows((hwnd, _) =>
        {
            if (Describe(hwnd) is { } window) result.Add(window);
            return true;
        }, IntPtr.Zero);
        return result;
    }

    private static string NameOf(string? exe, IntPtr hwnd)
    {
        if (exe is null || Path.GetFileName(exe).Equals("ApplicationFrameHost.exe", StringComparison.OrdinalIgnoreCase))
            return Native.Title(hwnd);
        if (Names.TryGetValue(exe, out var cached)) return cached;
        string? description = null;
        try { description = FileVersionInfo.GetVersionInfo(exe).FileDescription; }
        catch (IOException) { }
        return Names[exe] = string.IsNullOrWhiteSpace(description) ? Path.GetFileNameWithoutExtension(exe) : description;
    }

    public static void Activate(IntPtr hwnd)
    {
        if (!Native.IsWindow(hwnd)) return;
        if (Native.IsIconic(hwnd)) Native.ShowWindowAsync(hwnd, Native.SW_RESTORE);
        var popup = Native.GetLastActivePopup(hwnd); // a modal dialog must keep the focus
        Native.SetForegroundWindow(popup != IntPtr.Zero && Native.IsWindowVisible(popup) ? popup : hwnd);
    }

    public static void Minimize(IntPtr hwnd)
    {
        if (Native.IsWindow(hwnd)) Native.ShowWindowAsync(hwnd, Native.SW_MINIMIZE);
    }
}
