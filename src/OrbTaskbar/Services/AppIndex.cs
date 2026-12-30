using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Threading;
using OrbTaskbar.Core;

namespace OrbTaskbar.Services;

public sealed record InstalledApp(string Id, string Name, string? Target);

public sealed class AppCache
{
    public List<InstalledApp> Apps { get; set; } = [];
}

/// <summary>
/// Cached list of shell:AppsFolder (Win32 and Store apps). Rebuilt in the background at start,
/// when the Start menu changes, or when stale at panel open. Never per keystroke.
/// </summary>
internal sealed class AppIndex : IDisposable
{
    private readonly string _cachePath;
    private readonly Dispatcher _dispatcher;
    private readonly DispatcherTimer _debounce = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly List<FileSystemWatcher> _watchers = [];
    private DateTime _built = DateTime.MinValue;
    private bool _building;

    public IReadOnlyList<InstalledApp> Apps { get; private set; }
    public event Action? Updated;

    public AppIndex(string cachePath)
    {
        _cachePath = cachePath;
        _dispatcher = Dispatcher.CurrentDispatcher;
        Apps = JsonStore.Load<AppCache>(cachePath).Apps;
        _debounce.Tick += (_, _) => { _debounce.Stop(); Refresh(); };

        foreach (var folder in new[] { Environment.SpecialFolder.StartMenu, Environment.SpecialFolder.CommonStartMenu })
        {
            var path = Environment.GetFolderPath(folder);
            if (!Directory.Exists(path)) continue;
            var watcher = new FileSystemWatcher(path, "*.lnk") { IncludeSubdirectories = true };
            FileSystemEventHandler changed = (_, _) => _dispatcher.BeginInvoke(() => { _debounce.Stop(); _debounce.Start(); });
            watcher.Created += changed;
            watcher.Deleted += changed;
            watcher.EnableRaisingEvents = true;
            _watchers.Add(watcher);
        }
    }

    public void RefreshIfStale()
    {
        if (DateTime.UtcNow - _built > TimeSpan.FromMinutes(15)) Refresh();
    }

    public void Refresh()
    {
        if (_building) return;
        _building = true;
        var thread = new Thread(() =>
        {
            var apps = Scan();
            _dispatcher.BeginInvoke(() =>
            {
                _building = false;
                _built = DateTime.UtcNow;
                if (apps.Count == 0) return;
                Apps = apps;
                JsonStore.Save(_cachePath, new AppCache { Apps = apps });
                Updated?.Invoke();
            });
        }) { IsBackground = true, Priority = ThreadPriority.BelowNormal };
        thread.SetApartmentState(ApartmentState.STA); // the shell COM objects require it
        thread.Start();
    }

    private static List<InstalledApp> Scan()
    {
        var result = new List<InstalledApp>();
        try
        {
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application")!)!;
            dynamic items = shell.NameSpace("shell:AppsFolder").Items();
            foreach (dynamic item in items)
            {
                string name = item.Name, id = item.Path;
                if (string.IsNullOrWhiteSpace(name) || string.IsNullOrWhiteSpace(id)) continue;
                string? target = item.ExtendedProperty("System.Link.TargetParsingPath") as string;
                result.Add(new(id, name, target));
            }
            Marshal.FinalReleaseComObject(shell);
        }
        catch (Exception e) when (e is COMException or InvalidCastException or Microsoft.CSharp.RuntimeBinder.RuntimeBinderException)
        {
            Log.Write("App index failed", e);
        }
        return result;
    }

    public void Dispose()
    {
        _debounce.Stop();
        foreach (var watcher in _watchers) watcher.Dispose();
    }
}
