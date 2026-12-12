using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Diff;

public enum DiffMode
{
    SideBySide,
    Unified,
}

/// <param name="Context">The equal lines kept next to each difference when <paramref name="CollapseUnchanged"/> folds the rest.</param>
public sealed record ViewOptions(DiffMode Mode = DiffMode.SideBySide, bool CollapseUnchanged = false, int Context = 3);

/// <summary>Turns a <see cref="DiffDocument"/> into the rows a renderer draws. Run once per diff, not per frame.</summary>
public static class RowBuilder
{
    /// <summary>The fewest lines a fold hides: hiding fewer costs more than it saves.</summary>
    public const int MinFoldedLines = 4;

    private static readonly IReadOnlyList<WordSpan> NoWords = [];

    /// <remarks>
    /// Under a <see cref="DiffDocument.Note"/> the rows are plain pairs, neither folded nor unified. A file with an
    /// absent side is one column of Added (or Removed) rows whatever the options, never folded. Otherwise
    /// <see cref="DiffMode.Unified"/> gives one column, each Changed run's old lines as Removed rows before its new lines
    /// as Added rows; and <see cref="ViewOptions.CollapseUnchanged"/> folds every stretch of Equal rows farther than
    /// <see cref="ViewOptions.Context"/> rows from a difference that would hide <see cref="MinFoldedLines"/> or more,
    /// unless its key is in <paramref name="expandedFolds"/>. A file with no differences is not folded.
    /// </remarks>
    public static RowList Build(DiffDocument document, ViewOptions options, IReadOnlySet<int> expandedFolds)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(expandedFolds);

        var paired = Paired(document);
        if (document.Note is not null)
        {
            return new RowList(RowLayout.TwoColumns, paired);
        }

        if (document.LeftAbsent || document.RightAbsent)
        {
            return new RowList(RowLayout.OneColumn, paired);
        }

        var unified = options.Mode == DiffMode.Unified;
        var rows = unified ? Unify(paired) : paired;
        if (options.CollapseUnchanged)
        {
            rows = Collapse(rows, Math.Max(0, options.Context), expandedFolds);
        }

        return new RowList(unified ? RowLayout.OneColumn : RowLayout.TwoColumns, rows);
    }

    /// <summary>Side-by-side line rows: a Changed run's old and new lines paired row by row.</summary>
    private static List<DiffRow> Paired(DiffDocument document)
    {
        var oldWords = WordsByLine(document.OldWords);
        var newWords = WordsByLine(document.NewWords);
        List<DiffRow> rows = [];

        RowSide? Old(int line) => new RowSide(line, WordsOf(oldWords, line));
        RowSide? New(int line) => new RowSide(line, WordsOf(newWords, line));

        if (document.Note is not null)
        {
            var count = Math.Max(document.OldLines.Count, document.NewLines.Count);
            for (var line = 0; line < count; line++)
            {
                rows.Add(new DiffRow.Line(
                    line < document.OldLines.Count ? Old(line) : null,
                    line < document.NewLines.Count ? New(line) : null,
                    RowKind.Equal,
                    -1,
                    -1));
            }

            return rows;
        }

        var oldPos = 0;
        var newPos = 0;
        var runIndex = 0;
        var difference = 0;
        for (var hunk = 0; hunk < document.Hunks.Count; hunk++)
        {
            var (hunkOld, hunkNew) = document.Hunks[hunk];
            while (oldPos < hunkOld.Start && newPos < hunkNew.Start)
            {
                rows.Add(new DiffRow.Line(Old(oldPos++), New(newPos++), RowKind.Equal, -1, -1));
            }

            oldPos = hunkOld.Start;
            newPos = hunkNew.Start;
            while (runIndex < document.Runs.Count)
            {
                var run = document.Runs[runIndex++];
                var index = run.Kind == RunKind.Equal ? -1 : difference++;
                AddRun(rows, run, hunk, index, Old, New);
                oldPos = run.Old.End;
                newPos = run.New.End;
                if (run.Old.End >= hunkOld.End && run.New.End >= hunkNew.End)
                {
                    break;
                }
            }
        }

        while (oldPos < document.OldLines.Count && newPos < document.NewLines.Count)
        {
            rows.Add(new DiffRow.Line(Old(oldPos++), New(newPos++), RowKind.Equal, -1, -1));
        }

        return rows;
    }

    /// <summary>Each Changed run (its rows share a difference) as its old lines, Removed, then its new lines, Added.</summary>
    private static List<DiffRow> Unify(List<DiffRow> paired)
    {
        List<DiffRow> rows = new(paired.Count);
        var index = 0;
        while (index < paired.Count)
        {
            if (paired[index] is not DiffRow.Line { Kind: RowKind.Changed } first)
            {
                rows.Add(paired[index++]);
                continue;
            }

            var end = index;
            while (end < paired.Count && paired[end] is DiffRow.Line { Kind: RowKind.Changed } next && next.Difference == first.Difference)
            {
                end++;
            }

            for (var at = index; at < end; at++)
            {
                if (paired[at] is DiffRow.Line { Old: { } old } line)
                {
                    rows.Add(new DiffRow.Line(old, null, RowKind.Removed, line.Hunk, line.Difference));
                }
            }

            for (var at = index; at < end; at++)
            {
                if (paired[at] is DiffRow.Line { New: { } added } line)
                {
                    rows.Add(new DiffRow.Line(null, added, RowKind.Added, line.Hunk, line.Difference));
                }
            }

            index = end;
        }

        return rows;
    }

    /// <summary>The rows with each long stretch of Equal rows, beyond the context, as one fold (unless expanded).</summary>
    private static List<DiffRow> Collapse(List<DiffRow> lines, int context, IReadOnlySet<int> expandedFolds)
    {
        static bool IsEqual(DiffRow row) => row is DiffRow.Line { Kind: RowKind.Equal };

        if (lines.TrueForAll(IsEqual))
        {
            return lines;
        }

        List<DiffRow> rows = new(lines.Count);
        var index = 0;
        while (index < lines.Count)
        {
            if (!IsEqual(lines[index]))
            {
                rows.Add(lines[index++]);
                continue;
            }

            var end = index;
            while (end < lines.Count && IsEqual(lines[end]))
            {
                end++;
            }

            // The context stays next to a difference: none at the start or the end of the file.
            var from = index == 0 ? index : index + context;
            var to = end == lines.Count ? end : end - context;
            // Equal rows outside a note carry both sides.
            if (to - from >= MinFoldedLines
                && lines[from] is DiffRow.Line { Old: { } firstOld, New: { } firstNew }
                && lines[to - 1] is DiffRow.Line { Old: { } lastOld, New: { } lastNew }
                && !expandedFolds.Contains(firstOld.Line))
            {
                rows.AddRange(lines.GetRange(index, from - index));
                rows.Add(new DiffRow.Fold(new LineRange(firstOld.Line, lastOld.Line + 1), new LineRange(firstNew.Line, lastNew.Line + 1)));
                rows.AddRange(lines.GetRange(to, end - to));
            }
            else
            {
                rows.AddRange(lines.GetRange(index, end - index));
            }

            index = end;
        }

        return rows;
    }

    private static void AddRun(
        List<DiffRow> rows,
        Run run,
        int hunk,
        int difference,
        Func<int, RowSide?> old,
        Func<int, RowSide?> added)
    {
        var kind = run.Kind switch
        {
            RunKind.Added => RowKind.Added,
            RunKind.Removed => RowKind.Removed,
            RunKind.Changed => RowKind.Changed,
            _ => RowKind.Equal,
        };
        var count = Math.Max(run.Old.Length, run.New.Length);
        for (var offset = 0; offset < count; offset++)
        {
            rows.Add(new DiffRow.Line(
                offset < run.Old.Length ? old(run.Old.Start + offset) : null,
                offset < run.New.Length ? added(run.New.Start + offset) : null,
                kind,
                hunk,
                difference));
        }
    }

    private static Dictionary<int, List<WordSpan>> WordsByLine(IReadOnlyList<WordSpan> words)
    {
        Dictionary<int, List<WordSpan>> byLine = [];
        foreach (var word in words)
        {
            if (!byLine.TryGetValue(word.Line, out var list))
            {
                byLine[word.Line] = list = [];
            }

            list.Add(word);
        }

        return byLine;
    }

    private static IReadOnlyList<WordSpan> WordsOf(Dictionary<int, List<WordSpan>> byLine, int line) =>
        byLine.TryGetValue(line, out var words) ? words : NoWords;
}
