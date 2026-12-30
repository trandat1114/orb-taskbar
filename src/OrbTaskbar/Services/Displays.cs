using System.Runtime.InteropServices;
using OrbTaskbar.Core;
using OrbTaskbar.Interop;

namespace OrbTaskbar.Services;

internal static class Displays
{
    public static List<MonitorArea> All()
    {
        var result = new List<MonitorArea>();
        Native.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (monitor, _, _, _) =>
        {
            if (Describe(monitor) is { } area) result.Add(area);
            return true;
        }, IntPtr.Zero);
        return result;
    }

    public static MonitorArea? OfWindow(IntPtr hwnd) => Describe(Native.MonitorFromWindow(hwnd, 2 /* nearest */));

    private static MonitorArea? Describe(IntPtr monitor)
    {
        var info = new Native.MONITORINFOEX { cbSize = Marshal.SizeOf<Native.MONITORINFOEX>() };
        if (!Native.GetMonitorInfo(monitor, ref info)) return null;

        // The interface id survives reboots and re-ordering better than \\.\DISPLAYn.
        var device = new Native.DISPLAY_DEVICE { cb = Marshal.SizeOf<Native.DISPLAY_DEVICE>() };
        var id = Native.EnumDisplayDevices(info.szDevice, 0, ref device, 1) && !string.IsNullOrEmpty(device.DeviceID)
            ? device.DeviceID : info.szDevice;

        var scale = Native.GetDpiForMonitor(monitor, 0, out var dpi, out _) == 0 ? dpi / 96.0 : 1.0;
        return new(id, info.rcMonitor.ToRectI(), info.rcWork.ToRectI(), (info.dwFlags & 1) != 0, scale);
    }
}
