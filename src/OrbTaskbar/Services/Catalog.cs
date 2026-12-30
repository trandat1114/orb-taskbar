using System.IO;
using OrbTaskbar.Core;

namespace OrbTaskbar.Services;

internal sealed record AppRef(string Key, string Name, string LaunchTarget, IReadOnlyList<WindowInfo> Windows)
{
    public string IconSource => Path.IsPathFullyQualified(LaunchTarget) ? LaunchTarget : Shell.AppSource(LaunchTarget);
}

internal sealed record CatalogActions(
    Action<AppRef> Activate, Action<IntPtr> SwitchTo, Action OpenSettings, Action ToggleOrb, Action Exit);

/// <summary>
/// Turns cached apps, the window snapshot and settings into search items. Lists are rebuilt only
/// when their source changes, never per keystroke.
/// </summary>
internal sealed class Catalog
{
    private sealed class Provider : ISearchProvider
    {
        public List<SearchItem> Items { get; set; } = [];
        public IReadOnlyList<SearchItem> GetItems() => Items;
    }

    private readonly CatalogActions _actions;
    private readonly Provider _apps = new(), _running = new(), _pinned = new(), _files = new(),
        _windowsSettings = new(), _system = new(), _custom = new();
    private readonly Dictionary<string, InstalledApp> _byId = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<string, InstalledApp> _byTarget = new(StringComparer.OrdinalIgnoreCase);
    private OrbSettings _settings = new();
    private Dictionary<string, List<WindowInfo>> _windows = new(StringComparer.OrdinalIgnoreCase);
    private IntPtr _active;

    public Catalog(CatalogActions actions)
    {
        _actions = actions;
        _windowsSettings.Items = WindowsSettings().ToList();
        _system.Items = SystemCommands().ToList();
    }

    public IEnumerable<ISearchProvider> Providers =>
        [_running, _pinned, _custom, _apps, _windowsSettings, _system, _files];

    public void SetInstalled(IReadOnlyList<InstalledApp> apps)
    {
        _byId.Clear();
        _byTarget.Clear();
        foreach (var app in apps)
        {
            _byId.TryAdd(app.Id, app);
            if (app.Target is { Length: > 0 }) _byTarget.TryAdd(app.Target, app);
        }
        _apps.Items = apps.Select(a => AppItem(Ref(a.Id, a.Name, a.Id), ItemKind.Installed)).ToList();
    }

    public void SetSettings(OrbSettings settings)
    {
        _settings = settings;
        _custom.Items = settings.Commands.Select(c => new SearchItem
        {
            Key = "cmd:" + c.Name, Title = c.Name, Kind = ItemKind.Custom, Subtitle = c.Path, Glyph = "\uE756",
            Execute = () => Shell.Open(c.Path, c.Arguments),
        }).ToList();
        SetWindows([.. _windows.Values.SelectMany(w => w)], _active);
    }

    public void SetFiles(IReadOnlyList<string> files) => _files.Items = files.Select(f => new SearchItem
    {
        Key = "file:" + f, Title = Path.GetFileName(f), Subtitle = Path.GetDirectoryName(f) ?? "",
        Kind = ItemKind.File, IconSource = f, Execute = () => Shell.Open(f),
    }).ToList();

    /// <summary>The stable id used for pinning and recents for a given window.</summary>
    public (string Key, string Name, string LaunchTarget) Identify(WindowInfo window)
    {
        InstalledApp? app = null;
        if (window.AppId is not null) _byId.TryGetValue(window.AppId, out app);
        if (app is null && window.ExePath is not null)
        {
            _byTarget.TryGetValue(window.ExePath, out app);
            if (app is null) _byId.TryGetValue(window.ExePath, out app);
        }
        return app is not null
            ? (app.Id, app.Name, app.Id)
            : (window.AppKey, window.AppName, window.AppId ?? window.ExePath ?? window.AppKey);
    }

    public void SetWindows(IReadOnlyList<WindowInfo> windows, IntPtr active)
    {
        _active = active;
        var groups = windows.Select(w => (Id: Identify(w), Window: w))
            .GroupBy(x => x.Id.Key, StringComparer.OrdinalIgnoreCase).ToList();
        _windows = groups.ToDictionary(g => g.Key, g => g.Select(x => x.Window).ToList(), StringComparer.OrdinalIgnoreCase);

        _running.Items = groups.Select(g => AppItem(Ref(g.Key, g.First().Id.Name, g.First().Id.LaunchTarget), ItemKind.Running))
            .ToList();
        // Individual windows are searchable by title for window switching.
        _running.Items.AddRange(groups.Where(g => g.Count() > 1).SelectMany(g => WindowItems(Ref(g.Key, g.First().Id.Name, g.First().Id.LaunchTarget))));
        _pinned.Items = _settings.Pinned.Select(p => AppItem(Ref(p.Id, p.Name, p.Id), ItemKind.Pinned)).ToList();
    }

    public AppRef Ref(string key, string name, string launchTarget) =>
        new(key, name, launchTarget, _windows.GetValueOrDefault(key) ?? []);

    public IEnumerable<SearchItem> WindowItems(AppRef app) => app.Windows.Select(w => new SearchItem
    {
        Key = "win:" + w.Handle, Title = w.Title, Subtitle = w.IsMinimized ? $"{app.Name} · minimized" : app.Name,
        Kind = ItemKind.Window, Keywords = app.Name, IconSource = w.ExePath ?? app.IconSource,
        IsRunning = true, IsActive = w.Handle == _active, Tag = app, Execute = () => _actions.SwitchTo(w.Handle),
    });

    private SearchItem AppItem(AppRef app, ItemKind kind)
    {
        var count = app.Windows.Count;
        return new()
        {
            Key = "app:" + app.Key, Title = app.Name, Kind = kind, Tag = app, IconSource = app.IconSource,
            Keywords = count > 0 ? app.Windows[0].Title : "",
            Subtitle = count > 1 ? $"{count} windows · → to choose" : count == 1 ? app.Windows[0].Title : "",
            IsRunning = count > 0, IsActive = app.Windows.Any(w => w.Handle == _active),
            // Looked up on execution: the installed list is built before windows are known.
            Execute = () => _actions.Activate(Ref(app.Key, app.Name, app.LaunchTarget)),
        };
    }

    /// <summary>The unfiltered view shown when the search box is empty.</summary>
    public List<(string Section, SearchItem Item)> Home(IReadOnlyList<RecentApp> recent)
    {
        var rows = new List<(string, SearchItem)>();
        rows.AddRange(_pinned.Items.Select(i => ("Pinned", i)));
        var pinned = _settings.Pinned.Select(p => "app:" + p.Id).ToHashSet(StringComparer.OrdinalIgnoreCase);
        rows.AddRange(_running.Items.Where(i => i.Kind == ItemKind.Running && !pinned.Contains(i.Key)).Select(i => ("Running", i)));
        rows.AddRange(_windowsSettings.Items.Take(6).Append(_system.Items.First(i => i.Key == "orb:settings"))
            .Select(i => ("Quick Settings", i)));
        rows.AddRange(recent.Where(r => !_windows.ContainsKey(r.Key) && !pinned.Contains("app:" + r.Key)).Take(5)
            .Select(r => ("Recent", AppItem(Ref(r.Key, r.Name, r.LaunchTarget), ItemKind.Recent))));
        rows.AddRange(_custom.Items.Select(i => ("Commands", i)));
        rows.AddRange(_system.Items.Where(i => i.Key.StartsWith("sys:", StringComparison.Ordinal)).Select(i => ("System", i)));
        return rows;
    }

    private static IEnumerable<SearchItem> WindowsSettings()
    {
        // The first six also appear under Quick Settings on the home view.
        (string Name, string Page, string Glyph, string Words)[] pages =
        [
            ("Wi-Fi", "network-wifi", "\uE701", "wifi network internet"), ("Bluetooth", "bluetooth", "\uE702", "devices"),
            ("Sound", "sound", "\uE767", "audio speaker microphone volume"), ("Display", "display", "\uE7F4", "screen resolution scale"),
            ("Night light", "nightlight", "\uE708", "blue light"), ("Notifications", "notifications", "\uEA8F", "do not disturb focus"),
            ("Power & battery", "powersleep", "\uE83F", "sleep energy"), ("Personalization", "personalization", "\uE771", "theme wallpaper"),
            ("Taskbar settings", "taskbar", "\uE90E", ""), ("Installed apps", "appsfeatures", "\uE71D", "uninstall programs"),
            ("Default apps", "defaultapps", "\uE7AC", ""), ("Windows Update", "windowsupdate", "\uE895", ""),
            ("Storage", "storagesense", "\uEDA2", "disk space"), ("Typing", "typing", "\uE765", "keyboard"),
            ("Mouse", "mousetouchpad", "\uE962", "pointer"), ("Date & time", "dateandtime", "\uE787", "clock timezone"),
            ("Language & region", "regionlanguage", "\uE774", ""), ("VPN", "network-vpn", "\uE705", ""),
            ("Privacy & security", "privacy", "\uEA18", ""), ("About this PC", "about", "\uE946", "system info"),
            ("Accessibility", "easeofaccess", "\uE776", ""),
        ];
        return pages.Select(p => new SearchItem
        {
            Key = "settings:" + p.Page, Title = p.Name, Kind = ItemKind.QuickSetting, Glyph = p.Glyph,
            Keywords = p.Words, Subtitle = "Windows Settings", Execute = () => Shell.Open("ms-settings:" + p.Page),
        });
    }

    private IEnumerable<SearchItem> SystemCommands()
    {
        static SearchItem Item(string key, string title, string glyph, Action run, string words = "", bool confirm = false) => new()
        {
            Key = key, Title = title, Glyph = glyph, Kind = ItemKind.System, Keywords = words,
            NeedsConfirmation = confirm, Execute = run,
        };

        return
        [
            Item("sys:lock", "Lock", "\uE72E", () => Interop.Native.LockWorkStation()),
            Item("sys:sleep", "Sleep", "\uE708", () => Interop.Native.SetSuspendState(false, false, false), "suspend"),
            Item("sys:restart", "Restart", "\uE72C", () => Shell.Open("shutdown.exe", "/r /t 0"), "reboot", true),
            Item("sys:shutdown", "Shut down", "\uE7E8", () => Shell.Open("shutdown.exe", "/s /t 0"), "power off", true),
            Item("sys:signout", "Sign out", "\uF3B1", () => Shell.Open("shutdown.exe", "/l"), "log off", true),
            Item("sys:mute", "Mute / unmute", "\uE74F", () => Shell.MediaKey(0xAD), "volume sound"),
            Item("sys:volup", "Volume up", "\uE995", () => Shell.MediaKey(0xAF), "louder"),
            Item("sys:voldown", "Volume down", "\uE993", () => Shell.MediaKey(0xAE), "quieter"),
            Item("sys:play", "Play / pause", "\uE768", () => Shell.MediaKey(0xB3), "media music"),
            Item("sys:next", "Next track", "\uE893", () => Shell.MediaKey(0xB0), "media music"),
            Item("sys:taskmgr", "Task Manager", "\uE9D9", () => Shell.Open("taskmgr.exe")),
            Item("sys:explorer", "File Explorer", "\uEC50", () => Shell.Open("explorer.exe"), "files folder"),
            Item("sys:desktop", "Show desktop", "\uE8FC", Shell.ShowDesktop),
            Item("orb:settings", "Orb settings", "\uE713", _actions.OpenSettings, "preferences options cai dat"),
            Item("orb:toggle", "Show / hide orb", "\uE7B3", _actions.ToggleOrb),
            Item("orb:exit", "Exit Orb Taskbar", "\uE8BB", _actions.Exit, "quit close"),
        ];
    }
}
