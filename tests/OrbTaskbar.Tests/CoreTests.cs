using OrbTaskbar.Core;

namespace OrbTaskbar.Tests;

public class SettingsTests
{
    [Fact]
    public void Defaults_match_the_locked_baseline()
    {
        var s = new OrbSettings();
        Assert.Equal(48, s.Diameter);
        Assert.Equal(0.80, s.BackgroundOpacity);
        Assert.Equal(AnimationProfile.Subtle, s.Animation);
        Assert.Equal("Ctrl+Alt+Space", s.SearchHotkey);
        Assert.Equal(GamingBehavior.HideCompletely, s.Gaming);
        Assert.False(s.SnapToEdges);
        Assert.False(s.SnapToCorners);
        Assert.False(s.PinnedHotkeysEnabled);
    }

    [Theory]
    [InlineData(1, 32)]
    [InlineData(64, 64)]
    [InlineData(500, 80)]
    public void Diameter_is_clamped(int given, int expected) =>
        Assert.Equal(expected, new OrbSettings { Diameter = given }.Normalize().Diameter);

    [Fact]
    public void Round_trips_and_survives_a_corrupt_file()
    {
        var path = Path.Combine(Path.GetTempPath(), $"orb-{Guid.NewGuid():N}.json");
        try
        {
            Assert.True(JsonStore.Save(path, new OrbSettings { Diameter = 60, Pinned = [new("id", "Name")] }));
            var loaded = JsonStore.Load<OrbSettings>(path);
            Assert.Equal(60, loaded.Diameter);
            Assert.Equal("Name", loaded.Pinned.Single().Name);

            File.WriteAllText(path, "{ not json");
            Assert.Equal(48, JsonStore.Load<OrbSettings>(path).Diameter);
            Assert.True(File.Exists(path + ".bad"));
        }
        finally
        {
            File.Delete(path);
            File.Delete(path + ".bad");
        }
    }
}

public class StateMachineTests
{
    [Fact]
    public void Click_toggles_and_dismiss_closes()
    {
        var m = new OrbStateMachine();
        m.Fire(OrbTrigger.Click);
        Assert.Equal(OrbState.Expanded, m.State);
        m.Fire(OrbTrigger.QueryEntered);
        Assert.Equal(OrbState.Searching, m.State);
        m.Fire(OrbTrigger.Dismiss);
        Assert.Equal(OrbState.Collapsed, m.State);
    }

    [Fact]
    public void Hotkey_opens_search_without_a_click() =>
        Assert.Equal(OrbState.Searching, OrbStateMachine.Next(OrbState.Collapsed, OrbTrigger.SearchHotkey));

    [Fact]
    public void Drag_never_ends_expanded()
    {
        var m = new OrbStateMachine();
        m.Fire(OrbTrigger.DragStart);
        m.Fire(OrbTrigger.Click);
        m.Fire(OrbTrigger.DragEnd);
        Assert.Equal(OrbState.Collapsed, m.State);
    }

    [Fact]
    public void Only_game_exit_leaves_gaming_hidden()
    {
        foreach (var trigger in Enum.GetValues<OrbTrigger>().Where(t => t != OrbTrigger.GameExited))
            Assert.Equal(OrbState.GamingHidden, OrbStateMachine.Next(OrbState.GamingHidden, trigger));
        Assert.Equal(OrbState.Collapsed, OrbStateMachine.Next(OrbState.GamingHidden, OrbTrigger.GameExited));
    }
}

public class InputTests
{
    [Fact]
    public void Jitter_is_a_click()
    {
        var d = new ClickDragDetector();
        d.Down(new(10, 10), 4);
        Assert.False(d.Move(new(14, 6)));
        Assert.Equal(PressResult.Click, d.Up());
    }

    [Fact]
    public void Movement_past_threshold_is_a_drag_even_if_it_returns()
    {
        var d = new ClickDragDetector();
        d.Down(new(10, 10), 4);
        Assert.True(d.Move(new(15, 10)));
        Assert.False(d.Move(new(10, 10)));
        Assert.Equal(PressResult.DragEnd, d.Up());
    }

    [Theory]
    [InlineData("Ctrl+Alt+Space")]
    [InlineData("alt+shift+f5")]
    [InlineData("Ctrl+Alt+1")]
    public void Accepts_ordinary_shortcuts(string text) => Assert.True(HotkeyGesture.TryParse(text, out _));

    [Theory]
    [InlineData("Win+1")]
    [InlineData("Win+Shift+1")]
    [InlineData("Ctrl+Win+2")]
    [InlineData("Alt+Tab")]
    [InlineData("Ctrl+Esc")]
    [InlineData("Shift+A")]
    [InlineData("A")]
    [InlineData("")]
    public void Rejects_windows_and_system_shortcuts(string text) => Assert.False(HotkeyGesture.TryParse(text, out _));
}

public class LayoutTests
{
    private static readonly MonitorArea Primary = new("A", new(0, 0, 1920, 1080), new(0, 0, 1920, 1040), true);
    private static readonly MonitorArea Left = new("B", new(-2560, -200, 2560, 1440), new(-2560, -200, 2560, 1400), false, 1.5);
    private static readonly MonitorArea[] Both = [Primary, Left];

    [Fact]
    public void Negative_coordinates_are_valid_positions()
    {
        var orb = new RectI(-2000, -100, 48, 48);
        Assert.Equal(orb, OrbPlacement.Clamp(orb, Both));
    }

    [Theory]
    [InlineData(5000, 500, 1872, 500)]
    [InlineData(900, 2000, 900, 992)]
    [InlineData(-9000, 0, -2560, 0)]
    public void Cannot_leave_the_desktop(int x, int y, int expectedX, int expectedY) =>
        Assert.Equal(new RectI(expectedX, expectedY, 48, 48), OrbPlacement.Clamp(new(x, y, 48, 48), Both));

    [Fact]
    public void Snapping_is_opt_in_and_corner_mode_needs_both_edges()
    {
        var area = Primary.WorkArea;
        var nearLeft = new RectI(10, 500, 48, 48);
        var nearCorner = new RectI(10, 12, 48, 48);
        Assert.Equal(nearLeft, OrbPlacement.Snap(nearLeft, area, false, false, 24));
        Assert.Equal(0, OrbPlacement.Snap(nearLeft, area, true, false, 24).X);
        Assert.Equal(nearLeft, OrbPlacement.Snap(nearLeft, area, false, true, 24));
        Assert.Equal(new RectI(0, 0, 48, 48), OrbPlacement.Snap(nearCorner, area, false, true, 24));
    }

    [Theory]
    [InlineData(0, 0, PanelDirection.Right)]
    [InlineData(1872, 992, PanelDirection.Left)]
    [InlineData(1872, 0, PanelDirection.Left)]
    [InlineData(0, 992, PanelDirection.Right)]
    public void Panel_opens_towards_free_space_and_stays_visible(int x, int y, PanelDirection direction)
    {
        var (rect, actual) = PanelPlacement.Place(new(x, y, 48, 48), new(380, 540), Primary.WorkArea, 8);
        Assert.Equal(direction, actual);
        Assert.Equal(rect, rect.ClampInto(Primary.WorkArea));
    }

    [Fact]
    public void Panel_shrinks_to_a_tiny_work_area()
    {
        var work = new RectI(0, 0, 300, 400);
        var (rect, _) = PanelPlacement.Place(new(100, 100, 48, 48), new(380, 540), work, 8);
        Assert.Equal(work, rect);
    }

    [Fact]
    public void Each_monitor_keeps_its_own_position_across_a_restart()
    {
        var book = new PositionBook();
        var onPrimary = new RectI(300, 200, 48, 48);
        var onLeft = new RectI(-1500, 900, 72, 72);
        book.Record(Primary, onPrimary);
        book.Record(Left, onLeft);

        var path = Path.Combine(Path.GetTempPath(), $"orb-{Guid.NewGuid():N}.json");
        try
        {
            JsonStore.Save(path, book);
            var loaded = JsonStore.Load<PositionBook>(path);
            Assert.Equal(onLeft, loaded.Resolve(loaded.Choose(Both), 48));
            // Second monitor unplugged: the primary's own position comes back.
            Assert.Equal(onPrimary, loaded.Resolve(loaded.Choose([Primary]), 48));
        }
        finally { File.Delete(path); }
    }

    [Fact]
    public void Default_position_is_not_at_the_bottom()
    {
        var rect = new PositionBook().Resolve(Primary, 48);
        Assert.InRange(rect.Center.Y, 500, 540);
    }
}

public class SearchTests
{
    private sealed class Fixed(params SearchItem[] items) : ISearchProvider
    {
        public IReadOnlyList<SearchItem> GetItems() => items;
    }

    private static SearchItem Item(string key, string title, ItemKind kind) => new() { Key = key, Title = title, Kind = kind };

    [Theory]
    [InlineData("vsc", "Visual Studio Code")]
    [InlineData("stu code", "Visual Studio Code")]
    [InlineData("ntpd", "Notepad")]
    [InlineData("cai dat", "Cài đặt")]
    public void Fuzzy_matches(string query, string text) => Assert.NotNull(FuzzyMatcher.Score(query, text));

    [Fact]
    public void Non_matches_are_rejected() => Assert.Null(FuzzyMatcher.Score("xyz", "Notepad"));

    [Fact]
    public void Prefix_beats_scattered_letters() =>
        Assert.True(FuzzyMatcher.Score("note", "Notepad") > FuzzyMatcher.Score("note", "Network Tools Extra"));

    [Fact]
    public void Running_copy_wins_over_installed_and_appears_once()
    {
        var results = SearchEngine.Search("note", [
            new Fixed(Item("app:n", "Notepad", ItemKind.Installed)),
            new Fixed(Item("app:n", "Notepad", ItemKind.Running)),
        ]);
        Assert.Equal(ItemKind.Running, Assert.Single(results).Kind);
    }
}

public class PolicyTests
{
    [Theory]
    [InlineData(true, false, 1, ActiveClickBehavior.Minimize, WindowAction.Restore)]
    [InlineData(false, false, 1, ActiveClickBehavior.Minimize, WindowAction.Activate)]
    [InlineData(false, true, 1, ActiveClickBehavior.Minimize, WindowAction.Minimize)]
    [InlineData(false, true, 1, ActiveClickBehavior.DoNothing, WindowAction.None)]
    [InlineData(false, true, 3, ActiveClickBehavior.CycleWindows, WindowAction.Cycle)]
    public void Activation(bool minimized, bool active, int count, ActiveClickBehavior behavior, WindowAction expected) =>
        Assert.Equal(expected, ActivationPolicy.Decide(minimized, active, count, behavior));

    private static ForegroundInfo Info(bool covers = true, bool maximized = false, bool shell = false,
        string process = "game", bool exclusive = false) => new(covers, maximized, shell, process, exclusive);

    [Fact]
    public void Game_detection()
    {
        var s = new OrbSettings();
        Assert.True(GamePolicy.IsProtected(Info(), s));
        Assert.True(GamePolicy.IsProtected(Info(covers: false, exclusive: true), s));
        Assert.False(GamePolicy.IsProtected(Info(covers: false), s));
        Assert.False(GamePolicy.IsProtected(Info(maximized: true), s));
        Assert.False(GamePolicy.IsProtected(Info(shell: true), s));
        Assert.False(GamePolicy.IsProtected(Info(process: "explorer"), s));

        s.IgnoredProcesses = ["vlc.exe"];
        Assert.False(GamePolicy.IsProtected(Info(process: "vlc"), s));

        s.Detection = FullscreenDetection.GamesOnly;
        Assert.False(GamePolicy.IsProtected(Info(), s));
        s.GameProcesses = ["game.exe"];
        Assert.True(GamePolicy.IsProtected(Info(), s));
    }

    [Fact]
    public void Orb_stays_hidden_while_the_game_is_still_under_it()
    {
        Assert.True(GamePolicy.ShouldHide(true, false, false, false));
        Assert.True(GamePolicy.ShouldHide(false, true, orbOnGameMonitor: true, foregroundOnGameMonitor: false));
        Assert.False(GamePolicy.ShouldHide(false, true, orbOnGameMonitor: false, foregroundOnGameMonitor: false));
        Assert.False(GamePolicy.ShouldHide(false, true, orbOnGameMonitor: true, foregroundOnGameMonitor: true));
    }

    [Fact]
    public void Recent_list_is_most_recent_first_and_bounded()
    {
        var list = new RecentList();
        for (var i = 0; i < 20; i++) list.Touch(new($"k{i}", "n", "t"));
        list.Touch(new("k15", "n", "t"));
        Assert.Equal(RecentList.Capacity, list.Items.Count);
        Assert.Equal("k15", list.Items[0].Key);
        Assert.Single(list.Items, x => x.Key == "k15");
    }
}
