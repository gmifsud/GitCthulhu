using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;
using Resolve.Core.Resolution;

namespace Resolve.App.Panes;

/// <summary>
/// LEFT | band | RIGHT, both read-only: one file's diff as GitCthulhu sent it, aligned by its hunks. Within each hunk the
/// display diff tints only the lines that differ (added, changed, removed) and their changed words, and joins each
/// such run by a band; the panes scroll together through a <see cref="LineMap"/> of the hunks, and a thin strip of
/// buttons sits at each hunk's first line on the right. A header over each pane names its side and the file, and a bar
/// of marks right of the right pane shows where the differences are. When the texts and the hunks disagree the texts
/// are shown plain, unaligned, without marks or actions, and <see cref="Note"/> says why.
/// </summary>
public sealed class TwoPaneView : Grid
{
    internal const string MismatchNote = "The file changed while it was read: refresh to align it.";
    internal const string LoneCarriageReturnNote = "Lone carriage returns in this file stop the panes aligning: hunk actions are off.";
    internal const string StageLabel = "Stage hunk";
    internal const string UnstageLabel = "Unstage hunk";
    internal const string DiscardLabel = "Discard hunk";

    private const double StripRightMargin = 18;   // clear of the right pane's vertical scroll bar
    private const double ButtonFontSize = 11;
    private const double HeaderFontSize = 12;

    private readonly AvaloniaEditSurface _left;
    private readonly AvaloniaEditSurface _right;
    private readonly Canvas _strip = new() { ClipToBounds = true };
    private (LineRange Side, LineRange Result)[] _blocks = [];
    private Run[] _differences = [];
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
        _left.UseDiffLook(show.Path);
        _right.UseDiffLook(show.Path);
        Band = new BandCanvas(_left, _right, sideIsLeft: true) { ShowNumbers = true };
        ChangeMarks = new ChangeMarks(_right);
        LeftHeader = Header();
        RightHeader = Header();

        // No splitters: the panes share the width equally, and the gutter is always as wide as its numbers need.
        ColumnDefinitions = new ColumnDefinitions("*,Auto,*,Auto");
        RowDefinitions = new RowDefinitions("Auto,*");
        var headerBar = new Border { Background = DiffPalette.Gutter };
        SetColumnSpan(headerBar, ColumnDefinitions.Count);
        Place(headerBar, 0, row: 0);
        Place(LeftHeader, 0, row: 0);
        Place(RightHeader, 2, row: 0);
        SetColumnSpan(RightHeader, 2);
        Place(_left.View, 0);
        Place(Band, 1);
        Place(_right.View, 2);
        // Over the right pane; with no background only its buttons take the pointer.
        Place(_strip, 2);
        Place(ChangeMarks, 3);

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

    /// <summary>The bar of difference marks right of the right pane.</summary>
    internal ChangeMarks ChangeMarks { get; }

    /// <summary>The left pane's label and the file's path, over the left pane.</summary>
    internal TextBlock LeftHeader { get; }

    /// <summary>The right pane's label and the file's path, over the right pane.</summary>
    internal TextBlock RightHeader { get; }

    /// <summary>The display diff's line runs on show, hunk by hunk, Equal runs included: none while <see cref="Note"/> is set.</summary>
    internal IReadOnlyList<Run> Runs { get; private set; } = [];

    /// <summary>The differences on show: the non-Equal runs. None while <see cref="Note"/> is set.</summary>
    internal int DifferenceCount => _differences.Length;

    /// <summary>Raised with the hunk's index and the action when one of a hunk's buttons is pressed.</summary>
    public event Action<int, HunkAction>? HunkRequested;

    /// <summary>Shows another diff (or the same file again) in both panes, keeping the scroll position where it can.</summary>
    public void Load(ToWindow.Show show)
    {
        ArgumentNullException.ThrowIfNull(show);
        _left.Resync(show.LeftText);
        _right.Resync(show.RightText);
        _left.UseDiffLook(show.Path);
        _right.UseDiffLook(show.Path);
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

    /// <summary>The right pane's line where difference <paramref name="index"/> sits (where <see cref="GoToDifference"/> puts the caret): its first line, kept on the pane's last line for a removal at the end.</summary>
    internal int DifferenceLine(int index) => Math.Min(_differences[index].New.Start, _rightLastLine);

    /// <summary>
    /// The difference holding <paramref name="line"/> of the right pane (the caret's line), or -1 outside every
    /// difference and whenever <see cref="Note"/> is set. A difference with no lines on the right (a removal) holds the
    /// line it sits before. Differences are ordered by their right lines, so a binary search finds it.
    /// </summary>
    internal int DifferenceAt(int line)
    {
        int low = 0, high = _differences.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (DifferenceLine(middle) <= line)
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
        var range = _differences[index].New;
        return line < range.End || (range.IsEmpty && line == DifferenceLine(index)) ? index : -1;
    }

    /// <summary>Puts the right pane's caret on the difference's first line and scrolls it into view; does nothing for an index that is not a difference on show.</summary>
    internal void GoToDifference(int index)
    {
        if (index >= 0 && index < _differences.Length)
        {
            GoToLine(DifferenceLine(index));
        }
    }

    /// <summary>The hunks on show: none while <see cref="Note"/> is set.</summary>
    internal int HunkCount => _blocks.Length;

    /// <summary>Puts the right pane's caret on the hunk's first line and scrolls it into view; does nothing for an index that is not a hunk on show.</summary>
    public void GoToHunk(int index)
    {
        if (index >= 0 && index < _blocks.Length)
        {
            GoToLine(Anchor(index));
        }
    }

    /// <summary>Puts the right pane's caret on <paramref name="line"/>; scrolls it a third of the way down unless it is already well in view.</summary>
    private void GoToLine(int line)
    {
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

    private void Place(Control control, int column, int row = 1)
    {
        SetColumn(control, column);
        SetRow(control, row);
        Children.Add(control);
    }

    private static TextBlock Header() => new()
    {
        Foreground = DiffPalette.Text,
        FontSize = HeaderFontSize,
        Margin = new Thickness(8, 4),
        TextTrimming = TextTrimming.CharacterEllipsis,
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
        LeftHeader.Text = $"{show.LeftLabel}  {show.Path}";
        RightHeader.Text = $"{show.RightLabel}  {show.Path}";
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

        List<Run> runs = [];
        List<WordSpan> oldWords = [], newWords = [];
        foreach (var (side, result) in _blocks)
        {
            var view = DisplayDiff.Of(LinesOf(_left, side), side.Start, LinesOf(_right, result), result.Start);
            if (view.Runs.All(run => run.Kind == RunKind.Equal))
            {
                // Git saw a difference the display diff cannot: only a line ending, or the final newline. Tint it whole.
                runs.Add(new Run(side, result, RunKind.Changed));
            }
            else
            {
                runs.AddRange(view.Runs);
                oldWords.AddRange(view.OldWords);
                newWords.AddRange(view.NewWords);
            }
        }
        Runs = runs;
        _differences = [.. runs.Where(run => run.Kind != RunKind.Equal)];
        // Git's count, as the map's: the editor also counts the empty line after a final newline.
        ChangeMarks.Set(runs, LineMap.LineCount(show.RightText));

        List<Decoration> left = [], right = [];
        List<BandBlock> bands = [];
        foreach (var run in runs)
        {
            if (TintOf(run.Kind) is not { } tint)
            {
                continue;
            }
            // An empty side (an Added run's left, a Removed run's right) draws nothing in its pane.
            left.Add(new Decoration(run.Old.Start, run.Old.End, tint));
            right.Add(new Decoration(run.New.Start, run.New.End, tint));
            bands.Add(new BandBlock(run.Old, run.New, tint));
        }
        _left.SetDecorations(left);
        _right.SetDecorations(right);
        _left.SetWords(oldWords, DiffPalette.ChangedWord);
        _right.SetWords(newWords, DiffPalette.ChangedWord);
        Band.Runs = runs;
        Band.SetBlocks(bands);
        BuildStrip(_map is null ? [] : show.Hunks);
        OnScrolled(_left);
    }

    /// <summary>The lines of <paramref name="range"/> as the pane shows them, without their line breaks.</summary>
    private static string[] LinesOf(AvaloniaEditSurface surface, LineRange range)
    {
        var lines = new string[range.End - range.Start];
        for (var index = 0; index < lines.Length; index++)
        {
            lines[index] = surface.LineText(range.Start + index);
        }
        return lines;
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

    internal static RegionTint? TintOf(RunKind kind) => kind switch
    {
        RunKind.Removed => RegionTint.Removed,
        RunKind.Added => RegionTint.Added,
        RunKind.Changed => RegionTint.Changed,
        _ => null,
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
