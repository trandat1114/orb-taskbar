using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Ui;

/// <summary>
/// The collapsed orb: a static, non-activating circle. It has no hover handlers at all, so hover
/// can neither expand it nor cause it to redraw.
/// </summary>
internal sealed class OrbWindow : Window
{
    private readonly Ellipse _background = new();
    private readonly ScaleTransform _scale = new(1, 1);
    private readonly ClickDragDetector _detector = new();
    private readonly Ellipse _ring = new() { StrokeThickness = 2, Margin = new Thickness(0) };
    private readonly Ellipse _dot = new();
    // Sized explicitly: WPF would otherwise lay the content out at the system minimum window width.
    private readonly Grid _root = new() { HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top };

    public IntPtr Handle { get; }
    public bool Animate { get; set; } = true;

    public event Action? Clicked;
    public event Action<PointI>? DragStarted;
    public event Action<PointI>? Dragged;
    public event Action? DragEnded;
    public event Action? MenuRequested;
    public event Action? DisplaysChanged;

    public OrbWindow()
    {
        Title = "Orb";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        WindowStartupLocation = WindowStartupLocation.Manual;
        UseLayoutRounding = true;

        _ring.HorizontalAlignment = _dot.HorizontalAlignment = HorizontalAlignment.Center;
        _ring.VerticalAlignment = _dot.VerticalAlignment = VerticalAlignment.Center;
        var root = _root;
        root.RenderTransform = _scale;
        root.RenderTransformOrigin = new Point(0.5, 0.5);
        root.Children.Add(_background);
        root.Children.Add(_ring);
        root.Children.Add(_dot);
        Content = root;

        var helper = new WindowInteropHelper(this);
        Handle = helper.EnsureHandle();
        var ex = (long)Native.GetWindowLongPtr(Handle, Native.GWL_EXSTYLE);
        Native.SetWindowLongPtr(Handle, Native.GWL_EXSTYLE,
            (IntPtr)(ex | Native.WS_EX_TOOLWINDOW | Native.WS_EX_NOACTIVATE));
        HwndSource.FromHwnd(Handle)!.AddHook(WndProc);
    }

    public byte BackgroundAlpha => ((SolidColorBrush)_background.Fill).Color.A;
    public Size VisualSize => new(_root.ActualWidth, _root.ActualHeight);

    public void Apply(OrbSettings settings)
    {
        Width = Height = _root.Width = _root.Height = settings.Diameter;
        _background.Fill = Theme.Brush(settings.BackgroundColor, settings.BackgroundOpacity);
        _background.Stroke = Theme.Frozen(Color.FromArgb(0x38, 255, 255, 255));
        _background.StrokeThickness = 1;
        _ring.Width = _ring.Height = settings.Diameter * 0.42;
        _ring.Stroke = Theme.Brush(settings.AccentColor, 1);
        _dot.Width = _dot.Height = settings.Diameter * 0.12;
        _dot.Fill = _ring.Stroke;
    }

    // Press and Release take explicit points so the click/drag path can be exercised without a mouse.
    public void Press(PointI point)
    {
        var scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        _origin = point;
        _detector.Down(point, (int)Math.Round(SystemParameters.MinimumHorizontalDragDistance * scale));
        Pulse(0.92);
    }

    public void MoveTo(PointI point)
    {
        if (!_detector.IsPressed) return;
        if (_detector.Move(point))
        {
            Pulse(1);
            DragStarted?.Invoke(_origin);
        }
        if (_detector.IsDragging) Dragged?.Invoke(point);
    }

    public void Release()
    {
        var result = _detector.Up();
        Pulse(1);
        if (result == PressResult.Click) Clicked?.Invoke();
        else if (result == PressResult.DragEnd) DragEnded?.Invoke();
    }

    private PointI _origin;

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        CaptureMouse();
        Press(Native.Cursor());
        e.Handled = true;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (_detector.IsPressed) MoveTo(Native.Cursor());
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (!_detector.IsPressed) return;
        Release();
        ReleaseMouseCapture();
        e.Handled = true;
    }

    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        if (!_detector.IsPressed) return;
        // Capture was taken away: finish a drag, but never treat it as a click.
        var dragging = _detector.IsDragging;
        _detector.Up();
        Pulse(1);
        if (dragging) DragEnded?.Invoke();
    }

    protected override void OnMouseRightButtonUp(MouseButtonEventArgs e)
    {
        MenuRequested?.Invoke();
        e.Handled = true;
    }

    private void Pulse(double to)
    {
        if (!Animate || _scale.ScaleX == to && !_scale.HasAnimatedProperties)
        {
            _scale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
            _scale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
            _scale.ScaleX = _scale.ScaleY = 1;
            return;
        }
        var animation = new DoubleAnimation(to, TimeSpan.FromMilliseconds(100));
        _scale.BeginAnimation(ScaleTransform.ScaleXProperty, animation);
        _scale.BeginAnimation(ScaleTransform.ScaleYProperty, animation);
    }

    private IntPtr WndProc(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        switch (message)
        {
            case Native.WM_MOUSEACTIVATE:
                handled = true;
                return Native.MA_NOACTIVATE;
            case 0x24: // WM_GETMINMAXINFO: allow windows smaller than the system minimum
                Marshal.WriteInt32(lParam, 24, 1);
                Marshal.WriteInt32(lParam, 28, 1);
                handled = true;
                break;
            case Native.WM_DISPLAYCHANGE:
            case Native.WM_SETTINGCHANGE when (int)wParam == Native.SPI_SETWORKAREA:
                Dispatcher.BeginInvoke(() => DisplaysChanged?.Invoke());
                break;
        }
        return IntPtr.Zero;
    }
}

internal static class Theme
{
    public static SolidColorBrush Frozen(Color color)
    {
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        return brush;
    }

    public static SolidColorBrush Brush(string hex, double opacity)
    {
        Color color;
        try { color = (Color)ColorConverter.ConvertFromString(hex); }
        catch (FormatException) { color = Color.FromRgb(0x16, 0x18, 0x1D); }
        color.A = (byte)Math.Round(255 * opacity);
        return Frozen(color);
    }
}
