using System.ComponentModel;
using System.Diagnostics;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

internal static class Shell
{
    public static void Open(string target, string arguments = "")
    {
        try
        {
            using var _ = Process.Start(new ProcessStartInfo(target, arguments) { UseShellExecute = true });
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException or System.IO.FileNotFoundException)
        {
            Log.Write($"Could not open {target}", e);
        }
    }

    public static string AppSource(string id) => @"shell:AppsFolder\" + id;

    /// <summary>Launches an installed app by AppsFolder id, or a plain path.</summary>
    public static void LaunchApp(string idOrPath)
    {
        if (System.IO.Path.IsPathFullyQualified(idOrPath)) Open(idOrPath);
        else Open("explorer.exe", $"\"{AppSource(idOrPath)}\"");
    }

    // Synthesises a media key press for volume and playback; nothing is hooked.
    public static void MediaKey(byte virtualKey)
    {
        Native.keybd_event(virtualKey, 0, 1, IntPtr.Zero);
        Native.keybd_event(virtualKey, 0, 3, IntPtr.Zero);
    }

    public static void ShowDesktop()
    {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application")!)!;
        shell.ToggleDesktop();
    }
}

internal static class Log
{
    public static string? Path { get; set; }

    public static void Write(string message, Exception? exception = null)
    {
        Debug.WriteLine($"{message} {exception}");
        if (Path is null) return;
        try { System.IO.File.AppendAllText(Path, $"{DateTime.Now:O} {message} {exception}{Environment.NewLine}"); }
        catch (System.IO.IOException) { }
        catch (UnauthorizedAccessException) { }
    }
}
