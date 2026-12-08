using Avalonia;
using Avalonia.Controls;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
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
        new(1, "repo", "file.txt", "Index", "Working tree", left, right, hunks, ["file.txt"]);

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

    [AvaloniaFact]
    public void TwoHunksMakeTwoBandsAndDecorations()
    {
        var (_, view) = Host(RemovedAndAdded());
        var left = (AvaloniaEditSurface)view.Left;
        var right = (AvaloniaEditSurface)view.Right;

        Assert.Null(view.Note);
        Assert.Equal(
            [
                new BandBlock(new(2, 3), new(2, 2), RegionTint.FromLeft),
                new BandBlock(new(7, 7), new(6, 7), RegionTint.FromRight),
            ],
            view.Band.Blocks);
        Assert.Equal(RegionTint.FromLeft, left.TintAt(2));
        Assert.Null(left.TintAt(1));
        Assert.Null(left.TintAt(3));
        Assert.Null(left.TintAt(7));
        Assert.Equal(RegionTint.FromRight, right.TintAt(6));
        Assert.Null(right.TintAt(2));
        Assert.Null(right.TintAt(7));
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
        Assert.Empty(VisibleButtons(view));
        Assert.Equal(-1, view.HunkAt(2));
        view.GoToHunk(0);
        view.Left.ScrollTo(view.Left.LineToY(2));
        window.UpdateLayout();

        view.Load(Show(left, right, new WindowHunk(3, 1, 3, 1, [HunkAction.Stage])));
        window.UpdateLayout();

        Assert.Null(view.Note);
        Assert.Single(view.Band.Blocks);
        Assert.Equal(RegionTint.Both, ((AvaloniaEditSurface)view.Right).TintAt(2));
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
        Assert.Equal(
            [
                new BandBlock(new(9, 10), new(9, 11), RegionTint.Both),
                new BandBlock(new(59, 60), new(60, 61), RegionTint.Both),
            ],
            view.Band.Blocks);
        Assert.Equal(RegionTint.Both, ((AvaloniaEditSurface)view.Right).TintAt(10));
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
}
