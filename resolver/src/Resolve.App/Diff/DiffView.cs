using Avalonia.Media;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Diff;

/// <summary>
/// Draws any <see cref="RowList"/>: line rows with one or two sides, fold rows, in two columns (old number | old text |
/// divider | new number | new text) or one (old number | new number | text). One control, hosted in a
/// <see cref="ScrollViewer"/> as a logical scrollable. Unwrapped, every row has one height, so the visible rows are
/// found by division; wrapped, a <see cref="HeightIndex"/> holds the row tops, one line's height for every row until it
/// comes into view and is measured. Either way only visible rows are laid out (ADR 0007). There is no text caret: a
/// current row moves with the keys. The pointer selects text on one side (<see cref="Selection"/>), whose text comes
/// from the document, never from layouts, so a selection of any size costs only its visible rows to draw.
/// Each visible hunk's actions are glyph buttons in the gutter at its first row, in a canvas over the rows.
/// This file holds state, scrolling and row heights; <c>DiffView.Input.cs</c> keys, the pointer and the selection;
/// <c>DiffView.Hunks.cs</c> the hunk buttons; <c>DiffView.Draw.cs</c> drawing; <c>DiffView.Find.cs</c> find marks.
/// </summary>
public sealed partial class DiffView : Control, ILogicalScrollable
{
    public const int DrawnLineLimit = 10_000;
    public const double MinSplit = 0.15, MaxSplit = 0.85;
    internal const string StageLabel = "Stage hunk";
    internal const string UnstageLabel = "Unstage hunk";
    internal const string DiscardLabel = "Discard hunk";
    private const string StageGlyph = "+";
    private const string UnstageGlyph = "\u2212";  // minus sign
    // Anticlockwise open circle arrow. Not U+21B6 (anticlockwise top semicircle arrow): no font in the stack has it at a
    // useful size, and the fallback's is a flat smear at font 9.
    private const string DiscardGlyph = "\u21BA";
    private const char StageKey = 'S';
    private const char DiscardKey = 'D';
    public const double DefaultFontSize = 12, MinFontSize = 6, MaxFontSize = 24;
    private const double ButtonGap = 2;           // between the hunk buttons, and either side of their strip
    private const double DragThreshold = 4;       // how far a press moves before it selects rather than clicks
    private const double WheelSlack = 1e-9;       // ten deltas of 0.1 add up to a hair under 1
    private const int SidewaysStep = 8;           // characters one notch of the wheel, with Shift, moves the text across

    private static readonly DiffDocument NoDocument = DiffDocument.Create(null, null, []);
    private static Cursor? _splitCursor;

    private DiffDocument _document = NoDocument;
    private IRowColours? _colours;
    private bool _shown;
    private double _fontSize = DefaultFontSize;
    private string? _textFont;
    private Typeface _typeface = TypefaceFor(null);
    private double _split = 0.5;
    private bool _wrap;
    private WordLine _wordLine = WordLine.Plain;
    // The row tops while wrapping, null otherwise; and the rows measured taller than one line, which a new width resets.
    private HeightIndex? _heights;
    private readonly HashSet<int> _tallRows = [];
    private int _currentRow = -1;
    private Vector _offset;
    private Size _viewport;
    private Size _extent;
    private (double StartX, double StartSplit)? _drag;
    private RowSelection? _selection;
    // A press on a line row: where it was, the selection a drag from it makes (caret still at the anchor), and whether
    // the pointer has moved past the threshold, or the press extended a selection, so that moves select.
    private (Point Start, RowSelection From, bool Selecting)? _press;
    private RowColumn _pointerSide = RowColumn.New;
    // The Ctrl+wheel deltas not yet a whole step of the text size: under 1 either way.
    private double _zoomWheel;
    // With no background only its buttons take the pointer.
    private readonly Canvas _strip = new();
    private IReadOnlyList<WindowHunk> _hunkActions = [];
    // The button rows of the hunks on show, by hunk: only visible hunks have one.
    private readonly Dictionary<int, Control> _hunkRows = [];
    // The most actions one hunk on show offers: the gutter's button strip is that many buttons wide.
    private int _mostActions;

    public DiffView()
    {
        Focusable = true;
        ClipToBounds = true;
        LogicalChildren.Add(_strip);
        VisualChildren.Add(_strip);
        UpdateMetrics();
    }

    public event Action<int>? CurrentRowChanged;

    /// <summary>A fold row was clicked, or Enter pressed on it while current: its <see cref="DiffRow.Fold.Key"/>.</summary>
    public event Action<int>? FoldActivated;

    /// <summary>The split a divider drag ended on.</summary>
    public event Action<double>? SplitChanged;

    /// <summary>Raised with the hunk's index and the action when one of a hunk's buttons is pressed.</summary>
    public event Action<int, HunkAction>? HunkRequested;

    /// <summary>The wheel turned a whole notch with Ctrl (Cmd on macOS) held: +1 for a larger text, -1 for a smaller. The view does not scroll, nor change its own size.</summary>
    public event Action<int>? FontSizeRequested;

    public event EventHandler? ScrollInvalidated;

    public RowList Rows { get; private set; } = new(RowLayout.TwoColumns, []);

    /// <summary>The size of the text and the numbers, clamped to <see cref="MinFontSize"/>..<see cref="MaxFontSize"/>; the top row stays on top.</summary>
    public double FontSize
    {
        get => _fontSize;
        set
        {
            var size = Math.Clamp(value, MinFontSize, MaxFontSize);
            if (size == _fontSize)
            {
                return;
            }

            Reset(() => _fontSize = size);
        }
    }

    /// <summary>The installed font of the text and the numbers, before the window's own; null for the window's own alone.</summary>
    public string? TextFont
    {
        get => _textFont;
        set
        {
            var font = string.IsNullOrWhiteSpace(value) ? null : value;
            if (font == _textFont)
            {
                return;
            }

            Reset(() =>
            {
                _textFont = font;
                _typeface = TypefaceFor(font);
            });
        }
    }

    /// <summary>Takes a new size or font and lays everything out again, keeping the top row on top.</summary>
    private void Reset(Action change)
    {
        var top = VisibleRows.From;
        change();
        ClearLayouts();
        UpdateMetrics();
        // The buttons are as big as a row: those in view are made again at the new size.
        ClearHunkButtons();
        EstimateHeights();
        UpdateExtent();
        SetOffset(new Vector(_offset.X, TopOf(top)));
    }

    /// <summary>The old side's share of the text width in <see cref="RowLayout.TwoColumns"/>, clamped to <see cref="MinSplit"/>..<see cref="MaxSplit"/>.</summary>
    public double Split
    {
        get => _split;
        set
        {
            var split = Math.Clamp(value, MinSplit, MaxSplit);
            if (split == _split)
            {
                return;
            }

            var top = VisibleRows.From;
            _split = split;
            if (_heights is null)
            {
                UpdateExtent();
                return;
            }

            ResetHeights();
            UpdateExtent();
            SetOffset(new Vector(_offset.X, TopOf(top)));
        }
    }

    /// <summary>The line under changed text: how thick, whether whole, dashed or dotted, and how strong. Its colour is the change's.</summary>
    public WordLine WordLine
    {
        get => _wordLine;
        set
        {
            if (value == _wordLine)
            {
                return;
            }

            _wordLine = value;
            InvalidateVisual();
        }
    }

    /// <summary>
    /// Whether long lines wrap: each side to its column's width, a row as tall as its taller side, and no horizontal
    /// scrolling. A change keeps the top row on top.
    /// </summary>
    public bool Wrap
    {
        get => _wrap;
        set
        {
            if (value == _wrap)
            {
                return;
            }

            var top = VisibleRows.From;
            _wrap = value;
            ClearLayouts();
            EstimateHeights();
            UpdateExtent();
            SetOffset(new Vector(_offset.X, TopOf(top)));
        }
    }

    /// <summary>The selected text's place, or null for none. A new <see cref="Show"/> and a plain click clear it.</summary>
    public RowSelection? Selection => _selection;

    /// <summary>The selection's text, from the document's whole lines; empty for none.</summary>
    public string SelectedText => _selection?.TextIn(_document, Rows) ?? string.Empty;

    /// <summary>The text column the pointer was last in: the new one until it has been over the old.</summary>
    public RowColumn PointerSide => _pointerSide;

    /// <summary>The current row, or -1 for none.</summary>
    public int CurrentRow => _currentRow;

    /// <summary>
    /// The 0-based line to open the file at: the new text's at the current row (the first visible one when none is
    /// current), or nearest it where the row has none. Only a file with no new side gives the old text's line; a file
    /// with no lines gives 0.
    /// </summary>
    public int LineToOpen
    {
        get
        {
            var row = _currentRow >= 0 ? _currentRow : VisibleRows.From;
            return (_document.RightAbsent ? SideOf(row, DiffSide.Old)?.Line : Rows.NearestNewLine(row)) ?? 0;
        }
    }

    public Size Extent => _extent;

    public Vector Offset
    {
        get => _offset;
        set
        {
            var offset = Clamp(value);
            if (offset == _offset)
            {
                return;
            }

            _offset = offset;
            InvalidateVisual();
            PlaceHunkButtons();
            InvalidateHeights();
        }
    }

    public Size Viewport => _viewport;

    public bool CanHorizontallyScroll { get; set; } = true;

    public bool CanVerticallyScroll { get; set; } = true;

    public bool IsLogicalScrollEnabled => true;

    public Size ScrollSize => new(Math.Max(1, _charWidth) * SidewaysStep, RowHeight);

    public Size PageScrollSize => new(_viewport.Width, Math.Max(RowHeight, _viewport.Height - RowHeight));

    /// <summary>The rows touching the viewport, <c>To</c> exclusive.</summary>
    internal (int From, int To) VisibleRows
    {
        get
        {
            var count = Rows.Rows.Count;
            var bottom = _offset.Y + _viewport.Height;
            if (_heights is null)
            {
                var from = Math.Clamp((int)Math.Floor(_offset.Y / RowHeight), 0, count);
                var to = Math.Clamp((int)Math.Ceiling(bottom / RowHeight), from, count);
                return (from, to);
            }

            var first = Math.Min(_heights.RowAt(_offset.Y), count);
            var last = _heights.RowAt(bottom);
            if (last < count && _heights.TopOf(last) < bottom)
            {
                last++;
            }

            return (first, Math.Max(first, last));
        }
    }

    /// <summary>How many text layouts row text has needed: scrolling lays out only the rows it brings into view.</summary>
    internal int LayoutsCreated { get; private set; }

    /// <summary>One line's row height, every row's when not wrapping: a whole number of pixels, so row tops are exact.</summary>
    internal double RowHeight { get; private set; }

    /// <summary>Where the row starts below the first row's top; the row count gives the bottom of the last row.</summary>
    internal double TopOf(int row) => _heights?.TopOf(row) ?? row * RowHeight;

    /// <summary>The row's height: one line's, unless wrapped onto more.</summary>
    internal double HeightOf(int row) => _heights?.HeightOf(row) ?? RowHeight;

    /// <summary>The divider's centre across the view in <see cref="RowLayout.TwoColumns"/>; null in one column.</summary>
    internal double? DividerCentre => Geometry().DividerCentre;

    /// <param name="document">The texts the rows' sides index.</param>
    /// <param name="rows">The rows to draw.</param>
    /// <param name="colours">Syntax colours, or null for plain text.</param>
    /// <remarks>
    /// The first call starts at the top with no current row. A later one keeps the top visible line row and the current
    /// row by their lines (the new line, else the old) where the new rows still show them; otherwise the pixel offset
    /// stays, clamped, and the current row is dropped. The hunk buttons go: <see cref="SetHunkActions"/> brings them back.
    /// </remarks>
    public void Show(DiffDocument document, RowList rows, IRowColours? colours)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(rows);
        // The buttons name hunks of the old rows.
        _hunkActions = [];
        _mostActions = 0;
        ClearHunkButtons();
        var top = -1;
        var current = -1;
        if (_shown)
        {
            top = RowOfSameLine(TopLineRow(), rows);
            current = RowOfSameLine(_currentRow, rows);
        }
        else
        {
            _offset = default;
        }

        _shown = true;
        _selection = null;
        _press = null;
        // A rebuild of the same document's rows (a fold, a toggle, find opening a fold) keeps its longest line.
        if (!ReferenceEquals(document, _document))
        {
            _longestColumns = LongestColumns(document);
        }

        _document = document;
        _colours = colours;
        Rows = rows;
        ClearLayouts();
        UpdateMetrics();
        EstimateHeights();
        UpdateExtent();
        if (top >= 0)
        {
            SetOffset(new Vector(_offset.X, TopOf(top)));
        }

        SetCurrent(current);
    }

    /// <summary>Makes the row current and scrolls it a third of the way down, unless it is already well in view.</summary>
    public void GoToRow(int row)
    {
        if (Rows.Rows.Count == 0)
        {
            return;
        }

        row = Math.Clamp(row, 0, Rows.Rows.Count - 1);
        SetCurrent(row);
        MeasureUpTo(row);
        var top = TopOf(row);
        var wellInView = top >= _offset.Y + RowHeight && top + (2 * RowHeight) <= _offset.Y + _viewport.Height;
        if (!wellInView)
        {
            SetOffset(new Vector(_offset.X, top - (_viewport.Height / 3)));
        }
    }

    public bool BringIntoView(Control target, Rect targetRect) => false;

    public Control? GetControlInDirection(NavigationDirection direction, Control? from) => null;

    public void RaiseScrollInvalidated(EventArgs e) => ScrollInvalidated?.Invoke(this, e);

    protected override Size MeasureOverride(Size availableSize)
    {
        _strip.Measure(availableSize);
        return new Size(
            double.IsInfinity(availableSize.Width) ? 0 : availableSize.Width,
            double.IsInfinity(availableSize.Height) ? 0 : availableSize.Height);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        if (finalSize != _viewport)
        {
            var top = VisibleRows.From;
            var rewrap = _heights is not null && finalSize.Width != _viewport.Width;
            _viewport = finalSize;
            if (rewrap)
            {
                ResetHeights();
            }

            UpdateExtent();
            if (rewrap)
            {
                SetOffset(new Vector(_offset.X, TopOf(top)));
            }
        }

        // Before drawing, so a frame draws visible rows at their heights.
        MeasureVisibleRows();
        _strip.Arrange(new Rect(finalSize));
        return finalSize;
    }

    private void SetCurrent(int row)
    {
        if (row == _currentRow)
        {
            return;
        }

        _currentRow = row;
        InvalidateVisual();
        CurrentRowChanged?.Invoke(row);
    }

    /// <summary>Makes the row current, scrolling only as far as brings it whole into view (its top, if taller than the view).</summary>
    private void MoveCurrent(int row)
    {
        SetCurrent(row);
        MeasureUpTo(row);
        var top = TopOf(row);
        var height = _heights is null ? RowHeight : Math.Min(HeightOf(row), _viewport.Height);
        if (top < _offset.Y)
        {
            SetOffset(new Vector(_offset.X, top));
        }
        else if (top + height > _offset.Y + _viewport.Height)
        {
            SetOffset(new Vector(_offset.X, top + height - _viewport.Height));
        }
    }

    /// <summary>The first visible row that is a line row, or -1.</summary>
    private int TopLineRow()
    {
        var (from, to) = VisibleRows;
        for (var row = from; row < to; row++)
        {
            if (Rows.Rows[row] is DiffRow.Line)
            {
                return row;
            }
        }

        return -1;
    }

    /// <summary>The row of <paramref name="rows"/> showing the same new line (else old line) as this view's <paramref name="row"/>; -1 when gone or hidden.</summary>
    private int RowOfSameLine(int row, RowList rows)
    {
        if (row < 0 || row >= Rows.Rows.Count || Rows.Rows[row] is not DiffRow.Line line)
        {
            return -1;
        }

        var found = line.New is { } added ? rows.RowOfNewLine(added.Line) : -1;
        return found < 0 && line.Old is { } old ? rows.RowOfOldLine(old.Line) : found;
    }

    private void SetOffset(Vector offset)
    {
        _offset = Clamp(offset);
        InvalidateVisual();
        PlaceHunkButtons();
        InvalidateHeights();
        RaiseScrollInvalidated(EventArgs.Empty);
    }

    /// <summary>The row at <paramref name="y"/> below the first row's top; out of range above the first row or below the last.</summary>
    private int RowAt(double y) => _heights is null || y < 0 ? (int)Math.Floor(y / RowHeight) : _heights.RowAt(y);

    /// <summary>While wrapping, a new height index for the rows on show, every row one line's height until measured; none otherwise. O(rows).</summary>
    private void EstimateHeights()
    {
        _heights = _wrap ? new HeightIndex(Rows.Rows.Count, RowHeight) : null;
        _tallRows.Clear();
    }

    /// <summary>
    /// The column widths changed while wrapping: the layouts go and every row is one line's height again. Only the rows
    /// measured taller are touched, so a divider drag or a resize costs O(those · log n), not O(rows) per move.
    /// </summary>
    private void ResetHeights()
    {
        ClearLayouts();
        if (_heights is null)
        {
            return;
        }

        foreach (var row in _tallRows)
        {
            _heights.Set(row, RowHeight);
        }

        _tallRows.Clear();
    }

    /// <summary>While wrapping, the next layout pass measures the rows then in view.</summary>
    private void InvalidateHeights()
    {
        if (_heights is not null)
        {
            InvalidateArrange();
        }
    }

    /// <summary>Measures the visible rows until none changes: rows measured shorter can bring more into view.</summary>
    private void MeasureVisibleRows()
    {
        while (_heights is not null)
        {
            var (from, to) = VisibleRows;
            if (!MeasureRows(from, to))
            {
                return;
            }
        }
    }

    /// <summary>
    /// Measures <paramref name="row"/> and the rows a view's height above it, so a scroll to it lands on measured rows
    /// and the next layout pass does not push it away. O(visible).
    /// </summary>
    private void MeasureUpTo(int row)
    {
        if (_heights is not null)
        {
            MeasureRows(_heights.RowAt(Math.Max(0, _heights.TopOf(row) - _viewport.Height)), row + 1);
        }
    }

    /// <summary>
    /// While wrapping, gives rows <paramref name="from"/> to <paramref name="to"/> (exclusive) their laid-out heights. If any
    /// changed, the top visible row stays where it is on screen and the extent follows. Whether any changed.
    /// </summary>
    private bool MeasureRows(int from, int to)
    {
        if (_heights is null)
        {
            return false;
        }

        var top = VisibleRows.From;
        var within = _offset.Y - _heights.TopOf(top);
        var columns = Geometry();
        var changed = false;
        for (var row = Math.Max(0, from); row < Math.Min(to, Rows.Rows.Count); row++)
        {
            var height = MeasuredHeight(row, columns);
            if (height != _heights.HeightOf(row))
            {
                _heights.Set(row, height);
                if (height > RowHeight)
                {
                    _tallRows.Add(row);
                }
                else
                {
                    _tallRows.Remove(row);
                }

                changed = true;
            }
        }

        if (changed)
        {
            // The extent first, then the offset: the scroller clamps its own offset to a new extent and passes it on.
            UpdateExtent();
            SetOffset(new Vector(_offset.X, _heights.TopOf(top) + within));
        }

        return changed;
    }

    private Vector Clamp(Vector offset)
    {
        var maxX = CanHorizontallyScroll ? Math.Max(0, _extent.Width - _viewport.Width) : 0;
        var maxY = CanVerticallyScroll ? Math.Max(0, _extent.Height - _viewport.Height) : 0;
        return new Vector(Math.Clamp(offset.X, 0, maxX), Math.Clamp(offset.Y, 0, maxY));
    }

    /// <summary>
    /// The extent: every row's height, and wide enough that the longest drawn line can be scrolled whole into the
    /// narrowest text column (no wider than the view while wrapping). Called when the rows, the font, the split, the
    /// wrap, the viewport or a measured height change.
    /// </summary>
    private void UpdateExtent()
    {
        var geometry = Geometry();
        var narrowest = Rows.Layout == RowLayout.TwoColumns
            ? Math.Min(geometry.OldTextWidth, geometry.NewTextWidth)
            : geometry.NewTextWidth;
        var overflow = _wrap ? 0 : Math.Max(0, (_longestColumns * _charWidth) + (2 * TextPadding) - narrowest);
        _extent = new Size(_viewport.Width + overflow, _heights?.Total ?? Rows.Rows.Count * RowHeight);
        _offset = Clamp(_offset);
        InvalidateVisual();
        PlaceHunkButtons();
        InvalidateHeights();
        RaiseScrollInvalidated(EventArgs.Empty);
    }
}
