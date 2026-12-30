using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;

namespace OrbTaskbar;

/// <summary>
/// `--selftest &lt;dir&gt;` drives the real windows without synthesising global mouse or keyboard input.
/// Run it twice with the same --data-dir to check that the position survives a restart.
/// </summary>
internal static class SelfTest
{
    public static async Task<int> RunAsync(OrbController app, string output)
    {
        Directory.CreateDirectory(output);
        var report = new StringBuilder();
        var failures = 0;

        void Check(string name, bool ok, string detail = "")
        {
            if (!ok) failures++;
            report.AppendLine($"{(ok ? "PASS" : "FAIL")}  {name}{(detail.Length > 0 ? "  [" + detail + "]" : "")}");
        }

        static Task Pause() => Task.Delay(400);

        try
        {
            var expectedPath = Path.Combine(output, "expected-position.txt");
            await Pause();
            var rect = app.OrbRect();
            var scale = VisualTreeHelper.GetDpi(app.Orb).DpiScaleX;
            var expectedSize = (int)Math.Round(app.Settings.Diameter * scale);

            if (File.Exists(expectedPath))
            {
                var saved = File.ReadAllText(expectedPath);
                var now = $"{rect.X},{rect.Y}";
                Check("Position restored after restart", saved == now, $"saved {saved}, restored {now}");
                File.Delete(expectedPath);
            }

            Check("Orb diameter", rect.Width == expectedSize && rect.Height == expectedSize,
                $"{rect.Width}x{rect.Height}px at scale {scale}, setting {app.Settings.Diameter}");
            Check("Drawn orb matches diameter",
                app.Orb.VisualSize == new Size(app.Settings.Diameter, app.Settings.Diameter), $"{app.Orb.VisualSize}");

            var original = app.Settings.Diameter;
            foreach (var diameter in new[] { 32, 80, original })
            {
                app.Settings.Diameter = diameter;
                app.ApplySettings();
                app.RestorePosition();
                await Pause();
                var resized = app.OrbRect();
                Check($"Resize to {diameter}px",
                    resized.Width == (int)Math.Round(diameter * scale) && resized.Height == resized.Width
                    && app.Orb.VisualSize == new Size(diameter, diameter), $"window {resized.Width}x{resized.Height}, drawn {app.Orb.VisualSize}");
            }
            rect = app.OrbRect();

            Check("Background alpha matches opacity",
                app.Orb.BackgroundAlpha == (byte)Math.Round(255 * app.Settings.BackgroundOpacity), $"{app.Orb.BackgroundAlpha}");
            var ex = (long)Native.GetWindowLongPtr(app.Orb.Handle, Native.GWL_EXSTYLE);
            Check("Orb is a non-activating tool window",
                (ex & Native.WS_EX_TOOLWINDOW) != 0 && (ex & Native.WS_EX_NOACTIVATE) != 0);
            Check("Starts collapsed, panel not created", app.State == OrbState.Collapsed && app.Panel is null);
            Check("Search hotkey registered", app.HotkeyProblem is null, app.HotkeyProblem ?? app.Settings.SearchHotkey);
            Save(app.Orb, Path.Combine(output, "orb.png"));

            var point = rect.Center;
            app.Orb.Press(point);
            app.Orb.MoveTo(point with { X = point.X + 2 });
            app.Orb.Release();
            await Pause();
            Check("Click with small jitter expands", app.State == OrbState.Expanded && app.Panel!.IsVisible);
            Save(app.Panel!, Path.Combine(output, "panel.png"));

            var panel = app.Panel!;
            Native.GetWindowRect(panel.Handle, out var panelRect);
            var work = MonitorArea.Nearest(Services.Displays.All(), rect.Center).WorkArea;
            var p = panelRect.ToRectI();
            Check("Panel inside work area",
                p.X >= work.X && p.Y >= work.Y && p.Right <= work.Right && p.Bottom <= work.Bottom, $"{p} in {work}");

            panel.HandleKey(Key.Escape);
            await Pause();
            Check("Escape closes", app.State == OrbState.Collapsed && !panel.IsVisible);

            app.OpenSearch();
            await Pause();
            Check("Hotkey action opens search", app.State == OrbState.Searching && panel.IsVisible);
            Check("Search box has focus", panel.SearchBox.IsKeyboardFocused,
                FocusManager.GetFocusedElement(panel) == panel.SearchBox ? "logical focus set" : "no logical focus");

            panel.SearchBox.Text = "task man";
            await Pause();
            Check("Fuzzy search finds Task Manager", panel.Rows.Any(r => r.Title.Contains("Task Manager", StringComparison.OrdinalIgnoreCase)),
                string.Join("; ", panel.Rows.Take(4).Select(r => r.Title)));
            Save(panel, Path.Combine(output, "search.png"));
            panel.HandleKey(Key.Escape);
            await Pause();

            var hotkeys = app.RegisteredHotkeys;
            app.OpenSearch();
            app.OnGame(true);
            await Pause();
            Check("Game mode hides orb and panel",
                app.State == OrbState.GamingHidden && !app.Orb.IsVisible && !panel.IsVisible);
            Check("Game mode releases hotkeys", app.RegisteredHotkeys == 0);
            app.OpenSearch();
            Check("Search ignored during game", app.State == OrbState.GamingHidden && !panel.IsVisible);
            app.OnGame(false);
            await Pause();
            Check("Game exit restores orb, place, size and hotkeys",
                app.Orb.IsVisible && app.OrbRect() == rect && app.RegisteredHotkeys == hotkeys, $"{app.OrbRect()}");

            // Drag inward from wherever the orb is, so the clamp cannot hide a wrong offset.
            var before = app.OrbRect();
            var start = before.Center;
            var area = MonitorArea.Nearest(Services.Displays.All(), start).WorkArea;
            var target = new PointI(start.X + (start.X > area.Center.X ? -200 : 200),
                start.Y + (start.Y > area.Center.Y ? -100 : 100));
            app.Orb.Press(start);
            app.Orb.MoveTo(target);
            Check("Movement past threshold starts a drag", app.State == OrbState.Dragging);
            app.Orb.Release();
            await Pause();
            var dragged = app.OrbRect();
            Check("Drag moves the orb by the pointer delta without opening it",
                app.State == OrbState.Collapsed && !panel.IsVisible
                && Math.Abs(dragged.X - before.X - (target.X - start.X)) <= 1
                && Math.Abs(dragged.Y - before.Y - (target.Y - start.Y)) <= 1, $"{start} -> {dragged.Center}, pointer {target}");
            File.WriteAllText(expectedPath, $"{dragged.X},{dragged.Y}");

            app.OpenSettings();
            await Pause();
            var settings = Application.Current.Windows.OfType<Ui.SettingsWindow>().SingleOrDefault();
            Check("Settings window opens", settings is { IsVisible: true });
            settings?.Close();
        }
        catch (Exception e)
        {
            Check("Self-test crashed", false, e.ToString());
        }

        File.WriteAllText(Path.Combine(output, "results.txt"), report.ToString());
        return failures == 0 ? 0 : 1;
    }

    // Renders our own visual tree only; the screen is never captured.
    private static void Save(Window window, string path)
    {
        window.UpdateLayout();
        var dpi = VisualTreeHelper.GetDpi(window);
        var bitmap = new RenderTargetBitmap((int)Math.Ceiling(window.ActualWidth * dpi.DpiScaleX),
            (int)Math.Ceiling(window.ActualHeight * dpi.DpiScaleY), dpi.PixelsPerInchX, dpi.PixelsPerInchY, PixelFormats.Pbgra32);
        bitmap.Render((Visual)window.Content);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var stream = File.Create(path);
        encoder.Save(stream);
    }
}
