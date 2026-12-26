using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Presenters;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Styling;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;
using static Resolve.App.Shell.ToolbarParts;

namespace Resolve.App.Shell;

/// <summary>
/// The toolbar: step through the changes; Jump to Source; step through the files, with their count; collapse unchanged
/// lines. At the right, the difference count, the switch between side by side and unified, the text one size smaller
/// and larger, and the gear, whose menu holds the choices used less often (wrap, text size). Flat icons, each with a
/// name and a tool tip.
/// </summary>
public sealed partial class DiffWindow
{
    internal Control Toolbar { get; }

    internal Button PreviousChangeButton { get; }

    internal Button NextChangeButton { get; }

    /// <summary>The pencil: opens the file on show in the user's editor.</summary>
    internal Button JumpToSourceButton { get; }

    internal Button PreviousFileButton { get; }

    internal Button NextFileButton { get; }

    /// <summary>Which file of how many is on show: "2/5 files".</summary>
    internal TextBlock FilesText { get; }

    /// <summary>How many differences the file on show has: "1 difference", "3 differences".</summary>
    internal TextBlock DifferencesText { get; }

    /// <summary>Checked, unchanged lines away from the changes fold into rows that open when clicked.</summary>
    internal ToggleButton CollapseButton { get; }

    /// <summary>The switch's one part: the old side left of the new one.</summary>
    internal ToggleButton SideBySideButton { get; }

    /// <summary>The switch's other part: one column, with each change's old lines above its new ones.</summary>
    internal ToggleButton UnifiedSwitchButton { get; }

    /// <summary>The text one size smaller, as Ctrl and - do.</summary>
    internal Button SmallerTextButton { get; }

    /// <summary>The text one size larger, as Ctrl and = do.</summary>
    internal Button LargerTextButton { get; }

    /// <summary>The gear: opens <see cref="SettingsMenu"/>.</summary>
    internal Button SettingsButton { get; }

    internal MenuFlyout SettingsMenu { get; }

    /// <summary>Ticked, long lines wrap to the width of their column.</summary>
    internal MenuItem WrapItem { get; }

    internal MenuItem SmallerTextItem { get; }

    internal MenuItem LargerTextItem { get; }

    internal MenuItem ResetTextSizeItem { get; }

    /// <summary>A toolbar button that does what its key does, then gives focus back to the view so the keys keep working.</summary>
    private Button ToolbarButton(Geometry icon, string name, string tip, Action act)
    {
        var button = ToolbarControl(new Button(), icon, name, tip);
        button.Click += (_, _) =>
        {
            act();
            KeepKeysWorking();
        };
        return button;
    }

    private MenuFlyout CreateSettingsMenu()
    {
        var menu = new MenuFlyout { Placement = PlacementMode.BottomEdgeAlignedRight };
        foreach (var item in new Control[] { WrapItem, new Separator { [!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Separator)) }, SmallerTextItem, LargerTextItem, ResetTextSizeItem })
        {
            menu.Items.Add(item);
        }
        menu.Closed += (_, _) => KeepKeysWorking();
        return menu;
    }

    /// <summary>
    /// The groups in one row. The right-hand group keeps its place whatever the width: short of room, the difference
    /// count goes first, whole, and past that the left-hand group is cut at its end, never drawn over the right one.
    /// </summary>
    private Grid LayOutToolbar()
    {
        var steps = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Children =
            {
                PreviousChangeButton,
                NextChangeButton,
                ToolbarSeparator(),
                JumpToSourceButton,
                ToolbarSeparator(),
                PreviousFileButton,
                FilesText,
                NextFileButton,
                ToolbarSeparator(),
                CollapseButton,
            },
        };
        DockPanel.SetDock(steps, Dock.Left);
        var viewSwitch = new Border
        {
            [!Border.BorderBrushProperty] = DiffPalette.Shown(nameof(DiffPalette.Separator)),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4),
            Child = new StackPanel { Orientation = Orientation.Horizontal, Children = { SideBySideButton, UnifiedSwitchButton } },
        };
        var choices = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { viewSwitch, SmallerTextButton, LargerTextButton, SettingsButton } };
        Grid.SetColumn(choices, 1);
        var toolbar = new Grid
        {
            ColumnDefinitions = new ColumnDefinitions("*,Auto"),
            Margin = new Thickness(Gap, Gap / 2, Gap, 0),
            Children =
            {
                new DockPanel { ClipToBounds = true, Children = { steps, new WholeOrHidden { Child = DifferencesText } } },
                choices,
            },
        };
        StyleToolbarButtons(toolbar.Styles);
        return toolbar;
    }

    /// <summary>The toolbar's counts, and which buttons can act or why not, for the diff on show (none for a placeholder).</summary>
    private void UpdateToolbar()
    {
        var view = _show is not null && View is { IsVisible: true } shown ? shown : null;
        var noDiff = view is null ? NoDiffReason : null;
        var differences = view?.Rows.DifferenceCount ?? 0;
        var note = _code.AlignmentNote;
        // Under a note the sides are not aligned, so there is no count to give: the status line says why.
        DifferencesText.Text = view is null || note is not null ? string.Empty : differences == 1 ? "1 difference" : $"{differences} differences";
        EnableUnless(noDiff ?? note ?? (differences == 0 ? NoChangesReason : null), PreviousChangeButton, NextChangeButton);

        var files = _show?.Files ?? [];
        var index = _show is { } show ? files.Select(file => file.Path).ToList().IndexOf(show.Path) : -1;
        FilesText.Text = _show is null ? string.Empty : index < 0 ? $"{files.Count} files" : $"{index + 1}/{files.Count} files";
        EnableUnless(noDiff ?? (files.Count < 2 ? OneFileReason : null), PreviousFileButton, NextFileButton);

        EnableUnless(noDiff ?? (_show is { CanOpen: false } closed ? closed.CannotOpenReason ?? CannotOpenReason : null), JumpToSourceButton);

        // A file with one side is one column of changes, and one under a note is plain pairs, whatever is chosen: the
        // buttons keep showing the choice, which applies to the next file.
        var oneSided = Document is { LeftAbsent: true } or { RightAbsent: true };
        var notAligned = note is null ? null : NotAlignedReason;
        EnableUnless(noDiff ?? (oneSided ? NoUnchangedReason : notAligned), CollapseButton);
        EnableUnless(noDiff ?? (oneSided ? OneSideReason : notAligned), SideBySideButton, UnifiedSwitchButton);
    }

    /// <summary>A view choice changed: the choice is the window's, applied to the diff on show (if any) and saved.</summary>
    private void OnViewChoiceChanged()
    {
        if (_closed)
        {
            return;
        }
        var wrapChosen = _state.Wrap != WrapItem.IsChecked && _sharesWrap && !_followingWrap;
        _state = _state with
        {
            Mode = UnifiedSwitchButton.IsChecked == true ? DiffMode.Unified : DiffMode.SideBySide,
            CollapseUnchanged = CollapseButton.IsChecked == true,
            Wrap = WrapItem.IsChecked,
        };
        _code.SetChoices(_state.Mode, _state.CollapseUnchanged, _state.Wrap);
        UpdateToolbar();
        SaveState();
        if (wrapChosen)
        {
            // One choice for GitCthulhu's settings and its other windows.
            _link.Send(Protocol.SetWrap(_state.Wrap));
        }
        if (!_followingWrap)
        {
            KeepKeysWorking();
        }
    }

    /// <summary>GitCthulhu has said its wrap setting: from then on the menu's Wrap is that setting, and a change is sent.</summary>
    private bool _sharesWrap;

    /// <summary>Wrap is changing because GitCthulhu said so: not a choice to send back.</summary>
    private bool _followingWrap;

    /// <summary>GitCthulhu's wrap setting, when it says one (<see cref="SharedWrap"/>).</summary>
    private void FollowWrap(bool? said)
    {
        if (said is not bool wrap || _closed)
        {
            return;
        }
        _sharesWrap = true;
        var (shown, offer) = SharedWrap.Follow(wrap, _state.Wrap, _state.WrapShared);
        _state = _state with { WrapShared = true };
        if (offer)
        {
            _link.Send(Protocol.SetWrap(true));
        }
        if (WrapItem.IsChecked == shown)
        {
            SaveState();
            return;
        }
        _followingWrap = true;
        try
        {
            WrapItem.IsChecked = shown;
        }
        finally
        {
            _followingWrap = false;
        }
    }

}
