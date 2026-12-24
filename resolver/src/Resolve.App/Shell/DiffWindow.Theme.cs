using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Styling;
using Resolve.App.Diff;
using Resolve.App.Editor;

namespace Resolve.App.Shell;

/// <summary>
/// The palette in place of the system accent. Fluent draws checked toggles and boxes, focused text boxes, selected
/// items and more in the accent, which Windows supplies (red on some machines). This window lays every one of the
/// theme's accent brushes over with a palette colour in its own resources, so no control in it, one added later
/// included, takes the accent. Each theme brush is replaced, not the accent colour itself: a theme brush finds the
/// accent where the theme is, never in this window. The merge window keeps the accent.
/// </summary>
public sealed partial class DiffWindow
{
    /// <summary>The theme's brushes drawn in the accent at rest: a checked, selected or focused fill.</summary>
    private static readonly string[] AccentKeys =
    [
        "AccentButtonBackground",
        "CalendarDatePickerBackgroundFocused",
        "CalendarViewSelectedBorderBrush",
        "CalendarViewSelectedHoverBorderBrush",
        "CalendarViewSelectedPressedBorderBrush",
        "CheckBoxCheckBackgroundFillChecked",
        "CheckBoxCheckBackgroundFillIndeterminate",
        "CheckBoxCheckBackgroundStrokeIndeterminate",
        "ComboBoxBackgroundUnfocused",
        "ComboBoxItemBackgroundSelected",
        "ComboBoxItemBackgroundSelectedPointerOver",
        "ComboBoxItemBackgroundSelectedPressed",
        "DatePickerFlyoutPresenterHighlightFill",
        "RadioButtonOuterEllipseCheckedFill",
        "RadioButtonOuterEllipseCheckedStroke",
        "SliderThumbBackground",
        "SliderTrackValueFill",
        "SliderTrackValueFillPointerOver",
        "SliderTrackValueFillPressed",
        "SplitButtonBackgroundChecked",
        "SystemControlBackgroundAccentBrush",
        "SystemControlDisabledAccentBrush",
        "SystemControlHighlightAccent2RevealBackgroundBrush",
        "SystemControlHighlightAccent3RevealBackgroundBrush",
        "SystemControlHighlightAccentBrush",
        "SystemControlHighlightAccentRevealBackgroundBrush",
        "SystemControlHighlightAltAccentBrush",
        "SystemControlHighlightAltListAccentHighBrush",
        "SystemControlHighlightAltListAccentLowBrush",
        "SystemControlHighlightAltListAccentMediumBrush",
        "SystemControlHighlightListAccentHighBrush",
        "SystemControlHighlightListAccentLowBrush",
        "SystemControlHighlightListAccentMediumBrush",
        "TabItemHeaderSelectedPipeFill",
        "TableViewRowBackgroundSelected",
        "TableViewRowBackgroundSelectedPointerOver",
        "TableViewRowBackgroundSelectedPressed",
        "TextControlButtonBackgroundPressed",
        "TextControlSelectionHighlightColor",
        "TimePickerFlyoutPresenterHighlightFill",
        "ToggleButtonBackgroundChecked",
        "ToggleSwitchFillOn",
        "TreeViewItemBackgroundSelected",
        "TreeViewItemBackgroundSelectedPointerOver",
    ];

    /// <summary>The same fills under the pointer.</summary>
    private static readonly string[] AccentHoverKeys =
    [
        "AccentButtonBackgroundPointerOver",
        "CheckBoxCheckBackgroundFillCheckedPointerOver",
        "CheckBoxCheckBackgroundFillIndeterminatePointerOver",
        "CheckBoxCheckBackgroundStrokeCheckedPointerOver",
        "CheckBoxCheckBackgroundStrokeIndeterminatePointerOver",
        "RadioButtonOuterEllipseCheckedFillPointerOver",
        "RadioButtonOuterEllipseCheckedStrokePointerOver",
        "SliderThumbBackgroundPointerOver",
        "SplitButtonBackgroundCheckedPointerOver",
        "ToggleButtonBackgroundCheckedPointerOver",
        "ToggleSwitchFillOnPointerOver",
        "ToggleSwitchStrokeOnPointerOver",
    ];

    /// <summary>The same fills pressed; a checked toggle's is not the accent in the theme, but is laid over to match.</summary>
    private static readonly string[] AccentPressedKeys =
    [
        "AccentButtonBackgroundPressed",
        "CheckBoxCheckBackgroundFillCheckedPressed",
        "CheckBoxCheckBackgroundFillIndeterminatePressed",
        "CheckBoxCheckBackgroundStrokeCheckedPressed",
        "CheckBoxCheckBackgroundStrokeIndeterminatePressed",
        "RadioButtonOuterEllipseCheckedFillPressed",
        "RadioButtonOuterEllipseCheckedStrokePressed",
        "SliderThumbBackgroundPressed",
        "SplitButtonBackgroundCheckedPressed",
        "ToggleButtonBackgroundCheckedPressed",
        "ToggleSwitchFillOnPressed",
        "ToggleSwitchStrokeOnPressed",
    ];

    /// <summary>The accent as a line on the background: a focused box's border, a focus ring.</summary>
    private static readonly string[] FocusBorderKeys =
    [
        "SystemControlRevealFocusVisualBrush",
        "TextControlBorderBrushFocused",
    ];

    /// <summary>The accent as text on the background: links, a text box button under the pointer.</summary>
    private static readonly string[] AccentTextKeys =
    [
        "HyperlinkButtonForeground",
        "HyperlinkButtonForegroundPointerOver",
        "HyperlinkButtonForegroundPressed",
        "SystemControlForegroundAccentBrush",
        "SystemControlHyperlinkTextBrush",
        "TextControlButtonForegroundPointerOver",
    ];

    /// <summary>
    /// The accent colour and its shades, for a template that takes the colour itself: the palette's blues, from the
    /// pressed fill (dark) to accent text (light).
    /// </summary>
    private static (string Key, IBrush Shade)[] AccentColours =>
    [
        ("SystemAccentColor", DiffPalette.Accent),
        ("SystemAccentColorDark1", DiffPalette.AccentPressed),
        ("SystemAccentColorDark2", DiffPalette.AccentPressed),
        ("SystemAccentColorDark3", DiffPalette.AccentPressed),
        ("SystemAccentColorLight1", DiffPalette.AccentHover),
        ("SystemAccentColorLight2", DiffPalette.FocusBorder),
        ("SystemAccentColorLight3", DiffPalette.AccentText),
    ];

    /// <summary>
    /// The gear's menu in the palette: its surface and border, and its items at rest, under the pointer and pressed. The
    /// menu opens in a pop-up of its own, which still finds the resources of the button it opens from.
    /// </summary>
    private static void LayPaletteOverMenu(IResourceDictionary resources)
    {
        resources["MenuFlyoutPresenterBackground"] = DiffPalette.Gutter;
        resources["MenuFlyoutPresenterBorderBrush"] = DiffPalette.Separator;
        foreach (var state in new[] { string.Empty, "PointerOver", "Pressed" })
        {
            resources["MenuFlyoutItemForeground" + state] = DiffPalette.Text;
            resources["MenuFlyoutItemKeyboardAcceleratorTextForeground" + state] = DiffPalette.DimText;
        }
        resources["MenuFlyoutItemBackgroundPointerOver"] = DiffPalette.Hover;
        resources["MenuFlyoutItemBackgroundPressed"] = DiffPalette.Pressed;
    }

    /// <summary>GitCthulhu's theme, or null for the dark colours: what is on show changes at once and keeps its place.</summary>
    private void SetColours(IReadOnlyDictionary<string, string>? colours)
    {
        if (!DiffPalette.Use(colours))
        {
            return;
        }
        LayPalette();
        if (_show is { } show && Document is { } document)
        {
            _colours = RowHighlighter.For(show.Path, document);
            ShowRows();
        }
    }

    /// <summary>Lays the palette, as it is now, wherever this window's controls look for a colour.</summary>
    private void LayPalette()
    {
        // What the palette does not colour is the theme's: its light one on a light background.
        var background = DiffPalette.Colour(DiffPalette.EditorBackground).ToHsl();
        RequestedThemeVariant = background.L > 0.5 ? ThemeVariant.Light : ThemeVariant.Dark;
        DiffPalette.LayInto(Resources);
        LayPaletteOverAccent();
        LayPaletteOverMenu(SettingsButton.Resources);
    }

    /// <summary>Lays the palette over the theme's accent in this window's resources.</summary>
    private void LayPaletteOverAccent()
    {
        foreach (var (keys, brush) in new[]
        {
            (AccentKeys, DiffPalette.Accent),
            (AccentHoverKeys, DiffPalette.AccentHover),
            (AccentPressedKeys, DiffPalette.AccentPressed),
            (FocusBorderKeys, DiffPalette.FocusBorder),
            (AccentTextKeys, DiffPalette.AccentText),
        })
        {
            foreach (var key in keys)
            {
                Resources[key] = brush;
            }
        }
        foreach (var (key, shade) in AccentColours)
        {
            Resources[key] = DiffPalette.Colour(shade);
        }
    }
}
