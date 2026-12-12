using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.Diff;

namespace Resolve.App.Diff;

/// <summary>
/// The thin bar right of the diff view: one mark per difference, where its rows sit among all the rows, so a file's
/// changes show at a glance. A click on a mark makes the difference's first row current and scrolls it into view.
/// Every mark is always on show, so the bar holds and draws all of them: O(differences), never O(rows). Marks sit by
/// row, as if every row were one line tall, wrapped or not: a wrapped row's height is known only once it is in view.
/// </summary>
internal sealed class RowChangeMarks : Control
{
    internal const double BarWidth = 10;
    internal const double MinimumMarkHeight = 2;
    private const double HitSlack = 3;   // a 2-px mark is hard to hit exactly

    /// <summary>Shown only over a mark, the one thing a click acts on; between marks the arrow. Made on first use: a cursor needs the platform.</summary>
    private static Cursor? _hand;

    private readonly DiffView _view;
    private (int FirstRow, int EndRow, RegionTint Tint)[] _differences = [];
    private int _rowCount = 1;
    private (double Top, double Height, RegionTint Tint)[] _marks = [];
    private double _laidOutFor = double.NaN;

    public RowChangeMarks(DiffView view)
    {
        ArgumentNullException.ThrowIfNull(view);
        _view = view;
        Width = BarWidth;
        ClipToBounds = true;
    }

    /// <summary>The marks for the bar's current height, top to bottom in difference order: none under a note.</summary>
    internal IReadOnlyList<(double Top, double Height, RegionTint Tint)> Marks
    {
        get
        {
            LayOut();
            return _marks;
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

    /// <summary>
    /// Takes the rows on show: each difference is marked over its rows, coloured as its kind, the same in either layout:
    /// Changed when its rows are, or hold both removed and added lines (a change in one column), else theirs. Walks the
    /// changed rows only.
    /// </summary>
    public void Set(RowList rows)
    {
        ArgumentNullException.ThrowIfNull(rows);
        var differences = new (int, int, RegionTint)[rows.DifferenceCount];
        for (var difference = 0; difference < differences.Length; difference++)
        {
            var first = rows.FirstRowOfDifference(difference);
            var kind = KindAt(rows, first);
            var end = first + 1;
            while (rows.DifferenceAt(end) == difference)
            {
                if (KindAt(rows, end) != kind)
                {
                    kind = RowKind.Changed;
                }

                end++;
            }

            differences[difference] = (first, end, DiffView.TintOf(kind) ?? RegionTint.Changed);
        }

        _differences = differences;
        _rowCount = Math.Max(1, rows.Rows.Count);
        _laidOutFor = double.NaN;
        InvalidateVisual();
    }

    private static RowKind KindAt(RowList rows, int row) => rows.Rows[row] is DiffRow.Line line ? line.Kind : RowKind.Changed;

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

    protected override void OnSizeChanged(SizeChangedEventArgs e)
    {
        base.OnSizeChanged(e);
        InvalidateVisual();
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
        _view.GoToRow(_differences[index].FirstRow);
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

    /// <summary>Places each mark at its share of the bar's height, at least <see cref="MinimumMarkHeight"/> tall and inside the bar.</summary>
    private void LayOut()
    {
        var height = Bounds.Height;
        if (height == _laidOutFor)
        {
            return;
        }

        _laidOutFor = height;
        var scale = height / _rowCount;
        _marks = new (double, double, RegionTint)[_differences.Length];
        for (var index = 0; index < _differences.Length; index++)
        {
            var (first, end, tint) = _differences[index];
            var markHeight = Math.Min(height, Math.Max(MinimumMarkHeight, (end - first) * scale));
            var top = Math.Clamp(first * scale, 0, Math.Max(0, height - markHeight));
            _marks[index] = (top, markHeight, tint);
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
}
