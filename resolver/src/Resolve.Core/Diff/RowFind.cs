namespace Resolve.Core.Diff;

/// <summary>A match of a find: <see cref="Length"/> characters from <see cref="Start"/> of the 0-based line of that side's text.</summary>
public readonly record struct FindMatch(RowColumn Side, int Line, int Start, int Length);

/// <summary>Literal text found in both texts of a diff, line by line.</summary>
public static class RowFind
{
    /// <summary>
    /// Every match in both texts, ordered by new line then old line then column; empty for an empty needle. Ordinal;
    /// case-insensitive unless matchCase.
    /// </summary>
    /// <remarks>
    /// The order is the lines' order side by side, nothing folded: a line with no partner sorts by the lines of the
    /// other text before it. On one row the two sides' matches go by column, the old side first at the same column.
    /// Matches never overlap (the next is looked for after the end of the last) and never span lines. O(total text).
    /// </remarks>
    public static IReadOnlyList<FindMatch> All(DiffDocument document, string needle, bool matchCase)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(needle);
        if (needle.Length == 0)
        {
            return [];
        }

        var comparison = matchCase ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
        // Side by side with nothing folded: every line of both texts once, in order.
        var rows = RowBuilder.Build(document, new ViewOptions(), new HashSet<int>());
        List<FindMatch> matches = [], old = [], added = [];
        foreach (var row in rows.Rows)
        {
            if (row is not DiffRow.Line line)
            {
                continue;
            }

            old.Clear();
            added.Clear();
            if (line.Old is { } oldSide)
            {
                Collect(document.OldLines, RowColumn.Old, oldSide.Line, needle, comparison, old);
            }

            if (line.New is { } newSide)
            {
                Collect(document.NewLines, RowColumn.New, newSide.Line, needle, comparison, added);
            }

            int o = 0, n = 0;
            while (o < old.Count || n < added.Count)
            {
                matches.Add(n == added.Count || (o < old.Count && old[o].Start <= added[n].Start) ? old[o++] : added[n++]);
            }
        }

        return matches;
    }

    private static void Collect(
        IReadOnlyList<string> lines,
        RowColumn side,
        int line,
        string needle,
        StringComparison comparison,
        List<FindMatch> matches)
    {
        if (line < 0 || line >= lines.Count)
        {
            return;
        }

        var text = lines[line];
        for (var at = text.IndexOf(needle, comparison); at >= 0; at = text.IndexOf(needle, at + needle.Length, comparison))
        {
            matches.Add(new FindMatch(side, line, at, needle.Length));
        }
    }
}
