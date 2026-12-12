using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Resolve.App.Shell;
using Resolve.Core.Diff;

namespace Resolve.App.Diff;

/// <summary>
/// Draws any <see cref="RowList"/>: line rows with one or two sides, fold rows, in two columns (old number | old text |
/// divider | new number | new text) or one (old number | new number | text). One control, hosted in a
/// <see cref="ScrollViewer"/> as a logical scrollable: every row has one height, so the visible rows are found by
/// division and only they are laid out (ADR 0007). There is no text caret: a current row moves with the keys.
/// This file holds state, scrolling and input; <c>DiffView.Draw.cs</c> holds drawing.
/// </summary>
public sealed partial class DiffView : Control, ILogicalScrollable
{
    public const int DrawnLineLimit = 10_000;
    public const double MinSplit = 0.15, MaxSplit = 0.85;
    private const double DefaultFontSize = 12, MinFontSize = 8, MaxFontSize = 24;

    private static readonly DiffDocument NoDocument = DiffDocument.Create(null, null, []);
    private static Cursor? _splitCursor;

    private DiffDocument _document = NoDocument;
    private IRowColours? _colours;
    private bool _shown;
    private double _fontSize = DefaultFontSize;
    private double _split = 0.5;
    private int _currentRow = -1;
    private Vector _offset;
    private Size _viewport;
    private Size _extent;
    private (double StartX, double StartSplit)? _drag;

    public DiffView()
    {
        Focusable = true;
        ClipToBounds = true;
        UpdateMetrics();
    }

    public event Action<int>? CurrentRowChanged;

    /// <summary>A fold row was clicked, or Enter pressed on it while current: its <see cref="DiffRow.Fold.Key"/>.</summary>
    public event Action<int>? FoldActivated;

    /// <summary>The split a divider drag ended on.</summary>
    public event Action<double>? SplitChanged;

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
            UpdateExtent();
            SetOffset(new Vector(_offset.X, top * RowHeight));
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

            _split = split;
            UpdateExtent();
        }
    }

    /// <summary>Wrapping long lines comes with Task 10; until then rows never wrap.</summary>
    public bool Wrap { get; set; }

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
            var from = Math.Clamp((int)Math.Floor(_offset.Y / RowHeight), 0, count);
            var to = Math.Clamp((int)Math.Ceiling((_offset.Y + _viewport.Height) / RowHeight), from, count);
            return (from, to);
        }
    }

    /// <summary>How many text layouts row text has needed: scrolling lays out only the rows it brings into view.</summary>
    internal int LayoutsCreated { get; private set; }

    /// <summary>Every row's height: a whole number of pixels, so row tops are exact.</summary>
    internal double RowHeight { get; private set; }

    /// <summary>The divider's centre across the view in <see cref="RowLayout.TwoColumns"/>; null in one column.</summary>
    internal double? DividerCentre => Geometry().DividerCentre;

    /// <param name="document">The texts the rows' sides index.</param>
    /// <param name="rows">The rows to draw.</param>
    /// <param name="colours">Syntax colours, or null for plain text.</param>
    /// <remarks>
    /// The first call starts at the top with no current row. A later one keeps the top visible line row and the current
    /// row by their lines (the new line, else the old) where the new rows still show them; otherwise the pixel offset
    /// stays, clamped, and the current row is dropped.
    /// </remarks>
    public void Show(DiffDocument document, RowList rows, IRowColours? colours)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(rows);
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
        _document = document;
        _colours = colours;
        Rows = rows;
        ClearLayouts();
        UpdateMetrics();
        UpdateExtent();
        if (top >= 0)
        {
            SetOffset(new Vector(_offset.X, top * RowHeight));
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
        var top = row * RowHeight;
        var wellInView = top >= _offset.Y + RowHeight && top + (2 * RowHeight) <= _offset.Y + _viewport.Height;
        if (!wellInView)
        {
            SetOffset(new Vector(_offset.X, top - (_viewport.Height / 3)));
        }
    }

    public bool BringIntoView(Control target, Rect targetRect) => false;

    public Control? GetControlInDirection(NavigationDirection direction, Control? from) => null;

    public void RaiseScrollInvalidated(EventArgs e) => ScrollInvalidated?.Invoke(this, e);

    protected override Size MeasureOverride(Size availableSize) => new(
        double.IsInfinity(availableSize.Width) ? 0 : availableSize.Width,
        double.IsInfinity(availableSize.Height) ? 0 : availableSize.Height);

    protected override Size ArrangeOverride(Size finalSize)
    {
        if (finalSize != _viewport)
        {
            _viewport = finalSize;
            UpdateExtent();
        }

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
        var page = Math.Max(1, (int)(_viewport.Height / RowHeight) - 1);
        int? target = e.KeyModifiers switch
        {
            KeyModifiers.None => e.Key switch
            {
                Key.Up => from - step,
                Key.Down => from + step,
                Key.PageUp => from - page,
                Key.PageDown => from + page,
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

        var row = (int)Math.Floor((point.Y + _offset.Y) / RowHeight);
        if (row < 0 || row >= Rows.Rows.Count)
        {
            return;
        }

        MoveCurrent(row);
        if (Rows.Rows[row] is DiffRow.Fold fold)
        {
            FoldActivated?.Invoke(fold.Key);
        }

        e.Handled = true;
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

        Cursor = IsOnDivider(point) ? _splitCursor ??= new Cursor(StandardCursorType.SizeWestEast) : null;
    }

    protected override void OnPointerReleased(PointerReleasedEventArgs e)
    {
        ArgumentNullException.ThrowIfNull(e);
        base.OnPointerReleased(e);
        if (_drag is not null)
        {
            e.Pointer.Capture(null);
            EndDrag();
        }
    }

    protected override void OnPointerCaptureLost(PointerCaptureLostEventArgs e)
    {
        base.OnPointerCaptureLost(e);
        EndDrag();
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

        var row = (int)Math.Floor((point.Y + _offset.Y) / RowHeight);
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

    /// <summary>Makes the row current, scrolling only as far as brings it whole into view.</summary>
    private void MoveCurrent(int row)
    {
        SetCurrent(row);
        var top = row * RowHeight;
        if (top < _offset.Y)
        {
            SetOffset(new Vector(_offset.X, top));
        }
        else if (top + RowHeight > _offset.Y + _viewport.Height)
        {
            SetOffset(new Vector(_offset.X, top + RowHeight - _viewport.Height));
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
        RaiseScrollInvalidated(EventArgs.Empty);
    }

    private Vector Clamp(Vector offset)
    {
        var maxX = CanHorizontallyScroll ? Math.Max(0, _extent.Width - _viewport.Width) : 0;
        var maxY = CanVerticallyScroll ? Math.Max(0, _extent.Height - _viewport.Height) : 0;
        return new Vector(Math.Clamp(offset.X, 0, maxX), Math.Clamp(offset.Y, 0, maxY));
    }

    /// <summary>
    /// The extent: every row's height, and wide enough that the longest drawn line can be scrolled whole into the
    /// narrowest text column. Called when the rows, the font, the split or the viewport change.
    /// </summary>
    private void UpdateExtent()
    {
        var geometry = Geometry();
        var narrowest = Rows.Layout == RowLayout.TwoColumns
            ? Math.Min(geometry.OldTextWidth, geometry.NewTextWidth)
            : geometry.NewTextWidth;
        var overflow = Math.Max(0, (_longestColumns * _charWidth) + (2 * TextPadding) - narrowest);
        _extent = new Size(_viewport.Width + overflow, Rows.Rows.Count * RowHeight);
        _offset = Clamp(_offset);
        InvalidateVisual();
        RaiseScrollInvalidated(EventArgs.Empty);
    }
}
