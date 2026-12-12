using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.Core.Tests.Diff;

public class RowBuilderTests
{
    private static WindowHunk Hunk(int oldStart, int oldLines, int newStart, int newLines) =>
        new(oldStart, oldLines, newStart, newLines, []);

    private static RowList Build(string left, string right, params WindowHunk[] hunks) =>
        RowBuilder.Build(DiffDocument.Create(left, right, hunks), new ViewOptions(), new HashSet<int>());

    private static DiffRow.Line LineAt(RowList rows, int index) => Assert.IsType<DiffRow.Line>(rows.Rows[index]);

    [Fact]
    public void EqualLinesPairUp()
    {
        var rows = Build("a\nb\n", "a\nb\n");

        Assert.Equal(RowLayout.TwoColumns, rows.Layout);
        Assert.Equal(2, rows.Rows.Count);
        var second = LineAt(rows, 1);
        Assert.Equal(RowKind.Equal, second.Kind);
        Assert.Equal(1, second.Old!.Value.Line);
        Assert.Equal(1, second.New!.Value.Line);
        Assert.Equal(0, rows.DifferenceCount);
    }

    [Fact]
    public void AChangedRunPairsRowByRowAndPadsTheShorterSide()
    {
        var rows = Build("a\nx\ny\nz\n", "a\nP\nQ\nR\nz\n", Hunk(2, 2, 2, 3));

        Assert.Equal(5, rows.Rows.Count);
        var changed = new[] { LineAt(rows, 1), LineAt(rows, 2), LineAt(rows, 3) };
        Assert.All(changed, row => Assert.Equal(RowKind.Changed, row.Kind));
        Assert.All(changed, row => Assert.Equal(0, row.Difference));
        Assert.All(changed, row => Assert.Equal(0, row.Hunk));
        Assert.Equal(2, changed[1].Old!.Value.Line);
        Assert.Equal(2, changed[1].New!.Value.Line);
        Assert.Null(changed[2].Old);
        Assert.Equal(3, changed[2].New!.Value.Line);
    }

    [Fact]
    public void AnAddedRunHasNoOldSide()
    {
        var rows = Build("a\n", "a\nb\nc\n", Hunk(1, 0, 2, 2));

        Assert.Equal(3, rows.Rows.Count);
        foreach (var index in new[] { 1, 2 })
        {
            var row = LineAt(rows, index);
            Assert.Equal(RowKind.Added, row.Kind);
            Assert.Null(row.Old);
            Assert.Equal(index, row.New!.Value.Line);
        }
    }

    [Fact]
    public void ARemovedRunHasNoNewSide()
    {
        var rows = Build("a\nb\nc\n", "a\n", Hunk(2, 2, 1, 0));

        Assert.Equal(3, rows.Rows.Count);
        foreach (var index in new[] { 1, 2 })
        {
            var row = LineAt(rows, index);
            Assert.Equal(RowKind.Removed, row.Kind);
            Assert.Null(row.New);
            Assert.Equal(index, row.Old!.Value.Line);
        }
    }

    [Fact]
    public void LinesOutsideHunksAreEqualRowsWithNoHunk()
    {
        var rows = Build("a\nb\nc\n", "a\nB\nc\n", Hunk(2, 1, 2, 1));

        foreach (var index in new[] { 0, 2 })
        {
            var row = LineAt(rows, index);
            Assert.Equal(RowKind.Equal, row.Kind);
            Assert.Equal(-1, row.Hunk);
            Assert.Equal(-1, row.Difference);
        }
    }

    [Fact]
    public void EqualRunsInsideAHunkKeepTheHunkButNoDifference()
    {
        var rows = Build("a\nb\nc\n", "a\nB\nc\nd\n", Hunk(1, 3, 1, 4));

        Assert.Equal(4, rows.Rows.Count);
        Assert.Equal((0, -1), (LineAt(rows, 0).Hunk, LineAt(rows, 0).Difference));
        Assert.Equal((0, 0), (LineAt(rows, 1).Hunk, LineAt(rows, 1).Difference));
        Assert.Equal((0, -1), (LineAt(rows, 2).Hunk, LineAt(rows, 2).Difference));
        Assert.Equal((0, 1), (LineAt(rows, 3).Hunk, LineAt(rows, 3).Difference));
        Assert.Equal(2, rows.DifferenceCount);
        Assert.Equal(1, rows.HunkCount);
    }

    [Fact]
    public void WordsLandOnTheirOwnRows()
    {
        var rows = Build("one two\nthree\n", "one TWO\nthree\nfour\n", Hunk(1, 2, 1, 3));

        var first = LineAt(rows, 0);
        Assert.Equal(RowKind.Changed, first.Kind);
        Assert.Equal([new WordSpan(0, 4, 3)], first.Old!.Value.Words);
        Assert.Equal([new WordSpan(0, 4, 3)], first.New!.Value.Words);
        Assert.Empty(LineAt(rows, 1).Old!.Value.Words);
        Assert.Empty(LineAt(rows, 2).New!.Value.Words);
    }

    [Fact]
    public void TheNoteGivesPlainPairedRows()
    {
        var document = DiffDocument.Create("a\nb\nc\n", "a\nB\n", [Hunk(9, 1, 9, 1)]);
        Assert.NotNull(document.Note);

        var rows = RowBuilder.Build(document, new ViewOptions(), new HashSet<int>());

        Assert.Equal(3, rows.Rows.Count);
        Assert.Equal(0, rows.DifferenceCount);
        Assert.All(rows.Rows.Cast<DiffRow.Line>(), row => Assert.Equal(RowKind.Equal, row.Kind));
        Assert.Equal(1, LineAt(rows, 1).Old!.Value.Line);
        Assert.Equal(1, LineAt(rows, 1).New!.Value.Line);
        Assert.Null(LineAt(rows, 2).New);
    }

    private static readonly ViewOptions Collapsed = new(CollapseUnchanged: true);

    private static readonly ViewOptions Unified = new(Mode: DiffMode.Unified);

    /// <summary>Lines "1" to "<paramref name="count"/>", each on its own line.</summary>
    private static string Numbered(int count) => string.Concat(Enumerable.Range(1, count).Select(number => $"{number}\n"));

    /// <summary>
    /// 1 + <paramref name="between"/> + 2 lines: line 1 and the last line changed, <paramref name="between"/> equal lines
    /// between them (two hunks, so the equal lines sit outside both).
    /// </summary>
    private static DiffDocument TwoChangesApart(int between)
    {
        var left = Numbered(between + 2);
        var lines = left.Split('\n')[..^1];
        lines[0] = "ONE";
        lines[^1] = "LAST";
        var right = string.Concat(lines.Select(line => line + "\n"));
        return DiffDocument.Create(left, right, [Hunk(1, 1, 1, 1), Hunk(between + 2, 1, between + 2, 1)]);
    }

    private static string Shape(RowList rows) => string.Join(
        ",",
        rows.Rows.Select(row => row is DiffRow.Fold fold ? $"fold {fold.Count}" : ((DiffRow.Line)row).Kind.ToString()));

    [Fact]
    public void AFarStretchFolds()
    {
        var rows = RowBuilder.Build(TwoChangesApart(100), Collapsed, new HashSet<int>());

        Assert.Equal(9, rows.Rows.Count);
        Assert.Equal("Changed,Equal,Equal,Equal,fold 94,Equal,Equal,Equal,Changed", Shape(rows));
        var fold = Assert.IsType<DiffRow.Fold>(rows.Rows[4]);
        Assert.Equal((4, 98), (fold.Old.Start, fold.Old.End));
        Assert.Equal((4, 98), (fold.New.Start, fold.New.End));
        Assert.Equal(4, fold.Key);
        Assert.Equal(3, LineAt(rows, 3).Old!.Value.Line);
        Assert.Equal(98, LineAt(rows, 5).Old!.Value.Line);
    }

    [Fact]
    public void TheEndsFoldBeyondTheContext()
    {
        // Line 50 of 100 changed: 49 equal lines before it, 50 after; only the 3 next to the change stay.
        var left = Numbered(100);
        var right = left.Replace("\n50\n", "\nFIFTY\n", StringComparison.Ordinal);

        var rows = RowBuilder.Build(DiffDocument.Create(left, right, [Hunk(50, 1, 50, 1)]), Collapsed, new HashSet<int>());

        Assert.Equal("fold 46,Equal,Equal,Equal,Changed,Equal,Equal,Equal,fold 47", Shape(rows));
        Assert.Equal(0, Assert.IsType<DiffRow.Fold>(rows.Rows[0]).Key);
        Assert.Equal(53, Assert.IsType<DiffRow.Fold>(rows.Rows[8]).Key);
    }

    [Fact]
    public void AShortStretchDoesNotFold()
    {
        foreach (var between in new[] { 6, 9 })
        {
            var rows = RowBuilder.Build(TwoChangesApart(between), Collapsed, new HashSet<int>());

            Assert.Equal(between + 2, rows.Rows.Count);
            Assert.All(rows.Rows, row => Assert.IsType<DiffRow.Line>(row));
        }

        // Ten lines between: four would hide, so they fold.
        Assert.Contains(RowBuilder.Build(TwoChangesApart(10), Collapsed, new HashSet<int>()).Rows, row => row is DiffRow.Fold { Count: 4 });
    }

    [Fact]
    public void EqualLinesInsideAHunkFoldAndKeepTheirHunk()
    {
        // One hunk spanning lines 1 to 12: lines 2 to 11 are equal inside it.
        var left = Numbered(12);
        var right = left.Replace("1\n2\n", "ONE\n2\n", StringComparison.Ordinal).Replace("\n12\n", "\nTWELVE\n", StringComparison.Ordinal);

        var rows = RowBuilder.Build(DiffDocument.Create(left, right, [Hunk(1, 12, 1, 12)]), Collapsed, new HashSet<int>());

        Assert.Equal("Changed,Equal,Equal,Equal,fold 4,Equal,Equal,Equal,Changed", Shape(rows));
        Assert.All(rows.Rows.OfType<DiffRow.Line>(), row => Assert.Equal(0, row.Hunk));
        Assert.Equal(1, rows.HunkCount);
    }

    [Fact]
    public void AnExpandedFoldIsRows()
    {
        var document = TwoChangesApart(100);

        var rows = RowBuilder.Build(document, Collapsed, new HashSet<int> { 4, 12345 });

        Assert.Equal(102, rows.Rows.Count);
        Assert.Equal(Enumerable.Range(0, 102), rows.Rows.Cast<DiffRow.Line>().Select(row => row.Old!.Value.Line));
        Assert.Equal(Shape(RowBuilder.Build(document, new ViewOptions(), new HashSet<int>())), Shape(rows));
    }

    [Fact]
    public void NoDifferencesMeansNoFolds()
    {
        var text = Numbered(100);

        var rows = RowBuilder.Build(DiffDocument.Create(text, text, []), Collapsed, new HashSet<int>());

        Assert.Equal(100, rows.Rows.Count);
        Assert.All(rows.Rows, row => Assert.IsType<DiffRow.Line>(row));
    }

    [Fact]
    public void TheNoteIsNeitherFoldedNorUnified()
    {
        var document = DiffDocument.Create(Numbered(20), Numbered(19), [Hunk(90, 1, 90, 1)]);
        Assert.NotNull(document.Note);

        var rows = RowBuilder.Build(document, new ViewOptions(DiffMode.Unified, CollapseUnchanged: true), new HashSet<int>());

        Assert.Equal(RowLayout.TwoColumns, rows.Layout);
        Assert.Equal(20, rows.Rows.Count);
        Assert.All(rows.Rows, row => Assert.IsType<DiffRow.Line>(row));
    }

    [Fact]
    public void UnifiedPutsOldBeforeNew()
    {
        var document = DiffDocument.Create("a\nx\ny\nz\n", "a\nP\nQ\nR\nz\n", [Hunk(2, 2, 2, 3)]);

        var rows = RowBuilder.Build(document, Unified, new HashSet<int>());

        Assert.Equal(RowLayout.OneColumn, rows.Layout);
        Assert.Equal("Equal,Removed,Removed,Added,Added,Added,Equal", Shape(rows));
        Assert.Equal([1, 2], new[] { LineAt(rows, 1), LineAt(rows, 2) }.Select(row => row.Old!.Value.Line));
        Assert.All(new[] { LineAt(rows, 1), LineAt(rows, 2) }, row => Assert.Null(row.New));
        Assert.Equal([1, 2, 3], new[] { LineAt(rows, 3), LineAt(rows, 4), LineAt(rows, 5) }.Select(row => row.New!.Value.Line));
        Assert.All(new[] { LineAt(rows, 3), LineAt(rows, 4), LineAt(rows, 5) }, row => Assert.Null(row.Old));
        Assert.All(rows.Rows.Skip(1).Take(5).Cast<DiffRow.Line>(), row => Assert.Equal((0, 0), (row.Hunk, row.Difference)));
        Assert.Equal(1, rows.DifferenceCount);
    }

    [Fact]
    public void UnifiedKeepsTheWords()
    {
        var rows = RowBuilder.Build(DiffDocument.Create("one two\n", "one TWO\n", [Hunk(1, 1, 1, 1)]), Unified, new HashSet<int>());

        Assert.Equal("Removed,Added", Shape(rows));
        Assert.Equal([new WordSpan(0, 4, 3)], LineAt(rows, 0).Old!.Value.Words);
        Assert.Equal([new WordSpan(0, 4, 3)], LineAt(rows, 1).New!.Value.Words);
    }

    [Fact]
    public void UnifiedEqualRowsCarryBothNumbers()
    {
        // Line 1 removed: equal lines then sit one apart, and both numbers show.
        var rows = RowBuilder.Build(DiffDocument.Create("gone\na\nb\n", "a\nb\n", [Hunk(1, 1, 0, 0)]), Unified, new HashSet<int>());

        Assert.Equal("Removed,Equal,Equal", Shape(rows));
        Assert.Equal((1, 0), (LineAt(rows, 1).Old!.Value.Line, LineAt(rows, 1).New!.Value.Line));
        Assert.Equal((2, 1), (LineAt(rows, 2).Old!.Value.Line, LineAt(rows, 2).New!.Value.Line));
    }

    [Fact]
    public void UnifiedFoldsToo()
    {
        var rows = RowBuilder.Build(TwoChangesApart(100), new ViewOptions(DiffMode.Unified, CollapseUnchanged: true), new HashSet<int>());

        Assert.Equal(RowLayout.OneColumn, rows.Layout);
        Assert.Equal("Removed,Added,Equal,Equal,Equal,fold 94,Equal,Equal,Equal,Removed,Added", Shape(rows));
    }

    [Fact]
    public void AnAddedFileIsOneColumnInEitherMode()
    {
        var added = DiffDocument.Create(null, Numbered(50), [Hunk(0, 0, 1, 50)]);
        var deleted = DiffDocument.Create(Numbered(50), null, [Hunk(1, 50, 0, 0)]);

        foreach (var mode in new[] { DiffMode.SideBySide, DiffMode.Unified })
        {
            var options = new ViewOptions(mode, CollapseUnchanged: true);
            var addedRows = RowBuilder.Build(added, options, new HashSet<int>());
            var deletedRows = RowBuilder.Build(deleted, options, new HashSet<int>());

            Assert.Equal(RowLayout.OneColumn, addedRows.Layout);
            Assert.Equal(50, addedRows.Rows.Count);
            Assert.All(addedRows.Rows.Cast<DiffRow.Line>(), row => Assert.Equal((RowKind.Added, true), (row.Kind, row.Old is null)));
            Assert.Equal(RowLayout.OneColumn, deletedRows.Layout);
            Assert.Equal(50, deletedRows.Rows.Count);
            Assert.All(deletedRows.Rows.Cast<DiffRow.Line>(), row => Assert.Equal((RowKind.Removed, true), (row.Kind, row.New is null)));
        }
    }

    [Fact]
    public void LookupsSeeThroughFolds()
    {
        var rows = RowBuilder.Build(TwoChangesApart(100), Collapsed, new HashSet<int>());

        Assert.Equal(-1, rows.RowOfNewLine(50));
        Assert.Equal(-1, rows.RowOfOldLine(4));
        Assert.Equal(3, rows.RowOfNewLine(3));
        Assert.Equal(5, rows.RowOfNewLine(98));
        Assert.Equal(8, rows.RowOfOldLine(101));
        Assert.Equal(2, rows.DifferenceCount);
        Assert.Equal(8, rows.FirstRowOfDifference(1));
        Assert.Equal(1, rows.NextDifference(4, forward: true));
    }
}
