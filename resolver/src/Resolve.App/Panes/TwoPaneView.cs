using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.Immutable;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;
using Resolve.Core.Resolution;

namespace Resolve.App.Panes;

/// <summary>
/// LEFT | band | RIGHT, both read-only: one file's diff as GitCthulhu sent it, aligned by its hunks. Each hunk is tinted
/// in both panes and joined by a band, the panes scroll together through a <see cref="LineMap"/>, and a thin strip of
/// buttons sits at each hunk's first line on the right. When the texts and the hunks disagree the texts are shown
/// plain, unaligned and without actions, and <see cref="Note"/> says why.
/// </summary>
public sealed class TwoPaneView : Grid
{
    internal const string MismatchNote = "The file changed while it was read: refresh to align it.";
    internal const string LoneCarriageReturnNote = "Lone carriage returns in this file stop the panes aligning: hunk actions are off.";
    internal const string StageLabel = "Stage hunk";
    internal const string UnstageLabel = "Unstage hunk";
    internal const string DiscardLabel = "Discard hunk";

    private const double SplitterWidth = 3;
    private const double StripRightMargin = 18;   // clear of the right pane's vertical scroll bar
    private const double ButtonFontSize = 11;

    private static readonly IBrush SplitterBrush = new ImmutableSolidColorBrush(Color.FromArgb(70, 148, 163, 184));

    private readonly AvaloniaEditSurface _left;
    private readonly AvaloniaEditSurface _right;
    private readonly Canvas _strip = new() { ClipToBounds = true };
    private (LineRange Side, LineRange Result)[] _blocks = [];
    private Control[] _rows = [];
    private (int From, int To) _shown;
    private int _rightLastLine;
    private LineMap? _map;
    private bool _syncing;

    public TwoPaneView(ToWindow.Show show)
    {
        ArgumentNullException.ThrowIfNull(show);
        _left = new AvaloniaEditSurface(show.LeftText, readOnly: true, NewLineOf(show.LeftText));
        _right = new AvaloniaEditSurface(show.RightText, readOnly: true, NewLineOf(show.RightText));
        Band = new BandCanvas(_left, _right, sideIsLeft: true) { MinWidth = 12 };

        ColumnDefinitions = new ColumnDefinitions("*,Auto,0.08*,Auto,*");
        Place(_left.View, 0);
        Place(Splitter(), 1);
        Place(Band, 2);
        Place(Splitter(), 3);
        Place(_right.View, 4);
        // Over the right pane; with no background only its buttons take the pointer.
        Place(_strip, 4);

        _left.Scrolled += _ => OnScrolled(_left);
        _right.Scrolled += _ => OnScrolled(_right);
        _right.View.SizeChanged += (_, _) => PlaceStrip();
        Align(show);
    }

    public IEditorSurface Left => _left;

    public IEditorSurface Right => _right;

    /// <summary>Why the panes are not aligned, or null when they are.</summary>
    public string? Note { get; private set; }

    internal BandCanvas Band { get; }

    /// <summary>Raised with the hunk's index and the action when one of a hunk's buttons is pressed.</summary>
    public event Action<int, HunkAction>? HunkRequested;

    /// <summary>Shows another diff (or the same file again) in both panes, keeping the scroll position where it can.</summary>
    public void Load(ToWindow.Show show)
    {
        ArgumentNullException.ThrowIfNull(show);
        _left.Resync(show.LeftText);
        _right.Resync(show.RightText);
        Align(show);
    }

    /// <summary>
    /// The hunk holding <paramref name="line"/> of the right pane (the caret's line), or -1 outside every hunk and
    /// whenever <see cref="Note"/> is set. A hunk with no lines on the right holds the line it sits before.
    /// </summary>
    public int HunkAt(int line)
    {
        // The last hunk anchored at or before the line; anchors are ordered because the map accepted the blocks.
        int low = 0, high = _blocks.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (Anchor(middle) <= line)
            {
                low = middle + 1;
            }
            else
            {
                high = middle;
            }
        }
        var index = low - 1;
        if (index < 0)
        {
            return -1;
        }
        var range = _blocks[index].Result;
        return line < range.End || (range.IsEmpty && line == Anchor(index)) ? index : -1;
    }

    /// <summary>The hunks on show: none while <see cref="Note"/> is set.</summary>
    internal int HunkCount => _blocks.Length;

    /// <summary>The right pane's line where hunk <paramref name="index"/> sits (where <see cref="GoToHunk"/> puts the caret).</summary>
    internal int HunkLine(int index) => Anchor(index);

    /// <summary>Puts the right pane's caret on the hunk's first line and scrolls it into view; does nothing for an index that is not a hunk on show.</summary>
    public void GoToHunk(int index)
    {
        if (index < 0 || index >= _blocks.Length)
        {
            return;
        }
        var line = Anchor(index);
        _right.MoveCaretToLine(line);
        var first = _right.YToLine(_right.VerticalOffset);
        var last = _right.YToLine(_right.VerticalOffset + _right.ViewportHeight);
        if (line > first && line < last - 1)
        {
            return;
        }
        var visible = Math.Max(1, last - first);
        _right.ScrollTo(_right.LineToY(Math.Max(0, line - (visible / 3))));
    }

    private void Place(Control control, int column)
    {
        SetColumn(control, column);
        Children.Add(control);
    }

    private static GridSplitter Splitter() => new()
    {
        Width = SplitterWidth,
        Background = SplitterBrush,
        ResizeDirection = GridResizeDirection.Columns,
        ResizeBehavior = GridResizeBehavior.PreviousAndNext,
    };

    private static string NewLineOf(string text) => text.Contains("\r\n", StringComparison.Ordinal) ? "\r\n" : "\n";

    /// <summary>
    /// Builds the map, tints, bands and action strip for <paramref name="show"/>, whose texts the surfaces already hold.
    /// Never throws for texts and hunks that disagree: they are shown without alignment or actions and <see cref="Note"/>
    /// is set. A lone CR is checked first: git does not break a line there but the editor does, so every line after it
    /// would sit below the hunk ranges, and refreshing would not help.
    /// </summary>
    private void Align(ToWindow.Show show)
    {
        // The old rows index the old blocks: drop them before the blocks change.
        _strip.Children.Clear();
        _rows = [];
        _shown = (0, 0);
        var blocks = Protocol.Blocks(show.Hunks);
        if (!BreaksAgree(_left, show.LeftText) || !BreaksAgree(_right, show.RightText))
        {
            Unalign(LoneCarriageReturnNote);
        }
        else
        {
            try
            {
                _map = LineMap.Build(blocks, LineMap.LineCount(show.LeftText), LineMap.LineCount(show.RightText));
                _blocks = [.. blocks];
                Note = null;
            }
            catch (ArgumentException)
            {
                Unalign(MismatchNote);
            }
        }
        _rightLastLine = show.RightText.AsSpan().Count('\n');

        List<Decoration> left = [], right = [];
        List<BandBlock> bands = [];
        for (var index = 0; index < _blocks.Length; index++)
        {
            var (side, result) = _blocks[index];
            var tint = TintOf(show.Hunks[index]);
            left.Add(new Decoration(side.Start, side.End, tint));
            right.Add(new Decoration(result.Start, result.End, tint));
            bands.Add(new BandBlock(side, result, tint));
        }
        _left.SetDecorations(left);
        _right.SetDecorations(right);
        Band.SetBlocks(bands);
        BuildStrip(_map is null ? [] : show.Hunks);
        OnScrolled(_left);
    }

    private void Unalign(string note)
    {
        _map = null;
        _blocks = [];
        Note = note;
    }

    /// <summary>True when the editor broke the text exactly where git does: once per <c>'\n'</c> and nowhere else.</summary>
    private static bool BreaksAgree(AvaloniaEditSurface surface, string text) =>
        surface.LineCount - 1 == text.AsSpan().Count('\n');

    private static RegionTint TintOf(WindowHunk hunk) => (hunk.OldLines > 0, hunk.NewLines > 0) switch
    {
        (true, false) => RegionTint.FromLeft,
        (false, true) => RegionTint.FromRight,
        _ => RegionTint.Both,
    };

    /// <summary>Where a hunk sits in the right pane: its first line, kept on the pane's last line for a deletion at the end.</summary>
    private int Anchor(int index) => Math.Min(_blocks[index].Result.Start, _rightLastLine);

    private void BuildStrip(IReadOnlyList<WindowHunk> hunks)
    {
        _rows = new Control[hunks.Count];
        for (var index = 0; index < hunks.Count; index++)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, IsVisible = false };
            var hunk = index;
            foreach (var action in hunks[index].Actions)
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
            _rows[index] = row;
            _strip.Children.Add(row);
        }
        PlaceStrip();
    }

    private static string LabelOf(HunkAction action) => action switch
    {
        HunkAction.Stage => StageLabel,
        HunkAction.Unstage => UnstageLabel,
        HunkAction.Discard => DiscardLabel,
        _ => throw new ArgumentOutOfRangeException(nameof(action), action, "Not a hunk action."),
    };

    /// <summary>
    /// Shows the rows of the hunks whose first line is on screen, at that line, and hides the rows that were shown
    /// before: O(log n + visible), never O(hunks) (ADR 0007).
    /// </summary>
    private void PlaceStrip()
    {
        var first = _right.YToLine(_right.VerticalOffset);
        var last = _right.YToLine(_right.VerticalOffset + _right.ViewportHeight);
        int from = 0, high = _rows.Length;
        while (from < high)
        {
            var middle = (from + high) / 2;
            if (Anchor(middle) >= first)
            {
                high = middle;
            }
            else
            {
                from = middle + 1;
            }
        }
        var to = from;
        while (to < _rows.Length && Anchor(to) <= last)
        {
            to++;
        }
        for (var index = _shown.From; index < _shown.To; index++)
        {
            if (index < from || index >= to)
            {
                _rows[index].IsVisible = false;
            }
        }
        for (var index = from; index < to; index++)
        {
            Canvas.SetTop(_rows[index], _right.LineToY(Anchor(index)) - _right.VerticalOffset);
            _rows[index].IsVisible = true;
        }
        _shown = (from, to);
    }

    /// <summary>The pane that raised the event leads and the other follows through the map; the guard stops the follower's own event from feeding back.</summary>
    private void OnScrolled(AvaloniaEditSurface master)
    {
        Band.InvalidateVisual();
        if (master == _right)
        {
            PlaceStrip();
        }
        if (_map is null || _syncing)
        {
            return;
        }
        _syncing = true;
        try
        {
            var line = ScrollSync.FractionalLine(master);
            if (master == _left)
            {
                ScrollSync.Follow(_right, _map.ToResult(line));
            }
            else
            {
                ScrollSync.Follow(_left, _map.ToSide(line));
            }
        }
        finally
        {
            _syncing = false;
        }
    }
}
