using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.VisualTree;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.OutgoingWindow;
using static Resolve.App.Shell.ToolbarParts;

namespace Resolve.App.Shell;

/// <summary>
/// The title line (what is listed, how many, Refresh) and the code's toolbar, which is the diff window's: step through
/// the changes; Jump to Source; step through the files, with their count; collapse; the difference count; the switch
/// between side by side and unified; the gear (wrap, text size). And the palette.
/// </summary>
public sealed partial class OutgoingWindow
{
    private const string DetachedHead = "detached HEAD";

    /// <summary>"Outgoing · Backend · feature/x  →  origin/feature/x", or "… · on no remote".</summary>
    internal TextBlock TitleText { get; private set; } = null!;

    /// <summary>Under the title, for an incoming list of a branch that has commits of its own: a pull will merge or rebase.</summary>
    internal TextBlock DivergedText { get; private set; } = null!;

    /// <summary>"4 commits", and "list cut at 1000" when it is.</summary>
    internal TextBlock CountText { get; private set; } = null!;

    internal Button RefreshButton { get; private set; } = null!;

    internal Control Toolbar { get; private set; } = null!;

    internal Button PreviousChangeButton { get; private set; } = null!;

    internal Button NextChangeButton { get; private set; } = null!;

    internal Button JumpToSourceButton { get; private set; } = null!;

    internal Button PreviousFileButton { get; private set; } = null!;

    internal Button NextFileButton { get; private set; } = null!;

    /// <summary>Which file of how many is on show: "2/5 files".</summary>
    internal TextBlock FilesText { get; private set; } = null!;

    internal TextBlock DifferencesText { get; private set; } = null!;

    internal ToggleButton CollapseButton { get; private set; } = null!;

    internal ToggleButton SideBySideButton { get; private set; } = null!;

    internal ToggleButton UnifiedSwitchButton { get; private set; } = null!;

    internal Button SettingsButton { get; private set; } = null!;

    /// <summary>The text one size smaller, as Ctrl and - do.</summary>
    internal Button SmallerTextButton { get; private set; } = null!;

    /// <summary>The text one size larger, as Ctrl and = do.</summary>
    internal Button LargerTextButton { get; private set; } = null!;

    internal MenuFlyout SettingsMenu { get; private set; } = null!;

    internal MenuItem WrapItem { get; private set; } = null!;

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

    private void CreateToolbar()
    {
        PreviousChangeButton = ToolbarButton(Icons.ArrowUp, "Previous change", "Previous change (Shift+F7)", () => _code.StepHunk(forward: false));
        NextChangeButton = ToolbarButton(Icons.ArrowDown, "Next change", "Next change (F7)", () => _code.StepHunk(forward: true));
        JumpToSourceButton = ToolbarButton(Icons.Pencil, "Jump to Source", "Open the working copy in your editor (F4)", JumpToSource);
        PreviousFileButton = ToolbarButton(Icons.ArrowLeft, "Previous file", "Previous file (Shift+F8)", () => StepFile(forward: false));
        NextFileButton = ToolbarButton(Icons.ArrowRight, "Next file", "Next file (F8)", () => StepFile(forward: true));
        FilesText = ToolbarText(nameof(DiffPalette.AccentText));
        DifferencesText = ToolbarText(nameof(DiffPalette.Text));
        DifferencesText.Margin = new Thickness(Gap, 0);
        CollapseButton = ToolbarControl(new ToggleButton { IsChecked = _state.CollapseUnchanged }, Icons.Collapse, "Collapse unchanged", CollapseTip);
        CollapseButton.IsCheckedChanged += (_, _) => OnViewChoiceChanged();
        SideBySideButton = ToolbarControl(new SwitchButton { IsChecked = _state.Mode == DiffMode.SideBySide }, Icons.SideBySide, "Side by side");
        UnifiedSwitchButton = ToolbarControl(new SwitchButton { IsChecked = _state.Mode == DiffMode.Unified }, Icons.Unified, "Unified");
        // One side's change is the other's too: listening to both would apply each choice twice.
        UnifiedSwitchButton.IsCheckedChanged += (_, _) => OnViewChoiceChanged();
        SideBySideButton.Click += (_, _) => KeepKeysWorking();
        UnifiedSwitchButton.Click += (_, _) => KeepKeysWorking();
        WrapItem = new MenuItem { Header = "Wrap", ToggleType = MenuItemToggleType.CheckBox, IsChecked = _state.Wrap };
        WrapItem.PropertyChanged += (_, e) =>
        {
            if (e.Property == MenuItem.IsCheckedProperty)
            {
                OnViewChoiceChanged();
            }
        };
        SettingsMenu = new MenuFlyout { Placement = PlacementMode.BottomEdgeAlignedRight };
        foreach (var item in new Control[]
        {
            WrapItem,
            new Separator { [!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Separator)) },
            TextSizeItem("Smaller text", '-', () => ChangeFontSize(-1)),
            TextSizeItem("Larger text", '=', () => ChangeFontSize(1)),
            TextSizeItem("Reset text size", null, () => _code.ResetZoom()),
        })
        {
            SettingsMenu.Items.Add(item);
        }
        SettingsMenu.Closed += (_, _) => KeepKeysWorking();
        SettingsButton = ToolbarControl(new Button { Flyout = SettingsMenu }, Icons.Gear, "Settings");
        SmallerTextButton = ToolbarButton(Icons.ZoomOut, SmallerTextName, TextSizeTip(SmallerTextName, '-'), () => ChangeFontSize(-1));
        LargerTextButton = ToolbarButton(Icons.ZoomIn, LargerTextName, TextSizeTip(LargerTextName, '='), () => ChangeFontSize(1));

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
            Margin = new Thickness(0, 0, 0, Gap / 2),
            Children =
            {
                new DockPanel { ClipToBounds = true, Children = { steps, new WholeOrHidden { Child = DifferencesText } } },
                choices,
            },
        };
        StyleToolbarButtons(toolbar.Styles);
        Toolbar = toolbar;
    }

    /// <summary>What is listed at the left, cut at its end when the window is narrow; the count and Refresh keep their place at the right.</summary>
    private Grid LayOutTitle()
    {
        TitleText = new TextBlock
        {
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
            [!TextBlock.FontSizeProperty] = UiText.Label,
            FontWeight = FontWeight.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        CountText = ToolbarText(nameof(DiffPalette.AccentText));
        CountText.Margin = new Thickness(Gap, 0);
        RefreshButton = new Button
        {
            Content = "Refresh",
            [!Button.FontSizeProperty] = UiText.Small,
            Padding = new Thickness(10, 3),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(RefreshButton, "Refresh");
        ToolTip.SetTip(RefreshButton, ReviewWords.RefreshTip(null));
        RefreshButton.Click += (_, _) =>
        {
            Refresh();
            KeepKeysWorking();
        };
        DivergedText = ToolbarText(nameof(DiffPalette.Text));
        DivergedText.TextWrapping = TextWrapping.Wrap;
        DivergedText.Margin = new Thickness(0, Gap / 2, 0, 0);
        DivergedText.IsVisible = false;
        Grid.SetColumn(CountText, 1);
        Grid.SetColumn(RefreshButton, 2);
        Grid.SetRow(DivergedText, 1);
        Grid.SetColumnSpan(DivergedText, 3);
        var title = new Grid
        {
            ColumnDefinitions = new ColumnDefinitions("*,Auto,Auto"),
            RowDefinitions = new RowDefinitions("Auto,Auto"),
            Margin = new Thickness(0, 0, 0, Gap / 2),
            Children = { TitleText, CountText, RefreshButton, DivergedText },
        };
        StyleToolbarButtons(title.Styles);
        return title;
    }

    /// <summary>The title line and the window's own title, for the list on show.</summary>
    private void UpdateTitle()
    {
        if (_outgoing is not { } outgoing)
        {
            TitleText.Text = AppTitle;
            CountText.Text = string.Empty;
            Title = AppTitle;
            return;
        }
        var branch = outgoing.Branch ?? DetachedHead;
        var name = ReviewWords.Name(outgoing);
        TitleText.Text = ReviewWords.Title(outgoing, branch);
        ToolTip.SetTip(TitleText, TitleText.Text);
        CountText.Text = ReviewWords.Count(outgoing, _clock.GetUtcNow());
        var diverged = ReviewWords.Diverged(outgoing, branch);
        DivergedText.Text = diverged ?? string.Empty;
        DivergedText.IsVisible = diverged is not null;
        ToolTip.SetTip(RefreshButton, ReviewWords.RefreshTip(outgoing));
        Title = $"{name} · {outgoing.Repository} · {branch}";
    }

    /// <summary>The toolbar's counts, and which buttons can act or why not, for the comparison on show (none under a placeholder).</summary>
    private void UpdateToolbar()
    {
        var view = _show is not null && _code.View is { IsVisible: true } shown ? shown : null;
        var noDiff = view is null ? NoDiffReason : null;
        var note = _code.AlignmentNote;
        var differences = view?.Rows.DifferenceCount ?? 0;
        DifferencesText.Text = view is null || note is not null ? string.Empty : differences == 1 ? "1 difference" : $"{differences} differences";
        EnableUnless(noDiff ?? note ?? (differences == 0 ? NoChangesReason : null), PreviousChangeButton, NextChangeButton);

        var files = FileOrder;
        var index = _pickedPath is null ? -1 : files.ToList().IndexOf(_pickedPath);
        FilesText.Text = files.Count == 0 ? string.Empty : index < 0 ? $"{files.Count} files" : $"{index + 1}/{files.Count} files";
        EnableUnless(files.Count < 2 ? OneFileReason : null, PreviousFileButton, NextFileButton);

        EnableUnless(noDiff ?? (_show is { CanOpen: false } closed ? closed.CannotOpenReason ?? CannotOpenReason : null), JumpToSourceButton);

        var oneSided = _code.Document is { LeftAbsent: true } or { RightAbsent: true };
        var notAligned = note is null ? null : NotAlignedReason;
        EnableUnless(noDiff ?? (oneSided ? NoUnchangedReason : notAligned), CollapseButton);
        EnableUnless(noDiff ?? (oneSided ? OneSideReason : notAligned), SideBySideButton, UnifiedSwitchButton);
    }

    /// <summary>A view choice changed: the choice is the window's, applied to the comparison on show (if any) and saved.</summary>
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
            _link.Send(OutgoingProtocol.SetWrap(_state.Wrap));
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
            _link.Send(OutgoingProtocol.SetWrap(true));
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

    /// <summary>GitCthulhu's theme, or null for the dark colours: what is on show changes at once and keeps its place.</summary>
    private void SetColours(IReadOnlyDictionary<string, string>? colours)
    {
        if (!DiffPalette.Use(colours))
        {
            return;
        }
        LayPalette();
        if (_show is not null)
        {
            _code.Rehighlight();
        }
        // The graph is drawn in the palette's colours as they were when it was drawn.
        foreach (var row in CommitList.GetVisualDescendants().OfType<CommitRow>())
        {
            row.Lane.InvalidateVisual();
        }
    }

    /// <summary>Lays the palette, as it is now, wherever this window's controls look for a colour.</summary>
    private void LayPalette() => WindowTheme.Lay(this, SettingsButton.Resources);
}
