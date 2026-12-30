namespace OrbTaskbar.Core;

public enum AnimationProfile { Subtle, Static }
public enum ActiveClickBehavior { Minimize, DoNothing, CycleWindows }
public enum GamingBehavior { HideCompletely, StayVisible }
public enum FullscreenDetection { AnyFullscreen, GamesOnly }

public sealed record PinnedApp(string Id, string Name);
public sealed record CustomCommand(string Name, string Path, string Arguments = "");

public sealed class OrbSettings
{
    public const int DefaultDiameter = 48, MinDiameter = 32, MaxDiameter = 80;
    public const double DefaultOpacity = 0.80, MinOpacity = 0.20, MaxOpacity = 1.0;
    public const string DefaultSearchHotkey = "Ctrl+Alt+Space";

    public int Diameter { get; set; } = DefaultDiameter;
    public double BackgroundOpacity { get; set; } = DefaultOpacity;
    public AnimationProfile Animation { get; set; } = AnimationProfile.Subtle;
    public bool ReducedMotion { get; set; }
    public string BackgroundColor { get; set; } = "#16181D";
    public string AccentColor { get; set; } = "#7AA2F7";
    public bool SnapToEdges { get; set; }
    public bool SnapToCorners { get; set; }
    public int SnapDistance { get; set; } = 24;
    public ActiveClickBehavior ActiveClick { get; set; } = ActiveClickBehavior.Minimize;
    public GamingBehavior Gaming { get; set; } = GamingBehavior.HideCompletely;
    public FullscreenDetection Detection { get; set; } = FullscreenDetection.AnyFullscreen;
    public List<string> GameProcesses { get; set; } = [];
    public List<string> IgnoredProcesses { get; set; } = [];
    public string SearchHotkey { get; set; } = DefaultSearchHotkey;
    public bool PinnedHotkeysEnabled { get; set; }
    public string PinnedHotkeyModifiers { get; set; } = "Ctrl+Alt";
    public bool FileSearchEnabled { get; set; }
    public List<PinnedApp> Pinned { get; set; } = [];
    public List<CustomCommand> Commands { get; set; } = [];

    /// <summary>Repairs out-of-range or missing values (hand-edited or older files).</summary>
    public OrbSettings Normalize()
    {
        Diameter = Math.Clamp(Diameter, MinDiameter, MaxDiameter);
        BackgroundOpacity = double.IsFinite(BackgroundOpacity)
            ? Math.Clamp(BackgroundOpacity, MinOpacity, MaxOpacity) : DefaultOpacity;
        SnapDistance = Math.Clamp(SnapDistance, 4, 100);
        if (!HotkeyGesture.TryParse(SearchHotkey, out _)) SearchHotkey = DefaultSearchHotkey;
        if (!HotkeyGesture.TryParse(PinnedHotkeyModifiers + "+1", out _)) PinnedHotkeyModifiers = "Ctrl+Alt";
        BackgroundColor ??= "#16181D";
        AccentColor ??= "#7AA2F7";
        GameProcesses ??= [];
        IgnoredProcesses ??= [];
        Pinned ??= [];
        Commands ??= [];
        return this;
    }
}
