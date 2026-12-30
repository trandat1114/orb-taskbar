using System.IO;
using System.Windows;
using OrbTaskbar.Services;

namespace OrbTaskbar;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        string? Option(string name) => Array.IndexOf(args, name) is var i and >= 0 && i + 1 < args.Length ? args[i + 1] : null;

        var data = Path.GetFullPath(Option("--data-dir")
            ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "OrbTaskbar"));
        Directory.CreateDirectory(data);
        Log.Path = Path.Combine(data, "log.txt");

        // One instance per data directory; launching again brings a hidden orb back.
        var name = "Local\\OrbTaskbar." + Convert.ToHexString(
            System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(data.ToUpperInvariant())))[..16];
        using var mutex = new Mutex(true, name, out var first);
        using var show = new EventWaitHandle(false, EventResetMode.AutoReset, name + ".show");
        if (!first)
        {
            show.Set();
            return 0;
        }

        var application = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        application.DispatcherUnhandledException += (_, e) =>
        {
            Log.Write("Unhandled", e.Exception);
            e.Handled = true;
        };

        using var controller = new OrbController(data) { KeepPanelOpen = args.Contains("--keep-expanded") };
        var registration = ThreadPool.RegisterWaitForSingleObject(show,
            (_, _) => application.Dispatcher.BeginInvoke(controller.ShowOrb), null, Timeout.Infinite, false);

        var exitCode = 0;
        application.Startup += (_, _) =>
        {
            controller.Start();
            if (controller.KeepPanelOpen) controller.OpenSearch();
            if (Option("--selftest") is { } output)
                application.Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.ApplicationIdle,
                    async () =>
                    {
                        exitCode = await SelfTest.RunAsync(controller, Path.GetFullPath(output));
                        application.Shutdown();
                    });
        };
        application.Run();
        registration.Unregister(null);
        return exitCode;
    }
}
