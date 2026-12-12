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

    [Fact]
    public void AnAbsentSideStillBuildsTwoColumns()
    {
        var document = DiffDocument.Create(null, "a\nb\n", [Hunk(0, 0, 1, 2)]);

        var rows = RowBuilder.Build(document, new ViewOptions(), new HashSet<int>());

        Assert.Equal(RowLayout.TwoColumns, rows.Layout);
        Assert.Equal(2, rows.Rows.Count);
        Assert.All(rows.Rows.Cast<DiffRow.Line>(), row => Assert.Null(row.Old));
    }

    [Fact]
    public void OtherOptionsAreNotSupportedYet()
    {
        var document = DiffDocument.Create("a\n", "a\n", []);

        Assert.Throws<NotSupportedException>(
            () => RowBuilder.Build(document, new ViewOptions(CollapseUnchanged: true), new HashSet<int>()));
        Assert.Throws<NotSupportedException>(
            () => RowBuilder.Build(document, new ViewOptions(Mode: DiffMode.Unified), new HashSet<int>()));
    }
}
