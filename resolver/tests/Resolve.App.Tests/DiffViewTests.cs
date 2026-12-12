using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.App.Tests.Support;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.App.Tests;

public class DiffViewTests
{
    private static string Text(int count) => string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}\n"));

    private static DiffDocument Document(int lines) => DiffDocument.Create(Text(lines), Text(lines), []);

    private static DiffRow.Line Equal(int old, int added) => new(new RowSide(old, []), new RowSide(added, []), RowKind.Equal, -1, -1);

    private static RowList EqualRows(int count, RowLayout layout = RowLayout.TwoColumns) =>
        new(layout, [.. Enumerable.Range(0, count).Select(line => (DiffRow)Equal(line, line))]);

    private static (Window Window, ScrollViewer Scroller, DiffView View) Host(DiffDocument document, RowList rows)
    {
        var view = new DiffView();
        var scroller = new ScrollViewer { Content = view, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        var window = new Window { Width = 800, Height = 400, Content = scroller };
        window.Show();
        view.Show(document, rows, null);
        Settle(window);
        return (window, scroller, view);
    }

    private static void Settle(Window window)
    {
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
        window.UpdateLayout();
    }

    /// <summary>Forces a draw of the view, as a frame would.</summary>
    private static void Render(Window window, DiffView view)
    {
        Settle(window);
        using var bitmap = new RenderTargetBitmap(new PixelSize(800, 400));
        bitmap.Render(view);
    }

    /// <summary>The middle of the row in window coordinates, at <paramref name="x"/> across the view.</summary>
    private static Point RowPoint(Window window, DiffView view, int row, double x) =>
        view.TranslatePoint(new Point(x, (row * view.RowHeight) - view.Offset.Y + (view.RowHeight / 2)), window)!.Value;

    private static void Click(Window window, Point point)
    {
        window.MouseDown(point, MouseButton.Left);
        window.MouseUp(point, MouseButton.Left);
    }

    private static void Press(Window window, PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None)
    {
        window.KeyPressQwerty(key, modifiers);
        window.KeyReleaseQwerty(key, modifiers);
    }

    [AvaloniaFact]
    public void OnlyVisibleRowsAreLaidOut()
    {
        var (window, _, view) = Host(Document(50_000), EqualRows(50_000));

        Render(window, view);
        var (from, to) = view.VisibleRows;
        var bound = (2 * (to - from)) + 4;
        Assert.True(to - from is > 5 and < 100, $"{from}..{to} visible");
        Assert.InRange(view.LayoutsCreated, 1, bound);
        var before = view.LayoutsCreated;

        view.GoToRow(49_999);
        Render(window, view);

        Assert.Equal(49_999, view.CurrentRow);
        Assert.Equal(50_000, view.VisibleRows.To);
        Assert.InRange(view.LayoutsCreated - before, 1, bound);
    }

    [AvaloniaFact]
    public void TheExtentIsRowsTimesRowHeight()
    {
        var (_, _, view) = Host(Document(100), EqualRows(100));

        Assert.True(view.RowHeight > 0);
        Assert.Equal(100 * view.RowHeight, view.Extent.Height, 3);
        Assert.InRange(view.Viewport.Height, 100, 400);
    }

    [AvaloniaFact]
    public void ScrollingMovesTheVisibleRows()
    {
        var (window, scroller, view) = Host(Document(1_000), EqualRows(1_000));
        Assert.Equal(0, view.VisibleRows.From);

        scroller.Offset = new Vector(0, 100 * view.RowHeight);
        Settle(window);

        Assert.Equal(100 * view.RowHeight, view.Offset.Y, 3);
        Assert.Equal(100, view.VisibleRows.From);
        Assert.True(view.VisibleRows.To > 105);
    }

    [AvaloniaFact]
    public void ALongLineIsCutForDrawingOnly()
    {
        var line = new string('x', 1_000_000);
        var document = DiffDocument.Create(line, line, []);
        var (window, _, view) = Host(document, EqualRows(1));

        Render(window, view);

        var drawn = view.LaidOut(0, DiffSide.New)?.Text;
        Assert.NotNull(drawn);
        Assert.Equal(DiffView.DrawnLineLimit + 1, drawn.Length);
        Assert.EndsWith("…", drawn, StringComparison.Ordinal);
        Assert.Equal(1_000_000, document.NewLines[0].Length);
    }

    [AvaloniaFact]
    public void TabsDrawFourColumnsWide()
    {
        var document = DiffDocument.Create("a\tb\n\tc\n", "a\tb\n\tc\n", []);
        var (window, _, view) = Host(document, EqualRows(2));

        Render(window, view);

        Assert.Equal("a   b", view.LaidOut(0, DiffSide.Old)?.Text);
        Assert.Equal("    c", view.LaidOut(1, DiffSide.New)?.Text);
    }

    private sealed class FixedColours(params ColourSpan[] spans) : IRowColours
    {
        public IReadOnlyList<ColourSpan> ColoursOf(DiffSide side, int line) => spans;
    }

    [AvaloniaFact]
    public void SyntaxColoursApplyInOrderThroughTabs()
    {
        var (red, blue) = (Colors.Red, Colors.Blue);
        var document = DiffDocument.Create("\tab cd\n", "\tab cd\n", []);
        var view = new DiffView();
        var window = new Window { Width = 800, Height = 400, Content = new ScrollViewer { Content = view } };
        window.Show();
        // The whole line red, then "ab" blue over it: the later span wins.
        view.Show(document, EqualRows(1), new FixedColours(new ColourSpan(0, 6, red), new ColourSpan(1, 2, blue)));
        Render(window, view);

        var (text, layout) = view.LaidOut(0, DiffSide.New)!.Value;
        List<Color?> colours = [];
        foreach (var run in layout.TextLines.SelectMany(line => line.TextRuns))
        {
            colours.AddRange(Enumerable.Repeat((run.Properties?.ForegroundBrush as ISolidColorBrush)?.Color, run.Length));
        }

        Assert.Equal("    ab cd", text);
        Assert.Equal([red, red, red, red, blue, blue, red, red, red], colours.Take(text.Length));
    }

    [AvaloniaFact]
    public void AFoldRowRaisesFoldActivatedOnClickAndEnter()
    {
        List<DiffRow> rows = [.. Enumerable.Range(0, 10).Select(line => (DiffRow)Equal(line, line))];
        rows.Add(new DiffRow.Fold(new LineRange(10, 52), new LineRange(10, 52)));
        rows.AddRange(Enumerable.Range(52, 10).Select(line => (DiffRow)Equal(line, line)));
        var (window, _, view) = Host(Document(62), new RowList(RowLayout.TwoColumns, rows));
        List<int> activated = [];
        view.FoldActivated += activated.Add;
        Render(window, view);

        Click(window, RowPoint(window, view, 10, 100));
        Assert.Equal([10], activated);
        Assert.Equal(10, view.CurrentRow);

        Press(window, PhysicalKey.Enter);
        Assert.Equal([10, 10], activated);

        view.GoToRow(0);
        Press(window, PhysicalKey.Enter);
        Assert.Equal([10, 10], activated);
    }

    [AvaloniaFact]
    public void AFoldRowIsClickedAtTheDividerNotDragged()
    {
        List<DiffRow> rows = [.. Enumerable.Range(0, 10).Select(line => (DiffRow)Equal(line, line))];
        rows.Add(new DiffRow.Fold(new LineRange(10, 52), new LineRange(10, 52)));
        rows.AddRange(Enumerable.Range(52, 10).Select(line => (DiffRow)Equal(line, line)));
        var (window, _, view) = Host(Document(62), new RowList(RowLayout.TwoColumns, rows));
        List<int> activated = [];
        List<double> splits = [];
        view.FoldActivated += activated.Add;
        view.SplitChanged += splits.Add;
        Render(window, view);
        var divider = view.DividerCentre;
        Assert.NotNull(divider);

        var point = RowPoint(window, view, 10, divider.Value);
        window.MouseDown(point, MouseButton.Left);
        window.MouseMove(point + new Point(100, 0));
        window.MouseUp(point + new Point(100, 0), MouseButton.Left);

        Assert.Equal([10], activated);
        Assert.Equal(0.5, view.Split);
        Assert.Empty(splits);
    }

    [AvaloniaFact]
    public void OneColumnLayoutHasNoDivider()
    {
        var (window, _, view) = Host(Document(100), EqualRows(100, RowLayout.OneColumn));
        var changes = 0;
        view.SplitChanged += _ => changes++;
        Render(window, view);

        Assert.Null(view.DividerCentre);
        var middle = RowPoint(window, view, 2, view.Bounds.Width / 2);
        window.MouseDown(middle, MouseButton.Left);
        window.MouseMove(middle + new Point(100, 0));
        window.MouseUp(middle + new Point(100, 0), MouseButton.Left);

        Assert.Equal(0.5, view.Split);
        Assert.Equal(0, changes);
    }

    [AvaloniaFact]
    public void TwoColumnDividerDragChangesTheSplit()
    {
        var (window, _, view) = Host(Document(100), EqualRows(100));
        List<double> changes = [];
        view.SplitChanged += changes.Add;
        Render(window, view);
        var divider = view.DividerCentre;
        Assert.NotNull(divider);
        var start = RowPoint(window, view, 2, divider.Value);

        window.MouseDown(start, MouseButton.Left);
        window.MouseMove(start + new Point(100, 0));
        var grown = view.Split;
        Assert.InRange(grown, 0.55, DiffView.MaxSplit);
        Assert.Empty(changes);
        Assert.True(view.DividerCentre > divider + 50);

        window.MouseMove(start + new Point(2_000, 0));
        Assert.Equal(DiffView.MaxSplit, view.Split);
        window.MouseUp(start + new Point(2_000, 0), MouseButton.Left);

        Assert.Equal([DiffView.MaxSplit], changes);
        Assert.Equal(-1, view.CurrentRow);
    }

    [AvaloniaFact]
    public void ArrowKeysMoveTheCurrentRow()
    {
        var (window, _, view) = Host(Document(100), EqualRows(100));
        List<int> changes = [];
        view.CurrentRowChanged += changes.Add;
        Render(window, view);

        Click(window, RowPoint(window, view, 2, 100));
        Assert.Equal(2, view.CurrentRow);
        Press(window, PhysicalKey.ArrowDown);
        Assert.Equal(3, view.CurrentRow);
        Press(window, PhysicalKey.ArrowUp);
        Press(window, PhysicalKey.ArrowUp);
        Assert.Equal(1, view.CurrentRow);

        Press(window, PhysicalKey.PageDown);
        var page = view.CurrentRow - 1;
        Assert.True(page > 5, $"a page is {page} rows");
        Press(window, PhysicalKey.PageUp);
        Assert.Equal(1, view.CurrentRow);

        Press(window, PhysicalKey.End, Keys.Command);
        Settle(window);
        Assert.Equal(99, view.CurrentRow);
        Assert.Equal(100, view.VisibleRows.To);

        Press(window, PhysicalKey.Home, Keys.Command);
        Settle(window);
        Assert.Equal(0, view.CurrentRow);
        Assert.Equal(0, view.VisibleRows.From);
        Press(window, PhysicalKey.ArrowUp);
        Assert.Equal(0, view.CurrentRow);

        Assert.Equal([2, 3, 2, 1, 1 + page, 1, 99, 0], changes);
    }

    [AvaloniaFact]
    public void GoToRowScrollsItIntoView()
    {
        var (window, _, view) = Host(Document(1_000), EqualRows(1_000));
        List<int> changes = [];
        view.CurrentRowChanged += changes.Add;

        view.GoToRow(500);
        Settle(window);
        var (from, to) = view.VisibleRows;
        Assert.Equal(500, view.CurrentRow);
        Assert.InRange(500 - from, 1, (to - from) / 2);

        view.GoToRow(502);
        Settle(window);
        Assert.Equal(from, view.VisibleRows.From);
        Assert.Equal([500, 502], changes);
    }

    [AvaloniaFact]
    public void ChangingTheFontSizeKeepsTheTopRow()
    {
        var (window, scroller, view) = Host(Document(5_000), EqualRows(5_000));
        Assert.Equal(12, view.FontSize);
        var height = view.RowHeight;
        scroller.Offset = new Vector(0, 1_000 * height);
        Settle(window);
        Assert.Equal(1_000, view.VisibleRows.From);

        view.FontSize = 16;
        Settle(window);

        Assert.Equal(1_000, view.VisibleRows.From);
        Assert.True(view.RowHeight > height, $"{view.RowHeight} is not taller than {height}");
        Assert.Equal(5_000 * view.RowHeight, view.Extent.Height, 3);

        view.FontSize = 100;
        Assert.Equal(24, view.FontSize);
        view.FontSize = 2;
        Assert.Equal(8, view.FontSize);
    }

    [AvaloniaFact]
    public void AnotherShowKeepsTheTopAndCurrentRowsByTheirLines()
    {
        var (window, scroller, view) = Host(Document(1_000), EqualRows(1_000));
        Assert.Equal(-1, view.CurrentRow);
        scroller.Offset = new Vector(0, 100 * view.RowHeight);
        Settle(window);
        view.GoToRow(105);

        // Ten old lines removed at the top: new line n now sits on row n + 10.
        List<DiffRow> rows = [.. Enumerable.Range(0, 10).Select(line => (DiffRow)new DiffRow.Line(new RowSide(line, []), null, RowKind.Removed, 0, 0))];
        rows.AddRange(Enumerable.Range(0, 990).Select(line => (DiffRow)Equal(line + 10, line)));
        view.Show(DiffDocument.Create(Text(1_000), Text(990), []), new RowList(RowLayout.TwoColumns, rows), null);
        Settle(window);

        Assert.Equal(110, view.VisibleRows.From);
        Assert.Equal(115, view.CurrentRow);

        // A list without those lines keeps the pixel offset, clamped, and drops the current row.
        view.Show(Document(3), EqualRows(3), null);
        Settle(window);
        Assert.Equal(0, view.VisibleRows.From);
        Assert.Equal(-1, view.CurrentRow);
    }

    // ---- wrap (headless text metrics are stubs: relations only, never pixel values) ----

    /// <summary>About <paramref name="length"/> characters of words.</summary>
    private static string LongLine(int length) => string.Concat(Enumerable.Repeat("token ", length / 6));

    /// <summary><paramref name="count"/> lines on each side, every one about 2,000 characters long.</summary>
    private static DiffDocument LongLines(int count)
    {
        var text = string.Concat(Enumerable.Range(0, count).Select(line => $"{line} {LongLine(2_000)}\n"));
        return DiffDocument.Create(text, text, []);
    }

    [AvaloniaFact]
    public void AWrappedRowIsTallerThanOneLine()
    {
        var text = $"{LongLine(2_000)}\nshort\n";
        var (window, _, view) = Host(DiffDocument.Create(text, text, []), EqualRows(2));
        Assert.True(view.Extent.Width > view.Viewport.Width);

        view.Wrap = true;
        Render(window, view);

        Assert.True(view.HeightOf(0) > view.RowHeight, $"{view.HeightOf(0)} is not taller than {view.RowHeight}");
        Assert.True(view.LaidOut(0, DiffSide.New)!.Value.Layout.TextLines.Count > 1);
        Assert.Equal(view.RowHeight, view.HeightOf(1));
        Assert.Equal(view.HeightOf(0), view.TopOf(1));
        Assert.Equal(view.HeightOf(0) + view.RowHeight, view.Extent.Height, 3);
        // No horizontal scrolling while wrapping.
        Assert.Equal(view.Viewport.Width, view.Extent.Width, 3);
    }

    [AvaloniaFact]
    public void BothSidesOfARowShareItsHeight()
    {
        var line = LongLine(2_000);
        var (window, _, view) = Host(DiffDocument.Create($"{line}\nshort\nshort\n", $"short\nshort\n{line}\n", []), EqualRows(3));

        view.Wrap = true;
        Render(window, view);

        var old = view.LaidOut(0, DiffSide.Old)!.Value.Layout;
        Assert.True(old.TextLines.Count > 1);
        Assert.Single(view.LaidOut(0, DiffSide.New)!.Value.Layout.TextLines);
        Assert.True(view.HeightOf(0) >= old.Height, $"row {view.HeightOf(0)}, old side {old.Height}");
        Assert.Equal(view.RowHeight, view.HeightOf(1));
        // The long line on the new side, in a column as wide, makes its row as tall.
        Assert.Equal(view.HeightOf(0), view.HeightOf(2));
        Assert.Equal(view.HeightOf(0), view.TopOf(1));
        Assert.Equal(view.HeightOf(0) + view.RowHeight, view.TopOf(2));
    }

    [AvaloniaFact]
    public void NarrowingTheWindowKeepsTheTopRow()
    {
        var (window, scroller, view) = Host(LongLines(500), EqualRows(500));
        view.Wrap = true;
        Settle(window);
        scroller.Offset = new Vector(0, view.TopOf(100));
        Settle(window);
        Assert.Equal(100, view.VisibleRows.From);
        var tall = view.HeightOf(100);
        Assert.True(tall > view.RowHeight);

        window.Width = 500;
        Settle(window);

        Assert.Equal(100, view.VisibleRows.From);
        Assert.Equal(view.TopOf(100), view.Offset.Y, 3);
        Assert.True(view.HeightOf(100) > tall, $"{view.HeightOf(100)} is not taller than {tall}");

        // A font change keeps it too.
        view.FontSize = 16;
        Settle(window);
        Assert.Equal(100, view.VisibleRows.From);
    }

    [AvaloniaFact]
    public void WrapOffRestoresOneHeight()
    {
        var (window, scroller, view) = Host(LongLines(200), EqualRows(200));
        view.Wrap = true;
        Settle(window);
        scroller.Offset = new Vector(0, view.TopOf(50));
        Settle(window);
        Assert.Equal(50, view.VisibleRows.From);
        Assert.True(view.HeightOf(50) > view.RowHeight);

        view.Wrap = false;
        Render(window, view);

        Assert.Equal(50, view.VisibleRows.From);
        Assert.Equal(view.RowHeight, view.HeightOf(50));
        Assert.Equal(50 * view.RowHeight, view.TopOf(50), 3);
        Assert.Equal(200 * view.RowHeight, view.Extent.Height, 3);
        Assert.Single(view.LaidOut(50, DiffSide.New)!.Value.Layout.TextLines);
        Assert.True(view.Extent.Width > view.Viewport.Width);
    }

    [AvaloniaFact]
    public void KeysAndClicksFindWrappedRows()
    {
        var (window, _, view) = Host(LongLines(300), EqualRows(300));
        view.Wrap = true;
        Render(window, view);

        view.GoToRow(150);
        Render(window, view);
        var (from, to) = view.VisibleRows;
        Assert.InRange(150, from, to - 1);

        // A click low in a tall row finds that row, not one a row height would give.
        var row = view.VisibleRows.From;
        var y = view.TopOf(row) + view.HeightOf(row) - 2 - view.Offset.Y;
        Assert.True(y > view.RowHeight);
        Click(window, view.TranslatePoint(new Point(100, y), window)!.Value);
        Assert.Equal(row, view.CurrentRow);

        Press(window, PhysicalKey.ArrowDown);
        Render(window, view);
        Assert.Equal(row + 1, view.CurrentRow);
        Assert.True(view.TopOf(row + 1) >= view.Offset.Y);
        Assert.True(view.TopOf(row + 1) + Math.Min(view.HeightOf(row + 1), view.Viewport.Height) <= view.Offset.Y + view.Viewport.Height + 0.5);
    }

    // ---- parity with the two-pane view: tints, words, numbers, hunk buttons, change marks ----

    private static string Lines(int count, string newLine = "\n") =>
        string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}{newLine}"));

    private static string[] LinesOf(string text) => text.Split('\n')[..^1];

    private static (DiffDocument Document, RowList Rows) Build(string left, string right, params WindowHunk[] hunks)
    {
        var document = DiffDocument.Create(left, right, hunks);
        return (document, RowBuilder.Build(document, new ViewOptions(), new HashSet<int>()));
    }

    /// <summary>The view in a scroller with the change marks right of it, as the diff window hosts them, showing the texts and their hunks.</summary>
    private static (Window Window, ScrollViewer Scroller, DiffView View, RowChangeMarks Marks) HostDiff(
        string left, string right, params WindowHunk[] hunks)
    {
        var view = new DiffView();
        var scroller = new ScrollViewer { Content = view, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        var marks = new RowChangeMarks(view);
        var grid = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        Grid.SetColumn(marks, 1);
        grid.Children.Add(scroller);
        grid.Children.Add(marks);
        var window = new Window { Width = 1000, Height = 600, Content = grid };
        window.Show();
        ShowDiff(view, marks, left, right, hunks);
        Settle(window);
        return (window, scroller, view, marks);
    }

    private static void ShowDiff(DiffView view, RowChangeMarks marks, string left, string right, params WindowHunk[] hunks)
    {
        var (document, rows) = Build(left, right, hunks);
        view.Show(document, rows, null);
        view.SetHunkActions(hunks);
        marks.Set(rows);
    }

    /// <summary>Ten lines; the right drops line 3 and gains "new" after line 7.</summary>
    private static (string Left, string Right, WindowHunk[] Hunks) RemovedAndAdded() => (
        Lines(10),
        "line 1\nline 2\nline 4\nline 5\nline 6\nline 7\nnew\nline 8\nline 9\nline 10\n",
        [new WindowHunk(3, 1, 2, 0, [HunkAction.Stage]), new WindowHunk(7, 0, 7, 1, [HunkAction.Stage])]);

    /// <summary>Ten lines; line 5 is "LINE five" on the right, in one hunk with three lines of context either side.</summary>
    private static (string Left, string Right, WindowHunk[] Hunks) OneChangedLineInContext() => (
        Lines(10),
        Lines(10).Replace("line 5\n", "LINE five\n", StringComparison.Ordinal),
        [new WindowHunk(2, 7, 2, 7, [HunkAction.Stage])]);

    /// <summary>The rows of <paramref name="view"/> with a tint on either side.</summary>
    private static List<int> TintedRows(DiffView view) =>
        [.. Enumerable.Range(0, view.Rows.Rows.Count).Where(row => view.TintAt(row, DiffSide.Old) is not null || view.TintAt(row, DiffSide.New) is not null)];

    [AvaloniaFact]
    public void AddedAndRemovedLinesTakeTheirTints()
    {
        var (left, right, hunks) = RemovedAndAdded();
        var (_, _, view, _) = HostDiff(left, right, hunks);
        var removed = view.Rows.RowOfOldLine(2);
        var added = view.Rows.RowOfNewLine(6);

        Assert.Equal(RegionTint.Removed, view.TintAt(removed, DiffSide.Old));
        Assert.Null(view.TintAt(removed, DiffSide.New));                 // the filler side
        Assert.Equal(RegionTint.Added, view.TintAt(added, DiffSide.New));
        Assert.Null(view.TintAt(added, DiffSide.Old));
        Assert.Equal([removed, added], TintedRows(view));
        Assert.All(Enumerable.Range(0, view.Rows.Rows.Count), row =>
        {
            Assert.Empty(view.WordsAt(row, DiffSide.Old));
            Assert.Empty(view.WordsAt(row, DiffSide.New));
        });
    }

    [AvaloniaFact]
    public void OnlyChangedLinesAreTinted()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (_, _, view, _) = HostDiff(left, right, hunks);

        Assert.Equal([4], TintedRows(view));
        Assert.Equal(RegionTint.Changed, view.TintAt(4, DiffSide.Old));
        Assert.Equal(RegionTint.Changed, view.TintAt(4, DiffSide.New));
    }

    [AvaloniaFact]
    public void ChangedWordsAreTinted()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var expected = DisplayDiff.Of(LinesOf(left)[1..8], 1, LinesOf(right)[1..8], 1);
        var (window, _, view, _) = HostDiff(left, right, hunks);
        Render(window, view);

        // The two sides' spans differ ("5" against "five"), so swapping them would show.
        Assert.NotEqual(expected.OldWords, expected.NewWords);
        Assert.Equal(expected.OldWords, view.WordsAt(4, DiffSide.Old));
        Assert.Equal(expected.NewWords, view.WordsAt(4, DiffSide.New));
        Assert.Empty(view.WordsAt(3, DiffSide.New));
    }

    [AvaloniaFact]
    public void TintsFollowRunsNotHunks()
    {
        // One hunk: line 3 changes, line 4 is context, "new" is added before line 5.
        var right = "line 1\nline 2\nLINE 3\nline 4\nnew\nline 5\nline 6\n";
        var (_, _, view, _) = HostDiff(Lines(6), right, new WindowHunk(3, 3, 3, 4, [HunkAction.Stage]));

        Assert.Equal(RegionTint.Changed, view.TintAt(view.Rows.RowOfNewLine(2), DiffSide.New));
        Assert.Null(view.TintAt(view.Rows.RowOfNewLine(3), DiffSide.New));
        Assert.Equal(RegionTint.Added, view.TintAt(view.Rows.RowOfNewLine(4), DiffSide.New));
        Assert.Equal(2, view.Rows.DifferenceCount);
    }

    [AvaloniaFact]
    public void TheCurrentRowIsOutlinedOverItsTints()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (window, _, view, _) = HostDiff(left, right, hunks);
        Render(window, view);
        Assert.Equal(0, view.CurrentRowOutlinesDrawn);

        view.GoToRow(4);                                         // the tinted, changed row
        Render(window, view);
        var drawn = view.CurrentRowOutlinesDrawn;
        Assert.True(drawn > 0);
        using var bitmap = new RenderTargetBitmap(new PixelSize(1000, 600));
        bitmap.Render(view);
        Assert.Equal(drawn + 1, view.CurrentRowOutlinesDrawn);   // once per frame, not per side
        Assert.NotEqual(((ISolidColorBrush)DiffPalette.CurrentRow).Color, ((ISolidColorBrush)DiffPalette.CurrentRowOutline).Color);
    }

    [AvaloniaFact]
    public void ChangedLinesHaveBrightNumbers()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (_, _, view, _) = HostDiff(left, right, hunks);

        Assert.True(view.NumberIsBright(4, DiffSide.Old));
        Assert.True(view.NumberIsBright(4, DiffSide.New));
        Assert.All(Enumerable.Range(0, 10).Where(row => row != 4), row =>
        {
            Assert.False(view.NumberIsBright(row, DiffSide.Old));
            Assert.False(view.NumberIsBright(row, DiffSide.New));
        });
    }

    [AvaloniaFact]
    public void ChangedNumbersUseEachSidesOwnRange()
    {
        var rightLines = LinesOf(Lines(10)).ToList();
        rightLines.InsertRange(5, ["new a", "new b"]);
        var right = string.Concat(rightLines.Select(line => line + "\n"));
        var (_, _, view, _) = HostDiff(Lines(10), right, new WindowHunk(5, 0, 6, 2, [HunkAction.Stage]));

        var bright = Enumerable.Range(0, view.Rows.Rows.Count).Where(row => view.NumberIsBright(row, DiffSide.New));

        Assert.Equal([view.Rows.RowOfNewLine(5), view.Rows.RowOfNewLine(6)], bright);
        Assert.DoesNotContain(Enumerable.Range(0, view.Rows.Rows.Count), row => view.NumberIsBright(row, DiffSide.Old));
    }

    [AvaloniaFact]
    public void ANoteShowsPlainRowsWithoutTintsMarksOrButtons()
    {
        var left = Lines(5);
        var right = Lines(5).Replace("line 3", "LINE 3", StringComparison.Ordinal);
        // The hunk runs past the end of both texts: they changed after the diff was taken.
        var (window, _, view, marks) = HostDiff(left, right, new WindowHunk(10, 2, 10, 2, [HunkAction.Stage, HunkAction.Discard]));
        Render(window, view);

        Assert.Equal(5, view.Rows.Rows.Count);
        Assert.Empty(TintedRows(view));
        Assert.All(Enumerable.Range(0, 5), row =>
        {
            Assert.Empty(view.WordsAt(row, DiffSide.New));
            Assert.False(view.NumberIsBright(row, DiffSide.New));
        });
        Assert.Empty(view.VisibleHunkButtons);
        Assert.Empty(marks.Marks);
        Assert.Equal(-1, view.Rows.HunkAt(2));

        ShowDiff(view, marks, left, right, new WindowHunk(3, 1, 3, 1, [HunkAction.Stage]));
        Settle(window);

        Assert.Equal([2], TintedRows(view));
        Assert.NotEmpty(view.WordsAt(2, DiffSide.New));
        Assert.Single(marks.Marks);
        Assert.Equal(["Stage hunk"], view.VisibleHunkButtons.Select(button => (button as Button)?.Content as string));
        Assert.Equal(0, view.Rows.HunkAt(2));
    }

    [AvaloniaFact]
    public void CrlfAndMissingFinalNewlineAlign()
    {
        // Sixty CRLF lines. The right changes line 10 into two lines, and ends its last line with a newline the left lacks.
        var left = Lines(60, "\r\n")[..^2].Replace("line 10\r\n", "ten\r\n", StringComparison.Ordinal);
        var right = Lines(60, "\r\n").Replace("line 10\r\n", "TEN\r\nmore\r\n", StringComparison.Ordinal);
        var (_, _, view, _) = HostDiff(
            left,
            right,
            new WindowHunk(10, 1, 10, 2, [HunkAction.Stage]),
            new WindowHunk(60, 1, 61, 1, [HunkAction.Stage]));

        Assert.Equal(RegionTint.Changed, view.TintAt(view.Rows.RowOfNewLine(10), DiffSide.New));
        Assert.Null(view.TintAt(view.Rows.RowOfNewLine(11), DiffSide.New));
        // The last hunk differs only in its line ending, which the display diff does not see: it is tinted whole.
        var last = view.Rows.RowOfNewLine(60);
        Assert.Equal(last, view.Rows.RowOfOldLine(59));
        Assert.Equal(RegionTint.Changed, view.TintAt(last, DiffSide.Old));
        Assert.Equal(RegionTint.Changed, view.TintAt(last, DiffSide.New));
        Assert.Equal(2, view.Rows.DifferenceCount);
    }

    [AvaloniaFact]
    public void ActionsFollowTheHunk()
    {
        var left = Lines(200);
        var right = left.Replace("line 31\n", "LINE 31\n", StringComparison.Ordinal);
        var (window, scroller, view, _) = HostDiff(left, right, new WindowHunk(31, 1, 31, 1, [HunkAction.Stage, HunkAction.Discard]));
        List<(int, HunkAction)> requested = [];
        view.HunkRequested += (hunk, action) => requested.Add((hunk, action));

        var buttons = view.VisibleHunkButtons.Cast<Button>().ToList();
        Assert.Equal(["Stage hunk", "Discard hunk"], buttons.Select(button => button.Content as string));
        Assert.All(buttons, button => Assert.Equal(11, button.FontSize));
        var discard = buttons[1];
        double Top() => discard.TranslatePoint(new Point(0, 0), view)!.Value.Y;
        // Within a pixel: layout rounds the row's position.
        Assert.Equal(30 * view.RowHeight, Top(), tolerance: 1.0);
        Assert.True(discard.TranslatePoint(new Point(discard.Bounds.Width, 0), view)!.Value.X > view.DividerCentre);

        scroller.Offset = new Vector(0, 20 * view.RowHeight);
        Settle(window);
        Assert.Equal(10 * view.RowHeight, Top(), tolerance: 1.0);

        var centre = discard.TranslatePoint(new Point(discard.Bounds.Width / 2, discard.Bounds.Height / 2), window)!.Value;
        window.MouseDown(centre, MouseButton.Left);
        window.MouseUp(centre, MouseButton.Left);

        Assert.Equal([(0, HunkAction.Discard)], requested);
        Assert.Equal(-1, view.CurrentRow);                      // the press was the button's, not the row's
    }

    [AvaloniaFact]
    public void HunkButtonsExistOnlyForVisibleHunks()
    {
        // Every third line of 3,000 changes: 1,000 hunks.
        var left = Lines(3_000);
        var right = string.Concat(LinesOf(left).Select((line, index) => (index % 3 == 0 ? line.ToUpperInvariant() : line) + "\n"));
        var hunks = Enumerable.Range(0, 1_000).Select(index => new WindowHunk((3 * index) + 1, 1, (3 * index) + 1, 1, [HunkAction.Stage])).ToArray();
        var (window, scroller, view, _) = HostDiff(left, right, hunks);
        Assert.Equal(1_000, view.Rows.HunkCount);

        var count = view.VisibleHunkButtons.Count;
        Assert.InRange(count, 1, 59);
        Assert.Equal(count, view.GetVisualDescendants().OfType<Button>().Count());

        scroller.Offset = new Vector(0, view.Extent.Height);
        Settle(window);

        Assert.InRange(view.VisibleHunkButtons.Count, 1, 59);
        Assert.Equal(view.VisibleHunkButtons.Count, view.GetVisualDescendants().OfType<Button>().Count());
        Assert.All(view.VisibleHunkButtons, button =>
        {
            var top = button.TranslatePoint(new Point(0, 0), view)!.Value.Y;
            Assert.InRange(top, -1, view.Bounds.Height);
        });
    }

    [AvaloniaFact]
    public void MarksStayInsideTheBar()
    {
        // A one-line file changed whole, and a long file whose first line changes and whose last line goes.
        var longRight = Lines(100_000)[..^"line 100000\n".Length].Replace("line 1\n", "LINE 1\n", StringComparison.Ordinal);
        (string Left, string Right, WindowHunk[] Hunks)[] shows =
        [
            ("a\n", "b\n", [new WindowHunk(1, 1, 1, 1, [HunkAction.Stage])]),
            (Lines(100_000), longRight, [new WindowHunk(1, 1, 1, 1, [HunkAction.Stage]), new WindowHunk(100_000, 1, 99_999, 0, [HunkAction.Stage])]),
        ];
        RegionTint[][] tints = [[RegionTint.Changed], [RegionTint.Changed, RegionTint.Removed]];

        for (var index = 0; index < shows.Length; index++)
        {
            var (_, _, view, marks) = HostDiff(shows[index].Left, shows[index].Right, shows[index].Hunks);
            var height = marks.Bounds.Height;

            Assert.True(height > 100, $"the bar is {height} px tall");
            Assert.Equal(RowChangeMarks.BarWidth, marks.Bounds.Width, 3);
            Assert.Equal(tints[index], marks.Marks.Select(mark => mark.Tint));
            Assert.Equal(view.Rows.DifferenceCount, marks.Marks.Count);
            Assert.All(marks.Marks, mark =>
            {
                Assert.True(mark.Top >= 0, $"{mark} starts above the bar");
                Assert.True(mark.Height >= RowChangeMarks.MinimumMarkHeight, $"{mark} is too thin to see");
                Assert.True(mark.Top + mark.Height <= height + 0.001, $"{mark} ends below the bar of {height}");
            });
        }
    }

    [AvaloniaFact]
    public void AWholeFileChangeFillsTheBar()
    {
        var (_, _, _, marks) = HostDiff("a\n", "b\n", new WindowHunk(1, 1, 1, 1, [HunkAction.Stage]));

        var mark = Assert.Single(marks.Marks);

        Assert.Equal(0, mark.Top, 3);
        Assert.Equal(marks.Bounds.Height, mark.Height, 3);
    }

    [Fact]
    public void MarksAreBrightOnTheDarkBackground()
    {
        static Color MarkOf(RegionTint tint) => ((ISolidColorBrush)RowChangeMarks.MarkFor(tint)).Color;

        Assert.Equal(Color.Parse("#5FB865"), MarkOf(RegionTint.Added));
        Assert.Equal(Color.Parse("#5A8DD6"), MarkOf(RegionTint.Changed));
        Assert.Equal(Color.Parse("#868A91"), MarkOf(RegionTint.Removed));
    }

    [AvaloniaFact]
    public void ClickingAMarkGoesToItsRow()
    {
        var right = Lines(200).Replace("line 150\n", "LINE 150\n", StringComparison.Ordinal);
        var (window, _, view, marks) = HostDiff(Lines(200), right, new WindowHunk(150, 1, 150, 1, [HunkAction.Stage]));
        Assert.Equal(0, view.Offset.Y);

        var mark = Assert.Single(marks.Marks);
        var point = marks.TranslatePoint(new Point(marks.Bounds.Width / 2, mark.Top + (mark.Height / 2)), window)!.Value;
        window.MouseDown(point, MouseButton.Left);
        window.MouseUp(point, MouseButton.Left);
        Settle(window);

        Assert.Equal(149, view.CurrentRow);
        Assert.True(view.Offset.Y > 0);
        Assert.InRange(149, view.VisibleRows.From, view.VisibleRows.To - 1);
    }

    [AvaloniaFact]
    public void TheHandShowsOnlyOverAMark()
    {
        var right = Lines(200).Replace("line 150\n", "LINE 150\n", StringComparison.Ordinal);
        var (window, _, _, marks) = HostDiff(Lines(200), right, new WindowHunk(150, 1, 150, 1, [HunkAction.Stage]));
        var mark = Assert.Single(marks.Marks);
        Point At(double y) => marks.TranslatePoint(new Point(marks.Bounds.Width / 2, y), window)!.Value;

        window.MouseMove(At(mark.Top + (mark.Height / 2)));
        Assert.NotNull(marks.Cursor);

        window.MouseMove(At(5));
        Assert.Null(marks.Cursor);
    }
}
