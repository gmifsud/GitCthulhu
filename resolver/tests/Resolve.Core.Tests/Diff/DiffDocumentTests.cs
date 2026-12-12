using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;
using Resolve.Core.Resolution;

namespace Resolve.Core.Tests.Diff;

public class DiffDocumentTests
{
    private static WindowHunk Hunk(int oldStart, int oldLines, int newStart, int newLines) =>
        new(oldStart, oldLines, newStart, newLines, []);

    [Fact]
    public void LinesSplitWhereGitSplitsThem()
    {
        var document = DiffDocument.Create("a\r\nb\rc\n", "", []);

        Assert.Equal(["a", "b␍c"], document.OldLines);
        Assert.Equal(LineMap.LineCount("a\r\nb\rc\n"), document.OldLines.Count);
        Assert.Empty(document.NewLines);
    }

    [Fact]
    public void AHunkGivesRunsAndWords()
    {
        var document = DiffDocument.Create("a\nb\nc\n", "a\nB\nc\nd\n", [Hunk(2, 1, 2, 1), Hunk(3, 0, 4, 1)]);

        Assert.Null(document.Note);
        Assert.Equal(
            [
                new Run(new LineRange(1, 2), new LineRange(1, 2), RunKind.Changed),
                new Run(new LineRange(3, 3), new LineRange(3, 4), RunKind.Added),
            ],
            document.Runs.Where(run => run.Kind != RunKind.Equal));
        Assert.Equal(2, document.Hunks.Count);
        Assert.Single(document.OldWords);
        Assert.Single(document.NewWords);
        Assert.Equal(1, document.OldWords[0].Line);
        Assert.Equal(1, document.NewWords[0].Line);
    }

    [Fact]
    public void ARunSequenceIncludesEqualRunsInsideAHunk()
    {
        var document = DiffDocument.Create("a\nb\nc\n", "a\nB\nc\nd\n", [Hunk(1, 3, 1, 4)]);

        Assert.Equal(
            [
                new Run(new LineRange(0, 1), new LineRange(0, 1), RunKind.Equal),
                new Run(new LineRange(1, 2), new LineRange(1, 2), RunKind.Changed),
                new Run(new LineRange(2, 3), new LineRange(2, 3), RunKind.Equal),
                new Run(new LineRange(3, 3), new LineRange(3, 4), RunKind.Added),
            ],
            document.Runs);
    }

    [Fact]
    public void AHunkTheDisplayDiffSeesAsEqualIsChangedWhole()
    {
        var document = DiffDocument.Create("a\nb", "a\nb\n", [Hunk(2, 1, 2, 1)]);

        Assert.Equal([new Run(new LineRange(1, 2), new LineRange(1, 2), RunKind.Changed)], document.Runs);
        Assert.Empty(document.OldWords);
        Assert.Empty(document.NewWords);
    }

    [Fact]
    public void HunksThatDoNotFitGiveTheNote()
    {
        var document = DiffDocument.Create("a\n", "a\n", [Hunk(5, 1, 5, 1)]);

        Assert.Equal(DiffDocument.MismatchNote, document.Note);
        Assert.Empty(document.Runs);
        Assert.Empty(document.Hunks);
        Assert.Equal(["a"], document.OldLines);
        Assert.Equal(["a"], document.NewLines);
    }

    [Fact]
    public void AnAbsentSideIsNotAnEmptyOne()
    {
        Assert.True(DiffDocument.Create(null, "x\n", [Hunk(0, 0, 1, 1)]).LeftAbsent);
        Assert.False(DiffDocument.Create("", "x\n", [Hunk(0, 0, 1, 1)]).LeftAbsent);
        Assert.True(DiffDocument.Create("x\n", null, [Hunk(1, 1, 0, 0)]).RightAbsent);
    }

    [Fact]
    public void AnAbsentSideHasNoLinesAndStillValidatesHunks()
    {
        var added = DiffDocument.Create(null, "x\ny\n", [Hunk(0, 0, 1, 2)]);
        Assert.Null(added.Note);
        Assert.Empty(added.OldLines);
        Assert.Equal([new Run(new LineRange(0, 0), new LineRange(0, 2), RunKind.Added)], added.Runs);

        var wrong = DiffDocument.Create(null, "x\n", [Hunk(1, 1, 1, 1)]);
        Assert.Equal(DiffDocument.MismatchNote, wrong.Note);
    }
}
