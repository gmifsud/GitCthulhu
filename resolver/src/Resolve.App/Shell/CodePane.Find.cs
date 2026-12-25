using Resolve.App.Diff;
using Resolve.Core.Diff;

namespace Resolve.App.Shell;

/// <summary>
/// Find: the find bar's opening and closing, the search over the diff on show, stepping through the matches (opening
/// the fold that hides one), and the marks the view draws for them.
/// </summary>
internal sealed partial class CodePane
{
    /// <summary>Every match of the find bar's needle in the document on show, in <see cref="RowFind"/>'s order; empty while the bar is closed.</summary>
    private IReadOnlyList<FindMatch> _allMatches = [];
    /// <summary>The matches as the rows on show have them, in row order: in one column, an equal line's match once.</summary>
    private List<FindMatch> _shownMatches = [];
    /// <summary>The current match, kept by value so a rebuild of the rows finds it again; null for none.</summary>
    private FindMatch? _currentMatch;

    /// <summary>
    /// Opens the find bar with its box focused and its text selected, and searches at once. A selection within one line
    /// becomes the needle; otherwise the last needle stays. In the box already, Ctrl+F selects its text.
    /// </summary>
    internal void OpenFind()
    {
        if (View is not { IsVisible: true } view)
        {
            return;
        }
        if (FindBar.Box.IsFocused)
        {
            FindBar.Box.SelectAll();
            return;
        }
        var selected = view.SelectedText;
        if (selected.Length > 0 && !selected.Contains('\n', StringComparison.Ordinal))
        {
            FindBar.Box.Text = selected;
        }
        FindBar.IsVisible = true;
        FindBar.FocusBox();
        FindBar.SearchNow();
    }

    /// <summary>Closes the find bar: its marks go and the view has the focus; the needle stays for the next time.</summary>
    internal void CloseFind()
    {
        FindBar.IsVisible = false;
        FindBar.CancelPendingSearch();
        _allMatches = [];
        _shownMatches = [];
        _currentMatch = null;
        if (View is { } view)
        {
            view.SetFindMatches([], -1);
            view.Focus();
        }
    }

    /// <summary>
    /// Finds the needle in the document on show (once per needle or case: O(total text)) and goes to the current match,
    /// the first at or after the current row.
    /// </summary>
    private void Search()
    {
        if (!FindBar.IsVisible || Document is not { } document || View is null)
        {
            return;
        }
        _allMatches = RowFind.All(document, FindBar.Needle, FindBar.MatchCase);
        _currentMatch = null;
        ShowFindMarks();
        if (_currentMatch is not null)
        {
            GoToMatch(_shownMatches.IndexOf(_currentMatch.Value));
        }
    }

    /// <summary>
    /// To the next (or previous) match, wrapping. A search still waiting for typing to pause runs first and goes to its
    /// first match. With the bar closed (F3), the bar opens and the last needle is searched for.
    /// </summary>
    internal void StepFind(bool forward)
    {
        if (View is not { IsVisible: true })
        {
            return;
        }
        if (!FindBar.IsVisible)
        {
            FindBar.IsVisible = true;
            FindBar.SearchNow();
            return;
        }
        if (FindBar.RunPendingSearch() || _shownMatches.Count == 0)
        {
            return;
        }
        var count = _shownMatches.Count;
        var index = _currentMatch is { } current ? _shownMatches.IndexOf(current) : -1;
        GoToMatch(index < 0 ? 0 : (index + (forward ? 1 : count - 1)) % count);
    }

    /// <summary>
    /// Makes the shown match at <paramref name="index"/> current and its row the view's current row; a match hidden in a
    /// fold opens the fold first, and the fold stays open as a clicked one does.
    /// </summary>
    private void GoToMatch(int index)
    {
        if (View is not { } view || index < 0 || index >= _shownMatches.Count)
        {
            return;
        }
        var match = _shownMatches[index];
        _currentMatch = match;
        var row = RowOfMatch(view.Rows, match);
        if (row >= 0 && view.Rows.Rows[row] is DiffRow.Fold fold && _expandedFolds.Add(fold.Key))
        {
            ShowRows();
            row = RowOfMatch(view.Rows, match);
        }
        else
        {
            view.SetFindMatches(_shownMatches, index);
            FindBar.SetCount(index, _shownMatches.Count);
        }
        view.GoToRow(row);
    }

    /// <summary>
    /// Gives the view the matches as the rows on show have them, while the bar is open: in row order (in unified, a
    /// change's old lines come before its new ones), and in one column an equal line's matches once, as its new line.
    /// The current match stays current; without one, it is the first at or after the current row (or the first).
    /// </summary>
    private void ShowFindMarks()
    {
        if (!FindBar.IsVisible || View is not { } view)
        {
            return;
        }
        var rows = view.Rows;
        var oneColumn = rows.Layout == RowLayout.OneColumn;
        List<(FindMatch Match, int Row)> shown = new(_allMatches.Count);
        foreach (var match in _allMatches)
        {
            var row = RowOfMatch(rows, match);
            if (row < 0 || (oneColumn && match.Side == RowColumn.Old && rows.Rows[row] is not DiffRow.Line { New: null }))
            {
                continue;
            }
            shown.Add((match, row));
        }
        // Stable: matches on one row (or in one fold) keep the order RowFind gave them.
        shown = [.. shown.OrderBy(entry => entry.Row)];
        _shownMatches = [.. shown.Select(entry => entry.Match)];
        var current = _currentMatch is { } kept ? _shownMatches.IndexOf(kept) : -1;
        if (current < 0 && shown.Count > 0)
        {
            current = Math.Max(0, shown.FindIndex(entry => entry.Row >= view.CurrentRow));
        }
        _currentMatch = current >= 0 ? _shownMatches[current] : null;
        view.SetFindMatches(_shownMatches, current);
        FindBar.SetCount(current, _shownMatches.Count);
    }

    /// <summary>The row showing the match's line, or the fold row hiding it; -1 for neither.</summary>
    private static int RowOfMatch(RowList rows, FindMatch match)
    {
        var old = match.Side == RowColumn.Old;
        var row = old ? rows.RowOfOldLine(match.Line) : rows.RowOfNewLine(match.Line);
        return row >= 0 ? row : old ? rows.FoldContainingOldLine(match.Line) : rows.FoldContainingNewLine(match.Line);
    }
}
