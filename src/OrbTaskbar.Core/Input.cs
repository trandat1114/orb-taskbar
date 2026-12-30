namespace OrbTaskbar.Core;

public enum PressResult { None, Click, DragEnd }

/// <summary>Separates a click from a drag by a movement threshold (physical pixels).</summary>
public sealed class ClickDragDetector
{
    private PointI _origin;
    private int _threshold;

    public bool IsPressed { get; private set; }
    public bool IsDragging { get; private set; }

    public void Down(PointI point, int threshold)
    {
        _origin = point;
        _threshold = Math.Max(1, threshold);
        IsPressed = true;
        IsDragging = false;
    }

    /// <summary>True exactly once: when this movement turns the press into a drag.</summary>
    public bool Move(PointI point)
    {
        if (!IsPressed || IsDragging) return false;
        if (Math.Abs(point.X - _origin.X) <= _threshold && Math.Abs(point.Y - _origin.Y) <= _threshold)
            return false;
        IsDragging = true;
        return true;
    }

    public PressResult Up()
    {
        var result = !IsPressed ? PressResult.None : IsDragging ? PressResult.DragEnd : PressResult.Click;
        IsPressed = IsDragging = false;
        return result;
    }
}

[Flags]
public enum HotkeyModifiers { None = 0, Alt = 1, Control = 2, Shift = 4 }

/// <summary>
/// A global shortcut. The Windows key is intentionally unrepresentable so the app can never
/// register over Win+Number, Win+T, Win+D, Win+E, Win+Tab and friends.
/// </summary>
public readonly record struct HotkeyGesture(HotkeyModifiers Modifiers, int VirtualKey)
{
    private static readonly Dictionary<string, int> Named = new(StringComparer.OrdinalIgnoreCase)
    {
        ["Space"] = 0x20, ["Tab"] = 0x09, ["Enter"] = 0x0D, ["Esc"] = 0x1B, ["Insert"] = 0x2D,
        ["Delete"] = 0x2E, ["Home"] = 0x24, ["End"] = 0x23, ["PageUp"] = 0x21, ["PageDown"] = 0x22,
        ["Left"] = 0x25, ["Up"] = 0x26, ["Right"] = 0x27, ["Down"] = 0x28, ["`"] = 0xC0,
    };

    public static bool TryParse(string? text, out HotkeyGesture gesture)
    {
        gesture = default;
        var parts = (text ?? "").Split('+', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length < 2) return false;

        var modifiers = HotkeyModifiers.None;
        foreach (var part in parts[..^1])
        {
            switch (part.ToLowerInvariant())
            {
                case "ctrl" or "control": modifiers |= HotkeyModifiers.Control; break;
                case "alt": modifiers |= HotkeyModifiers.Alt; break;
                case "shift": modifiers |= HotkeyModifiers.Shift; break;
                default: return false;
            }
        }
        if ((modifiers & (HotkeyModifiers.Control | HotkeyModifiers.Alt)) == 0) return false;

        var name = parts[^1];
        int key;
        if (name.Length == 1 && char.IsAsciiLetterOrDigit(name[0])) key = char.ToUpperInvariant(name[0]);
        else if (name.Length is 2 or 3 && name[0] is 'f' or 'F' && int.TryParse(name[1..], out var f) && f is >= 1 and <= 24)
            key = 0x70 + f - 1;
        else if (!Named.TryGetValue(name, out key)) return false;

        if (IsReserved(modifiers, key)) return false;
        gesture = new(modifiers, key);
        return true;
    }

    private static bool IsReserved(HotkeyModifiers m, int key)
    {
        bool alt = m.HasFlag(HotkeyModifiers.Alt), ctrl = m.HasFlag(HotkeyModifiers.Control);
        if (alt && key is 0x09 or 0x1B or 0x73) return true;       // Alt+Tab, Alt+Esc, Alt+F4
        if (ctrl && key == 0x1B) return true;                      // Ctrl+Esc, Ctrl+Shift+Esc
        if (ctrl && alt && key == 0x2E) return true;               // Ctrl+Alt+Del
        return false;
    }
}
