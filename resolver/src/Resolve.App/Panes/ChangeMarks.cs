using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Panes;

/// <summary>
/// The thin bar right of the diff window's right pane: one mark per difference, where it sits in the whole file, so a
/// file's changes show at a glance. A click on a mark scrolls the right pane to that difference; the left follows
/// through the panes' map. Every mark is always on show, so the bar holds and draws all of them: O(differences),
/// never O(lines).
/// </summary>
internal sealed class ChangeMarks : Control
{
    internal const double BarWidth = 10;
    internal const double MinimumMarkHeight = 2;
    private const double HitSlack = 3;   // a 2-px mark is hard to hit exactly

    private readonly AvaloniaEditSurface _right;
    private (int Start, int End, RegionTint Tint)[] _differences = [];
    private int _lineCount = 1;
    private (double Top, double Height, RegionTint Tint)[] _marks = [];
    private double _laidOutFor = double.NaN;
    /// <summary>Shown only over a mark, the one thing a click acts on; between marks the arrow (no cursor of its own). Made on first use: a cursor needs the platform.</summary>
    private static Cursor? _hand;

    public ChangeMarks(AvaloniaEditSurface right)
    {
        ArgumentNullException.ThrowIfNull(right);
        _right = right;
        Width = BarWidth;
        ClipToBounds = true;
    }

    /// <summary>The marks for the bar's current height, top to bottom in run order: none while the panes show a note.</summary>
    internal IReadOnlyList<(double Top, double Height, RegionTint Tint)> Marks
    {
        get
        {
            LayOut();
            return _marks;
        }
    }

    /// <summary>
    /// Takes the display diff's runs and the right text's line count as git counts it. Each non-Equal run is marked at its right-side
    /// lines; a Removed run, which has none, at the line it sits before.
    /// </summary>
    internal void Set(IReadOnlyList<Run> runs, int lineCount)
    {
        ArgumentNullException.ThrowIfNull(runs);
        List<(int, int, RegionTint)> differences = [];
        foreach (var run in runs)
        {
            if (TwoPaneView.TintOf(run.Kind) is { } tint)
            {
                differences.Add((run.New.Start, run.New.End, tint));
            }
        }
        _differences = [.. differences];
        _lineCount = Math.Max(1, lineCount);
        _laidOutFor = double.NaN;
        InvalidateVisual();
    }

    /// <summary>Places each mark at its share of the bar's height, at least <see cref="MinimumMarkHeight"/> tall and inside the bar.</summary>
    private void LayOut()
    {
        var height = Bounds.Height;
        if (height == _laidOutFor)
        {
            return;
        }
        _laidOutFor = height;
        var scale = height / _lineCount;
        _marks = new (double, double, RegionTint)[_differences.Length];
        for (var index = 0; index < _differences.Length; index++)
        {
            var (start, end, tint) = _differences[index];
            var markHeight = Math.Min(height, Math.Max(MinimumMarkHeight, (end - start) * scale));
            var top = Math.Clamp(start * scale, 0, Math.Max(0, height - markHeight));
            _marks[index] = (top, markHeight, tint);
        }
    }

    /// <summary>A mark's colour: a brighter shade of its line tint, so a 2-px mark shows on the editor background.</summary>
    internal static IBrush MarkFor(RegionTint tint) => tint switch
    {
        RegionTint.Added => DiffPalette.AddedMark,
        RegionTint.Changed => DiffPalette.ChangedMark,
        RegionTint.Removed => DiffPalette.RemovedMark,
        _ => throw new ArgumentOutOfRangeException(nameof(tint), tint, "Not a diff tint."),
    };

    protected override void OnSizeChanged(SizeChangedEventArgs e)
    {
        base.OnSizeChanged(e);
        InvalidateVisual();
    }

    public override void Render(DrawingContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        // The whole bar is painted so the whole bar takes the pointer.
        context.FillRectangle(DiffPalette.EditorBackground, new Rect(Bounds.Size));
        foreach (var (top, height, tint) in Marks)
        {
            context.FillRectangle(MarkFor(tint), new Rect(0, top, Bounds.Width, height));
        }
    }

    protected override void OnPointerPressed(PointerPressedEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerPressed(e);
        if (!e.GetCurrentPoint(this).Properties.IsLeftButtonPressed || MarkAt(e.GetPosition(this).Y) is not { } index)
        {
            return;
        }
        e.Handled = true;
        ScrollToLine(_differences[index].Start);
    }

    protected override void OnPointerMoved(PointerEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerMoved(e);
        var over = MarkAt(e.GetPosition(this).Y) is not null;
        if (over != (Cursor is not null && Cursor == _hand))
        {
            if (over)
            {
                Cursor = _hand ??= new Cursor(StandardCursorType.Hand);
            }
            else
            {
                ClearValue(CursorProperty);
            }
        }
    }

    /// <summary>The mark under <paramref name="y"/>, give or take <see cref="HitSlack"/>; the nearest when several are.</summary>
    private int? MarkAt(double y)
    {
        int? best = null;
        var bestDistance = double.MaxValue;
        var marks = Marks;
        for (var index = 0; index < marks.Count; index++)
        {
            var (top, height, _) = marks[index];
            var distance = y < top ? top - y : y > top + height ? y - (top + height) : 0;
            if (distance <= HitSlack && distance < bestDistance)
            {
                best = index;
                bestDistance = distance;
            }
        }
        return best;
    }

    /// <summary>Scrolls the right pane so <paramref name="line"/> sits a third of the way down, as stepping to a hunk does.</summary>
    private void ScrollToLine(int line)
    {
        var first = _right.YToLine(_right.VerticalOffset);
        var last = _right.YToLine(_right.VerticalOffset + _right.ViewportHeight);
        var visible = Math.Max(1, last - first);
        _right.ScrollTo(_right.LineToY(Math.Max(0, line - (visible / 3))));
    }
}
