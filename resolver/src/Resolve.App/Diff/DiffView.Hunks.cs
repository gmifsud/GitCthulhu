using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Resolve.App.Shell;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Diff;

/// <summary>
/// The hunk buttons: each visible hunk's actions, a row of glyph buttons in the gutter's strip at its first row, in a
/// canvas over the rows; only the hunks in view have them (ADR 0007). A button is a square a row tall, its glyph at the
/// text's size; its tool tip and automation name give the action in words.
/// </summary>
public sealed partial class DiffView
{
    /// <summary>The hunk buttons that exist: those of the hunks whose first row is visible, in hunk order.</summary>
    internal IReadOnlyList<Control> VisibleHunkButtons =>
        [.. _hunkRows.OrderBy(pair => pair.Key).SelectMany(pair => ((Panel)pair.Value).Children)];

    /// <summary>
    /// The actions each hunk of the rows on show offers, by hunk index: buttons in the gutter at the hunk's first row,
    /// for visible hunks only. The gutter widens to hold the most buttons one hunk has, and is as narrow as without
    /// buttons when no hunk offers an action. Call after <see cref="Show"/>; under a note the rows have no hunks and
    /// nothing shows. O(hunks), once per diff.
    /// </summary>
    public void SetHunkActions(IReadOnlyList<WindowHunk> hunks)
    {
        ArgumentNullException.ThrowIfNull(hunks);
        ClearHunkButtons();
        _hunkActions = hunks;
        var most = 0;
        for (var hunk = 0; hunk < Math.Min(Rows.HunkCount, hunks.Count); hunk++)
        {
            most = Math.Max(most, hunks[hunk].Actions.Count);
        }

        if (most == _mostActions)
        {
            PlaceHunkButtons();
            return;
        }

        // The text columns narrow or widen: as a new split does, which places the buttons.
        var top = VisibleRows.From;
        _mostActions = most;
        if (_heights is null)
        {
            UpdateExtent();
            return;
        }

        ResetHeights();
        UpdateExtent();
        SetOffset(new Vector(_offset.X, TopOf(top)));
    }

    /// <summary>The width of the gutter's button strip: the most buttons one hunk has, and the gaps between and around them; 0 for none.</summary>
    private double ButtonStripWidth => _mostActions == 0 ? 0 : (_mostActions * RowHeight) + ((_mostActions + 1) * ButtonGap);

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

        var left = Geometry().StripX + ButtonGap;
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

            // The strip moves with the split and the view's width; on a wrapped row, the buttons sit on its first line.
            Canvas.SetLeft(row, left);
            Canvas.SetTop(row, TopOf(Rows.FirstRowOfHunk(hunk)) - _offset.Y);
        }
    }

    private StackPanel HunkRow(int hunk)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = ButtonGap };
        foreach (var action in _hunkActions[hunk].Actions)
        {
            var button = new Button
            {
                Content = GlyphOf(action),
                FontSize = _fontSize,
                Width = RowHeight,
                Height = RowHeight,
                MinWidth = 0,
                MinHeight = 0,
                Padding = default,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                VerticalContentAlignment = VerticalAlignment.Center,
            };
            AutomationProperties.SetName(button, LabelOf(action));
            ToolTip.SetTip(button, TipOf(action, Keymap.Current));
            button.Click += (_, _) => HunkRequested?.Invoke(hunk, action);
            row.Children.Add(button);
        }

        return row;
    }

    private static string GlyphOf(HunkAction action) => action switch
    {
        HunkAction.Stage => StageGlyph,
        HunkAction.Unstage => UnstageGlyph,
        HunkAction.Discard => DiscardGlyph,
        _ => throw new ArgumentOutOfRangeException(nameof(action), action, "Not a hunk action."),
    };

    /// <summary>
    /// The action in words and its key as <paramref name="style"/> writes it, which <see cref="Shell.DiffWindow"/>
    /// binds: Alt+S (Cmd+Option+S on macOS) stages or unstages, Alt+D discards.
    /// </summary>
    internal static string TipOf(HunkAction action, KeyStyle style) =>
        $"{LabelOf(action)} ({Keymap.ExitKeyName(action == HunkAction.Discard ? DiscardKey : StageKey, style)})";

    private static string LabelOf(HunkAction action) => action switch
    {
        HunkAction.Stage => StageLabel,
        HunkAction.Unstage => UnstageLabel,
        HunkAction.Discard => DiscardLabel,
        _ => throw new ArgumentOutOfRangeException(nameof(action), action, "Not a hunk action."),
    };
}
