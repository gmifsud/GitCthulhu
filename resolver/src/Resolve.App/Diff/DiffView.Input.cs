using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Resolve.App.Shell;
using Resolve.Core.Diff;

namespace Resolve.App.Diff;

/// <summary>
/// Input: the keys that move the current row, the Ctrl+wheel text size, the pointer's presses, drags and the divider,
/// and the selection they make, with the text it covers.
/// </summary>
public sealed partial class DiffView
{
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
        NameHunkButtons();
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
}
