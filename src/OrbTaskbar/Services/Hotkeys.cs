using System.Windows.Interop;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

/// <summary>RegisterHotKey only: no keyboard hook, so no input is ever intercepted.</summary>
internal sealed class Hotkeys : IDisposable
{
    private readonly HwndSource _sink = new(new HwndSourceParameters("OrbTaskbar.Hotkeys") { WindowStyle = 0 });
    private readonly Dictionary<int, Action> _actions = [];
    private int _nextId;

    public Hotkeys() => _sink.AddHook(WndProc);

    public int Count => _actions.Count;

    public bool Register(HotkeyGesture gesture, Action action)
    {
        var id = ++_nextId;
        // HotkeyModifiers values match MOD_ALT/CONTROL/SHIFT; 0x4000 = MOD_NOREPEAT.
        if (!Native.RegisterHotKey(_sink.Handle, id, (uint)gesture.Modifiers | 0x4000, (uint)gesture.VirtualKey))
            return false;
        _actions[id] = action;
        return true;
    }

    public void UnregisterAll()
    {
        foreach (var id in _actions.Keys) Native.UnregisterHotKey(_sink.Handle, id);
        _actions.Clear();
    }

    private IntPtr WndProc(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (message == Native.WM_HOTKEY && _actions.TryGetValue((int)wParam, out var action))
        {
            handled = true;
            action();
        }
        return IntPtr.Zero;
    }

    public void Dispose()
    {
        UnregisterAll();
        _sink.Dispose();
    }
}
