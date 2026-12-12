using Avalonia;
using Avalonia.Media;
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

    /// <summary>Marks the matches on that line of that side, mapped through the tab expansion and the drawing cut.</summary>
    private void DrawFindMarks(DrawingContext context, SideText text, Point origin, double y, DiffSide side, int line)
    {
        var matches = side == DiffSide.Old ? _oldMatches : _newMatches;
        // The first match on the line or after it.
        int low = 0, high = matches.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (matches[middle].Line < line)
            {
                low = middle + 1;
            }
            else
            {
                high = middle;
            }
        }

        for (var index = low; index < matches.Length && matches[index].Line == line; index++)
        {
            var match = matches[index];
            var current = match == _currentMatch;
            var drawn = DrawBands(
                context,
                text.Layout,
                origin,
                y,
                DrawnColumn(text, match.Start),
                DrawnColumn(text, match.Start + match.Length),
                current ? DiffPalette.FindCurrent : DiffPalette.FindMatch);
            FindMarksDrawn += drawn;
            CurrentFindMarksDrawn += current ? drawn : 0;
        }
    }
}
