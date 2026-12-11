using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Tests;

public class DisplayDiffTests
{
    [Fact]
    public void ContextLinesAreEqualRuns()
    {
        var view = DisplayDiff.Of(["a", "b", "c"], 0, ["a", "X", "c"], 0);

        Assert.Equal(
            [
                new Run(new LineRange(0, 1), new LineRange(0, 1), RunKind.Equal),
                new Run(new LineRange(1, 2), new LineRange(1, 2), RunKind.Changed),
                new Run(new LineRange(2, 3), new LineRange(2, 3), RunKind.Equal),
            ],
            view.Runs);
    }

    [Fact]
    public void RemovedAndAddedRuns()
    {
        var added = DisplayDiff.Of(["a", "c"], 0, ["a", "b", "c"], 0);
        Assert.Contains(new Run(new LineRange(1, 1), new LineRange(1, 2), RunKind.Added), added.Runs);

        var removed = DisplayDiff.Of(["a", "b", "c"], 0, ["a", "c"], 0);
        Assert.Contains(new Run(new LineRange(1, 2), new LineRange(1, 1), RunKind.Removed), removed.Runs);
    }

    [Fact]
    public void ChangedWordsAreOnlyTheDifferentTokens()
    {
        var view = DisplayDiff.Of(["int total = a + b;"], 0, ["long total = a + c;"], 0);

        Assert.Equal([new WordSpan(0, 0, 3), new WordSpan(0, 16, 1)], view.OldWords);
        Assert.Equal([new WordSpan(0, 0, 4), new WordSpan(0, 17, 1)], view.NewWords);
    }

    [Fact]
    public void UnequalChangedRunPairsThenTintsTheRest()
    {
        var view = DisplayDiff.Of(["a1", "b1", "c1"], 0, ["a2", "b2", "c2", "d2", "e2"], 0);

        var run = Assert.Single(view.Runs);
        Assert.Equal(new Run(new LineRange(0, 3), new LineRange(0, 5), RunKind.Changed), run);
        Assert.Equal([0, 1, 2], view.OldWords.Select(w => w.Line).Distinct());
        Assert.Equal([0, 1, 2], view.NewWords.Select(w => w.Line).Distinct());
    }

    [Fact]
    public void LongLinesSkipTheWordDiff()
    {
        var view = DisplayDiff.Of(
            [new string('a', DisplayDiff.WordDiffLimit + 1)], 0,
            [new string('b', DisplayDiff.WordDiffLimit + 1)], 0);

        Assert.Empty(view.OldWords);
        Assert.Empty(view.NewWords);
    }

    [Fact]
    public void StartsAreAbsolute()
    {
        var view = DisplayDiff.Of(["a", "int x"], 40, ["a", "long x"], 42);

        Assert.Equal(
            [
                new Run(new LineRange(40, 41), new LineRange(42, 43), RunKind.Equal),
                new Run(new LineRange(41, 42), new LineRange(43, 44), RunKind.Changed),
            ],
            view.Runs);
        Assert.Equal([new WordSpan(41, 0, 3)], view.OldWords);
        Assert.Equal([new WordSpan(43, 0, 4)], view.NewWords);
    }
}
