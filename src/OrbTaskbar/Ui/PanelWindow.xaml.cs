using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;
using OrbTaskbar.Services;

namespace OrbTaskbar.Ui;

public sealed class Row(SearchItem item, string section) : INotifyPropertyChanged
{
    private static readonly FontFamily Symbols = new("Segoe Fluent Icons, Segoe MDL2 Assets");
    private static readonly FontFamily Letters = new("Segoe UI");
    private ImageSource? _icon;
    private bool _requested;
    private string? _override;

    public event PropertyChangedEventHandler? PropertyChanged;

    public SearchItem Item { get; } = item;
    public string Section { get; } = section;
    public string Title => Item.Title;
    public bool IsRunning => Item.IsRunning;
    public double IndicatorWidth => Item.IsActive ? 12 : 6;
    public string Glyph => Item.Glyph.Length > 0 ? Item.Glyph : _icon is not null || Item.Title.Length == 0 ? "" : Item.Title[..1];
    public FontFamily GlyphFont => Item.Glyph.Length > 0 ? Symbols : Letters;
    public string Subtitle => _override ?? Item.Subtitle;
    public Visibility SubtitleVisibility => Subtitle.Length == 0 ? Visibility.Collapsed : Visibility.Visible;

    public bool AwaitingConfirmation => _override is not null;

    public void AskConfirmation()
    {
        _override = "Press Enter again to confirm";
        Changed(nameof(Subtitle));
        Changed(nameof(SubtitleVisibility));
    }

    /// <summary>Loaded only when a row is actually realised on screen.</summary>
    public ImageSource? Icon
    {
        get
        {
            if (_requested || Item.IconSource is not { } source) return _icon;
            _requested = true;
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.Background, () =>
            {
                _icon = Icons.Get(source);
                Changed(nameof(Icon));
                Changed(nameof(Glyph));
            });
            return null;
        }
    }

    private void Changed(string name) => PropertyChanged?.Invoke(this, new(name));
}

public partial class PanelWindow : Window
{
    private OrbSettings _settings = new();

    public IntPtr Handle { get; }
    public Brush Accent { get; private set; } = Brushes.CornflowerBlue;
    public bool KeepOpen { get; set; }

    public event Action<string>? QueryChanged;
    public event Action<SearchItem>? Invoked;
    public event Action<SearchItem>? DrillRequested;
    public event Action? BackRequested;
    public event Action? DismissRequested;
    public Func<SearchItem, IReadOnlyList<(string Label, Action Run)>>? MenuFor;

    public PanelWindow()
    {
        InitializeComponent();
        DataContext = this;
        Handle = new WindowInteropHelper(this).EnsureHandle();
        var ex = (long)Native.GetWindowLongPtr(Handle, Native.GWL_EXSTYLE);
        Native.SetWindowLongPtr(Handle, Native.GWL_EXSTYLE, (IntPtr)(ex | Native.WS_EX_TOOLWINDOW));

        SearchBox.TextChanged += (_, _) =>
        {
            Placeholder.Visibility = SearchBox.Text.Length == 0 ? Visibility.Visible : Visibility.Hidden;
            QueryChanged?.Invoke(SearchBox.Text);
        };
        PreviewKeyDown += (_, e) => e.Handled = HandleKey(e.Key == Key.System ? e.SystemKey : e.Key);
        Deactivated += (_, _) =>
        {
            if (IsVisible && !KeepOpen) DismissRequested?.Invoke();
        };
        Results.PreviewMouseLeftButtonUp += (_, e) =>
        {
            if (RowAt(e.OriginalSource) is { } row) Invoke(row);
        };
        Results.PreviewMouseRightButtonUp += (_, e) =>
        {
            if (RowAt(e.OriginalSource) is not { } row) return;
            Results.SelectedItem = row;
            ShowMenu(row);
            e.Handled = true;
        };
    }

    public IReadOnlyList<Row> Rows { get; private set; } = [];

    public void Apply(OrbSettings settings)
    {
        _settings = settings;
        Width = 380;
        Root.Background = Theme.Brush(settings.BackgroundColor, settings.BackgroundOpacity);
        Accent = Theme.Brush(settings.AccentColor, 1);
        SearchFrame.BorderBrush = Accent; // the search box always owns keyboard focus
    }

    public void SetRows(IReadOnlyList<Row> rows, bool keepSelection = false)
    {
        var selected = keepSelection ? (Results.SelectedItem as Row)?.Item.Key : null;
        Rows = rows;
        var view = new ListCollectionView(rows.ToList());
        view.GroupDescriptions.Add(new PropertyGroupDescription(nameof(Row.Section)));
        Results.ItemsSource = view;
        Results.SelectedItem = rows.FirstOrDefault(r => r.Item.Key == selected) ?? rows.FirstOrDefault();
        if (Results.SelectedItem is not null) Results.ScrollIntoView(Results.SelectedItem);
    }

    public void ResetQuery()
    {
        if (SearchBox.Text.Length > 0) SearchBox.Clear();
    }

    /// <summary>Positions the panel beside the orb and gives the search box keyboard focus.</summary>
    public void Open(RectI orb, MonitorArea monitor, bool animate, bool reducedMotion)
    {
        var size = new SizeI((int)Math.Round(380 * monitor.Scale), (int)Math.Round(540 * monitor.Scale));
        var (rect, direction) = PanelPlacement.Place(orb, size, monitor.WorkArea, (int)Math.Round(8 * monitor.Scale));

        Move(rect); // first move lands on the target monitor so its DPI applies
        Height = rect.Height / monitor.Scale;
        Width = rect.Width / monitor.Scale;
        Animate(animate, reducedMotion, direction);
        Show();
        Move(rect);
        Activate();
        Native.SetForegroundWindow(Handle);
        FocusSearch();
        Dispatcher.BeginInvoke(DispatcherPriority.Input, FocusSearch);
    }

    public void FocusSearch()
    {
        SearchBox.Focus();
        Keyboard.Focus(SearchBox);
        SearchBox.SelectAll();
    }

    private void Move(RectI r) => Native.SetWindowPos(Handle, IntPtr.Zero, r.X, r.Y, 0, 0,
        Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);

    private void Animate(bool animate, bool reducedMotion, PanelDirection direction)
    {
        // Finite, one-shot animations handled by WPF's render thread; nothing loops.
        Root.BeginAnimation(OpacityProperty, null);
        RootScale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
        RootScale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
        if (!animate) return;

        var duration = TimeSpan.FromMilliseconds(reducedMotion ? 80 : 140);
        Root.BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, duration) { FillBehavior = FillBehavior.Stop });
        if (reducedMotion) return;

        Root.RenderTransformOrigin = direction switch
        {
            PanelDirection.Right => new(0, 0.1), PanelDirection.Left => new(1, 0.1),
            PanelDirection.Below => new(0.1, 0), _ => new(0.1, 1),
        };
        var grow = new DoubleAnimation(0.96, 1, duration)
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
            FillBehavior = FillBehavior.Stop,
        };
        RootScale.BeginAnimation(ScaleTransform.ScaleXProperty, grow);
        RootScale.BeginAnimation(ScaleTransform.ScaleYProperty, grow);
    }

    public bool HandleKey(Key key)
    {
        var row = Results.SelectedItem as Row;
        switch (key)
        {
            case Key.Escape: DismissRequested?.Invoke(); return true;
            case Key.Down: Select(1); return true;
            case Key.Up: Select(-1); return true;
            case Key.PageDown: Select(8); return true;
            case Key.PageUp: Select(-8); return true;
            case Key.Enter:
                if (row is not null) Invoke(row);
                return true;
            case Key.Right when row?.Item.Tag is AppRef { Windows.Count: > 1 } && row.Item.Kind != ItemKind.Window
                                && SearchBox.CaretIndex == SearchBox.Text.Length:
                DrillRequested?.Invoke(row.Item);
                return true;
            case Key.Left when SearchBox.Text.Length == 0:
                BackRequested?.Invoke();
                return true;
            case Key.Apps:
            case Key.F10 when Keyboard.Modifiers == ModifierKeys.Shift:
                if (row is not null) ShowMenu(row);
                return true;
            default: return false;
        }
    }

    private void Select(int delta)
    {
        if (Rows.Count == 0) return;
        var index = Results.SelectedItem is Row row ? Rows.ToList().IndexOf(row) : 0;
        index = Math.Abs(delta) == 1
            ? (index + delta + Rows.Count) % Rows.Count
            : Math.Clamp(index + delta, 0, Rows.Count - 1);
        Results.SelectedItem = Rows[index];
        Results.ScrollIntoView(Rows[index]);
    }

    private void Invoke(Row row)
    {
        if (row.Item.NeedsConfirmation && !row.AwaitingConfirmation)
        {
            Results.SelectedItem = row;
            row.AskConfirmation();
            return;
        }
        Invoked?.Invoke(row.Item);
    }

    private void ShowMenu(Row row)
    {
        var entries = MenuFor?.Invoke(row.Item);
        if (entries is null || entries.Count == 0) return;
        var menu = new ContextMenu
        {
            PlacementTarget = (UIElement?)Results.ItemContainerGenerator.ContainerFromItem(row) ?? Results,
            Placement = PlacementMode.Bottom,
        };
        foreach (var (label, run) in entries)
        {
            var item = new MenuItem { Header = label };
            item.Click += (_, _) => run();
            menu.Items.Add(item);
        }
        menu.Closed += (_, _) => FocusSearch();
        menu.IsOpen = true;
    }

    private Row? RowAt(object source) =>
        source is DependencyObject element && ItemsControl.ContainerFromElement(Results, element) is ListBoxItem item
            ? item.DataContext as Row : null;
}
