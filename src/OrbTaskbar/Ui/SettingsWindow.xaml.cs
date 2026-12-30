using System.Windows;
using System.Windows.Controls;
using OrbTaskbar.Core;

namespace OrbTaskbar.Ui;

public partial class SettingsWindow : Window
{
    private readonly OrbSettings _current;

    public event Action<OrbSettings>? Saved;

    public SettingsWindow(OrbSettings current)
    {
        _current = current;
        InitializeComponent();
        Load(current);
        SaveButton.Click += (_, _) => Save();
        CancelButton.Click += (_, _) => Close();
        // Restores the baseline look and behaviour; pins and commands are the user's data and stay.
        ResetButton.Click += (_, _) => Load(new OrbSettings { Pinned = current.Pinned, Commands = current.Commands });
    }

    private void Load(OrbSettings s)
    {
        Diameter.Value = s.Diameter;
        Opacity_.Value = Math.Round(s.BackgroundOpacity * 100);
        BackgroundColor.Text = s.BackgroundColor;
        AccentColor.Text = s.AccentColor;
        Choices(Animation, s.Animation, (AnimationProfile.Subtle, "Subtle"), (AnimationProfile.Static, "Completely static"));
        ReducedMotion.IsChecked = s.ReducedMotion;
        SnapEdges.IsChecked = s.SnapToEdges;
        SnapCorners.IsChecked = s.SnapToCorners;
        Choices(ActiveClick, s.ActiveClick, (ActiveClickBehavior.Minimize, "Minimize it"),
            (ActiveClickBehavior.DoNothing, "Do nothing"), (ActiveClickBehavior.CycleWindows, "Cycle its windows"));
        SearchHotkey.Text = s.SearchHotkey;
        PinnedHotkeys.IsChecked = s.PinnedHotkeysEnabled;
        PinnedModifiers.Text = s.PinnedHotkeyModifiers;
        Choices(Gaming, s.Gaming, (GamingBehavior.HideCompletely, "Hide the orb completely"),
            (GamingBehavior.StayVisible, "Keep the orb visible"));
        Choices(Detection, s.Detection, (FullscreenDetection.AnyFullscreen, "Any fullscreen application"),
            (FullscreenDetection.GamesOnly, "Exclusive fullscreen and listed games only"));
        GameProcesses.Text = string.Join(Environment.NewLine, s.GameProcesses);
        IgnoredProcesses.Text = string.Join(Environment.NewLine, s.IgnoredProcesses);
        FileSearch.IsChecked = s.FileSearchEnabled;
        Commands.Text = string.Join(Environment.NewLine,
            s.Commands.Select(c => $"{c.Name} | {c.Path} | {c.Arguments}".TrimEnd(' ', '|')));
    }

    private static void Choices<T>(ComboBox box, T selected, params (T Value, string Label)[] options)
    {
        box.ItemsSource = options.Select(o => new KeyValuePair<T, string>(o.Value, o.Label)).ToList();
        box.DisplayMemberPath = "Value";
        box.SelectedValuePath = "Key";
        box.SelectedValue = selected;
    }

    private static List<string> Lines(TextBox box) =>
        box.Text.Split('\n', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries).ToList();

    private void Save()
    {
        if (!HotkeyGesture.TryParse(SearchHotkey.Text, out _) || !HotkeyGesture.TryParse(PinnedModifiers.Text + "+1", out _))
        {
            MessageBox.Show(this, "Use Ctrl and/or Alt (optionally Shift) plus a key. Windows-key and system shortcuts are not allowed.",
                Title, MessageBoxButton.OK, MessageBoxImage.Warning);
            return;
        }

        var commands = Lines(Commands).Select(line => line.Split('|', 3, StringSplitOptions.TrimEntries))
            .Where(p => p.Length >= 2 && p[0].Length > 0 && p[1].Length > 0)
            .Select(p => new CustomCommand(p[0], p[1], p.Length > 2 ? p[2] : ""))
            .ToList();

        Saved?.Invoke(new OrbSettings
        {
            Diameter = (int)Diameter.Value,
            BackgroundOpacity = Opacity_.Value / 100,
            BackgroundColor = BackgroundColor.Text.Trim(),
            AccentColor = AccentColor.Text.Trim(),
            Animation = (AnimationProfile)Animation.SelectedValue,
            ReducedMotion = ReducedMotion.IsChecked == true,
            SnapToEdges = SnapEdges.IsChecked == true,
            SnapToCorners = SnapCorners.IsChecked == true,
            SnapDistance = _current.SnapDistance,
            ActiveClick = (ActiveClickBehavior)ActiveClick.SelectedValue,
            SearchHotkey = SearchHotkey.Text.Trim(),
            PinnedHotkeysEnabled = PinnedHotkeys.IsChecked == true,
            PinnedHotkeyModifiers = PinnedModifiers.Text.Trim(),
            Gaming = (GamingBehavior)Gaming.SelectedValue,
            Detection = (FullscreenDetection)Detection.SelectedValue,
            GameProcesses = Lines(GameProcesses),
            IgnoredProcesses = Lines(IgnoredProcesses),
            FileSearchEnabled = FileSearch.IsChecked == true,
            Commands = commands,
            Pinned = _current.Pinned,
        }.Normalize());
        Close();
    }
}
