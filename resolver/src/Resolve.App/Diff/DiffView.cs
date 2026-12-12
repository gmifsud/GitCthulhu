using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Layout;
using Resolve.App.Shell;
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
/// Each visible hunk's actions are buttons at the right of its first row, in a canvas over the rows.
/// This file holds state, scrolling, input and the hunk buttons; <c>DiffView.Draw.cs</c> holds drawing.
/// </summary>
public sealed partial class DiffView : Control, ILogicalScrollable
{
    public const int DrawnLineLimit = 10_000;
    public const double MinSplit = 0.15, MaxSplit = 0.85;
    internal const string StageLabel = "Stage hunk";
    internal const string UnstageLabel = "Unstage hunk";
    internal const string DiscardLabel = "Discard hunk";
    public const double DefaultFontSize = 12, MinFontSize = 8, MaxFontSize = 24;
    private const double ButtonFontSize = 11;
    private const double StripRightMargin = 18;   // clear of the scroller's vertical scroll bar
    private const double DragThreshold = 4;       // how far a press moves before it selects rather than clicks
    private const double WheelSlack = 1e-9;       // ten deltas of 0.1 add up to a hair under 1

    private static readonly DiffDocument NoDocument = DiffDocument.Create(null, null, []);
    private static Cursor? _splitCursor;

    private DiffDocument _document = NoDocument;
    private IRowColours? _colours;
    private bool _shown;
    private double _fontSize = DefaultFontSize;
    private double _split = 0.5;
    private bool _wrap;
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

            var top = VisibleRows.From;
            _fontSize = size;
            ClearLayouts();
            UpdateMetrics();
            EstimateHeights();
            UpdateExtent();
            SetOffset(new Vector(_offset.X, TopOf(top)));
        }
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

    public Size ScrollSize => new(Math.Max(1, _charWidth) * 4, RowHeight);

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

    /// <summary>The hunk buttons that exist: those of the hunks whose first row is visible, in hunk order.</summary>
    internal IReadOnlyList<Control> VisibleHunkButtons =>
        [.. _hunkRows.OrderBy(pair => pair.Key).SelectMany(pair => ((Panel)pair.Value).Children)];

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

    /// <summary>Selects every line of <paramref name="side"/> (in one column, every row's shown side).</summary>
    public void SelectAll(RowColumn side)
    {
        var count = Rows.Rows.Count;
        if (count == 0)
        {
            return;
        }

        // A column past the end of the last row's line means its end, whatever that row shows.
        SetSelection(new RowSelection(SelectionSide(side), new RowPosition(0, 0), new RowPosition(count - 1, int.MaxValue)));
    }

    /// <summary>Puts <see cref="SelectedText"/> on the clipboard; with nothing selected, does nothing.</summary>
    public Task CopyAsync()
    {
        var text = SelectedText;
        return text.Length == 0 || TopLevel.GetTopLevel(this)?.Clipboard is not { } clipboard
            ? Task.CompletedTask
            : clipboard.SetTextAsync(text);
    }

    /// <summary>
    /// The actions each hunk of the rows on show offers, by hunk index: buttons at the right of the hunk's first row,
    /// for visible hunks only. Call after <see cref="Show"/>; under a note the rows have no hunks and nothing shows.
    /// </summary>
    public void SetHunkActions(IReadOnlyList<WindowHunk> hunks)
    {
        ArgumentNullException.ThrowIfNull(hunks);
        ClearHunkButtons();
        _hunkActions = hunks;
        PlaceHunkButtons();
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

    protected override void OnKeyDown(KeyEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnKeyDown(e);
        var count = Rows.Rows.Count;
        if (e.Handled || count == 0)
        {
            return;
        }

        if (e.Key == Key.Enter && e.KeyModifiers == KeyModifiers.None)
        {
            if (_currentRow >= 0 && Rows.Rows[_currentRow] is DiffRow.Fold fold)
            {
                FoldActivated?.Invoke(fold.Key);
                e.Handled = true;
            }

            return;
        }

        var command = Keymap.Current == KeyStyle.Mac ? KeyModifiers.Meta : KeyModifiers.Control;
        var from = _currentRow >= 0 ? _currentRow : VisibleRows.From;
        var step = _currentRow >= 0 ? 1 : 0;
        int? target = e.KeyModifiers switch
        {
            KeyModifiers.None => e.Key switch
            {
                Key.Up => from - step,
                Key.Down => from + step,
                Key.PageUp => PageFrom(from, forward: false),
                Key.PageDown => PageFrom(from, forward: true),
                _ => null,
            },
            _ when e.KeyModifiers == command => e.Key switch
            {
                Key.Home => 0,
                Key.End => count - 1,
                _ => null,
            },
            _ => null,
        };
        if (target is int row)
        {
            MoveCurrent(Math.Clamp(row, 0, count - 1));
            e.Handled = true;
        }
    }

    protected override void OnPointerWheelChanged(PointerWheelEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerWheelChanged(e);
        var command = Keymap.Current == KeyStyle.Mac ? KeyModifiers.Meta : KeyModifiers.Control;
        if (e.KeyModifiers != command)
        {
            _zoomWheel = 0;
            return;
        }

        if (e.Handled || e.Delta.Y == 0)
        {
            return;
        }

        // Handled, so the scroller does not scroll as well. A touchpad sends many small deltas for one gesture: they add
        // up, one step per whole notch, and a turn the other way drops what was left.
        e.Handled = true;
        if (Math.Sign(e.Delta.Y) != Math.Sign(_zoomWheel))
        {
            _zoomWheel = 0;
        }

        _zoomWheel += e.Delta.Y;
        while (Math.Abs(_zoomWheel) >= 1 - WheelSlack)
        {
            var step = Math.Sign(_zoomWheel);
            _zoomWheel -= step;
            FontSizeRequested?.Invoke(step);
        }
    }

    protected override void OnKeyUp(KeyEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnKeyUp(e);
        var command = Keymap.Current == KeyStyle.Mac ? KeyModifiers.Meta : KeyModifiers.Control;
        if (!e.KeyModifiers.HasFlag(command))
        {
            _zoomWheel = 0;
        }
    }

    protected override void OnPointerPressed(PointerPressedEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerPressed(e);
        if (!e.GetCurrentPoint(this).Properties.IsLeftButtonPressed)
        {
            return;
        }

        Focus();
        var point = e.GetPosition(this);
        if (IsOnDivider(point))
        {
            _drag = (point.X, _split);
            e.Pointer.Capture(this);
            e.Handled = true;
            return;
        }

        var row = RowAt(point.Y + _offset.Y);
        if (row < 0 || row >= Rows.Rows.Count)
        {
            return;
        }

        e.Handled = true;
        if (Rows.Rows[row] is DiffRow.Fold fold)
        {
            SetSelection(null);
            MoveCurrent(row);
            FoldActivated?.Invoke(fold.Key);
            return;
        }

        var side = NotePointerSide(point);
        if (e.ClickCount == 2)
        {
            SetSelection(WordAt(row, side, ColumnAt(point, row, side, under: true)));
            MoveCurrent(row);
            return;
        }

        // Shift extends the selection on its own side from its anchor; otherwise a press clears it and may start one.
        var extend = _selection is not null && e.KeyModifiers.HasFlag(KeyModifiers.Shift);
        var origin = extend
            ? _selection! with { Caret = _selection.Anchor }
            : new RowSelection(SelectionSide(side), PositionAt(point, side), PositionAt(point, side));
        SetSelection(extend ? origin with { Caret = PositionAt(point, origin.Side) } : null);
        _press = (point, origin, extend);
        e.Pointer.Capture(this);
        MoveCurrent(row);
    }

    protected override void OnPointerMoved(PointerEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerMoved(e);
        var point = e.GetPosition(this);
        var x = point.X;
        if (_drag is var (startX, startSplit))
        {
            var textWidth = Geometry().TextWidth;
            if (textWidth > 0)
            {
                Split = startSplit + ((x - startX) / textWidth);
            }

            return;
        }

        if (_press is var (start, origin, selecting))
        {
            if (!selecting && Math.Abs(point.X - start.X) < DragThreshold && Math.Abs(point.Y - start.Y) < DragThreshold)
            {
                return;
            }

            // In two columns the caret stays in the column the drag started in, wherever the pointer goes.
            _press = (start, origin, true);
            SetSelection(origin with { Caret = PositionAt(point, origin.Side) });
            return;
        }

        NotePointerSide(point);
        Cursor = IsOnDivider(point) ? _splitCursor ??= new Cursor(StandardCursorType.SizeWestEast) : null;
    }

    protected override void OnPointerReleased(PointerReleasedEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerReleased(e);
        if (_drag is not null || _press is not null)
        {
            e.Pointer.Capture(null);
            EndDrag();
            _press = null;
        }
    }

    protected override void OnPointerCaptureLost(PointerCaptureLostEventArgs e)
    {
        base.OnPointerCaptureLost(e);
        EndDrag();
        _press = null;
    }

    /// <summary>The side a selection of <paramref name="side"/> names: in one column, nominally the new side.</summary>
    private RowColumn SelectionSide(RowColumn side) => Rows.Layout == RowLayout.OneColumn ? RowColumn.New : side;

    /// <summary>Notes the text column under the point (the divider's left is the old one) and returns it; in one column, the new one.</summary>
    private RowColumn NotePointerSide(Point point)
    {
        if (Geometry().DividerCentre is double centre)
        {
            _pointerSide = point.X < centre ? RowColumn.Old : RowColumn.New;
            return _pointerSide;
        }

        return RowColumn.New;
    }

    private void SetSelection(RowSelection? selection)
    {
        if (selection == _selection)
        {
            return;
        }

        _selection = selection;
        InvalidateVisual();
    }

    /// <summary>
    /// The place under the point in <paramref name="side"/>'s column: above the first row, the start; below the last,
    /// the end of the last row; across a row, the column its layout hits (the column's edge when the point is beyond it).
    /// </summary>
    private RowPosition PositionAt(Point point, RowColumn side)
    {
        var count = Rows.Rows.Count;
        var y = point.Y + _offset.Y;
        if (count == 0 || y < 0)
        {
            return new RowPosition(0, 0);
        }

        if (y >= TopOf(count))
        {
            return new RowPosition(count - 1, int.MaxValue);
        }

        var row = Math.Clamp(RowAt(y), 0, count - 1);
        return new RowPosition(row, ColumnAt(point, row, side, under: false));
    }

    /// <summary>The word, run of spaces or run of other characters at the column of the row's line in that column; null on an empty line, a filler or a fold.</summary>
    private RowSelection? WordAt(int row, RowColumn side, int column)
    {
        if (Shown(row, side) is not { } shown || SourceLine(shown.Side, shown.Row.Line) is not { Length: > 0 } line)
        {
            return null;
        }

        static int KindOf(char c) => char.IsLetterOrDigit(c) || c == '_' ? 0 : char.IsWhiteSpace(c) ? 1 : 2;
        var at = Math.Clamp(column, 0, line.Length - 1);
        var kind = KindOf(line[at]);
        var start = at;
        while (start > 0 && KindOf(line[start - 1]) == kind)
        {
            start--;
        }

        var end = at + 1;
        while (end < line.Length && KindOf(line[end]) == kind)
        {
            end++;
        }

        return new RowSelection(SelectionSide(side), new RowPosition(row, start), new RowPosition(row, end));
    }

    /// <summary>
    /// The text side a row shows in <paramref name="side"/>'s column, and its line: in one column, the side the row
    /// shows; null for a fold row or a filler.
    /// </summary>
    private (DiffSide Side, RowSide Row)? Shown(int row, RowColumn side)
    {
        if (row < 0 || row >= Rows.Rows.Count || Rows.Rows[row] is not DiffRow.Line line)
        {
            return null;
        }

        if (Rows.Layout == RowLayout.OneColumn)
        {
            return line.New is { } shown ? (DiffSide.New, shown) : line.Old is { } old ? (DiffSide.Old, old) : null;
        }

        var present = side == RowColumn.Old ? line.Old : line.New;
        return present is { } rowSide ? (side == RowColumn.Old ? DiffSide.Old : DiffSide.New, rowSide) : null;
    }

    /// <summary>The 0-based line of that side's text; null when it has no such line.</summary>
    private string? SourceLine(DiffSide side, int line)
    {
        var lines = side == DiffSide.Old ? _document.OldLines : _document.NewLines;
        return line >= 0 && line < lines.Count ? lines[line] : null;
    }

    /// <summary>
    /// The row a page away from <paramref name="from"/>. Unwrapped, a view's height of rows less one. Wrapped, the row at
    /// a view's height below (above) the row's top, found in the height index after measuring the rows on the way:
    /// at most a view's height of rows, as no row is shorter than one line. At least one row either way.
    /// </summary>
    private int PageFrom(int from, bool forward)
    {
        if (_heights is null)
        {
            var page = Math.Max(1, (int)(_viewport.Height / RowHeight) - 1);
            return forward ? from + page : from - page;
        }

        var rows = (int)Math.Ceiling(_viewport.Height / RowHeight) + 1;
        if (forward)
        {
            MeasureRows(from, from + rows);
            return Math.Max(_heights.RowAt(_heights.TopOf(from) + _viewport.Height), from + 1);
        }

        MeasureRows(from - rows, from + 1);
        var y = _heights.TopOf(from) - _viewport.Height;
        if (y <= 0)
        {
            return 0;
        }

        // The first row starting within a view's height above.
        var up = _heights.RowAt(y);
        if (_heights.TopOf(up) < y)
        {
            up++;
        }

        return Math.Max(0, Math.Min(up, from - 1));
    }

    private void EndDrag()
    {
        if (_drag is not var (_, startSplit))
        {
            return;
        }

        _drag = null;
        if (_split != startSplit)
        {
            SplitChanged?.Invoke(_split);
        }
    }

    /// <summary>Whether the point is on the divider: fold rows span both columns and have none.</summary>
    private bool IsOnDivider(Point point)
    {
        if (Geometry().DividerCentre is not double centre || Math.Abs(point.X - centre) > DividerWidth / 2)
        {
            return false;
        }

        var row = RowAt(point.Y + _offset.Y);
        return row < 0 || row >= Rows.Rows.Count || Rows.Rows[row] is not DiffRow.Fold;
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

    private void ClearHunkButtons()
    {
        _strip.Children.Clear();
        _hunkRows.Clear();
    }

    /// <summary>
    /// Gives each hunk whose first row is visible its row of buttons, at that row, and drops the rows of hunks that
    /// left the view: O(log n + visible), never O(hunks) (ADR 0007). Hunks are ordered by their first rows.
    /// </summary>
    private void PlaceHunkButtons()
    {
        var count = Math.Min(Rows.HunkCount, _hunkActions.Count);
        var (from, to) = VisibleRows;
        int first = 0, high = count;
        while (first < high)
        {
            var middle = (first + high) / 2;
            if (Rows.FirstRowOfHunk(middle) >= from)
            {
                high = middle;
            }
            else
            {
                first = middle + 1;
            }
        }

        var end = first;
        while (end < count && Rows.FirstRowOfHunk(end) < to)
        {
            end++;
        }

        List<int>? gone = null;
        foreach (var hunk in _hunkRows.Keys)
        {
            if (hunk < first || hunk >= end)
            {
                (gone ??= []).Add(hunk);
            }
        }

        foreach (var hunk in gone ?? [])
        {
            _strip.Children.Remove(_hunkRows[hunk]);
            _hunkRows.Remove(hunk);
        }

        for (var hunk = first; hunk < end; hunk++)
        {
            if (!_hunkRows.TryGetValue(hunk, out var row))
            {
                if (_hunkActions[hunk].Actions.Count == 0)
                {
                    continue;
                }

                row = HunkRow(hunk);
                _hunkRows[hunk] = row;
                _strip.Children.Add(row);
            }

            Canvas.SetTop(row, TopOf(Rows.FirstRowOfHunk(hunk)) - _offset.Y);
        }
    }

    private StackPanel HunkRow(int hunk)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2 };
        foreach (var action in _hunkActions[hunk].Actions)
        {
            var button = new Button
            {
                Content = LabelOf(action),
                FontSize = ButtonFontSize,
                Padding = new Thickness(6, 0),
                MinHeight = 0,
            };
            button.Click += (_, _) => HunkRequested?.Invoke(hunk, action);
            row.Children.Add(button);
        }

        Canvas.SetRight(row, StripRightMargin);
        return row;
    }

    private static string LabelOf(HunkAction action) => action switch
    {
        HunkAction.Stage => StageLabel,
        HunkAction.Unstage => UnstageLabel,
        HunkAction.Discard => DiscardLabel,
        _ => throw new ArgumentOutOfRangeException(nameof(action), action, "Not a hunk action."),
    };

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
