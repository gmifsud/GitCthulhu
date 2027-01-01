using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Media.TextFormatting;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.App.Shell;
using Resolve.App.Tests.Support;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.App.Tests;

/// <remarks>
/// Every window a test opens is closed when the test ends. Avalonia's keyboard device is global: a key pressed on one
/// window goes to whatever element holds focus in any open window, so a window left open can take a later test's keys.
/// </remarks>
public sealed class DiffViewTests : IDisposable
{
    private readonly List<Window> _windows = [];

    public void Dispose()
    {
        foreach (var window in _windows)
        {
            window.Close();
        }
    }

    /// <summary>Shows <paramref name="window"/>, to be closed when the test ends.</summary>
    private void Open(Window window)
    {
        _windows.Add(window);
        window.Show();
    }

    private static string Text(int count) => string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}\n"));

    private static DiffDocument Document(int lines) => DiffDocument.Create(Text(lines), Text(lines), []);

    private static DiffRow.Line Equal(int old, int added) => new(new RowSide(old, []), new RowSide(added, []), RowKind.Equal, -1, -1);

    private static RowList EqualRows(int count, RowLayout layout = RowLayout.TwoColumns) =>
        new(layout, [.. Enumerable.Range(0, count).Select(line => (DiffRow)Equal(line, line))]);

    private (Window Window, ScrollViewer Scroller, DiffView View) Host(DiffDocument document, RowList rows)
    {
        var view = new DiffView();
        var scroller = new ScrollViewer { Content = view, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        var window = new Window { Width = 800, Height = 400, Content = scroller };
        Open(window);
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

    private static void Click(Window window, Point point, RawInputModifiers modifiers = RawInputModifiers.None)
    {
        window.MouseDown(point, MouseButton.Left, modifiers);
        window.MouseUp(point, MouseButton.Left, modifiers);
    }

    /// <summary>Presses <paramref name="key"/> with the view focused: a key goes to the focused element of any open window.</summary>
    private static void Press(Window window, DiffView view, PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None)
    {
        view.Focus();
        Assert.True(view.IsFocused, "The view is not focused before the key press: focus was taken by another window's element.");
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
    public void LongFilesShowWholeNumbers()
    {
        var (_, _, view) = Host(Document(100_000), EqualRows(100_000));
        using var sixDigits = new TextLayout("100000", DiffView.TypefaceFor(null), view.FontSize, Brushes.White);
        var wide = view.NumberWidth;

        // The number and the margins either side of it.
        var needed = sixDigits.WidthIncludingTrailingWhitespace + (2 * DiffView.NumberMargin);
        Assert.True(wide >= needed, $"a gutter {wide} px wide cannot hold 100000 and its margins, {needed} px");

        view.Show(Document(5), EqualRows(5), null);
        Assert.True(view.NumberWidth < wide, $"a five-line file's gutter is {view.NumberWidth} px, not narrower than {wide}");
    }

    [AvaloniaFact]
    public void ATouchpadZoomsOneStepPerWholeNotch()
    {
        var (window, _, view) = Host(Document(100), EqualRows(100));
        List<int> steps = [];
        view.FontSizeRequested += steps.Add;
        var over = RowPoint(window, view, 2, 100);

        // A precision touchpad's gesture: many small deltas, one step for each whole notch they add up to.
        for (var tick = 0; tick < 10; tick++)
        {
            window.MouseWheel(over, new Vector(0, 0.1), Keys.Command);
        }

        Assert.Equal([1], steps);

        // A mouse's notch is still one step.
        window.MouseWheel(over, new Vector(0, 1), Keys.Command);
        Assert.Equal([1, 1], steps);

        // Half a notch, then the modifier let go: the half is forgotten.
        window.MouseWheel(over, new Vector(0, -0.5), Keys.Command);
        window.MouseWheel(over, new Vector(0, -0.1));
        window.MouseWheel(over, new Vector(0, -0.5), Keys.Command);
        Assert.Equal([1, 1], steps);

        // A turn the other way starts afresh: the -0.5 left over does not cancel it.
        window.MouseWheel(over, new Vector(0, 0.6), Keys.Command);
        window.MouseWheel(over, new Vector(0, 0.4), Keys.Command);
        Assert.Equal([1, 1, 1], steps);
    }

    [AvaloniaFact]
    public void TheLongestLineIsFoundOncePerDocument()
    {
        var document = Document(1_000);
        var (_, _, view) = Host(document, EqualRows(1_000));
        Assert.Equal(1, view.LongestColumnScans);

        // A rebuild of the same document's rows (a fold opened, a toggle) does not scan its lines again.
        view.Show(document, EqualRows(1_000), null);
        view.Show(document, EqualRows(500), null);
        Assert.Equal(1, view.LongestColumnScans);

        view.Show(Document(1_000), EqualRows(1_000), null);
        Assert.Equal(2, view.LongestColumnScans);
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
        Open(window);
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

        Press(window, view, PhysicalKey.Enter);
        Assert.Equal([10, 10], activated);

        view.GoToRow(0);
        Press(window, view, PhysicalKey.Enter);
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
        Press(window, view, PhysicalKey.ArrowDown);
        Assert.Equal(3, view.CurrentRow);
        Press(window, view, PhysicalKey.ArrowUp);
        Press(window, view, PhysicalKey.ArrowUp);
        Assert.Equal(1, view.CurrentRow);

        Press(window, view, PhysicalKey.PageDown);
        var page = view.CurrentRow - 1;
        Assert.True(page > 5, $"a page is {page} rows");
        Press(window, view, PhysicalKey.PageUp);
        Assert.Equal(1, view.CurrentRow);

        Press(window, view, PhysicalKey.End, Keys.Command);
        Settle(window);
        Assert.Equal(99, view.CurrentRow);
        Assert.Equal(100, view.VisibleRows.To);

        Press(window, view, PhysicalKey.Home, Keys.Command);
        Settle(window);
        Assert.Equal(0, view.CurrentRow);
        Assert.Equal(0, view.VisibleRows.From);
        Press(window, view, PhysicalKey.ArrowUp);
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
        Assert.Equal(6, view.FontSize);
    }

    [Theory]
    [InlineData("Zed Mono", "Zed Mono")]
    [InlineData("", null)]
    [InlineData(null, null)]
    [InlineData("A, B", null)]          // Avalonia would read two families,
    [InlineData("a#b", null)]           // or a file and a family in it
    public void ATextFontComesBeforeTheWindowsOwn(string? chosen, string? first)
    {
        var families = DiffView.TypefaceFor(chosen).FontFamily.FamilyNames;

        Assert.Equal(first ?? "DejaVu Sans Mono", families[0]);
        Assert.Contains("Consolas", families);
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
        Assert.True(150 >= from && 150 < to, $"GoToRow(150) left rows {from}..{to} visible, not row 150");

        // A click low in a tall row finds that row, not one a row height would give.
        var row = view.VisibleRows.From;
        var y = view.TopOf(row) + view.HeightOf(row) - 2 - view.Offset.Y;
        Assert.True(y > view.RowHeight, $"the click point {y} px down is not below row {row}'s first line ({view.RowHeight} px): the row did not wrap");
        Click(window, view.TranslatePoint(new Point(100, y), window)!.Value);
        Assert.True(view.CurrentRow == row, $"a click low in row {row} made row {view.CurrentRow} current");

        Press(window, view, PhysicalKey.ArrowDown);
        Render(window, view);
        Assert.True(view.CurrentRow == row + 1, $"Down from row {row} made row {view.CurrentRow} current, not {row + 1}");
        Assert.True(view.TopOf(row + 1) >= view.Offset.Y, $"after Down, row {row + 1}'s top {view.TopOf(row + 1)} is above the view's top {view.Offset.Y}");
        var bottom = view.TopOf(row + 1) + Math.Min(view.HeightOf(row + 1), view.Viewport.Height);
        Assert.True(bottom <= view.Offset.Y + view.Viewport.Height + 0.5, $"after Down, row {row + 1} ends at {bottom}, below the view's bottom {view.Offset.Y + view.Viewport.Height}");
    }

    [AvaloniaFact]
    public void PageDownInAWrappedViewMovesAboutOneScreen()
    {
        // Every row wraps onto a few lines, shorter than the view.
        var text = string.Concat(Enumerable.Range(0, 300).Select(line => $"{line} {LongLine(300)}\n"));
        var (window, _, view) = Host(DiffDocument.Create(text, text, []), EqualRows(300));
        view.Wrap = true;
        Render(window, view);
        view.GoToRow(100);
        Render(window, view);
        Assert.InRange(view.HeightOf(100), view.RowHeight + 1, view.Viewport.Height / 2);

        Press(window, view, PhysicalKey.PageDown);
        Render(window, view);
        var down = view.CurrentRow;
        Assert.True(down > 101, $"PageDown went from 100 to {down}");
        Assert.True(view.TopOf(down) - view.TopOf(100) <= view.Viewport.Height, $"PageDown went {view.TopOf(down) - view.TopOf(100)} px in a view {view.Viewport.Height} px tall");

        Press(window, view, PhysicalKey.PageUp);
        Render(window, view);
        var up = view.CurrentRow;
        Assert.True(up < down - 1, $"PageUp went from {down} to {up}");
        Assert.True(view.TopOf(down) - view.TopOf(up) <= view.Viewport.Height, $"PageUp went {view.TopOf(down) - view.TopOf(up)} px in a view {view.Viewport.Height} px tall");
    }

    // ---- selection and copy ----

    /// <summary>The window point at the source <paramref name="column"/> of the row's text in <paramref name="side"/>'s column.</summary>
    private static Point TextPoint(Window window, DiffView view, int row, RowColumn side, int column) =>
        view.TranslatePoint(view.PointAt(row, side, column), window)!.Value;

    private static void Drag(Window window, Point from, Point to, RawInputModifiers modifiers = RawInputModifiers.None)
    {
        window.MouseDown(from, MouseButton.Left, modifiers);
        window.MouseMove((from + to) / 2, modifiers);
        window.MouseMove(to, modifiers);
        window.MouseUp(to, MouseButton.Left, modifiers);
    }

    /// <summary>Old lines "old 1".. and new lines "new 1"..: a side's text shows which side it came from.</summary>
    private static DiffDocument TwoTexts(int lines) =>
        DiffDocument.Create(
            string.Concat(Enumerable.Range(1, lines).Select(number => $"old {number}\n")),
            string.Concat(Enumerable.Range(1, lines).Select(number => $"new {number}\n")),
            []);

    [AvaloniaFact]
    public void DraggingSelectsOnOneSideOnly()
    {
        var (window, _, view) = Host(TwoTexts(20), EqualRows(20));
        Render(window, view);
        Assert.Null(view.Selection);

        // From the old side's row 1, column 2, to well inside the new column on row 3: the caret stays on the old side.
        var newColumn = RowPoint(window, view, 3, view.DividerCentre!.Value + 100);
        Drag(window, TextPoint(window, view, 1, RowColumn.Old, 2), newColumn);

        var selection = view.Selection;
        Assert.NotNull(selection);
        Assert.Equal(RowColumn.Old, selection.Side);
        Assert.Equal(new RowPosition(1, 2), selection.Anchor);
        Assert.Equal(new RowPosition(3, "old 4".Length), selection.Caret);
        Assert.Equal("d 2\nold 3\nold 4", view.SelectedText);
        Assert.Equal(1, view.CurrentRow);

        // Shift+click extends it from the same anchor.
        Click(window, TextPoint(window, view, 5, RowColumn.Old, 3), RawInputModifiers.Shift);
        Assert.Equal(new RowSelection(RowColumn.Old, new RowPosition(1, 2), new RowPosition(5, 3)), view.Selection);
        Assert.Equal("d 2\nold 3\nold 4\nold 5\nold", view.SelectedText);

        // A drag on the new side selects there, backwards too.
        Drag(window, TextPoint(window, view, 7, RowColumn.New, 3), TextPoint(window, view, 6, RowColumn.New, 1));
        Assert.Equal(new RowSelection(RowColumn.New, new RowPosition(7, 3), new RowPosition(6, 1)), view.Selection);
        Assert.Equal("ew 7\nnew", view.SelectedText);

        // A click without a drag clears it and moves the current row.
        Click(window, TextPoint(window, view, 9, RowColumn.New, 2));
        Assert.Null(view.Selection);
        Assert.Equal(string.Empty, view.SelectedText);
        Assert.Equal(9, view.CurrentRow);

        // So does another show.
        Drag(window, TextPoint(window, view, 1, RowColumn.New, 0), TextPoint(window, view, 2, RowColumn.New, 0));
        Assert.Equal("new 2\n", view.SelectedText);
        view.Show(TwoTexts(20), EqualRows(20), null);
        Assert.Null(view.Selection);
    }

    [AvaloniaFact]
    public void ADragFromTheDividerOrAFoldSelectsNothing()
    {
        List<DiffRow> rows = [.. Enumerable.Range(0, 10).Select(line => (DiffRow)Equal(line, line))];
        rows.Add(new DiffRow.Fold(new LineRange(10, 15), new LineRange(10, 15)));
        rows.AddRange(Enumerable.Range(15, 5).Select(line => (DiffRow)Equal(line, line)));
        var (window, _, view) = Host(TwoTexts(20), new RowList(RowLayout.TwoColumns, rows));
        Render(window, view);

        Drag(window, RowPoint(window, view, 2, view.DividerCentre!.Value), TextPoint(window, view, 4, RowColumn.New, 2));
        Assert.Null(view.Selection);

        Drag(window, RowPoint(window, view, 10, 100), TextPoint(window, view, 12, RowColumn.New, 2));
        Assert.Null(view.Selection);
    }

    [AvaloniaFact]
    public void DoubleClickSelectsAWord()
    {
        var document = DiffDocument.Create("alpha beta_2 gamma\n", "a\ttwo three\n", []);
        var (window, _, view) = Host(document, EqualRows(1));
        Render(window, view);

        var beta = TextPoint(window, view, 0, RowColumn.Old, 8);
        Click(window, beta);
        Click(window, beta);

        Assert.Equal(new RowSelection(RowColumn.Old, new RowPosition(0, 6), new RowPosition(0, 12)), view.Selection);
        Assert.Equal("beta_2", view.SelectedText);

        // After a tab drawn three columns wide, the word is found by its source column, not its drawn one.
        Assert.Equal("a   two three", view.LaidOut(0, DiffSide.New)?.Text);
        var two = TextPoint(window, view, 0, RowColumn.New, 3);
        Click(window, two);
        Click(window, two);
        Assert.Equal(new RowSelection(RowColumn.New, new RowPosition(0, 2), new RowPosition(0, 5)), view.Selection);
        Assert.Equal("two", view.SelectedText);
    }

    [AvaloniaFact]
    public void CopyGivesTheWholeLongLine()
    {
        var line = new string('x', 1_000_000);
        var text = $"{line}\nshort\n";
        var (window, _, view) = Host(DiffDocument.Create(text, text, []), EqualRows(2));
        Render(window, view);
        Assert.Equal(DiffView.DrawnLineLimit + 1, view.LaidOut(0, DiffSide.New)?.Text.Length);

        // Dragged to the start of the next row: the whole line, though only its start was drawn.
        Drag(window, TextPoint(window, view, 0, RowColumn.New, 0), TextPoint(window, view, 1, RowColumn.New, 0));
        Assert.Equal(line + "\n", view.SelectedText);

        view.SelectAll(RowColumn.Old);
        Assert.Equal(RowColumn.Old, view.Selection?.Side);
        Assert.Equal(text[..^1], view.SelectedText);
    }

    [AvaloniaFact]
    public void TheSelectionIsDrawnOnlyOnVisibleRows()
    {
        var (window, _, view) = Host(Document(50_000), EqualRows(50_000));
        Render(window, view);
        var before = view.LayoutsCreated;

        view.SelectAll(RowColumn.New);
        Render(window, view);

        Assert.Equal(50_000, view.SelectedText.Split('\n').Length);
        Assert.InRange(view.LayoutsCreated - before, 0, 2 * (view.VisibleRows.To - view.VisibleRows.From));
        Assert.True(view.SelectionBandsDrawn > 0);
    }

    [AvaloniaFact]
    public void FindMarksAreDrawnOnlyOnVisibleRows()
    {
        var (window, _, view) = Host(Document(50_000), EqualRows(50_000));
        // "line" at the start of every line of both sides; the current one is new line 3.
        var matches = Enumerable.Range(0, 50_000)
            .SelectMany(line => new[] { new FindMatch(RowColumn.Old, line, 0, 4), new FindMatch(RowColumn.New, line, 0, 4) })
            .ToList();

        view.SetFindMatches(matches, 7);
        Render(window, view);
        var (marks, currents) = (view.FindMarksDrawn, view.CurrentFindMarksDrawn);
        RenderFrame(view);

        // One frame: the visible rows' marks, the current one once.
        var visible = view.VisibleRows.To - view.VisibleRows.From;
        Assert.InRange(view.FindMarksDrawn - marks, 2, 2 * visible);
        Assert.Equal(1, view.CurrentFindMarksDrawn - currents);

        // Cleared: none drawn.
        view.SetFindMatches([], -1);
        Render(window, view);
        marks = view.FindMarksDrawn;
        RenderFrame(view);
        Assert.Equal(marks, view.FindMarksDrawn);
    }

    /// <summary>Every character of the line is a match of a one-character needle, on both sides.</summary>
    private static List<FindMatch> EveryCharacter(int line, int length) =>
        [.. Enumerable.Range(0, length).SelectMany(column => new[] { new FindMatch(RowColumn.Old, line, column, 1), new FindMatch(RowColumn.New, line, column, 1) })];

    [AvaloniaFact]
    public void MatchesPastTheDrawingCutAreNotVisited()
    {
        // Wrapped, so every drawn character of the line is in its column: only the cut bounds the work.
        var line = new string('x', 25_000);
        var text = $"{line}\nshort\n";
        var (window, _, view) = Host(DiffDocument.Create(text, text, []), EqualRows(2));
        view.Wrap = true;
        view.SetFindMatches(EveryCharacter(0, line.Length), 0);
        Render(window, view);
        var visited = view.FindMatchesVisited;

        RenderFrame(view);

        // Both sides: at most the drawn length each, never the 25,000 matches past the cut.
        Assert.InRange(view.FindMatchesVisited - visited, 1, 2 * (DiffView.DrawnLineLimit + 1));
        Assert.True(view.FindMarksDrawn > 0);
    }

    [AvaloniaFact]
    public void AWrappedRowVisitsOnlyTheMatchesOnItsVisibleLines()
    {
        var line = new string('x', 25_000);
        var text = $"{line}\nshort\n";
        var (window, scroller, view) = Host(DiffDocument.Create(text, text, []), EqualRows(2));
        view.Wrap = true;
        view.SetFindMatches(EveryCharacter(0, line.Length), 0);
        Render(window, view);
        Assert.True(view.HeightOf(0) > 4 * view.Viewport.Height, $"row 0 is {view.HeightOf(0)} px in a view {view.Viewport.Height} px tall");

        // Halfway down the tall row: only some of its visual lines show, none of its first or last.
        scroller.Offset = new Vector(0, view.HeightOf(0) / 2);
        Render(window, view);
        Assert.Equal((0, 1), view.VisibleRows);
        var (marks, visited) = (view.FindMarksDrawn, view.FindMatchesVisited);
        RenderFrame(view);

        // Per side, the characters of the visual lines in view, with a line of slack either way: well under the cut.
        var layout = view.LaidOut(0, DiffSide.New)!.Value.Layout;
        var lineHeight = layout.TextLines[0].Height;
        var perLine = layout.TextLines.Max(textLine => textLine.Length);
        var bound = 2 * ((int)Math.Ceiling(view.Viewport.Height / lineHeight) + 2) * perLine;
        Assert.True(bound < DiffView.DrawnLineLimit / 2, $"bound {bound}");
        Assert.InRange(view.FindMatchesVisited - visited, 2, bound);
        Assert.True(view.FindMarksDrawn - marks >= 2, "no marks drawn halfway down the row");
    }

    [AvaloniaFact]
    public void MatchesScrolledAwayAcrossAreNotVisited()
    {
        var line = new string('x', 9_000);
        var text = $"{line}\nshort\n";
        var (window, scroller, view) = Host(DiffDocument.Create(text, text, []), EqualRows(2));
        view.SetFindMatches(EveryCharacter(0, line.Length), 0);
        Render(window, view);
        var visited = view.FindMatchesVisited;
        RenderFrame(view);

        // About a column's width of characters per side (800 pixels between both), not 9,000.
        Assert.InRange(view.FindMatchesVisited - visited, 2, 400);

        // Scrolled halfway along: the marks there are drawn.
        scroller.Offset = new Vector(scroller.Extent.Width / 2, 0);
        Render(window, view);
        var (marks, visitedThere) = (view.FindMarksDrawn, view.FindMatchesVisited);
        RenderFrame(view);
        Assert.InRange(view.FindMatchesVisited - visitedThere, 2, 400);
        Assert.True(view.FindMarksDrawn - marks >= 2);
    }

    /// <summary>One frame of the view, without settling the window first (which may draw a frame of its own).</summary>
    private static void RenderFrame(DiffView view)
    {
        using var bitmap = new RenderTargetBitmap(new PixelSize(800, 400));
        bitmap.Render(view);
    }

    [AvaloniaFact]
    public void UnifiedDragTakesEachRowsSide()
    {
        var left = "same\nold only\nsame 2\n";
        var right = "same\nnew only\nsame 2\n";
        var document = DiffDocument.Create(left, right, [new WindowHunk(2, 1, 2, 1, [])]);
        var rows = RowBuilder.Build(document, new ViewOptions(Mode: DiffMode.Unified), new HashSet<int>());
        Assert.Equal(RowLayout.OneColumn, rows.Layout);
        var (window, _, view) = Host(document, rows);
        Render(window, view);

        Drag(window, TextPoint(window, view, 0, RowColumn.New, 0), TextPoint(window, view, rows.Rows.Count - 1, RowColumn.New, 6));

        Assert.Equal("same\nold only\nnew only\nsame 2", view.SelectedText);
    }

    // ---- tints, words, numbers, hunk buttons, change marks ----

    private static string Lines(int count, string newLine = "\n") =>
        string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}{newLine}"));

    private static string[] LinesOf(string text) => text.Split('\n')[..^1];

    private static (DiffDocument Document, RowList Rows) Build(string left, string right, params WindowHunk[] hunks)
    {
        var document = DiffDocument.Create(left, right, hunks);
        return (document, RowBuilder.Build(document, new ViewOptions(), new HashSet<int>()));
    }

    /// <summary>The view in a scroller with the change marks right of it, as the diff window hosts them, showing the texts and their hunks.</summary>
    private (Window Window, ScrollViewer Scroller, DiffView View, RowChangeMarks Marks) HostDiff(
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
        Open(window);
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
    public void AChangedLineIsRedOnTheOldSideAndGreenOnTheNewWithAnEdgeOfItsSide()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (_, _, view, _) = HostDiff(left, right, hunks);

        Assert.Same(DiffPalette.DiffRemovedLine, view.WashAt(4, DiffSide.Old));
        Assert.Same(DiffPalette.DiffAddedLine, view.WashAt(4, DiffSide.New));
        Assert.Same(DiffView.WordMark(DiffSide.Old), view.EdgeAt(4, DiffSide.Old));
        Assert.Same(DiffView.WordMark(DiffSide.New), view.EdgeAt(4, DiffSide.New));
        Assert.Null(view.WashAt(3, DiffSide.Old));                       // an unchanged line has neither
        Assert.Null(view.EdgeAt(3, DiffSide.Old));
    }

    [AvaloniaFact]
    public void ARemovedLineIsRedAndAnAddedLineGreen()
    {
        var (left, right, hunks) = RemovedAndAdded();
        var (_, _, view, _) = HostDiff(left, right, hunks);
        var removed = view.Rows.RowOfOldLine(2);
        var added = view.Rows.RowOfNewLine(6);

        Assert.Same(DiffPalette.DiffRemovedLine, view.WashAt(removed, DiffSide.Old));
        Assert.Same(DiffPalette.DiffAddedLine, view.WashAt(added, DiffSide.New));
        Assert.NotNull(view.EdgeAt(removed, DiffSide.Old));
        Assert.Null(view.EdgeAt(removed, DiffSide.New));                 // the filler side

        var (red, green) = (DiffPalette.Colour(DiffPalette.DiffRemovedLine), DiffPalette.Colour(DiffPalette.DiffAddedLine));
        Assert.True(red.R > red.G && red.R > red.B);
        Assert.True(green.G > green.R && green.G > green.B);
    }

    private static readonly string[] SyntaxNames = ["keyword", "string_literal", "comment", "number", "field_name", "constant"];

    [AvaloniaFact]
    public void EveryCodeColourReadsOnARedAndOnAGreenLine()
    {
        // The complaint this answers: a red or pink keyword on a removed line's red.
        foreach (var wash in new[] { DiffPalette.DiffRemovedLine, DiffPalette.DiffAddedLine })
        {
            var ground = DiffPalette.Colour(wash);
            Assert.True(DiffPalette.Contrast(DiffPalette.Colour(DiffPalette.OnWash(DiffPalette.Text, wash, DiffView.TextContrast)), ground) >= DiffView.TextContrast);
            IBrush[] inks =
            [
                .. SyntaxNames.Select(name => (IBrush)new Avalonia.Media.Immutable.ImmutableSolidColorBrush(DiffPalette.SyntaxColourOfSent(name)!.Value)),
                DiffPalette.RemovedMark, DiffPalette.AddedMark,
            ];
            foreach (var ink in inks)
            {
                var drawn = DiffPalette.OnWash(ink, wash, DiffView.GlanceContrast);
                Assert.True(DiffPalette.Contrast(DiffPalette.Colour(drawn), ground) >= DiffView.GlanceContrast);
                Assert.Same(drawn, DiffPalette.OnWash(ink, wash, DiffView.GlanceContrast));     // made once
            }
        }

        // One that reads already is left as the theme has it.
        Assert.Same(DiffPalette.Text, DiffPalette.OnWash(DiffPalette.Text, DiffPalette.EditorBackground, DiffView.TextContrast));
    }

    [AvaloniaFact]
    public void ChangedWordsAreUnderlinedNotFilled()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (window, _, view, _) = HostDiff(left, right, hunks);
        Render(window, view);
        var (lines, edges) = (view.WordUnderlinesDrawn, view.EdgesDrawn);
        Render(window, view);

        // In one frame: a line for each side's word of the one changed line, and an edge for each side.
        Assert.Equal(view.WordsAt(4, DiffSide.Old).Count + view.WordsAt(4, DiffSide.New).Count, view.WordUnderlinesDrawn - lines);
        Assert.Equal(2, view.EdgesDrawn - edges);
    }

    [AvaloniaFact]
    public void TheLineUnderAChangedWordIsAsSettingsHasIt()
    {
        var (left, right, hunks) = OneChangedLineInContext();
        var (window, _, view, _) = HostDiff(left, right, hunks);
        var words = view.WordsAt(4, DiffSide.Old).Count + view.WordsAt(4, DiffSide.New).Count;

        // What one frame draws: how many lines, and how many marks they are made of.
        (int Lines, int Marks) Frame()
        {
            Render(window, view);
            var (lines, marks) = (view.WordUnderlinesDrawn, view.WordMarksDrawn);
            Render(window, view);
            return (view.WordUnderlinesDrawn - lines, view.WordMarksDrawn - marks);
        }

        // Nothing chosen: a whole line for each word, as before it was a choice.
        Assert.Equal(WordLine.Plain, view.WordLine);
        Assert.Equal((words, words), Frame());

        // Thinner and fainter is still one mark a word; dotted is several.
        view.WordLine = new WordLine(1, null, 40);
        Assert.Equal((words, words), Frame());
        view.WordLine = new WordLine(1, "dotted", 40);
        var dotted = Frame();
        Assert.Equal(words, dotted.Lines);
        Assert.True(dotted.Marks > words, $"{dotted.Marks} dots for {words} words");
        view.WordLine = new WordLine(1, "dashed", 40);
        var dashed = Frame();
        Assert.InRange(dashed.Marks, words, dotted.Marks);

        // No strength: no line at all; the line's edge stays.
        view.WordLine = new WordLine(2, null, 0);
        var edges = view.EdgesDrawn;
        Assert.Equal((0, 0), Frame());
        Assert.True(view.EdgesDrawn > edges);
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
        Assert.Equal(["Stage hunk"], view.VisibleHunkButtons.Select(AutomationProperties.GetName));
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
        Assert.Equal(["Stage hunk", "Discard hunk"], buttons.Select(AutomationProperties.GetName));
        Assert.All(buttons, button => Assert.Equal(view.FontSize, button.FontSize));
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

    /// <summary>
    /// Forty long lines, which wrap from font 12 up; lines 2 and 4 change, near enough the top to show wrapped at font
    /// 24. The first hunk offers Stage and Discard, the second Unstage.
    /// </summary>
    private static (string Left, string Right, WindowHunk[] Hunks) TwoLongHunks()
    {
        var left = string.Concat(Enumerable.Range(1, 40).Select(number => $"line {number} {new string('x', 80)}\n"));
        var right = left
            .Replace("line 2 ", "LINE 2 ", StringComparison.Ordinal)
            .Replace("line 4 ", "LINE 4 ", StringComparison.Ordinal);
        return (left, right, [new WindowHunk(2, 1, 2, 1, [HunkAction.Stage, HunkAction.Discard]), new WindowHunk(4, 1, 4, 1, [HunkAction.Unstage])]);
    }

    private static void ShowDiffIn(DiffView view, DiffMode mode, string left, string right, params WindowHunk[] hunks)
    {
        var document = DiffDocument.Create(left, right, hunks);
        view.Show(document, RowBuilder.Build(document, new ViewOptions(Mode: mode), new HashSet<int>()), null);
        view.SetHunkActions(hunks);
    }

    /// <summary>The button's left and right edges across the view.</summary>
    private static (double Left, double Right) Across(Control button, DiffView view)
    {
        var left = button.TranslatePoint(new Point(0, 0), view)!.Value.X;
        return (left, left + button.Bounds.Width);
    }

    [AvaloniaFact]
    public void HunkButtonsSitInTheGutterNotOverTheText()
    {
        var (left, right, hunks) = TwoLongHunks();
        var (window, _, view, _) = HostDiff(left, right, hunks);

        foreach (var mode in new[] { DiffMode.SideBySide, DiffMode.Unified })
        {
            foreach (var size in new[] { 8.0, 12.0, 24.0 })
            {
                foreach (var wrap in new[] { false, true })
                {
                    view.FontSize = size;
                    view.Wrap = wrap;
                    ShowDiffIn(view, mode, left, right, hunks);
                    Render(window, view);
                    var where = $"{mode}, font {size}, wrap {wrap}";
                    if (wrap && size >= 12)
                    {
                        // The buttons' row is wrapped onto more lines: they stay a line tall, on its first.
                        Assert.True(view.HeightOf(view.Rows.FirstRowOfHunk(0)) > view.RowHeight, $"{where}: the hunk's row did not wrap");
                    }

                    var strip = view.HunkButtonStrip;
                    RowColumn[] sides = view.Rows.Layout == RowLayout.TwoColumns ? [RowColumn.Old, RowColumn.New] : [RowColumn.New];
                    Assert.True(view.VisibleHunkButtons.Count == 3, $"{where}: {view.VisibleHunkButtons.Count} buttons");
                    Assert.All(view.VisibleHunkButtons, button =>
                    {
                        var (from, to) = Across(button, view);
                        Assert.True(from >= strip.X - 0.5 && to <= strip.X + strip.Width + 0.5, $"{where}: a button at {from}..{to} is outside the gutter's strip {strip}");
                        foreach (var side in sides)
                        {
                            var (x, width) = view.TextColumnOf(side);
                            Assert.True(to <= x + 0.5 || from >= x + width - 0.5, $"{where}: a button at {from}..{to} covers the {side} text at {x}..{x + width}");
                        }

                        Assert.True(button.Bounds.Height <= view.RowHeight + 0.001, $"{where}: a button {button.Bounds.Height} px tall in a row of {view.RowHeight}");
                    });
                }
            }
        }
    }

    [AvaloniaFact]
    public void TheGutterWidensOnlyWhenThereAreActions()
    {
        var (left, right, hunks) = TwoLongHunks();
        var (window, _, view, _) = HostDiff(left, right, hunks);
        WindowHunk[] none = [.. hunks.Select(hunk => hunk with { Actions = [] })];

        foreach (var mode in new[] { DiffMode.SideBySide, DiffMode.Unified })
        {
            ShowDiffIn(view, mode, left, right, none);
            Settle(window);
            var numbers = view.NumberWidth;
            var text = view.TextColumnOf(RowColumn.New).X;
            Assert.Equal(0, view.HunkButtonStrip.Width);
            if (mode == DiffMode.Unified)
            {
                // Today's: the two number columns, then the text.
                Assert.Equal(2 * numbers, text, 3);
            }

            ShowDiffIn(view, mode, left, right, hunks);
            Render(window, view);
            var strip = view.HunkButtonStrip.Width;
            // The first hunk's two buttons, side by side.
            var buttons = view.VisibleHunkButtons.Take(2).Sum(button => button.Bounds.Width);

            Assert.True(strip >= buttons, $"{mode}: a strip of {strip} px cannot hold two buttons of {buttons} px");
            Assert.Equal(numbers, view.NumberWidth, 3);
            Assert.Equal(text + (mode == DiffMode.Unified ? strip : strip * (1 - view.Split)), view.TextColumnOf(RowColumn.New).X, 3);
        }
    }

    [AvaloniaFact]
    public void ButtonsScaleWithTheFont()
    {
        var (left, right, hunks) = TwoLongHunks();
        var (window, _, view, _) = HostDiff(left, right, hunks);

        double SizeAt(double size)
        {
            view.FontSize = size;
            Render(window, view);
            var button = view.VisibleHunkButtons[0];
            Assert.Equal(size, ((Button)button).FontSize);
            return button.Bounds.Height;
        }

        var small = SizeAt(8);
        var large = SizeAt(24);
        Assert.True(large > small, $"a button is {large} px at font 24 and {small} px at font 8");
        Assert.Equal(view.VisibleHunkButtons[0].Bounds.Width, view.VisibleHunkButtons[0].Bounds.Height, 3);
    }

    [AvaloniaFact]
    public void HunkButtonsHaveNamesAndTips()
    {
        HunkAction[] all = [HunkAction.Stage, HunkAction.Unstage, HunkAction.Discard];
        var (window, _, view, _) = HostDiff(Lines(5), Lines(5).Replace("line 3", "LINE 3", StringComparison.Ordinal), new WindowHunk(3, 1, 3, 1, all));
        Render(window, view);

        var buttons = view.VisibleHunkButtons.Cast<Button>().ToList();
        Assert.Equal(["+", "−", "↺"], buttons.Select(button => button.Content as string));
        Assert.Equal(["Stage hunk", "Unstage hunk", "Discard hunk"], buttons.Select(AutomationProperties.GetName));
        // Each tip names its key as the platform writes it, as the merge window's footer does.
        var (stage, discard) = (Keymap.ExitKeyName('S', Keymap.Current), Keymap.ExitKeyName('D', Keymap.Current));
        Assert.Equal([$"Stage hunk ({stage})", $"Unstage hunk ({stage})", $"Discard hunk ({discard})"], buttons.Select(button => ToolTip.GetTip(button) as string));
        Assert.Equal(
            ["Stage hunk (Alt+S)", "Unstage hunk (Alt+S)", "Discard hunk (Alt+D)"],
            all.Select(action => DiffView.TipOf(action, KeyStyle.Standard)));
        Assert.Equal(
            ["Stage hunk (Cmd+Option+S)", "Unstage hunk (Cmd+Option+S)", "Discard hunk (Cmd+Option+D)"],
            all.Select(action => DiffView.TipOf(action, KeyStyle.Mac)));
    }

    [AvaloniaFact]
    public void ASelectionTurnsItsHunksButtonsIntoLineButtons()
    {
        var right = Lines(9).Replace("line 2", "LINE 2", StringComparison.Ordinal).Replace("line 3", "LINE 3", StringComparison.Ordinal)
            .Replace("line 8", "LINE 8", StringComparison.Ordinal);
        HunkAction[] actions = [HunkAction.Stage, HunkAction.Discard];
        var (window, _, view, _) = HostDiff(Lines(9), right, new WindowHunk(2, 2, 2, 2, actions), new WindowHunk(8, 1, 8, 1, actions));
        Render(window, view);
        var buttons = view.VisibleHunkButtons;
        IEnumerable<string?> Names() => view.VisibleHunkButtons.Select(AutomationProperties.GetName);
        Point Row(int row) => view.TranslatePoint(new Point(view.DividerCentre!.Value + 200, (row + 0.5) * view.RowHeight), window)!.Value;

        Drag(window, Row(0), Row(1));
        Assert.Equal(["Stage 1 line", "Discard 1 line", "Stage hunk", "Discard hunk"], Names());
        Assert.Equal("Stage 1 line (" + Keymap.ExitKeyName('S', Keymap.Current) + ")", ToolTip.GetTip(view.VisibleHunkButtons[0]));
        Assert.Equal(buttons, view.VisibleHunkButtons);     // renamed where they are, not made again

        view.SelectAll(RowColumn.New);
        Assert.Equal(["Stage 2 lines", "Discard 2 lines", "Stage 1 line", "Discard 1 line"], Names());

        Drag(window, Row(4), Row(5));                       // lines that did not change
        Assert.Equal(["Stage hunk", "Discard hunk", "Stage hunk", "Discard hunk"], Names());
    }

    [AvaloniaFact]
    public void TheWidestNumberIsClearOfTheButtons()
    {
        var longRight = Lines(100_000).Replace("line 1\n", "LINE 1\n", StringComparison.Ordinal);
        var (window, _, view, _) = HostDiff(Lines(100_000), longRight, new WindowHunk(1, 1, 1, 1, [HunkAction.Stage, HunkAction.Discard]));
        Render(window, view);
        using var sixDigits = new TextLayout("100000", DiffView.TypefaceFor(null), view.FontSize, Brushes.White);

        Assert.True(view.NumberWidth >= sixDigits.WidthIncludingTrailingWhitespace + (2 * DiffView.NumberMargin), $"a field of {view.NumberWidth} px cannot hold 100000");
        Assert.NotEmpty(view.VisibleHunkButtons);
        Assert.All(view.VisibleHunkButtons, button =>
            Assert.True(Across(button, view).Right <= view.NewNumberX + 0.5, $"a button ends at {Across(button, view).Right}, over the number field at {view.NewNumberX}"));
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
    public void MarksHaveTheSameColourInBothModes()
    {
        foreach (var (left, right, hunks, tints) in new[]
        {
            (OneChangedLineInContext().Left, OneChangedLineInContext().Right, OneChangedLineInContext().Hunks, new[] { RegionTint.Changed }),
            (RemovedAndAdded().Left, RemovedAndAdded().Right, RemovedAndAdded().Hunks, new[] { RegionTint.Removed, RegionTint.Added }),
        })
        {
            var (window, _, view, marks) = HostDiff(left, right, hunks);
            Assert.Equal(tints, marks.Marks.Select(mark => mark.Tint));

            // Unified, a changed line is a removed row then an added one: still one change.
            var document = DiffDocument.Create(left, right, hunks);
            var unified = RowBuilder.Build(document, new ViewOptions(Mode: DiffMode.Unified), new HashSet<int>());
            view.Show(document, unified, null);
            marks.Set(unified);
            Settle(window);
            Assert.Equal(tints, marks.Marks.Select(mark => mark.Tint));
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
        Assert.Equal(Color.Parse("#E06C66"), MarkOf(RegionTint.Removed));
    }

    /// <summary>The WCAG contrast ratio of two colours.</summary>
    private static double Contrast(Color a, Color b)
    {
        static double Luminance(Color colour)
        {
            static double Channel(byte value)
            {
                var c = value / 255.0;
                return c <= 0.03928 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
            }
            return (0.2126 * Channel(colour.R)) + (0.7152 * Channel(colour.G)) + (0.0722 * Channel(colour.B));
        }
        var (x, y) = (Luminance(a), Luminance(b));
        return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05);
    }

    [Fact]
    public void TheCurrentMatchReadsAtLeastAsWellAsTheOthers()
    {
        static Color Of(IBrush brush) => ((ISolidColorBrush)brush).Color;
        var (current, other) = (Of(DiffPalette.FindCurrent), Of(DiffPalette.FindMatch));
        // The text colour and every syntax colour: a comment found by find must stay readable.
        Color[] inks =
        [
            Of(DiffPalette.Text), Color.Parse("#CF8E6D"), Color.Parse("#6AAB73"), Color.Parse("#7A7E85"),
            Color.Parse("#2AACB8"), Color.Parse("#B3AE60"), Color.Parse("#56A8F5"), Color.Parse("#C77DBB"),
            Color.Parse("#D5B778"), Color.Parse("#BABABA"),
        ];

        Assert.NotEqual(other, current);
        Assert.True(Contrast(Of(DiffPalette.Text), current) >= 4.5, $"text on the current match: {Contrast(Of(DiffPalette.Text), current):0.00}");
        Assert.All(inks, ink => Assert.True(
            Contrast(ink, current) >= Contrast(ink, other),
            $"{ink} reads {Contrast(ink, current):0.00} on the current match, {Contrast(ink, other):0.00} on the others"));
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
