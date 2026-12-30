using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

/// <summary>An out-of-context WinEvent hook. Callbacks arrive on the creating (UI) thread; no polling.</summary>
internal sealed class WinEventHook : IDisposable
{
    private readonly Native.WinEventProc _proc; // kept alive for the native side
    private IntPtr _hook;

    public WinEventHook(uint min, uint max, Action<uint, IntPtr, int> handler, uint processId = 0)
    {
        _proc = (_, evt, hwnd, idObject, idChild, _, _) =>
        {
            if (hwnd != IntPtr.Zero && idChild == 0) handler(evt, hwnd, idObject);
        };
        _hook = Native.SetWinEventHook(min, max, IntPtr.Zero, _proc, processId, 0, Native.WINEVENT_SKIPOWNPROCESS);
    }

    public void Dispose()
    {
        if (_hook != IntPtr.Zero) Native.UnhookWinEvent(_hook);
        _hook = IntPtr.Zero;
    }
}
