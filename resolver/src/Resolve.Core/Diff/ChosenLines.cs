using Resolve.Core.DiffWindow;

namespace Resolve.Core.Diff;

/// <summary>
/// The changed lines of one hunk that a selection touches, and how many lines (side by side: rows) staging them, and
/// taking them back, will change. The two counts differ from the lines touched only at the end of a text with no last
/// newline, whose lines are tied to those after them.
/// </summary>
public sealed record ChosenLines(LineChoice Lines, int StageCount, int TakeBackCount)
{
    /// <summary>
    /// What <paramref name="selection"/> chooses in <paramref name="hunk"/>: each changed row it touches, whole, with both
    /// sides of a row that has two. Null when it touches no change there. O(the hunk's selected rows).
    /// </summary>
    public static ChosenLines? In(DiffDocument document, RowList rows, RowSelection? selection, int hunk)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(rows);
        if (selection is not { IsEmpty: false } || hunk < 0 || hunk >= rows.HunkCount)
        {
            return null;
        }

        var (start, end) = (selection.Start, selection.End);
        var last = Math.Min(end.Row, rows.Rows.Count - 1);
        // Stopping before a line's first character does not touch it, unless it has none.
        if (end.Row > start.Row && last == end.Row && end.Column <= 0 && selection.LineOf(document, rows, last) is { Length: > 0 })
        {
            last--;
        }

        List<int> old = [], added = [];
        var touched = 0;
        for (var row = Math.Max(start.Row, rows.FirstRowOfHunk(hunk)); row <= last; row++)
        {
            if (rows.Rows[row] is not DiffRow.Line line)
            {
                continue;
            }

            if (line.Hunk != hunk)
            {
                break;
            }

            if (line.Kind == RowKind.Equal && !DiffersInLastNewline(document, line.Old?.Line, line.New?.Line))
            {
                continue;
            }

            touched++;
            if (line.Old is { } left)
            {
                old.Add(left.Line + 1);
            }

            if (line.New is { } right)
            {
                added.Add(right.Line + 1);
            }
        }

        if (touched == 0)
        {
            return null;
        }

        var lines = new LineChoice(old, added);
        var (hunkOld, hunkNew) = document.Hunks[hunk];
        var tied = (document.OldEndsOpen && hunkOld.End == document.OldLines.Count)
            || (document.NewEndsOpen && hunkNew.End == document.NewLines.Count);
        return tied
            ? new ChosenLines(lines, Count(document, rows.Layout, hunk, lines, onOld: true), Count(document, rows.Layout, hunk, lines, onOld: false))
            : new ChosenLines(lines, touched, touched);
    }

    /// <summary>Whether two lines that read the same are a change to git: one is its text's last, with no newline, and the other is not.</summary>
    private static bool DiffersInLastNewline(DiffDocument document, int? old, int? added) =>
        old is { } left && added is { } right && EndsOpen(document, left, isOld: true) != EndsOpen(document, right, isOld: false);

    private static bool EndsOpen(DiffDocument document, int line, bool isOld) => isOld
        ? document.OldEndsOpen && line == document.OldLines.Count - 1
        : document.NewEndsOpen && line == document.NewLines.Count - 1;

    /// <summary>
    /// How many lines, or rows, change once those the choice depends on come along. The same rule as GitCthulhu's
    /// <c>Hunk::only</c> (<c>core_domain/src/chosen_lines.rs</c>), which does the cutting: the two change together.
    /// <paramref name="onOld"/>: the old text is there (staging), rather than the new one.
    /// </summary>
    private static int Count(DiffDocument document, RowLayout layout, int hunk, LineChoice choice, bool onOld)
    {
        HashSet<int> old = [.. choice.Old], added = [.. choice.New];
        var rows = GitRows(document, hunk)
            .ConvertAll(row => row.ConvertAll(line => line with { Picked = (line.Kind == RowKind.Removed ? old : line.Kind == RowKind.Added ? added : []).Contains(line.Number) }));
        int Picked() => rows.Sum(row => row.Count(line => line.Picked));
        while (true)
        {
            // The text as it would be: a line that is in the text there now stays unless picked, and one that is not comes when picked.
            var result = rows.SelectMany((row, at) => row.Select(line => (Row: at, Line: line)))
                .Where(item => item.Line.Kind == RowKind.Equal || (item.Line.Kind == RowKind.Removed == onOld) != item.Line.Picked)
                .ToList();
            var early = result.FindIndex(item => item.Line.EndsOpen);
            if (early < 0 || early == result.Count - 1)
            {
                break;
            }

            var before = Picked();
            // The old last line changes with its row; the lines after the new one make way for it.
            var forced = result[early].Line.Picked ? result.Skip(early + 1) : [result[early]];
            foreach (var row in forced.Select(item => item.Row).Distinct().ToList())
            {
                rows[row] = rows[row].ConvertAll(line => line with { Picked = line.Kind != RowKind.Equal });
            }

            if (Picked() == before)
            {
                break;
            }
        }

        return layout == RowLayout.OneColumn ? Picked() : rows.Count(row => row.Exists(line => line.Picked));
    }

    /// <summary>The hunk's lines as git has them, by row: in each run of changes the first old line with the first new one, and so on.</summary>
    private static List<List<GitLine>> GitRows(DiffDocument document, int hunk)
    {
        var (hunkOld, hunkNew) = document.Hunks[hunk];
        List<List<GitLine>> rows = [];
        List<GitLine> old = [], added = [];
        void EndRun()
        {
            for (var at = 0; at < Math.Max(old.Count, added.Count); at++)
            {
                rows.Add([.. old.Skip(at).Take(1), .. added.Skip(at).Take(1)]);
            }

            old.Clear();
            added.Clear();
        }

        foreach (var run in document.Runs)
        {
            if (run.Old.Start < hunkOld.Start || run.Old.End > hunkOld.End || run.New.Start < hunkNew.Start || run.New.End > hunkNew.End)
            {
                continue;
            }

            for (var offset = 0; offset < Math.Max(run.Old.Length, run.New.Length); offset++)
            {
                int? left = offset < run.Old.Length ? run.Old.Start + offset : null;
                int? right = offset < run.New.Length ? run.New.Start + offset : null;
                if (run.Kind == RunKind.Equal && !DiffersInLastNewline(document, left, right))
                {
                    EndRun();
                    rows.Add([new GitLine(RowKind.Equal, 0, left is { } line && EndsOpen(document, line, isOld: true), false)]);
                    continue;
                }

                if (left is { } gone)
                {
                    old.Add(new GitLine(RowKind.Removed, gone + 1, EndsOpen(document, gone, isOld: true), false));
                }

                if (right is { } came)
                {
                    added.Add(new GitLine(RowKind.Added, came + 1, EndsOpen(document, came, isOld: false), false));
                }
            }
        }

        EndRun();
        return rows;
    }

    /// <summary>A line of the hunk: Removed, Added or Equal, its 1-based number, and whether its text ends in it with no newline.</summary>
    private readonly record struct GitLine(RowKind Kind, int Number, bool EndsOpen, bool Picked);
}
