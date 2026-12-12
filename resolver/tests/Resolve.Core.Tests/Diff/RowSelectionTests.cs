using Resolve.Core.Diff;
using Resolve.Core.Merge;

namespace Resolve.Core.Tests.Diff;

public class RowSelectionTests
{
    private static DiffRow.Line Line(int? old, int? added, RowKind kind) =>
        new(old is int o ? new RowSide(o, []) : null, added is int a ? new RowSide(a, []) : null, kind, -1, -1);

    // Old: one two three four five. New: one TWO added three five.
    // Rows: 0 equal "one"; 1 changed "two"/"TWO"; 2 added (old filler); 3 fold hiding "three"; 4 removed "four" (new filler); 5 equal "five".
    private static (DiffDocument Document, RowList Rows) Sample(RowLayout layout = RowLayout.TwoColumns)
    {
        var document = DiffDocument.Create("one\ntwo\nthree\nfour\nfive\n", "one\nTWO\nadded\nthree\nfive\n", []);
        var rows = new RowList(layout, [
            Line(0, 0, RowKind.Equal),
            Line(1, 1, RowKind.Changed),
            Line(null, 2, RowKind.Added),
            new DiffRow.Fold(new LineRange(2, 3), new LineRange(3, 4)),
            Line(3, null, RowKind.Removed),
            Line(4, 4, RowKind.Equal),
        ]);
        return (document, rows);
    }

    [Fact]
    public void TextSkipsFillersAndFolds()
    {
        var (document, rows) = Sample();

        Assert.Equal("one\ntwo\nfour\nfive", new RowSelection(RowColumn.Old, new(0, 0), new(5, 4)).TextIn(document, rows));
        Assert.Equal("one\nTWO\nadded\nfive", new RowSelection(RowColumn.New, new(0, 0), new(5, 4)).TextIn(document, rows));
        // Ends on a filler and a fold row: they add nothing.
        Assert.Equal("wo\nfour", new RowSelection(RowColumn.Old, new(1, 1), new(4, 9)).TextIn(document, rows));
        Assert.Equal("added", new RowSelection(RowColumn.New, new(2, 0), new(4, 3)).TextIn(document, rows));
    }

    [Fact]
    public void TextWithinOneLine()
    {
        var (document, rows) = Sample();

        Assert.Equal("WO", new RowSelection(RowColumn.New, new(1, 1), new(1, 3)).TextIn(document, rows));
        Assert.Equal("two", new RowSelection(RowColumn.Old, new(1, 0), new(1, 99)).TextIn(document, rows));
        Assert.Equal(string.Empty, new RowSelection(RowColumn.Old, new(1, 2), new(1, 2)).TextIn(document, rows));
        // To the start of the next row: the whole line and its line break.
        Assert.Equal("one\n", new RowSelection(RowColumn.Old, new(0, 0), new(1, 0)).TextIn(document, rows));
        Assert.Equal("ne\ntwo\n", new RowSelection(RowColumn.Old, new(0, 1), new(2, 0)).TextIn(document, rows));
    }

    [Fact]
    public void ABackwardsSelectionGivesTheSameText()
    {
        var (document, rows) = Sample();
        var forward = new RowSelection(RowColumn.New, new(0, 1), new(5, 2));
        var backward = new RowSelection(RowColumn.New, new(5, 2), new(0, 1));

        Assert.Equal("ne\nTWO\nadded\nfi", forward.TextIn(document, rows));
        Assert.Equal(forward.TextIn(document, rows), backward.TextIn(document, rows));
        Assert.Equal(forward.Start, backward.Start);
        Assert.Equal(forward.End, backward.End);
        Assert.Equal("WO", new RowSelection(RowColumn.New, new(1, 3), new(1, 1)).TextIn(document, rows));
    }

    [Fact]
    public void ALongLineIsTakenWhole()
    {
        var line = new string('x', 1_000_000);
        var document = DiffDocument.Create($"{line}\n", $"{line}\n", []);
        var rows = new RowList(RowLayout.TwoColumns, [Line(0, 0, RowKind.Equal)]);

        Assert.Equal(line, new RowSelection(RowColumn.New, new(0, 0), new(0, int.MaxValue)).TextIn(document, rows));
    }

    [Fact]
    public void UnifiedSelectionTakesEachRowsSide()
    {
        // One column: the removed row shows its old line, the added row its new line, whatever the nominal side.
        var (document, rows) = Sample(RowLayout.OneColumn);

        Assert.Equal("one\nTWO\nadded\nfour\nfive", new RowSelection(RowColumn.New, new(0, 0), new(5, 4)).TextIn(document, rows));
        Assert.Equal("one\nTWO\nadded\nfour\nfive", new RowSelection(RowColumn.Old, new(0, 0), new(5, 4)).TextIn(document, rows));
        Assert.Equal("dded\nfo", new RowSelection(RowColumn.New, new(4, 2), new(2, 1)).TextIn(document, rows));
    }
}
