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

namespace Resolve.App.Shell;

/// <summary>
/// The toolbar: step through the changes; Jump to Source; step through the files, with their count; collapse unchanged
/// lines. At the right, the difference count, the switch between side by side and unified, and the gear, whose menu
/// holds the choices used less often (wrap, text size). Flat icons, each with a name and a tool tip.
/// </summary>
public sealed partial class DiffWindow
{
    private const double ToolbarButtonWidth = 26;
    private const double ToolbarButtonHeight = 24;

    // Why a button cannot be pressed, for its tool tip.
    private const string NoDiffReason = "No diff on show";
    private const string NoChangesReason = "No changes in this file";
    private const string OneFileReason = "Only one file";
    private const string OneSideReason = "This file has only one side";
    private const string NoUnchangedReason = "This file has no unchanged lines";
    private const string NotAlignedReason = "The two sides could not be lined up";
    /// <summary>For a file GitCthulhu says cannot be opened, without saying why.</summary>
    private const string CannotOpenReason = "This file cannot be opened";

    private const string NamedKeyClass = "named-key";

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

    /// <summary>Gives a button its icon, its size, its name and its tool tip (the name when null), which shows while disabled too.</summary>
    private static T ToolbarControl<T>(T button, Geometry icon, string name, string? tip = null) where T : Button
    {
        button.Content = Icons.Line(icon);
        button.Width = ToolbarButtonWidth;
        button.Height = ToolbarButtonHeight;
        button.Padding = default;
        button.HorizontalContentAlignment = HorizontalAlignment.Center;
        button.VerticalContentAlignment = VerticalAlignment.Center;
        AutomationProperties.SetName(button, name);
        // Kept for when the button is enabled again: disabled, it says why instead (EnableUnless).
        button.Tag = tip ?? name;
        ToolTip.SetTip(button, button.Tag);
        ToolTip.SetShowOnDisabled(button, true);
        return button;
    }

    /// <summary>Enables the button, or disables it with <paramref name="reason"/> as its tool tip when there is one.</summary>
    private static void EnableUnless(string? reason, params ReadOnlySpan<Button> buttons)
    {
        foreach (var button in buttons)
        {
            button.IsEnabled = reason is null;
            ToolTip.SetTip(button, reason ?? button.Tag);
        }
    }

    private static TextBlock ToolbarText(string colour) => new()
    {
        [!TextBlock.ForegroundProperty] = DiffPalette.Shown(colour),
        FontSize = 12,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(4, 0),
    };

    private static Border ToolbarSeparator() => new()
    {
        Width = 1,
        Height = 16,
        [!Border.BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Separator)),
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(4, 0),
    };

    /// <summary>A menu item that changes the text size, showing the key that does the same, if one does.</summary>
    private static MenuItem TextSizeItem(string header, char? key, Action act)
    {
        var item = new MenuItem { Header = header };
        if (key is { } chord)
        {
            var name = Keymap.CommandKeyName(chord, Keymap.Current);
            // The gesture is only shown: the window's own keys act. It would name the = key "+", so its text is laid over.
            item.InputGesture = new KeyGesture(chord == '-' ? Key.OemMinus : Key.OemPlus, KeyModifiers.Control);
            // A style beats what the template binds only when it depends on a class.
            item.Classes.Add(NamedKeyClass);
            item.Styles.Add(new Style(x => x.OfType<MenuItem>().Class(NamedKeyClass).Template().OfType<TextBlock>().Name("PART_InputGestureText"))
            {
                Setters = { new Setter(TextBlock.TextProperty, name) },
            });
            AutomationProperties.SetAcceleratorKey(item, name);
        }
        item.Click += (_, _) => act();
        return item;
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
        var choices = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { viewSwitch, SettingsButton } };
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

    /// <summary>Flat at rest; a quiet surface under the pointer; the palette's blue while on. Later styles win.</summary>
    private static void StyleToolbarButtons(Styles styles)
    {
        void Paint(Func<Selector, Selector> state, object background, string foreground) =>
            styles.Add(new Style(x => state(x.Is<Button>()).Template().OfType<ContentPresenter>().Name("PART_ContentPresenter"))
            {
                Setters =
                {
                    new Setter(ContentPresenter.BackgroundProperty, background),
                    new Setter(ContentPresenter.ForegroundProperty, DiffPalette.Shown(foreground)),
                },
            });

        // At rest on the button itself, whose template takes them from it.
        styles.Add(new Style(x => x.Is<Button>())
        {
            Setters = { new Setter(BackgroundProperty, Brushes.Transparent), new Setter(ForegroundProperty, DiffPalette.Shown(nameof(DiffPalette.Text))) },
        });
        Paint(button => button.Class(":pointerover"), DiffPalette.Shown(nameof(DiffPalette.Hover)), nameof(DiffPalette.Text));
        Paint(button => button.Class(":pressed"), DiffPalette.Shown(nameof(DiffPalette.Pressed)), nameof(DiffPalette.Text));
        Paint(button => button.Class(":disabled"), Brushes.Transparent, nameof(DiffPalette.DisabledIcon));
        Paint(button => button.Class(":checked"), DiffPalette.Shown(nameof(DiffPalette.Accent)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":pointerover"), DiffPalette.Shown(nameof(DiffPalette.AccentHover)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":pressed"), DiffPalette.Shown(nameof(DiffPalette.AccentPressed)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":disabled"), DiffPalette.Shown(nameof(DiffPalette.Hover)), nameof(DiffPalette.DisabledIcon));
    }

    /// <summary>The toolbar's counts, and which buttons can act or why not, for the diff on show (none for a placeholder).</summary>
    private void UpdateToolbar()
    {
        var view = _show is not null && View is { IsVisible: true } shown ? shown : null;
        var noDiff = view is null ? NoDiffReason : null;
        var differences = view?.Rows.DifferenceCount ?? 0;
        // Under a note the sides are not aligned, so there is no count to give: the status line says why.
        DifferencesText.Text = view is null || _note is not null ? string.Empty : differences == 1 ? "1 difference" : $"{differences} differences";
        EnableUnless(noDiff ?? _note ?? (differences == 0 ? NoChangesReason : null), PreviousChangeButton, NextChangeButton);

        var files = _show?.Files ?? [];
        var index = _show is { } show ? files.Select(file => file.Path).ToList().IndexOf(show.Path) : -1;
        FilesText.Text = _show is null ? string.Empty : index < 0 ? $"{files.Count} files" : $"{index + 1}/{files.Count} files";
        EnableUnless(noDiff ?? (files.Count < 2 ? OneFileReason : null), PreviousFileButton, NextFileButton);

        EnableUnless(noDiff ?? (_show is { CanOpen: false } closed ? closed.CannotOpenReason ?? CannotOpenReason : null), JumpToSourceButton);

        // A file with one side is one column of changes, and one under a note is plain pairs, whatever is chosen: the
        // buttons keep showing the choice, which applies to the next file.
        var oneSided = Document is { LeftAbsent: true } or { RightAbsent: true };
        var notAligned = _note is null ? null : NotAlignedReason;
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
        _state = _state with
        {
            Mode = UnifiedSwitchButton.IsChecked == true ? DiffMode.Unified : DiffMode.SideBySide,
            CollapseUnchanged = CollapseButton.IsChecked == true,
            Wrap = WrapItem.IsChecked,
        };
        if (View is not null)
        {
            View.Wrap = _state.Wrap;
        }
        ShowRows();
        UpdateToolbar();
        SaveState();
        KeepKeysWorking();
    }

    /// <summary>One part of a switch: pressing it turns it on and the part beside it off; pressing the one already on does nothing.</summary>
    private sealed class SwitchButton : RadioButton
    {
        /// <summary>It looks like a toggle button, not a radio button.</summary>
        protected override Type StyleKeyOverride => typeof(ToggleButton);
    }

    /// <summary>Its child at the right, or nothing when there is no room for all of it: part of a number reads as another number.</summary>
    private sealed class WholeOrHidden : Decorator
    {
        public WholeOrHidden() => ClipToBounds = true;

        protected override Size MeasureOverride(Size availableSize)
        {
            Child!.Measure(Size.Infinity);
            return new Size(Math.Min(Child.DesiredSize.Width, availableSize.Width), Child.DesiredSize.Height);
        }

        protected override Size ArrangeOverride(Size finalSize)
        {
            var width = Child!.DesiredSize.Width;
            // Hidden is out of sight past the edge, not invisible: a screen reader still finds it.
            Child.Arrange(new Rect(width <= finalSize.Width ? finalSize.Width - width : finalSize.Width, 0, width, finalSize.Height));
            return finalSize;
        }
    }
}
