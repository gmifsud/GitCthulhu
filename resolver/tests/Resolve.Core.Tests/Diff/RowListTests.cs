using System.Diagnostics;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Tests.Diff;

public class RowListTests
{
    private static WindowHunk Hunk(int oldStart, int oldLines, int newStart, int newLines) =>
        new(oldStart, oldLines, newStart, newLines, []);

    // Rows: 0 equal, 1-2 changed (difference 0, hunk 0), 3 equal, 4 equal, 5 added (difference 1, hunk 1), 6 equal.
    private static RowList Sample()
    {
        var left = string.Join("\n", ["a", "b", "c", "d", "e", "f"]) + "\n";
        var right = string.Join("\n", ["a", "B", "C", "d", "e", "new", "f"]) + "\n";
        return RowBuilder.Build(
            DiffDocument.Create(left, right, [Hunk(2, 2, 2, 2), Hunk(5, 0, 6, 1)]),
            new ViewOptions(),
            new HashSet<int>());
    }

    [Fact]
    public void LookupsRoundTrip()
    {
        var rows = Sample();

        Assert.Equal(7, rows.Rows.Count);
        Assert.Equal(2, rows.DifferenceCount);
        Assert.Equal(2, rows.HunkCount);
        Assert.Equal(1, rows.FirstRowOfDifference(0));
        Assert.Equal(5, rows.FirstRowOfDifference(1));
        Assert.Equal(1, rows.FirstRowOfHunk(0));
        Assert.Equal(5, rows.FirstRowOfHunk(1));
        Assert.Equal([-1, 0, 0, -1, -1, 1, -1], Enumerable.Range(0, 7).Select(rows.DifferenceAt));
        Assert.Equal([-1, 0, 0, -1, -1, 1, -1], Enumerable.Range(0, 7).Select(rows.HunkAt));
        for (var difference = 0; difference < rows.DifferenceCount; difference++)
        {
            Assert.Equal(difference, rows.DifferenceAt(rows.FirstRowOfDifference(difference)));
        }

        for (var hunk = 0; hunk < rows.HunkCount; hunk++)
        {
            Assert.Equal(hunk, rows.HunkAt(rows.FirstRowOfHunk(hunk)));
        }
    }

    [Fact]
    public void LinesMapBackToRows()
    {
        var rows = Sample();

        Assert.Equal(1, rows.RowOfNewLine(1));
        Assert.Equal(5, rows.RowOfNewLine(5));
        Assert.Equal(6, rows.RowOfNewLine(6));
        Assert.Equal(1, rows.RowOfOldLine(1));
        Assert.Equal(6, rows.RowOfOldLine(5));
        Assert.Equal(-1, rows.RowOfNewLine(7));
        Assert.Equal(-1, rows.RowOfOldLine(6));
        Assert.Equal(-1, rows.RowOfOldLine(-1));
    }

    [Fact]
    public void LinesInAFoldAreNotFound()
    {
        var rows = new RowList(
            RowLayout.TwoColumns,
            [
                new DiffRow.Fold(new LineRange(0, 3), new LineRange(0, 3)),
                new DiffRow.Line(new RowSide(3, []), new RowSide(3, []), RowKind.Equal, -1, -1),
            ]);

        Assert.Equal(-1, rows.RowOfNewLine(1));
        Assert.Equal(1, rows.RowOfNewLine(3));
        Assert.Equal(-1, rows.DifferenceAt(0));
        Assert.Equal(-1, rows.HunkAt(0));
    }

    [Fact]
    public void AFoldIsFoundByTheLinesItHides()
    {
        // Old lines 0-2 and new lines 0-2 folded; a changed row; old 4-9 and new 5-10 folded.
        var rows = new RowList(
            RowLayout.TwoColumns,
            [
                new DiffRow.Fold(new LineRange(0, 3), new LineRange(0, 3)),
                new DiffRow.Line(new RowSide(3, []), new RowSide(3, []), RowKind.Changed, 0, 0),
                new DiffRow.Line(null, new RowSide(4, []), RowKind.Added, 0, 0),
                new DiffRow.Fold(new LineRange(4, 10), new LineRange(5, 11)),
            ]);

        Assert.Equal(0, rows.FoldContainingOldLine(0));
        Assert.Equal(0, rows.FoldContainingNewLine(2));
        Assert.Equal(-1, rows.FoldContainingOldLine(3));                // shown, not folded
        Assert.Equal(-1, rows.FoldContainingNewLine(4));
        Assert.Equal(3, rows.FoldContainingOldLine(4));
        Assert.Equal(3, rows.FoldContainingOldLine(9));
        Assert.Equal(-1, rows.FoldContainingOldLine(10));
        Assert.Equal(3, rows.FoldContainingNewLine(10));
        Assert.Equal(-1, rows.FoldContainingNewLine(11));
        Assert.Equal(-1, rows.FoldContainingNewLine(-1));
        Assert.Equal(-1, new RowList(RowLayout.TwoColumns, []).FoldContainingOldLine(0));
    }

    [Fact]
    public void ARowWithNoNewLineTakesTheNextOneElseTheOneBefore()
    {
        // A removed line; a fold; two removed lines; an equal row; two removed lines at the end.
        var rows = new RowList(
            RowLayout.TwoColumns,
            [
                new DiffRow.Line(new RowSide(0, []), null, RowKind.Removed, 0, 0),
                new DiffRow.Fold(new LineRange(1, 5), new LineRange(0, 4)),
                new DiffRow.Line(new RowSide(5, []), null, RowKind.Removed, 1, 1),
                new DiffRow.Line(new RowSide(6, []), null, RowKind.Removed, 1, 1),
                new DiffRow.Line(new RowSide(7, []), new RowSide(4, []), RowKind.Equal, -1, -1),
                new DiffRow.Line(new RowSide(8, []), null, RowKind.Removed, 2, 2),
                new DiffRow.Line(new RowSide(9, []), null, RowKind.Removed, 2, 2),
            ]);

        Assert.Equal([0, 0, 4, 4, 4, 4, 4], Enumerable.Range(0, 7).Select(row => rows.NearestNewLine(row)));
        Assert.Null(new RowList(RowLayout.OneColumn, [new DiffRow.Line(new RowSide(0, []), null, RowKind.Removed, 0, 0)]).NearestNewLine(0));
        Assert.Null(new RowList(RowLayout.TwoColumns, []).NearestNewLine(0));
    }

    [Fact]
    public void NextDifferenceWraps()
    {
        var rows = Sample();

        Assert.Equal(0, rows.NextDifference(0, forward: true));
        Assert.Equal(1, rows.NextDifference(2, forward: true));
        Assert.Equal(1, rows.NextDifference(3, forward: true));
        Assert.Equal(0, rows.NextDifference(5, forward: true));
        Assert.Equal(0, rows.NextDifference(6, forward: true));
        Assert.Equal(1, rows.NextDifference(0, forward: false));
        Assert.Equal(1, rows.NextDifference(1, forward: false));
        Assert.Equal(0, rows.NextDifference(3, forward: false));
        Assert.Equal(0, rows.NextDifference(5, forward: false));
        Assert.Equal(1, rows.NextDifference(6, forward: false));
    }

    [Fact]
    public void LookupsOnAnEmptyDocument()
    {
        var rows = RowBuilder.Build(DiffDocument.Create("", "", []), new ViewOptions(), new HashSet<int>());

        Assert.Empty(rows.Rows);
        Assert.Equal(0, rows.DifferenceCount);
        Assert.Equal(0, rows.HunkCount);
        Assert.Equal(-1, rows.FirstRowOfDifference(0));
        Assert.Equal(-1, rows.FirstRowOfHunk(0));
        Assert.Equal(-1, rows.DifferenceAt(0));
        Assert.Equal(-1, rows.HunkAt(0));
        Assert.Equal(-1, rows.RowOfNewLine(0));
        Assert.Equal(-1, rows.RowOfOldLine(0));
        Assert.Equal(-1, rows.NextDifference(0, forward: true));
        Assert.Equal(-1, rows.NextDifference(0, forward: false));
    }

    [Fact]
    public void LookupsAreLogarithmic()
    {
        const int Lines = 100_000;
        var rows = new DiffRow[Lines];
        for (var index = 0; index < Lines; index++)
        {
            var inHunk = index % 100 == 0;
            rows[index] = new DiffRow.Line(
                new RowSide(index, []),
                new RowSide(index, []),
                inHunk ? RowKind.Changed : RowKind.Equal,
                inHunk ? index / 100 : -1,
                inHunk ? index / 100 : -1);
        }

        var list = new RowList(RowLayout.TwoColumns, rows);
        Assert.Equal(1_000, list.HunkCount);

        // Every 100th row is difference row / 100: the next difference from row r, inside one or not, is r / 100 + 1, wrapping.
        var watch = Stopwatch.StartNew();
        var wrong = 0;
        for (var call = 0; call < 10_000; call++)
        {
            var (row, from, line) = (call * 9 % Lines, call * 7 % Lines, call * 3 % Lines);
            wrong += list.DifferenceAt(row) == (row % 100 == 0 ? row / 100 : -1) ? 0 : 1;
            wrong += list.NextDifference(from, forward: true) == ((from / 100) + 1) % 1_000 ? 0 : 1;
            wrong += list.RowOfNewLine(line) == line ? 0 : 1;
            wrong += list.NearestNewLine(line) == line ? 0 : 1;
        }

        watch.Stop();
        Assert.Equal(0, wrong);
        // The lookups are O(1) or a binary search: 40,000 of them take well under a millisecond. A scan of the rows
        // per call would take some 10^9 steps, many seconds; the bound is loose so a busy machine cannot fail it.
        Assert.True(watch.ElapsedMilliseconds < 2_000, $"took {watch.ElapsedMilliseconds} ms");
    }
}
