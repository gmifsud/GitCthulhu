using Avalonia;
using Avalonia.Media;
using Avalonia.Media.TextFormatting;
using Resolve.App.Editor;
using Resolve.Core.Diff;

namespace Resolve.App.Diff;

/// <summary>
/// Find marks: the matches the window found, by side and line, so a row finds its own by binary search; drawn under the
/// text of visible rows only, the current match stronger than the rest.
/// </summary>
public sealed partial class DiffView
{
    // The list last given, so a call with the same list (only the current match moved) does not sort again.
    private IReadOnlyList<FindMatch> _findMatches = [];
    private FindMatch[] _oldMatches = [];
    private FindMatch[] _newMatches = [];
    private FindMatch? _currentMatch;

    /// <summary>How many find marks have been drawn: only visible rows draw theirs.</summary>
    internal int FindMarksDrawn { get; private set; }

    /// <summary>How many of those were the current match's.</summary>
    internal int CurrentFindMarksDrawn { get; private set; }

    /// <summary>How many matches drawing has looked at: only those that can show, not every match on a visible line.</summary>
    internal int FindMatchesVisited { get; private set; }

    /// <summary>
    /// The matches to mark, in lines of the document on show, and which of them is current (-1 for none); an empty list
    /// clears them. O(m log m) for a new list (O(1) for the same list with another current match), then
    /// O(log m + its matches) per drawn row. New matches come in a new list: the same list is taken to hold the same ones.
    /// </summary>
    public void SetFindMatches(IReadOnlyList<FindMatch> matches, int current)
    {
        ArgumentNullException.ThrowIfNull(matches);
        if (!ReferenceEquals(matches, _findMatches))
        {
            _findMatches = matches;
            _oldMatches = Sorted(matches, RowColumn.Old);
            _newMatches = Sorted(matches, RowColumn.New);
        }

        _currentMatch = current >= 0 && current < matches.Count ? matches[current] : null;
        InvalidateVisual();
    }

    private static FindMatch[] Sorted(IReadOnlyList<FindMatch> matches, RowColumn side) =>
        [.. matches.Where(match => match.Side == side).OrderBy(match => match.Line).ThenBy(match => match.Start)];

    /// <summary>
    /// Marks the matches on that line of that side that can show, mapped through the tab expansion and the drawing cut,
    /// in a text column at <paramref name="x"/> of <paramref name="width"/>. Only those are visited: none past the cut;
    /// unwrapped, none scrolled out of the column across; wrapped, none on a visual line above or below the view.
    /// O(log m + the matches drawn), plus the row's visual lines while wrapping.
    /// </summary>
    private void DrawFindMarks(DrawingContext context, SideText text, Point origin, double x, double width, double y, DiffSide side, int line)
    {
        var matches = side == DiffSide.Old ? _oldMatches : _newMatches;
        // The drawn columns in view. Unwrapped: the text is monospaced (as the extent takes it), one column a character's
        // width. Wrapped: the characters of the visual lines the view's height crosses.
        var (firstDrawn, endDrawn) = _wrap
            ? DrawnColumnsInView(text.Layout, origin.Y)
            : _charWidth > 0
                ? ((int)Math.Floor((x - origin.X) / _charWidth), (int)Math.Ceiling((x + width - origin.X) / _charWidth))
                : (0, int.MaxValue);
        // Matches on a line are sorted by start and do not overlap, so their ends ascend too: the first ending in view.
        var low = FirstAtOrAfter(matches, line, match => match.Line == line && DrawnColumn(text, match.Start + match.Length) > firstDrawn);
        for (var index = low; index < matches.Length && matches[index].Line == line; index++)
        {
            var match = matches[index];
            var start = DrawnColumn(text, match.Start);
            // Past the cut nothing of the line is drawn but the "…"; past the column's right edge nothing shows.
            if (match.Start >= text.SourceLength || start >= endDrawn)
            {
                break;
            }

            FindMatchesVisited++;
            var current = match == _currentMatch;
            var drawn = DrawBands(
                context,
                text.Layout,
                origin,
                y,
                start,
                DrawnColumn(text, match.Start + match.Length),
                current ? DiffPalette.FindCurrent : DiffPalette.FindMatch);
            FindMarksDrawn += drawn;
            CurrentFindMarksDrawn += current ? drawn : 0;
        }
    }

    /// <summary>
    /// The drawn characters of a wrapped layout drawn at <paramref name="originY"/> (view coordinates) on the visual
    /// lines that cross the view's height, <c>End</c> exclusive; an empty range when none does.
    /// </summary>
    private (int First, int End) DrawnColumnsInView(TextLayout layout, double originY)
    {
        var (top, bottom) = (-originY, _viewport.Height - originY);
        int? first = null;
        var end = 0;
        var lineTop = 0.0;
        foreach (var textLine in layout.TextLines)
        {
            var lineBottom = lineTop + textLine.Height;
            if (lineTop >= bottom)
            {
                break;
            }

            if (lineBottom > top)
            {
                first ??= textLine.FirstTextSourceIndex;
                end = textLine.FirstTextSourceIndex + textLine.Length;
            }

            lineTop = lineBottom;
        }

        return first is int start ? (start, end) : (0, 0);
    }

    /// <summary>
    /// The first match on <paramref name="line"/> or a later line for which <paramref name="onLineAndAfter"/> holds, by
    /// binary search: it must be false for every earlier match on the line, and true from there to the line's end.
    /// </summary>
    private static int FirstAtOrAfter(FindMatch[] matches, int line, Func<FindMatch, bool> onLineAndAfter)
    {
        int low = 0, high = matches.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            var match = matches[middle];
            if (match.Line < line || (match.Line == line && !onLineAndAfter(match)))
            {
                low = middle + 1;
            }
            else
            {
                high = middle;
            }
        }

        return low;
    }
}
