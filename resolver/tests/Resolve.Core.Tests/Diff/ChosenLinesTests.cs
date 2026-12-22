using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.Core.Tests.Diff;

public sealed class ChosenLinesTests
{
    private const string Before = "top\na\nb\nc\nend\n";
    private const string After = "top\nA1\nB2\nC3\nend\n";

    /// <summary>What a selection from one row to another chooses in the only hunk; columns are 0 and the row's end.</summary>
    private static ChosenLines? Chosen(string left, string right, WindowHunk hunk, RowLayout layout, int from, int to, int endColumn = int.MaxValue)
    {
        var document = DiffDocument.Create(left, right, [hunk]);
        Assert.Null(document.Note);
        var rows = RowBuilder.Build(document, new ViewOptions(layout == RowLayout.OneColumn ? DiffMode.Unified : DiffMode.SideBySide), new HashSet<int>());
        return ChosenLines.In(document, rows, new RowSelection(RowColumn.New, new RowPosition(from, 0), new RowPosition(to, endColumn)), 0);
    }

    private static void Same(ChosenLines? chosen, int[] old, int[] added, int stage, int takeBack)
    {
        Assert.NotNull(chosen);
        Assert.Equal(old, chosen.Lines.Old);
        Assert.Equal(added, chosen.Lines.New);
        Assert.Equal((stage, takeBack), (chosen.StageCount, chosen.TakeBackCount));
    }

    [Fact]
    public void ARowSideBySideIsOneChange()
    {
        var hunk = new WindowHunk(1, 5, 1, 5, []);
        Same(Chosen(Before, After, hunk, RowLayout.TwoColumns, 2, 2), [3], [3], 1, 1);
        Same(Chosen(Before, After, hunk, RowLayout.TwoColumns, 0, 2), [2, 3], [2, 3], 2, 2);
        Assert.Null(Chosen(Before, After, hunk, RowLayout.TwoColumns, 0, 0));
    }

    [Fact]
    public void InOneColumnAnOldLineAndItsNewOneAreApart()
    {
        // Rows: top, a, b, c, A1, B2, C3, end.
        var hunk = new WindowHunk(1, 5, 1, 5, []);
        Same(Chosen(Before, After, hunk, RowLayout.OneColumn, 2, 2), [3], [], 1, 1);
        Same(Chosen(Before, After, hunk, RowLayout.OneColumn, 3, 4), [4], [2], 2, 2);
    }

    [Fact]
    public void StoppingBeforeARowsFirstCharacterDoesNotTouchIt()
    {
        var hunk = new WindowHunk(1, 5, 1, 5, []);
        Same(Chosen(Before, After, hunk, RowLayout.TwoColumns, 1, 2, endColumn: 0), [2], [2], 1, 1);
    }

    [Fact]
    public void EachHunkHasItsOwn()
    {
        var document = DiffDocument.Create("a\nx\ny\nb\n", "A\nx\ny\nB\n", [new WindowHunk(1, 1, 1, 1, []), new WindowHunk(4, 1, 4, 1, [])]);
        var rows = RowBuilder.Build(document, new ViewOptions(), new HashSet<int>());
        var all = new RowSelection(RowColumn.Old, new RowPosition(3, 1), new RowPosition(0, 0));
        Same(ChosenLines.In(document, rows, all, 0), [1], [1], 1, 1);
        Same(ChosenLines.In(document, rows, all, 1), [4], [4], 1, 1);
        Assert.Null(ChosenLines.In(document, rows, null, 0));
        Assert.Null(ChosenLines.In(document, rows, all with { Caret = all.Anchor }, 0));
    }

    [Fact]
    public void LinesTiedByAMissingLastNewlineAreCounted()
    {
        // `b` had no newline and gained one with `c`: git removes and adds it, though it reads the same. Staging `c`
        // brings `b` along; taking `c` back does not, as `b` then ends in the newline it has.
        var hunk = new WindowHunk(1, 2, 1, 3, []);
        Same(Chosen("a\nb", "a\nb\nc", hunk, RowLayout.TwoColumns, 2, 2), [], [3], 2, 1);
        Same(Chosen("a\nb", "a\nb\nc", hunk, RowLayout.OneColumn, 2, 2), [], [3], 3, 1);
    }
}
