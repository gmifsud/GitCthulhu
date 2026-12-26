using Avalonia.Headless.XUnit;
using Avalonia.Media;
using Resolve.App.Diff;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Tests;

public class SentColoursTests
{
    private static readonly string[] Inks = ["keyword", "comment", "no_such_colour"];

    private static DiffDocument Document(string left, string right) => DiffDocument.Create(left, right, []);

    private static CodeColours Sent(int[][] left, int[][] right) => new(Inks, left, right);

    [AvaloniaFact]
    public void ARunIsDrawnInThePalettesColourForItsInk()
    {
        var document = Document("class A {}\n", "class A {} // b\nplain\n");
        var colours = SentColours.For(Sent([[0, 5, 0]], [[0, 5, 0, 11, 4, 1, 6, 1, 2], []]), document, null);

        Assert.NotNull(colours);
        Assert.Equal([new ColourSpan(0, 5, Color.Parse("#CF8E6D"))], colours.ColoursOf(DiffSide.Old, 0));
        // An ink the palette does not know stays the colour of the text.
        Assert.Equal(
            [new ColourSpan(0, 5, Color.Parse("#CF8E6D")), new ColourSpan(11, 4, Color.Parse("#7A7E85"))],
            colours.ColoursOf(DiffSide.New, 0));
        Assert.Empty(colours.ColoursOf(DiffSide.New, 1));
        Assert.Empty(colours.ColoursOf(DiffSide.New, 2));
        Assert.Empty(colours.ColoursOf(DiffSide.New, -1));
    }

    [AvaloniaFact]
    public void TheKindsOfWordOnlyGitCthulhuTellsApartHaveColoursToo()
    {
        var document = Document("class A {}\n", "class A {}\n");
        string[] inks = ["type_name", "variable", "constant", "operator", "punctuation"];
        var sent = new CodeColours(inks, [[6, 1, 0, 8, 2, 4]], [[0, 1, 1, 1, 1, 2, 2, 1, 3]]);
        var colours = SentColours.For(sent, document, null);

        Assert.NotNull(colours);
        Assert.Equal(
            [new ColourSpan(6, 1, Color.Parse("#5FBFB0")), new ColourSpan(8, 2, Color.Parse("#BCBEC4"))],
            colours.ColoursOf(DiffSide.Old, 0));
        Assert.Equal(
            [new ColourSpan(0, 1, Color.Parse("#BCBEC4")), new ColourSpan(1, 1, Color.Parse("#C77DBB")), new ColourSpan(2, 1, Color.Parse("#BCBEC4"))],
            colours.ColoursOf(DiffSide.New, 0));
    }

    [AvaloniaFact]
    public void ASideThatDoesNotFitItsLinesIsLeftToTheWindowsOwnColours()
    {
        var document = Document("class A {}\n", "class B {}\nclass C {}\n");
        var own = RowHighlighter.For("x.cs", document);
        Assert.NotNull(own);

        // One line of runs for two lines of text on the right: that side is not GitCthulhu's.
        var colours = SentColours.For(Sent([[6, 1, 1]], [[0, 5, 0]]), document, own);
        Assert.NotNull(colours);
        Assert.True(colours.Covers(DiffSide.Old));
        Assert.False(colours.Covers(DiffSide.New));
        Assert.Equal([new ColourSpan(6, 1, Color.Parse("#7A7E85"))], colours.ColoursOf(DiffSide.Old, 0));
        Assert.Equal(own.ColoursOf(DiffSide.New, 1), colours.ColoursOf(DiffSide.New, 1));

        // Neither side fits: nothing is taken.
        Assert.Null(SentColours.For(Sent([], [[0, 5, 0]]), document, own));
    }

    [AvaloniaTheory]
    [InlineData(new[] { 6, 5, 0 })]      // past the end of "class A {}"
    [InlineData(new[] { -1, 2, 0 })]
    [InlineData(new[] { 0, 5, 3 })]      // an ink that was not named
    [InlineData(new[] { 0, 5 })]         // not whole runs
    public void ARunThatCannotBeOfTheLineRejectsItsSide(int[] run)
    {
        var document = Document("class A {}\n", "class A {}\n");
        var colours = SentColours.For(Sent([run], [[0, 5, 0]]), document, null);
        Assert.NotNull(colours);
        Assert.False(colours.Covers(DiffSide.Old));
        Assert.True(colours.Covers(DiffSide.New));
        Assert.Empty(colours.ColoursOf(DiffSide.Old, 0));
    }

    [AvaloniaFact]
    public void ALineTooLongForGitCthulhuIsColouredByTheWindow()
    {
        var longLine = "class A { /*" + new string('x', SentColours.LongLine) + "*/ }";
        var document = Document("class A {}\n", longLine + "\nclass B {}\n");
        var own = RowHighlighter.For("x.cs", document);
        Assert.NotNull(own);
        var colours = SentColours.For(Sent([[]], [[], []]), document, own);
        Assert.NotNull(colours);

        Assert.NotEmpty(colours.ColoursOf(DiffSide.New, 0));
        Assert.Equal(own.ColoursOf(DiffSide.New, 0), colours.ColoursOf(DiffSide.New, 0));
        // A short line sent without colours is plain, as GitCthulhu has it.
        Assert.Empty(colours.ColoursOf(DiffSide.New, 1));
    }

    [AvaloniaFact]
    public void AReloadKeepsTheColoursOfTheSideThatDidNotChange()
    {
        var first = Document("class A {}\n", "class B {}\n");
        var colours = SentColours.For(Sent([[0, 5, 0]], [[0, 5, 0]]), first, null);
        Assert.NotNull(colours);

        var kept = colours.KeptFor(Document("class A {}\n", "struct B {}\n"), null);
        Assert.NotNull(kept);
        Assert.True(kept.Covers(DiffSide.Old));
        Assert.False(kept.Covers(DiffSide.New));
        Assert.Null(colours.KeptFor(Document("x\n", "y\n"), null));
    }
}
