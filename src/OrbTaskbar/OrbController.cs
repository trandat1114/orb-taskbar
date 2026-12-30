using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Threading;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;
using OrbTaskbar.Services;
using OrbTaskbar.Ui;

namespace OrbTaskbar;

/// <summary>Wires the windows and services to the state machine. Holds no rendering logic.</summary>
internal sealed class OrbController : IDisposable
{
    private readonly string _settingsPath, _positionPath, _recentPath;
    private readonly OrbStateMachine _machine = new();
    private readonly PositionBook _positions;
    private readonly RecentList _recent;
    private readonly Catalog _catalog;
    private readonly AppIndex _apps;
    private readonly FileIndex _files = new();
    private readonly Hotkeys _hotkeys = new();
    private readonly GameGuard _guard;
    private readonly List<WinEventHook> _hooks = [];
    private readonly List<WinEventHook> _openHooks = [];
    private readonly DispatcherTimer _refresh = new() { Interval = TimeSpan.FromMilliseconds(200) };

    private PanelWindow? _panel;
    private SettingsWindow? _settingsWindow;
    private ContextMenu? _menu;
    private IReadOnlyList<MonitorArea> _dragMonitors = [];
    private (double X, double Y) _grab;
    private IntPtr _lastAppWindow;
    private string? _drill; // app key whose windows are listed
    private bool _userHidden;

    public OrbSettings Settings { get; private set; }
    public OrbWindow Orb { get; } = new();
    public PanelWindow? Panel => _panel;
    public OrbState State => _machine.State;
    public int RegisteredHotkeys => _hotkeys.Count;
    public string? HotkeyProblem { get; private set; }
    public bool KeepPanelOpen { get; set; }

    public OrbController(string dataDirectory)
    {
        _settingsPath = Path.Combine(dataDirectory, "settings.json");
        _positionPath = Path.Combine(dataDirectory, "position.json");
        _recentPath = Path.Combine(dataDirectory, "recent.json");
        Settings = JsonStore.Load<OrbSettings>(_settingsPath).Normalize();
        _positions = JsonStore.Load<PositionBook>(_positionPath);
        _recent = JsonStore.Load<RecentList>(_recentPath);

        _catalog = new(new(ActivateApp, AppWindows.Activate, OpenSettings, ToggleOrb, () => Application.Current.Shutdown()));
        _apps = new(Path.Combine(dataDirectory, "apps.json"));
        _guard = new(() => Settings, () => Displays.OfWindow(Orb.Handle)?.Id);
    }

    public void Start()
    {
        _catalog.SetInstalled(_apps.Apps);
        _apps.Updated += () =>
        {
            _catalog.SetInstalled(_apps.Apps);
            if (_machine.IsOpen) ShowResults(keepSelection: true);
        };
        _machine.Changed += OnState;
        _guard.Changed += OnGame;
        _refresh.Tick += (_, _) => { _refresh.Stop(); RefreshWindows(); };

        Orb.Clicked += () => _machine.Fire(OrbTrigger.Click);
        Orb.DragStarted += BeginDrag;
        Orb.Dragged += DragTo;
        Orb.DragEnded += EndDrag;
        Orb.MenuRequested += ShowOrbMenu;
        Orb.DisplaysChanged += RestorePosition;

        ApplySettings();
        RestorePosition();
        Orb.Show();
        RestorePosition(); // once shown, the monitor's DPI is in effect

        // The only hooks that live while collapsed; both are event-driven.
        _hooks.Add(new(Native.EVENT_SYSTEM_FOREGROUND, Native.EVENT_SYSTEM_FOREGROUND, (_, hwnd, _) => OnForeground(hwnd)));
        _hooks.Add(new(Native.EVENT_SYSTEM_MINIMIZESTART, Native.EVENT_SYSTEM_MINIMIZEEND, (_, _, _) => _guard.Evaluate()));
        OnForeground(Native.GetForegroundWindow());
        _apps.Refresh();
    }

    // ---- settings ----

    public void ApplySettings()
    {
        Orb.Apply(Settings);
        Orb.Animate = Settings.Animation != AnimationProfile.Static && !ReducedMotion;
        _panel?.Apply(Settings);
        _catalog.SetSettings(Settings);
        if (!Settings.FileSearchEnabled) _catalog.SetFiles([]);
        if (State != OrbState.GamingHidden) RegisterHotkeys();
    }

    private bool ReducedMotion => Settings.ReducedMotion || !SystemParameters.ClientAreaAnimation;

    private void SaveSettings() => JsonStore.Save(_settingsPath, Settings);

    private void UpdateSettings(Action<OrbSettings> change)
    {
        change(Settings);
        SaveSettings();
        ApplySettings();
    }

    private void RegisterHotkeys()
    {
        _hotkeys.UnregisterAll();
        HotkeyProblem = null;
        HotkeyGesture.TryParse(Settings.SearchHotkey, out var search);
        if (!_hotkeys.Register(search, OpenSearch))
        {
            HotkeyProblem = $"{Settings.SearchHotkey} is already used by another program. Change it in Settings.";
            Log.Write(HotkeyProblem);
        }
        if (!Settings.PinnedHotkeysEnabled) return;
        for (var i = 1; i <= 9; i++)
        {
            var index = i - 1;
            if (HotkeyGesture.TryParse($"{Settings.PinnedHotkeyModifiers}+{i}", out var gesture)
                && !_hotkeys.Register(gesture, () => ActivatePinned(index)))
                Log.Write($"Pinned shortcut {i} is unavailable.");
        }
    }

    // ---- state ----

    public void OpenSearch()
    {
        var wasOpen = _machine.IsOpen;
        _machine.Fire(OrbTrigger.SearchHotkey);
        if (!wasOpen) return;
        _panel!.Activate();
        _panel.FocusSearch();
    }

    public void Dismiss()
    {
        if (!KeepPanelOpen) _machine.Fire(OrbTrigger.Dismiss);
    }

    private static bool IsOpen(OrbState state) => state is OrbState.Expanded or OrbState.Searching;

    private void OnState(OrbState from, OrbState to)
    {
        if (IsOpen(from) && !IsOpen(to)) ClosePanel();
        if (to == OrbState.GamingHidden)
        {
            if (_menu is not null) _menu.IsOpen = false;
            _hotkeys.UnregisterAll(); // nothing may reach us while a game has the keyboard
            _refresh.Stop();
            _settingsWindow?.Hide();
            Orb.Hide();
        }
        else if (from == OrbState.GamingHidden)
        {
            if (!_userHidden) Orb.Show();
            RestorePosition();
            _settingsWindow?.Show();
            RegisterHotkeys();
        }
        else if (!IsOpen(from) && IsOpen(to)) OpenPanel();
    }

    public void OnGame(bool hide) => _machine.Fire(hide ? OrbTrigger.GameEntered : OrbTrigger.GameExited);

    private void OnForeground(IntPtr hwnd)
    {
        _guard.ForegroundChanged(hwnd);
        if (State == OrbState.GamingHidden || AppWindows.Describe(hwnd) is not { } window) return;
        _lastAppWindow = hwnd;
        var (key, name, target) = _catalog.Identify(window);
        _recent.Touch(new(key, name, target));
    }

    // ---- panel ----

    private PanelWindow CreatePanel()
    {
        var panel = new PanelWindow();
        panel.Apply(Settings);
        panel.QueryChanged += OnQuery;
        panel.Invoked += Execute;
        panel.DrillRequested += item =>
        {
            _drill = ((AppRef)item.Tag!).Key;
            ShowResults();
        };
        panel.BackRequested += () =>
        {
            _drill = null;
            ShowResults();
        };
        panel.DismissRequested += Dismiss;
        panel.MenuFor = MenuFor;
        return panel;
    }

    private void OpenPanel()
    {
        _panel ??= CreatePanel();
        _panel.KeepOpen = KeepPanelOpen;
        _drill = null;
        _panel.ResetQuery();
        _catalog.SetWindows(AppWindows.Enumerate(), _lastAppWindow);
        ShowResults();

        var monitors = Displays.All();
        Native.GetWindowRect(Orb.Handle, out var rect);
        var orb = rect.ToRectI();
        _panel.Open(orb, MonitorArea.Nearest(monitors, orb.Center),
            Settings.Animation != AnimationProfile.Static, ReducedMotion);

        // Window events are only of interest while the list is on screen.
        Action<uint, IntPtr, int> changed = (_, _, idObject) =>
        {
            if (idObject == 0 && !_refresh.IsEnabled) _refresh.Start();
        };
        _openHooks.Add(new(Native.EVENT_OBJECT_DESTROY, Native.EVENT_OBJECT_HIDE, changed));
        _openHooks.Add(new(Native.EVENT_OBJECT_NAMECHANGE, Native.EVENT_OBJECT_NAMECHANGE, changed));
        _openHooks.Add(new(Native.EVENT_SYSTEM_MINIMIZESTART, Native.EVENT_SYSTEM_MINIMIZEEND, changed));
        _openHooks.Add(new(Native.EVENT_OBJECT_CLOAKED, Native.EVENT_OBJECT_UNCLOAKED, changed));

        _apps.RefreshIfStale();
        if (Settings.FileSearchEnabled)
            _files.RefreshIfStale(() =>
            {
                _catalog.SetFiles(_files.Files);
                if (_machine.IsOpen) ShowResults(keepSelection: true);
            });
    }

    private void ClosePanel()
    {
        foreach (var hook in _openHooks) hook.Dispose();
        _openHooks.Clear();
        _refresh.Stop();
        _panel?.Hide();
        _panel?.SetRows([]);
        JsonStore.Save(_recentPath, _recent);
    }

    private void RefreshWindows()
    {
        if (!_machine.IsOpen) return;
        _catalog.SetWindows(AppWindows.Enumerate(), _lastAppWindow);
        ShowResults(keepSelection: true);
    }

    private void OnQuery(string query)
    {
        if (!_machine.IsOpen) return;
        _drill = null;
        _machine.Fire(string.IsNullOrWhiteSpace(query) ? OrbTrigger.QueryCleared : OrbTrigger.QueryEntered);
        ShowResults();
    }

    private void ShowResults(bool keepSelection = false)
    {
        if (_panel is null) return;
        var query = _panel.SearchBox.Text;
        List<Row> rows;
        if (_drill is not null && _catalog.Ref(_drill, "", "").Windows.Count > 0)
        {
            var app = _catalog.Ref(_drill, "", "");
            app = app with { Name = app.Windows[0].AppName };
            rows = _catalog.WindowItems(app).Select(i => new Row(i, "Windows  (← back)")).ToList();
        }
        else if (string.IsNullOrWhiteSpace(query))
        {
            rows = _catalog.Home(_recent.Items).Select(x => new Row(x.Item, x.Section)).ToList();
        }
        else
        {
            rows = SearchEngine.Search(query, _catalog.Providers).Select(i => new Row(i, "Results")).ToList();
        }
        if (HotkeyProblem is not null && string.IsNullOrWhiteSpace(query) && _drill is null)
            rows.Insert(0, new Row(new SearchItem
            {
                Key = "warn:hotkey", Title = "Search shortcut unavailable", Subtitle = HotkeyProblem,
                Kind = ItemKind.System, Glyph = "\uE7BA", Execute = OpenSettings,
            }, "Attention"));
        _panel.SetRows(rows, keepSelection);
    }

    private void Execute(SearchItem item)
    {
        // Run first, while we still own the foreground and may hand it to another window.
        try { item.Execute?.Invoke(); }
        catch (Exception e) { Log.Write($"Command '{item.Title}' failed", e); }
        _machine.Fire(OrbTrigger.Dismiss);
    }

    // ---- applications ----

    private void ActivateApp(AppRef app)
    {
        if (app.Windows.Count == 0)
        {
            Shell.LaunchApp(app.LaunchTarget);
            return;
        }
        var current = app.Windows.FirstOrDefault(w => w.Handle == _lastAppWindow);
        // Only "active" if it really is in front; the desktop or taskbar may have taken over since.
        var front = Native.GetForegroundWindow();
        var isActive = current is not null && !Native.IsIconic(current.Handle) && !AppWindows.IsShellWindow(front);
        var window = current ?? app.Windows[0];
        switch (ActivationPolicy.Decide(Native.IsIconic(window.Handle), isActive, app.Windows.Count, Settings.ActiveClick))
        {
            case WindowAction.Restore:
            case WindowAction.Activate: AppWindows.Activate(window.Handle); break;
            case WindowAction.Minimize: AppWindows.Minimize(window.Handle); break;
            case WindowAction.Cycle: AppWindows.Activate(app.Windows[^1].Handle); break;
            case WindowAction.None: AppWindows.Activate(window.Handle); break; // hand focus back
        }
    }

    private void ActivatePinned(int index)
    {
        if (index >= Settings.Pinned.Count) return;
        var pin = Settings.Pinned[index];
        _catalog.SetWindows(AppWindows.Enumerate(), _lastAppWindow);
        ActivateApp(_catalog.Ref(pin.Id, pin.Name, pin.Id));
        _machine.Fire(OrbTrigger.Dismiss);
    }

    private IReadOnlyList<(string, Action)> MenuFor(SearchItem item)
    {
        var entries = new List<(string, Action)>();
        if (item.Tag is not AppRef app) return entries;
        if (item.Kind == ItemKind.Window)
        {
            var handle = (IntPtr)long.Parse(item.Key["win:".Length..]);
            entries.Add(("Switch to", () => Execute(item)));
            entries.Add(("Minimize", () => AppWindows.Minimize(handle)));
            return entries;
        }

        entries.Add((app.Windows.Count > 0 ? "Open new instance" : "Open", () =>
        {
            Shell.LaunchApp(app.LaunchTarget);
            _machine.Fire(OrbTrigger.Dismiss);
        }));
        if (app.Windows.Count > 0)
        {
            entries.Add(("Restore / activate", () => { AppWindows.Activate(app.Windows[0].Handle); _machine.Fire(OrbTrigger.Dismiss); }));
            entries.Add(("Minimize all windows", () => { foreach (var w in app.Windows) AppWindows.Minimize(w.Handle); }));
        }

        var index = Settings.Pinned.FindIndex(p => string.Equals(p.Id, app.Key, StringComparison.OrdinalIgnoreCase));
        if (index < 0)
        {
            // A pin must be relaunchable, so it stores the launch target.
            entries.Add(("Pin", () => ChangePins(pins => pins.Add(new(app.LaunchTarget, app.Name)))));
            return entries;
        }
        entries.Add(("Unpin", () => ChangePins(pins => pins.RemoveAt(index))));
        if (index > 0)
            entries.Add(("Move up", () => ChangePins(pins => (pins[index - 1], pins[index]) = (pins[index], pins[index - 1]))));
        if (index < Settings.Pinned.Count - 1)
            entries.Add(("Move down", () => ChangePins(pins => (pins[index + 1], pins[index]) = (pins[index], pins[index + 1]))));
        return entries;
    }

    private void ChangePins(Action<List<PinnedApp>> change)
    {
        change(Settings.Pinned);
        SaveSettings();
        _catalog.SetSettings(Settings);
        ShowResults(keepSelection: true);
    }

    // ---- position ----

    public RectI OrbRect()
    {
        Native.GetWindowRect(Orb.Handle, out var rect);
        return rect.ToRectI();
    }

    private void Place(RectI r) => Native.SetWindowPos(Orb.Handle, IntPtr.Zero, r.X, r.Y, r.Width, r.Height,
        Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);

    public void RestorePosition()
    {
        var monitors = Displays.All();
        if (monitors.Count == 0) return;
        var rect = _positions.Resolve(_positions.Choose(monitors), Settings.Diameter);
        Place(rect);
        Place(rect); // a DPI change during the first call may have rescaled the window
    }

    private void BeginDrag(PointI origin)
    {
        _machine.Fire(OrbTrigger.DragStart);
        _dragMonitors = Displays.All();
        var rect = OrbRect();
        // Keep the grab point as a fraction so it survives a DPI change between monitors.
        _grab = ((double)(origin.X - rect.X) / rect.Width, (double)(origin.Y - rect.Y) / rect.Height);
    }

    private void DragTo(PointI cursor)
    {
        if (State != OrbState.Dragging) return;
        var rect = OrbRect();
        var moved = rect with
        {
            X = cursor.X - (int)Math.Round(_grab.X * rect.Width),
            Y = cursor.Y - (int)Math.Round(_grab.Y * rect.Height),
        };
        moved = OrbPlacement.Clamp(moved, _dragMonitors);
        Native.SetWindowPos(Orb.Handle, IntPtr.Zero, moved.X, moved.Y, 0, 0,
            Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
    }

    private void EndDrag()
    {
        if (State != OrbState.Dragging) return;
        var monitors = Displays.All();
        var rect = OrbPlacement.Clamp(OrbRect(), monitors);
        var monitor = MonitorArea.Nearest(monitors, rect.Center);
        rect = OrbPlacement.Snap(rect, monitor.WorkArea, Settings.SnapToEdges, Settings.SnapToCorners,
            (int)Math.Round(Settings.SnapDistance * monitor.Scale));
        MoveAndRemember(rect, monitor);
        _machine.Fire(OrbTrigger.DragEnd);
    }

    private void MoveAndRemember(RectI rect, MonitorArea monitor)
    {
        Place(rect);
        _positions.Record(monitor, rect);
        JsonStore.Save(_positionPath, _positions);
    }

    private void MoveToNextMonitor()
    {
        var monitors = Displays.All();
        var current = Displays.OfWindow(Orb.Handle);
        var next = monitors[(monitors.FindIndex(m => m.Id == current?.Id) + 1) % monitors.Count];
        MoveAndRemember(_positions.Resolve(next, Settings.Diameter), next); // its own saved spot
        RestorePosition();
    }

    private void ResetPosition()
    {
        _positions.Monitors.Clear();
        _positions.LastMonitor = null;
        JsonStore.Save(_positionPath, _positions);
        RestorePosition();
    }

    // ---- menu, settings, visibility ----

    private void ShowOrbMenu()
    {
        if (_menu is not null) _menu.IsOpen = false;
        var menu = new ContextMenu { PlacementTarget = Orb, Placement = PlacementMode.MousePoint };

        void Add(string header, Action run, bool? isChecked = null)
        {
            var item = new MenuItem { Header = header, IsChecked = isChecked == true };
            item.Click += (_, _) => run();
            menu.Items.Add(item);
        }

        Add("Search", OpenSearch);
        menu.Items.Add(new Separator());
        if (Displays.All().Count > 1) Add("Move to next monitor", MoveToNextMonitor);
        Add("Reset position", ResetPosition);
        Add("Snap to edges", () => UpdateSettings(s => s.SnapToEdges = !s.SnapToEdges), Settings.SnapToEdges);
        Add("Reduced motion", () => UpdateSettings(s => s.ReducedMotion = !s.ReducedMotion), Settings.ReducedMotion);
        menu.Items.Add(new Separator());
        Add("Settings…", OpenSettings);
        Add("Hide orb", ToggleOrb);
        Add("Exit", () => Application.Current.Shutdown());

        Native.SetForegroundWindow(Orb.Handle); // so Escape and outside clicks close the menu
        _menu = menu;
        menu.IsOpen = true;
    }

    public void OpenSettings()
    {
        if (State == OrbState.GamingHidden) return;
        if (_settingsWindow is null)
        {
            _settingsWindow = new(Settings);
            _settingsWindow.Closed += (_, _) => _settingsWindow = null;
            _settingsWindow.Saved += settings =>
            {
                Settings = settings;
                SaveSettings();
                ApplySettings();
                RestorePosition();
            };
        }
        _settingsWindow.Show();
        _settingsWindow.Activate();
    }

    private void ToggleOrb()
    {
        _userHidden = !_userHidden;
        if (_userHidden) Orb.Hide();
        else if (State != OrbState.GamingHidden) Orb.Show();
    }

    public void ShowOrb()
    {
        if (_userHidden) ToggleOrb();
    }

    public void Dispose()
    {
        foreach (var hook in _hooks.Concat(_openHooks)) hook.Dispose();
        _refresh.Stop();
        _guard.Dispose();
        _hotkeys.Dispose();
        _apps.Dispose();
        JsonStore.Save(_recentPath, _recent);
    }
}
