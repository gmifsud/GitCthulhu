using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Editor;
using Resolve.App.Panes;
using Resolve.Core.DiffWindow;
using Resolve.Core.Resolution;

namespace Resolve.App.Tests;

public class TwoPaneViewTests
{
    private const string MismatchNote = "The file changed while it was read: refresh to align it.";
    private const string LoneCarriageReturnNote = "Lone carriage returns in this file stop the panes aligning: hunk actions are off.";

    private static ToWindow.Show Show(string left, string right, params WindowHunk[] hunks) =>
        new(1, "repo", "file.txt", FileStatus.Modified, null, "Index", "Working tree", left, right, false, false, hunks, [new WindowFile("file.txt", FileStatus.Modified)]);

    private static string Lines(int count, string newLine = "\n") =>
        string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}{newLine}"));

    private static (Window Window, TwoPaneView View) Host(ToWindow.Show show, double height = 600)
    {
        var view = new TwoPaneView(show);
        var window = new Window { Width = 1000, Height = height, Content = view };
        window.Show();
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
        window.UpdateLayout();
        return (window, view);
    }

    /// <summary>Visible buttons with a text label: the hunk actions (the scroll bars' buttons have none).</summary>
    private static List<Button> VisibleButtons(Control root) =>
        [.. root.GetVisualDescendants().OfType<Button>().Where(button => button.IsEffectivelyVisible && button.Content is string)];

    /// <summary>Ten lines; the right drops line 3 and gains "new" after line 7.</summary>
    private static ToWindow.Show RemovedAndAdded()
    {
        var left = Lines(10);
        var right = "line 1\nline 2\nline 4\nline 5\nline 6\nline 7\nnew\nline 8\nline 9\nline 10\n";
        return Show(
            left,
            right,
            new WindowHunk(3, 1, 2, 0, [HunkAction.Stage]),
            new WindowHunk(7, 0, 7, 1, [HunkAction.Stage]));
    }

    /// <summary>Ten lines; line 5 is "LINE five" on the right, in one hunk with three lines of context either side.</summary>
    private static ToWindow.Show OneChangedLineInContext() =>
        Show(Lines(10), Lines(10).Replace("line 5\n", "LINE five\n", StringComparison.Ordinal), new WindowHunk(2, 7, 2, 7, [HunkAction.Stage]));

    private static string[] LinesOf(string text) => text.Split('\n')[..^1];

    [AvaloniaFact]
    public void AddedAndRemovedLinesTakeTheirTints()
    {
        var (_, view) = Host(RemovedAndAdded());
        var left = (AvaloniaEditSurface)view.Left;
        var right = (AvaloniaEditSurface)view.Right;

        Assert.Null(view.Note);
        Assert.Equal(
            [
                new BandBlock(new(2, 3), new(2, 2), RegionTint.Removed),
                new BandBlock(new(7, 7), new(6, 7), RegionTint.Added),
            ],
            view.Band.Blocks);
        Assert.Equal(RegionTint.Removed, left.TintAt(2));
        Assert.Null(left.TintAt(1));
        Assert.Null(left.TintAt(3));
        Assert.Null(left.TintAt(7));
        Assert.Equal(RegionTint.Added, right.TintAt(6));
        Assert.Null(right.TintAt(2));
        Assert.Null(right.TintAt(7));
        Assert.Empty(left.Words);
        Assert.Empty(right.Words);
    }

    [AvaloniaFact]
    public void OnlyChangedLinesAreTinted()
    {
        var (_, view) = Host(OneChangedLineInContext());

        foreach (var surface in new[] { (AvaloniaEditSurface)view.Left, (AvaloniaEditSurface)view.Right })
        {
            Assert.All([1, 2, 3, 5, 6, 7], line => Assert.Null(surface.TintAt(line)));
            Assert.Equal(RegionTint.Changed, surface.TintAt(4));
        }
        Assert.Equal([new BandBlock(new(4, 5), new(4, 5), RegionTint.Changed)], view.Band.Blocks);
        Assert.Equal([new Run(new(4, 5), new(4, 5), RunKind.Changed)], view.Runs.Where(run => run.Kind != RunKind.Equal));
    }

    [AvaloniaFact]
    public void ChangedWordsAreTinted()
    {
        var show = OneChangedLineInContext();
        var expected = DisplayDiff.Of(LinesOf(show.LeftText)[1..8], 1, LinesOf(show.RightText)[1..8], 1);

        var (_, view) = Host(show);

        // The two sides' spans differ ("5" against "five"), so swapping them would show.
        Assert.NotEqual(expected.OldWords, expected.NewWords);
        Assert.Equal(expected.OldWords,((AvaloniaEditSurface)view.Left).Words);
        Assert.Equal(expected.NewWords, ((AvaloniaEditSurface)view.Right).Words);
    }

    [AvaloniaFact]
    public void BandsFollowRunsNotHunks()
    {
        // One hunk: line 3 changes, line 4 is context, "new" is added before line 5.
        var right = "line 1\nline 2\nLINE 3\nline 4\nnew\nline 5\nline 6\n";
        var (_, view) = Host(Show(Lines(6), right, new WindowHunk(3, 3, 3, 4, [HunkAction.Stage])));

        Assert.Equal(
            [
                new BandBlock(new(2, 3), new(2, 3), RegionTint.Changed),
                new BandBlock(new(4, 4), new(4, 5), RegionTint.Added),
            ],
            view.Band.Blocks);
        Assert.Null(((AvaloniaEditSurface)view.Right).TintAt(3));
        Assert.Equal(RegionTint.Added, ((AvaloniaEditSurface)view.Right).TintAt(4));
    }

    [Fact]
    public void MergeTintsKeepTheirColours()
    {
        static Color WashOf(RegionTint tint) => ((ISolidColorBrush)RegionBackground.WashFor(tint)).Color;
        static Color InkOf(RegionTint tint) => ((ISolidColorBrush)RegionBackground.InkFor(tint)).Color;

        Assert.Equal(Color.FromArgb(80, 239, 68, 68), WashOf(RegionTint.Unresolved));
        Assert.Equal(Color.FromArgb(60, 59, 130, 246), WashOf(RegionTint.FromLeft));
        Assert.Equal(Color.FromArgb(60, 34, 197, 94), WashOf(RegionTint.FromRight));
        Assert.Equal(Color.FromArgb(50, 168, 85, 247), WashOf(RegionTint.Both));
        Assert.Equal(Color.FromArgb(60, 245, 158, 11), WashOf(RegionTint.Manual));
        Assert.Equal(Color.FromArgb(30, 148, 163, 184), WashOf(RegionTint.Applied));
        Assert.Equal(Color.FromRgb(239, 68, 68), InkOf(RegionTint.Unresolved));
        Assert.Equal(Color.FromRgb(59, 130, 246), InkOf(RegionTint.FromLeft));
        Assert.Equal(Color.FromRgb(34, 197, 94), InkOf(RegionTint.FromRight));
        Assert.Equal(Color.FromRgb(168, 85, 247), InkOf(RegionTint.Both));
        Assert.Equal(Color.FromRgb(245, 158, 11), InkOf(RegionTint.Manual));
        Assert.Equal(Color.FromRgb(148, 163, 184), InkOf(RegionTint.Applied));
        Assert.Equal(Color.Parse("#294436"), WashOf(RegionTint.Added));
        Assert.Equal(Color.Parse("#2A3A55"), WashOf(RegionTint.Changed));
        Assert.Equal(Color.Parse("#3A3D41"), WashOf(RegionTint.Removed));
    }

    /// <summary>One file per built-in definition the diff look can pick, besides those the extension test names.</summary>
    private static readonly string[] ColouredPaths =
    [
        "x.cs", "x.js", "x.ts", "x.html", "x.aspx", "x.boo", "x.atg", "x.css", "x.cpp", "x.java", "x.patch", "x.ps1",
        "x.php", "x.py", "x.sql", "x.vb", "x.xml", "README.md", "x.json",
    ];

    /// <summary>Every colour a definition can paint with: its named colours and every colour its rule sets reach, embedded languages' included.</summary>
    private static List<AvaloniaEdit.Highlighting.HighlightingColor> ColoursOf(AvaloniaEdit.Highlighting.IHighlightingDefinition definition)
    {
        var colours = new List<AvaloniaEdit.Highlighting.HighlightingColor>(definition.NamedHighlightingColors);
        var seen = new HashSet<AvaloniaEdit.Highlighting.HighlightingRuleSet>(ReferenceEqualityComparer.Instance);
        var pending = new Stack<AvaloniaEdit.Highlighting.HighlightingRuleSet>([definition.MainRuleSet]);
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
        var surface = new AvaloniaEditSurface("", readOnly: true, "\n");
        var definitions = new List<AvaloniaEdit.Highlighting.IHighlightingDefinition>();
        foreach (var path in ColouredPaths)
        {
            surface.UseDiffLook(path);
            Assert.NotNull(surface.SyntaxHighlighting);
            definitions.Add(surface.SyntaxHighlighting);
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

        var highlighting = AvaloniaEdit.Highlighting.HighlightingManager.Instance;
        static Color ColourOf(AvaloniaEdit.Highlighting.HighlightingColor colour) => ((ISolidColorBrush)colour.Foreground.GetBrush(null!)).Color;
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

        // AvaloniaEdit 12.0.0's own TeX definition cannot load (it has no main rule set): such a file is shown uncoloured.
        surface.UseDiffLook("x.tex");
        Assert.Null(surface.SyntaxHighlighting);
    }

    [AvaloniaFact]
    public void ACsFileIsColouredAndAnUnknownOneIsNot()
    {
        var show = OneChangedLineInContext();
        var (window, view) = Host(show with { Path = "src/x.cs" });
        var left = (AvaloniaEditSurface)view.Left;
        var right = (AvaloniaEditSurface)view.Right;
        static Color ColourOf(AvaloniaEdit.Highlighting.IHighlightingDefinition definition, string name) =>
            ((ISolidColorBrush)definition.GetNamedColor(name).Foreground.GetBrush(null!)).Color;

        Assert.Equal("C#", left.SyntaxHighlighting?.Name);
        Assert.Equal("C#", right.SyntaxHighlighting?.Name);
        Assert.Equal(Color.Parse("#CF8E6D"), ColourOf(right.SyntaxHighlighting!, "Keywords"));
        Assert.Equal(Color.Parse("#7A7E85"), ColourOf(right.SyntaxHighlighting!, "Comment"));
        Assert.Equal(Color.Parse("#1E1F22"), ((ISolidColorBrush)((TemplatedControl)right.View).Background!).Color);
        Assert.Equal(Color.Parse("#BCBEC4"), ((ISolidColorBrush)((TemplatedControl)right.View).Foreground!).Color);

        view.Load(show with { Path = "x.unknownext" });
        window.UpdateLayout();
        Assert.Null(left.SyntaxHighlighting);
        Assert.Null(right.SyntaxHighlighting);

        view.Load(show with { Path = "x.ts" });
        Assert.Equal("JavaScript", right.SyntaxHighlighting?.Name);

        view.Load(show with { Path = "README.md" });
        Assert.Equal("MarkDown", right.SyntaxHighlighting?.Name);
    }

    [AvaloniaFact]
    public void NumbersShowForEachVisibleLineOnBothSides()
    {
        var (_, view) = Host(Show(Lines(200), Lines(200)));

        var numbers = view.Band.Numbers().ToList();

        var left = numbers.Where(number => number.Left).ToList();
        var right = numbers.Where(number => !number.Left).ToList();
        Assert.NotEmpty(left);
        Assert.Equal(left.Count, right.Count);
        Assert.Equal(Enumerable.Range(1, left.Count), left.Select(number => number.Line));
        Assert.Equal(Enumerable.Range(1, right.Count), right.Select(number => number.Line));
        Assert.True(left.Count < 200);
        Assert.Equal(0, left[0].Y, 1);
        Assert.Equal(view.Left.LineToY(1), left[1].Y, 1);
    }

    [AvaloniaFact]
    public void ChangedLinesHaveBrightNumbers()
    {
        var (_, view) = Host(OneChangedLineInContext());

        var numbers = view.Band.Numbers().ToList();

        Assert.Equal([5], numbers.Where(number => number.Left && number.Changed).Select(number => number.Line));
        Assert.Equal([5], numbers.Where(number => !number.Left && number.Changed).Select(number => number.Line));
        Assert.Contains(numbers, number => number.Left && number.Line == 4 && !number.Changed);
    }

    [AvaloniaFact]
    public void NumbersFollowScrollAndLoad()
    {
        var (window, view) = Host(Show(Lines(200), Lines(200)));

        view.Left.ScrollTo(view.Left.LineToY(20));
        window.UpdateLayout();
        Assert.Equal(21, view.Band.Numbers().Where(number => number.Left).Min(number => number.Line));

        view.Load(Show(Lines(3), Lines(3)));
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
        window.UpdateLayout();
        Assert.Equal([1, 2, 3], view.Band.Numbers().Where(number => number.Left).Select(number => number.Line));
        Assert.Equal([1, 2, 3], view.Band.Numbers().Where(number => !number.Left).Select(number => number.Line));
    }

    [AvaloniaFact]
    public void TheMergeWindowDrawsNoNumbers()
    {
        var side = new AvaloniaEditSurface(Lines(5), readOnly: true, "\n");
        var result = new AvaloniaEditSurface(Lines(5), readOnly: true, "\n");

        var band = new BandCanvas(side, result, sideIsLeft: true);

        Assert.Empty(band.Numbers());
    }

    [AvaloniaFact]
    public void ChangedNumbersUseEachSidesOwnRange()
    {
        var rightLines = LinesOf(Lines(10)).ToList();
        rightLines.InsertRange(5, ["new a", "new b"]);
        var right = string.Concat(rightLines.Select(line => line + "\n"));
        var (_, view) = Host(Show(Lines(10), right, new WindowHunk(5, 0, 6, 2, [HunkAction.Stage])));

        var numbers = view.Band.Numbers().ToList();

        Assert.DoesNotContain(numbers, number => number.Left && number.Changed);
        Assert.Equal([6, 7], numbers.Where(number => !number.Left && number.Changed).Select(number => number.Line));
    }

    [AvaloniaFact]
    public void NotesDrawPlainNumbers()
    {
        var stale = Show(Lines(5), Lines(5).Replace("line 3", "LINE 3", StringComparison.Ordinal), new WindowHunk(10, 2, 10, 2, [HunkAction.Stage]));
        var (_, view) = Host(stale);

        var numbers = view.Band.Numbers().ToList();

        Assert.NotNull(view.Note);
        Assert.NotEmpty(numbers);
        Assert.DoesNotContain(numbers, number => number.Changed);
    }

    [AvaloniaFact]
    public void LongFilesShowWholeNumbers()
    {
        var (window, view) = Host(Show(Lines(100_000), Lines(100_000)));
        var band = view.Band;
        view.Left.ScrollTo(view.Left.LineToY(99_980));
        window.UpdateLayout();

        var numbers = band.Numbers().ToList();

        Assert.Contains(numbers, number => number.Line == 100_000);
        Assert.All(numbers, number => Assert.True(
            BandCanvas.NumberWidth(number.Line) + (2 * BandCanvas.NumberMargin) <= band.NumberFieldWidth + 0.001,
            $"{number.Line} does not fit"));
        Assert.True(band.Bounds.Width >= (2 * band.NumberFieldWidth) + 16);

        view.Load(Show(Lines(5), Lines(5)));
        window.UpdateLayout();
        Assert.True(band.NumberFieldWidth < 60);
    }

    [AvaloniaFact]
    public void ScrollingTheLeftFollowsOnTheRight()
    {
        // Ten lines are inserted after line 5 of 200.
        var left = Lines(200);
        var rightLines = left.Split('\n')[..^1].ToList();
        rightLines.InsertRange(5, Enumerable.Range(1, 10).Select(number => $"new {number}"));
        var right = string.Concat(rightLines.Select(line => line + "\n"));
        var show = Show(left, right, new WindowHunk(5, 0, 6, 10, [HunkAction.Stage]));
        var map = LineMap.Build(Protocol.Blocks(show.Hunks), 200, 210);
        var (window, view) = Host(show);

        var lineHeight = view.Left.LineToY(1);
        view.Left.ScrollTo(view.Left.LineToY(50) + (lineHeight / 2));
        window.UpdateLayout();

        Assert.Equal(60.5, map.ToResult(50.5), 3);
        Assert.Equal(map.ToResult(50.5) * view.Right.LineToY(1), view.Right.VerticalOffset, 1);

        view.Right.ScrollTo(view.Right.LineToY(30));
        window.UpdateLayout();
        Assert.Equal(map.ToSide(30) * view.Left.LineToY(1), view.Left.VerticalOffset, 1);
        Assert.Equal(view.Right.LineToY(30), view.Right.VerticalOffset, 1);
    }

    [AvaloniaFact]
    public void MismatchedHunksShowTheTextsWithoutBands()
    {
        var left = Lines(5);
        var right = Lines(5).Replace("line 3", "LINE 3", StringComparison.Ordinal);
        // The hunk runs past the end of both texts: they changed after the diff was taken.
        var stale = Show(left, right, new WindowHunk(10, 2, 10, 2, [HunkAction.Stage, HunkAction.Discard]));

        var (window, view) = Host(stale);

        Assert.Equal(MismatchNote, view.Note);
        Assert.Equal(left, ((AvaloniaEditSurface)view.Left).Text);
        Assert.Equal(right, ((AvaloniaEditSurface)view.Right).Text);
        Assert.Empty(view.Band.Blocks);
        Assert.All(Enumerable.Range(0, 6), line =>
        {
            Assert.Null(((AvaloniaEditSurface)view.Left).TintAt(line));
            Assert.Null(((AvaloniaEditSurface)view.Right).TintAt(line));
        });
        Assert.Empty(((AvaloniaEditSurface)view.Left).Words);
        Assert.Empty(((AvaloniaEditSurface)view.Right).Words);
        Assert.Empty(view.Runs);
        Assert.Empty(VisibleButtons(view));
        Assert.Equal(-1, view.HunkAt(2));
        view.GoToHunk(0);
        view.Left.ScrollTo(view.Left.LineToY(2));
        window.UpdateLayout();

        view.Load(Show(left, right, new WindowHunk(3, 1, 3, 1, [HunkAction.Stage])));
        window.UpdateLayout();

        Assert.Null(view.Note);
        Assert.Single(view.Band.Blocks);
        Assert.Equal(RegionTint.Changed, ((AvaloniaEditSurface)view.Right).TintAt(2));
        Assert.NotEmpty(((AvaloniaEditSurface)view.Right).Words);
        Assert.Equal(0, view.HunkAt(2));
    }

    [AvaloniaFact]
    public void ALoneCarriageReturnTurnsActionsOff()
    {
        // Git counts two lines before "c"; the editor breaks at the lone CR too and shows "c" on line 2, not 1.
        var stray = Show("a\rb\nc\n", "a\rb\nC\n", new WindowHunk(2, 1, 2, 1, [HunkAction.Stage, HunkAction.Discard]));

        var (window, view) = Host(stray);

        Assert.Equal(LoneCarriageReturnNote, view.Note);
        Assert.Empty(VisibleButtons(view));
        Assert.Empty(view.Band.Blocks);
        Assert.All(Enumerable.Range(0, 4), line =>
        {
            Assert.Null(((AvaloniaEditSurface)view.Left).TintAt(line));
            Assert.Null(((AvaloniaEditSurface)view.Right).TintAt(line));
        });
        Assert.Empty(((AvaloniaEditSurface)view.Left).Words);
        Assert.Empty(((AvaloniaEditSurface)view.Right).Words);
        Assert.Empty(view.Runs);
        Assert.All(Enumerable.Range(0, 4), line => Assert.Equal(-1, view.HunkAt(line)));
        view.GoToHunk(0);
        Assert.Equal(0, view.Right.CaretLine);

        view.Load(Show("a\nb\nc\n", "a\nb\nC\n", new WindowHunk(3, 1, 3, 1, [HunkAction.Stage])));
        window.UpdateLayout();

        Assert.Null(view.Note);
        Assert.Single(view.Band.Blocks);
        Assert.Equal(["Stage hunk"], VisibleButtons(view).Select(button => button.Content as string));
        Assert.Equal(0, view.HunkAt(2));
    }

    [AvaloniaFact]
    public void CrlfAndMissingFinalNewlineAlign()
    {
        // Sixty CRLF lines. The right changes line 10 into two lines, and ends its last line with a newline the left lacks.
        var left = Lines(60, "\r\n")[..^2].Replace("line 10\r\n", "ten\r\n", StringComparison.Ordinal);
        var right = Lines(60, "\r\n").Replace("line 10\r\n", "TEN\r\nmore\r\n", StringComparison.Ordinal);
        var show = Show(
            left,
            right,
            new WindowHunk(10, 1, 10, 2, [HunkAction.Stage]),
            new WindowHunk(60, 1, 61, 1, [HunkAction.Stage]));

        var (window, view) = Host(show, height: 400);

        Assert.Null(view.Note);
        Assert.Equal(left, ((AvaloniaEditSurface)view.Left).Text);
        Assert.Equal(right, ((AvaloniaEditSurface)view.Right).Text);
        // The last hunk differs only in its line ending, which the display diff does not see: it is tinted whole.
        Assert.Equal(
            [
                new BandBlock(new(9, 10), new(9, 11), RegionTint.Changed),
                new BandBlock(new(59, 60), new(60, 61), RegionTint.Changed),
            ],
            view.Band.Blocks);
        Assert.Equal(RegionTint.Changed, ((AvaloniaEditSurface)view.Right).TintAt(10));
        Assert.Null(((AvaloniaEditSurface)view.Right).TintAt(11));

        view.Left.ScrollTo(view.Left.LineToY(20));
        window.UpdateLayout();
        Assert.Equal(view.Right.LineToY(21), view.Right.VerticalOffset, 1);
    }

    [AvaloniaFact]
    public void ActionsFollowTheHunk()
    {
        var left = Lines(200);
        var right = left.Replace("line 31\n", "LINE 31\n", StringComparison.Ordinal);
        var show = Show(left, right, new WindowHunk(31, 1, 31, 1, [HunkAction.Stage, HunkAction.Discard]));
        var (window, view) = Host(show);
        var requested = new List<(int, HunkAction)>();
        view.HunkRequested += (hunk, action) => requested.Add((hunk, action));

        var buttons = VisibleButtons(view);
        Assert.Equal(["Stage hunk", "Discard hunk"], buttons.Select(button => button.Content as string));
        var discard = buttons[1];
        double Top() => discard.TranslatePoint(new Point(0, 0), view.Right.View)!.Value.Y;
        // Within a pixel: layout rounds the row's position.
        Assert.Equal(view.Right.LineToY(30), Top(), tolerance: 1.0);

        view.Right.ScrollTo(view.Right.LineToY(20));
        window.UpdateLayout();
        Assert.Equal(view.Right.LineToY(10), Top(), tolerance: 1.0);

        var centre = discard.TranslatePoint(new Point(discard.Bounds.Width / 2, discard.Bounds.Height / 2), window)!.Value;
        window.MouseDown(centre, MouseButton.Left);
        window.MouseUp(centre, MouseButton.Left);

        Assert.Equal([(0, HunkAction.Discard)], requested);
    }

    [AvaloniaFact]
    public void HeadersShowLabelAndPath()
    {
        var show = OneChangedLineInContext();
        var (window, view) = Host(show);

        Assert.Equal("Index  file.txt", view.LeftHeader.Text);
        Assert.Equal("Working tree  file.txt", view.RightHeader.Text);
        Assert.Equal(1, view.DifferenceCount);

        view.Load(show with { LeftLabel = "HEAD", RightLabel = "Index", Path = "src/other.txt" });
        window.UpdateLayout();

        Assert.Equal("HEAD  src/other.txt", view.LeftHeader.Text);
        Assert.Equal("Index  src/other.txt", view.RightHeader.Text);
    }

    [AvaloniaFact]
    public void MarksStayInsideTheBar()
    {
        // A one-line file changed whole, and a long file whose first line changes and whose last line goes.
        var longRight = Lines(100_000)[..^"line 100000\n".Length].Replace("line 1\n", "LINE 1\n", StringComparison.Ordinal);
        ToWindow.Show[] shows =
        [
            Show("a\n", "b\n", new WindowHunk(1, 1, 1, 1, [HunkAction.Stage])),
            Show(Lines(100_000), longRight, new WindowHunk(1, 1, 1, 1, [HunkAction.Stage]), new WindowHunk(100_000, 1, 99_999, 0, [HunkAction.Stage])),
        ];
        RegionTint[][] tints = [[RegionTint.Changed], [RegionTint.Changed, RegionTint.Removed]];

        for (var index = 0; index < shows.Length; index++)
        {
            var (_, view) = Host(shows[index]);
            var height = view.ChangeMarks.Bounds.Height;

            Assert.Null(view.Note);
            Assert.True(height > 100, $"the bar is {height} px tall");
            Assert.Equal(10, view.ChangeMarks.Bounds.Width, 3);
            Assert.Equal(tints[index], view.ChangeMarks.Marks.Select(mark => mark.Tint));
            Assert.Equal(view.DifferenceCount, view.ChangeMarks.Marks.Count);
            Assert.All(view.ChangeMarks.Marks, mark =>
            {
                Assert.True(mark.Top >= 0, $"{mark} starts above the bar");
                Assert.True(mark.Height >= 2, $"{mark} is too thin to see");
                Assert.True(mark.Top + mark.Height <= height + 0.001, $"{mark} ends below the bar of {height}");
            });
        }
    }

    [AvaloniaFact]
    public void AWholeFileChangeFillsTheBar()
    {
        // Git counts one line in "a\n"; the editor also shows the empty line after it, which is not part of the file.
        var (_, view) = Host(Show("a\n", "b\n", new WindowHunk(1, 1, 1, 1, [HunkAction.Stage])));

        var mark = Assert.Single(view.ChangeMarks.Marks);

        Assert.Equal(0, mark.Top, 3);
        Assert.Equal(view.ChangeMarks.Bounds.Height, mark.Height, 3);
    }

    [Fact]
    public void MarksAreBrightOnTheDarkBackground()
    {
        static Color MarkOf(RegionTint tint) => ((ISolidColorBrush)ChangeMarks.MarkFor(tint)).Color;

        Assert.Equal(Color.Parse("#5FB865"), MarkOf(RegionTint.Added));
        Assert.Equal(Color.Parse("#5A8DD6"), MarkOf(RegionTint.Changed));
        Assert.Equal(Color.Parse("#868A91"), MarkOf(RegionTint.Removed));
    }

    [AvaloniaFact]
    public void ClickingAMarkScrolls()
    {
        var right = Lines(200).Replace("line 150\n", "LINE 150\n", StringComparison.Ordinal);
        var (window, view) = Host(Show(Lines(200), right, new WindowHunk(150, 1, 150, 1, [HunkAction.Stage])));
        Assert.Equal(0, view.Right.VerticalOffset);

        var mark = Assert.Single(view.ChangeMarks.Marks);
        var point = view.ChangeMarks.TranslatePoint(new Point(view.ChangeMarks.Bounds.Width / 2, mark.Top + (mark.Height / 2)), window)!.Value;
        window.MouseDown(point, MouseButton.Left);
        window.MouseUp(point, MouseButton.Left);
        window.UpdateLayout();

        var first = view.Right.YToLine(view.Right.VerticalOffset);
        var last = view.Right.YToLine(view.Right.VerticalOffset + view.Right.ViewportHeight);
        Assert.True(view.Right.VerticalOffset > 0);
        Assert.InRange(149, first, last - 1);
        // The left pane follows through the map.
        Assert.Equal(view.Right.VerticalOffset, view.Left.VerticalOffset, 1);
    }

    [AvaloniaFact]
    public void NoMarksWhileANoteShows()
    {
        var stale = Show(Lines(5), Lines(5).Replace("line 3", "LINE 3", StringComparison.Ordinal), new WindowHunk(10, 2, 10, 2, [HunkAction.Stage]));
        var stray = Show("a\rb\nc\n", "a\rb\nC\n", new WindowHunk(2, 1, 2, 1, [HunkAction.Stage]));

        foreach (var show in new[] { stale, stray })
        {
            var (window, view) = Host(show);

            Assert.NotNull(view.Note);
            Assert.Empty(view.ChangeMarks.Marks);
            Assert.Equal(0, view.DifferenceCount);

            view.Load(OneChangedLineInContext());
            window.UpdateLayout();
            Assert.Single(view.ChangeMarks.Marks);
        }
    }

    [AvaloniaFact]
    public void GoToHunkMovesTheCaretAndHunkAtFindsIt()
    {
        var (_, view) = Host(RemovedAndAdded());

        view.GoToHunk(1);
        Assert.Equal(6, view.Right.CaretLine);
        Assert.Equal(1, view.HunkAt(view.Right.CaretLine));

        view.GoToHunk(0);
        Assert.Equal(2, view.Right.CaretLine);
        Assert.Equal(0, view.HunkAt(view.Right.CaretLine));

        Assert.Equal(-1, view.HunkAt(0));
        Assert.Equal(-1, view.HunkAt(3));
        Assert.Equal(-1, view.HunkAt(7));
    }

    [AvaloniaFact]
    public void PanesShareTheWidthAndTheGutterFitsTheBand()
    {
        var (window, view) = Host(OneChangedLineInContext());

        // Nothing can drag the gutter narrower than its numbers.
        Assert.Empty(view.GetVisualDescendants().OfType<GridSplitter>());
        var widths = new List<double>();
        foreach (var show in new[] { Show(Lines(5), Lines(5)), Show(Lines(100_000), Lines(100_000)) })
        {
            view.Load(show);
            window.UpdateLayout();

            var column = view.ColumnDefinitions[Grid.GetColumn(view.Band)];
            Assert.Equal(view.Band.DesiredSize.Width, column.ActualWidth, 3);
            Assert.Equal(view.Band.DesiredSize.Width, view.Band.Bounds.Width, 3);
            Assert.True(view.Left.View.Bounds.Width > 100);
            Assert.Equal(view.Left.View.Bounds.Width, view.Right.View.Bounds.Width, 1);
            // The right header sits over the right pane, and the marks stay right of it.
            Assert.Equal(view.Right.View.Bounds.X, view.RightHeader.Bounds.X - view.RightHeader.Margin.Left, 1);
            Assert.Equal(view.Right.View.Bounds.Right, view.ChangeMarks.Bounds.X, 1);
            widths.Add(column.ActualWidth);
        }
        Assert.True(widths[1] > widths[0], $"the gutter stayed {widths[0]} wide for six-digit numbers");
    }

    [AvaloniaFact]
    public void DifferencesAreFoundByTheirRightLine()
    {
        // One hunk holds two changed lines (2 and 4) with a line of context between them.
        var right = Lines(8).Replace("line 2\n", "TWO\n", StringComparison.Ordinal).Replace("line 4\n", "FOUR\n", StringComparison.Ordinal);
        var (_, view) = Host(Show(Lines(8), right, new WindowHunk(2, 3, 2, 3, [HunkAction.Stage])));

        Assert.Equal(1, view.HunkCount);
        Assert.Equal(2, view.DifferenceCount);
        Assert.Equal([1, 3], Enumerable.Range(0, view.DifferenceCount).Select(view.DifferenceLine));
        Assert.Equal([-1, 0, -1, 1, -1], Enumerable.Range(0, 5).Select(view.DifferenceAt));
    }

    [AvaloniaFact]
    public void TheHandShowsOnlyOverAMark()
    {
        var right = Lines(200).Replace("line 150\n", "LINE 150\n", StringComparison.Ordinal);
        var (window, view) = Host(Show(Lines(200), right, new WindowHunk(150, 1, 150, 1, [HunkAction.Stage])));
        var marks = view.ChangeMarks;
        var mark = Assert.Single(marks.Marks);
        Point At(double y) => marks.TranslatePoint(new Point(marks.Bounds.Width / 2, y), window)!.Value;

        window.MouseMove(At(mark.Top + (mark.Height / 2)));
        Assert.NotNull(marks.Cursor);

        window.MouseMove(At(5));
        Assert.Null(marks.Cursor);
    }

    [AvaloniaFact]
    public void ScrollingDrawsNumbersWithoutNewText()
    {
        var (_, view) = Host(OneChangedLineInContext());
        using var bitmap = new Avalonia.Media.Imaging.RenderTargetBitmap(new PixelSize(200, 600));

        bitmap.Render(view.Band);
        var created = view.Band.NumberTextsCreated;
        Assert.True(created > 0);
        bitmap.Render(view.Band);

        Assert.Equal(created, view.Band.NumberTextsCreated);
    }
}
