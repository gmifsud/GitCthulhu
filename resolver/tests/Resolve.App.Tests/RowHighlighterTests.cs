using Avalonia.Headless.XUnit;
using Avalonia.Media;
using Resolve.App.Diff;
using Resolve.Core.Diff;

namespace Resolve.App.Tests;

public class RowHighlighterTests
{
    private static DiffDocument Document(string text) => DiffDocument.Create(text, text, []);

    [AvaloniaFact]
    public void ACSharpKeywordGetsThePaletteColour()
    {
        var highlighter = RowHighlighter.For("src/x.cs", Document("class A {}"));

        Assert.NotNull(highlighter);
        var span = Assert.Single(highlighter.ColoursOf(DiffSide.New, 0), span => span.Start == 0);
        Assert.Equal(5, span.Length);
        Assert.Equal(Color.Parse("#CF8E6D"), span.Colour);
        Assert.Equal(span, Assert.Single(highlighter.ColoursOf(DiffSide.Old, 0), span => span.Start == 0));
    }

    [AvaloniaFact]
    public void AnUnknownExtensionGivesNoHighlighter()
    {
        Assert.Null(RowHighlighter.For("x.unknownext", Document("class A {}")));
        Assert.Null(RowHighlighter.For("Makefile", Document("class A {}")));
    }

    [AvaloniaFact]
    public void ATexFileGivesNoHighlighterBecauseItsDefinitionCannotLoad()
    {
        Assert.Null(RowHighlighter.For("x.tex", Document("\\section{A}")));
    }

    [AvaloniaFact]
    public void TypeScriptUsesJavaScript()
    {
        Assert.Equal("JavaScript", RowHighlighter.DefinitionFor(".ts")?.Name);
        Assert.Equal("JavaScript", RowHighlighter.DefinitionFor(".TSX")?.Name);
    }

    [AvaloniaFact]
    public void MarkdownUsesMarkDown()
    {
        Assert.Equal("MarkDown", RowHighlighter.DefinitionFor(".md")?.Name);
    }

    [AvaloniaFact]
    public void LaterLinesAreRightAfterAJump()
    {
        var lines = new List<string> { "/* opened here" };
        lines.AddRange(Enumerable.Range(2, 498).Select(number => $"line {number}"));
        lines.Add("closed here */");
        var highlighter = RowHighlighter.For("x.cs", Document(string.Join('\n', lines)));

        Assert.NotNull(highlighter);
        var spans = highlighter.ColoursOf(DiffSide.New, 499);
        var span = Assert.Single(spans);
        Assert.Equal(new ColourSpan(0, "closed here */".Length, Color.Parse("#7A7E85")), span);
    }

    [AvaloniaFact]
    public void ALineOutsideTheDocumentHasNoColours()
    {
        var highlighter = RowHighlighter.For("x.cs", Document("class A {}"));

        Assert.NotNull(highlighter);
        Assert.Empty(highlighter.ColoursOf(DiffSide.New, 5));
        Assert.Empty(highlighter.ColoursOf(DiffSide.New, -1));
    }
}
