using Resolve.Core.DiffWindow;

namespace Resolve.Core.Diff;

public enum DiffMode
{
    SideBySide,
    Unified,
}

public sealed record ViewOptions(DiffMode Mode = DiffMode.SideBySide, bool CollapseUnchanged = false, int Context = 3);

/// <summary>Turns a <see cref="DiffDocument"/> into the rows a renderer draws. Run once per diff, not per frame.</summary>
public static class RowBuilder
{
    private static readonly IReadOnlyList<WordSpan> NoWords = [];

    public static RowList Build(DiffDocument document, ViewOptions options, IReadOnlySet<int> expandedFolds)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(expandedFolds);
        if (options.Mode != DiffMode.SideBySide || options.CollapseUnchanged)
        {
            throw new NotSupportedException("Only side-by-side rows without collapsing are built so far.");
        }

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

            return new RowList(RowLayout.TwoColumns, rows);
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

        return new RowList(RowLayout.TwoColumns, rows);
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
