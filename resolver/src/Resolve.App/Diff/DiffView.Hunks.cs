using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Diff;

/// <summary>
/// The hunk buttons: each visible hunk's actions, a row of buttons at the right of its first row, in a canvas over the
/// rows; only the hunks in view have them (ADR 0007).
/// </summary>
public sealed partial class DiffView
{
    /// <summary>The hunk buttons that exist: those of the hunks whose first row is visible, in hunk order.</summary>
    internal IReadOnlyList<Control> VisibleHunkButtons =>
        [.. _hunkRows.OrderBy(pair => pair.Key).SelectMany(pair => ((Panel)pair.Value).Children)];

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
}
