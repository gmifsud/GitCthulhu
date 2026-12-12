using Avalonia.Headless.XUnit;
using Avalonia.Media;
using AvaloniaEdit.Highlighting;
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

    /// <summary>One file per built-in definition the diff window can pick, besides those the extension tests name.</summary>
    private static readonly string[] ColouredPaths =
    [
        "x.cs", "x.js", "x.ts", "x.html", "x.aspx", "x.boo", "x.atg", "x.css", "x.cpp", "x.java", "x.patch", "x.ps1",
        "x.php", "x.py", "x.sql", "x.vb", "x.xml", "README.md", "x.json",
    ];

    /// <summary>Every colour a definition can paint with: its named colours and every colour its rule sets reach, embedded languages' included.</summary>
    private static List<HighlightingColor> ColoursOf(IHighlightingDefinition definition)
    {
        var colours = new List<HighlightingColor>(definition.NamedHighlightingColors);
        var seen = new HashSet<HighlightingRuleSet>(ReferenceEqualityComparer.Instance);
        var pending = new Stack<HighlightingRuleSet>([definition.MainRuleSet]);
        while (pending.TryPop(out var ruleSet))
        {
            if (ruleSet is null || !seen.Add(ruleSet))
            {
                continue;
            }
            colours.AddRange(ruleSet.Rules.Select(rule => rule.Color));
            foreach (var span in ruleSet.Spans)
            {
                colours.AddRange([span.SpanColor, span.StartColor, span.EndColor]);
                pending.Push(span.RuleSet);
            }
        }
        return [.. colours.Where(colour => colour is not null)];
    }

    [AvaloniaFact]
    public void EverySyntaxColourReadsOnTheDiffBackground()
    {
        Color[] palette =
        [
            Color.Parse("#CF8E6D"), Color.Parse("#6AAB73"), Color.Parse("#7A7E85"),
            Color.Parse("#2AACB8"), Color.Parse("#B3AE60"), Color.Parse("#56A8F5"),
            Color.Parse("#C77DBB"), Color.Parse("#D5B778"), Color.Parse("#BABABA"),
        ];
        var definitions = new List<IHighlightingDefinition>();
        foreach (var path in ColouredPaths)
        {
            var definition = RowHighlighter.DefinitionFor(Path.GetExtension(path));
            Assert.NotNull(definition);
            Assert.True(RowHighlighter.Retune(definition), path);
            definitions.Add(definition);
        }
        Assert.Superset(
            new HashSet<string> { "MarkDown", "XML", "C#", "JavaScript", "Json" },
            definitions.Select(definition => definition.Name).ToHashSet());

        foreach (var definition in definitions)
        {
            Assert.All(ColoursOf(definition), colour =>
            {
                Assert.True(
                    colour.Foreground is null || palette.Contains(((ISolidColorBrush)colour.Foreground.GetBrush(null!)).Color),
                    $"{definition.Name} {colour.Name}: {colour.Foreground}");
                Assert.True(colour.Background is null, $"{definition.Name} {colour.Name} keeps a background");
                Assert.True(colour.FontWeight is null || colour.FontWeight == FontWeight.Normal, $"{definition.Name} {colour.Name} is {colour.FontWeight}");
            });
        }

        var highlighting = HighlightingManager.Instance;
        static Color ColourOf(HighlightingColor colour) => ((ISolidColorBrush)colour.Foreground.GetBrush(null!)).Color;
        void Expect(string definition, string name, string colour)
        {
            var found = ColoursOf(highlighting.GetDefinition(definition)).First(each => each.Name == name);
            Assert.Equal(Color.Parse(colour), ColourOf(found));
            Assert.True(found.FontWeight is null || found.FontWeight == FontWeight.Normal, $"{definition} {name} is {found.FontWeight}");
        }
        Assert.Null(highlighting.GetDefinition("C#").GetNamedColor("StringInterpolation").Foreground);
        foreach (var name in new[] { "Visibility", "Modifiers", "ParameterModifiers", "ThisOrBaseReference", "TrueFalse", "GetSetAddRemove" })
        {
            Expect("C#", name, "#CF8E6D");
        }
        Expect("C#", "DocComment", "#7A7E85");
        Expect("Json", "FieldName", "#C77DBB");
        Expect("Json", "Null", "#CF8E6D");
        Expect("Json", "Bool", "#CF8E6D");
        Expect("XML", "XmlTag", "#D5B778");
        Expect("XML", "AttributeName", "#BABABA");
        Expect("XML", "AttributeValue", "#6AAB73");
        Assert.Equal(
            Color.Parse("#2AACB8"),
            ((ISolidColorBrush)highlighting.GetDefinition("JavaScript").GetNamedColor("Digits").Foreground.GetBrush(null!)).Color);
        Assert.Equal(
            Color.Parse("#CF8E6D"),
            ((ISolidColorBrush)highlighting.GetDefinition("MarkDown").GetNamedColor("Heading").Foreground.GetBrush(null!)).Color);
        Assert.Null(highlighting.GetDefinition("MarkDown").GetNamedColor("BlockQuote").Foreground);
        Assert.Null(highlighting.GetDefinition("MarkDown").GetNamedColor("LineBreak").Background);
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
