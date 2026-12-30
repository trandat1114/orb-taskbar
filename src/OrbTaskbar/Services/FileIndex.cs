using System.IO;

namespace OrbTaskbar.Services;

/// <summary>Optional, bounded index of Desktop, Documents and Downloads. No full-disk scan.</summary>
internal sealed class FileIndex
{
    private const int MaxFiles = 20_000, MaxDepth = 4;
    private DateTime _built = DateTime.MinValue;
    private Task? _task;

    public IReadOnlyList<string> Files { get; private set; } = [];

    public void RefreshIfStale(Action updated)
    {
        if (_task is { IsCompleted: false } || DateTime.UtcNow - _built < TimeSpan.FromMinutes(10)) return;
        var dispatcher = System.Windows.Threading.Dispatcher.CurrentDispatcher;
        _task = Task.Run(() =>
        {
            var files = Scan();
            dispatcher.BeginInvoke(() =>
            {
                Files = files;
                _built = DateTime.UtcNow;
                updated();
            });
        });
    }

    private static List<string> Scan()
    {
        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var options = new EnumerationOptions
        {
            RecurseSubdirectories = true,
            MaxRecursionDepth = MaxDepth,
            IgnoreInaccessible = true,
            AttributesToSkip = FileAttributes.Hidden | FileAttributes.System | FileAttributes.ReparsePoint,
        };
        var result = new List<string>();
        foreach (var root in new[]
        {
            Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
            Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
            Path.Combine(profile, "Downloads"),
        })
        {
            if (!Directory.Exists(root)) continue;
            try
            {
                result.AddRange(Directory.EnumerateFiles(root, "*", options)
                    .Where(f => !f.Contains(@"\node_modules\") && !f.Contains(@"\obj\") && !f.Contains(@"\bin\"))
                    .Take(MaxFiles - result.Count));
            }
            catch (IOException e) { Log.Write("File index", e); }
        }
        return result;
    }
}
