using System.Globalization;
using System.Text;

namespace OrbTaskbar.Core;

public static class FuzzyMatcher
{
    /// <summary>Lower-cases and strips diacritics so "cai dat" finds "Cài đặt".</summary>
    public static string Fold(string text)
    {
        var builder = new StringBuilder(text.Length);
        foreach (var c in text.Normalize(NormalizationForm.FormD))
        {
            if (CharUnicodeInfo.GetUnicodeCategory(c) == UnicodeCategory.NonSpacingMark) continue;
            builder.Append(c is 'đ' or 'Đ' ? 'd' : char.ToLowerInvariant(c));
        }
        return builder.ToString();
    }

    /// <summary>Both arguments must already be folded. Null means no match.</summary>
    public static int? ScoreFolded(string query, string text)
    {
        var total = 0;
        var any = false;
        foreach (var token in query.Split(' ', StringSplitOptions.RemoveEmptyEntries))
        {
            if (ScoreToken(token, text) is not { } score) return null;
            total += score;
            any = true;
        }
        return any ? total : null;
    }

    public static int? Score(string query, string text) => ScoreFolded(Fold(query), Fold(text));

    private static int? ScoreToken(string token, string text)
    {
        if (text == token) return 1000;
        var lengthPenalty = Math.Min(text.Length, 99);
        if (text.StartsWith(token, StringComparison.Ordinal)) return 900 - lengthPenalty;

        var index = text.IndexOf(token, StringComparison.Ordinal);
        if (index > 0 && !char.IsLetterOrDigit(text[index - 1])) return 700 - lengthPenalty;

        var initials = new string(text.Where((c, i) => char.IsLetterOrDigit(c) && (i == 0 || !char.IsLetterOrDigit(text[i - 1]))).ToArray());
        if (token.Length > 1 && initials.StartsWith(token, StringComparison.Ordinal)) return 600 - lengthPenalty;
        if (index >= 0) return 500 - lengthPenalty;
        if (token.Length < 2) return null;

        // Ordered subsequence; reward adjacency, penalise gaps.
        int position = -1, score = 200;
        foreach (var c in token)
        {
            var found = text.IndexOf(c, position + 1);
            if (found < 0) return null;
            if (position >= 0) score += found == position + 1 ? 8 : -Math.Min(found - position, 10);
            position = found;
        }
        return Math.Clamp(score - lengthPenalty / 4, 1, 399);
    }
}

public enum ItemKind { Window, Running, Pinned, Recent, Custom, Installed, QuickSetting, System, File }

public sealed class SearchItem
{
    private string? _folded;

    /// <summary>Items sharing a key are the same thing; only the best ranked one is shown.</summary>
    public required string Key { get; init; }
    public required string Title { get; init; }
    public required ItemKind Kind { get; init; }
    public string Subtitle { get; set; } = "";
    public string Keywords { get; init; } = "";
    public string Glyph { get; init; } = "";
    public string? IconSource { get; init; }
    public bool IsRunning { get; init; }
    public bool IsActive { get; init; }
    public bool NeedsConfirmation { get; init; }
    public object? Tag { get; init; }
    public Action? Execute { get; init; }

    internal string FoldedTitle => _folded ??= FuzzyMatcher.Fold(Title);
    private string? _foldedKeywords;
    internal string FoldedKeywords => _foldedKeywords ??= FuzzyMatcher.Fold(Keywords);
}

public interface ISearchProvider
{
    /// <summary>Returns a cached list. Must not scan disks or enumerate windows per call.</summary>
    IReadOnlyList<SearchItem> GetItems();
}

public static class SearchEngine
{
    private static int Bonus(ItemKind kind) => kind switch
    {
        ItemKind.Running => 60, ItemKind.Window => 50, ItemKind.Pinned => 45, ItemKind.Recent => 40,
        ItemKind.Custom => 35, ItemKind.Installed => 30, ItemKind.QuickSetting => 20,
        ItemKind.System => 15, _ => 0,
    };

    public static List<SearchItem> Search(string query, IEnumerable<ISearchProvider> providers, int max = 40)
    {
        var folded = FuzzyMatcher.Fold(query.Trim());
        var best = new Dictionary<string, (SearchItem Item, int Score)>();
        foreach (var provider in providers)
        foreach (var item in provider.GetItems())
        {
            var score = FuzzyMatcher.ScoreFolded(folded, item.FoldedTitle);
            if (item.Keywords.Length > 0 && FuzzyMatcher.ScoreFolded(folded, item.FoldedKeywords) is { } keyword)
                score = Math.Max(score ?? 0, keyword - 100);
            if (score is null) continue;
            var total = score.Value + Bonus(item.Kind);
            if (!best.TryGetValue(item.Key, out var existing) || total > existing.Score)
                best[item.Key] = (item, total);
        }
        // A built-in command that duplicates an installed app (e.g. Task Manager) is listed once.
        var appTitles = best.Values.Where(x => x.Item.Kind is ItemKind.Installed or ItemKind.Running or ItemKind.Pinned)
            .Select(x => x.Item.FoldedTitle).ToHashSet();
        return best.Values.Where(x => x.Item.Kind != ItemKind.System || !appTitles.Contains(x.Item.FoldedTitle))
            .OrderByDescending(x => x.Score).ThenBy(x => x.Item.Title, StringComparer.CurrentCultureIgnoreCase)
            .Take(max).Select(x => x.Item).ToList();
    }
}
