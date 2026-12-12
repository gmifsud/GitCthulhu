using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Resolve.App.Diff;
using Resolve.App.Tests.Support;
using Resolve.Core.Diff;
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
}
