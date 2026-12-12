using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.Core.Tests.Diff;

public class RowFindTests
{
    private static WindowHunk Hunk(int oldStart, int oldLines, int newStart, int newLines) =>
        new(oldStart, oldLines, newStart, newLines, []);

    [Fact]
    public void FindsOnBothSides()
    {
        // Line 2 changed ("two x" to "TWO x x"), a line added after it: rows 0 equal, 1 changed, 2 added, 3 equal.
        var document = DiffDocument.Create("one x\ntwo x\nthree\n", "one x\nTWO x x\nadded x\nthree\n", [Hunk(2, 1, 2, 2)]);

        var matches = RowFind.All(document, "x", matchCase: true);

        // In the order the lines appear side by side; on one row, by column, the old side first at the same column.
        Assert.Equal(
            [
                new FindMatch(RowColumn.Old, 0, 4, 1),
                new FindMatch(RowColumn.New, 0, 4, 1),
                new FindMatch(RowColumn.Old, 1, 4, 1),
                new FindMatch(RowColumn.New, 1, 4, 1),
                new FindMatch(RowColumn.New, 1, 6, 1),
                new FindMatch(RowColumn.New, 2, 6, 1),
            ],
            matches);
    }

    [Fact]
    public void ARemovedLineComesBeforeTheLinesAfterIt()
    {
        // "gone x" removed between two equal lines.
        var document = DiffDocument.Create("x a\ngone x\nx b\n", "x a\nx b\n", [Hunk(2, 1, 1, 0)]);

        var matches = RowFind.All(document, "x", matchCase: true);

        Assert.Equal(
            [
                new FindMatch(RowColumn.Old, 0, 0, 1),
                new FindMatch(RowColumn.New, 0, 0, 1),
                new FindMatch(RowColumn.Old, 1, 5, 1),
                new FindMatch(RowColumn.Old, 2, 0, 1),
                new FindMatch(RowColumn.New, 1, 0, 1),
            ],
            matches);
    }

    [Fact]
    public void CaseIsIgnoredUnlessAsked()
    {
        var document = DiffDocument.Create(null, "Needle needle NEEDLE\n", [Hunk(0, 0, 1, 1)]);

        Assert.Equal([0, 7, 14], RowFind.All(document, "needle", matchCase: false).Select(match => match.Start));
        Assert.Equal([7], RowFind.All(document, "needle", matchCase: true).Select(match => match.Start));
        Assert.All(RowFind.All(document, "needle", matchCase: false), match => Assert.Equal(6, match.Length));
    }

    [Fact]
    public void AnEmptyNeedleFindsNothing()
    {
        var document = DiffDocument.Create("a\n", "a\n", []);

        Assert.Empty(RowFind.All(document, string.Empty, matchCase: false));
        Assert.Empty(RowFind.All(document, "b", matchCase: false));
        Assert.Empty(RowFind.All(DiffDocument.Create(null, null, []), "a", matchCase: false));
    }

    [Fact]
    public void OverlappingMatchesDoNotOverlap()
    {
        var document = DiffDocument.Create(null, "aaa\naaaa\n", [Hunk(0, 0, 1, 2)]);

        Assert.Equal(
            [new FindMatch(RowColumn.New, 0, 0, 2), new FindMatch(RowColumn.New, 1, 0, 2), new FindMatch(RowColumn.New, 1, 2, 2)],
            RowFind.All(document, "aa", matchCase: true));
    }

    [Fact]
    public void AMatchStaysWithinALine()
    {
        var document = DiffDocument.Create(null, "ab\ncd\n", [Hunk(0, 0, 1, 2)]);

        Assert.Empty(RowFind.All(document, "b\nc", matchCase: true));
        Assert.Empty(RowFind.All(document, "bc", matchCase: true));
    }

    [Fact]
    public void LinesOfADocumentWithANoteAreSearchedToo()
    {
        // Hunks that do not fit the texts: the lines pair by number.
        var document = DiffDocument.Create("x\n", "y\nx\n", [Hunk(9, 1, 9, 1)]);
        Assert.NotNull(document.Note);

        Assert.Equal(
            [new FindMatch(RowColumn.Old, 0, 0, 1), new FindMatch(RowColumn.New, 1, 0, 1)],
            RowFind.All(document, "x", matchCase: true));
    }
}
