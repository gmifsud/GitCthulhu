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

namespace Resolve.App.Shell;

/// <summary>
/// What the toolbars of the diff window and the Outgoing window are made of: flat icon buttons, each with a name and a
/// tool tip that says why while it is disabled; texts; separators; the text size items of the gear's menu; the switch.
/// </summary>
internal static class ToolbarParts
{
    internal const double ToolbarButtonWidth = 26;
    internal const double ToolbarButtonHeight = 24;

    // Why a button cannot be pressed, for its tool tip.
    internal const string NoDiffReason = "No diff on show";
    internal const string NoChangesReason = "No changes in this file";
    internal const string OneFileReason = "Only one file";
    internal const string OneSideReason = "This file has only one side";
    internal const string NoUnchangedReason = "This file has no unchanged lines";
    internal const string NotAlignedReason = "The two sides could not be lined up";
    /// <summary>For a file GitCthulhu says cannot be opened, without saying why.</summary>
    internal const string CannotOpenReason = "This file cannot be opened";

    internal const string NamedKeyClass = "named-key";

    /// <summary>Gives a button its icon, its size, its name and its tool tip (the name when null), which shows while disabled too.</summary>
    internal static T ToolbarControl<T>(T button, Geometry icon, string name, string? tip = null) where T : Button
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
    internal static void EnableUnless(string? reason, params ReadOnlySpan<Button> buttons)
    {
        foreach (var button in buttons)
        {
            button.IsEnabled = reason is null;
            ToolTip.SetTip(button, reason ?? button.Tag);
        }
    }

    internal static TextBlock ToolbarText(string colour) => new()
    {
        [!TextBlock.ForegroundProperty] = DiffPalette.Shown(colour),
        [!TextBlock.FontSizeProperty] = UiText.Small,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(4, 0),
    };

    internal static Border ToolbarSeparator() => new()
    {
        Width = 1,
        Height = 16,
        [!Border.BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Separator)),
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(4, 0),
    };

    internal const string SmallerTextName = "Smaller text";
    internal const string LargerTextName = "Larger text";
    /// <summary>What the collapse toggle says under the pointer: off, it is how the whole file is shown.</summary>
    internal const string CollapseTip = "Fold unchanged lines. Off, every line of the file shows";

    /// <summary>The tool tip of a text size button: its name and the key that does the same.</summary>
    internal static string TextSizeTip(string name, char key) => $"{name} ({Keymap.CommandKeyName(key, Keymap.Current)}, or Ctrl and the wheel)";

    /// <summary>A menu item that changes the text size, showing the key that does the same, if one does.</summary>
    internal static MenuItem TextSizeItem(string header, char? key, Action act)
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

    /// <summary>Flat at rest; a quiet surface under the pointer; the palette's blue while on. Later styles win.</summary>
    internal static void StyleToolbarButtons(Styles styles)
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
            Setters = { new Setter(TemplatedControl.BackgroundProperty, Brushes.Transparent), new Setter(TemplatedControl.ForegroundProperty, DiffPalette.Shown(nameof(DiffPalette.Text))) },
        });
        Paint(button => button.Class(":pointerover"), DiffPalette.Shown(nameof(DiffPalette.Hover)), nameof(DiffPalette.Text));
        Paint(button => button.Class(":pressed"), DiffPalette.Shown(nameof(DiffPalette.Pressed)), nameof(DiffPalette.Text));
        Paint(button => button.Class(":disabled"), Brushes.Transparent, nameof(DiffPalette.DisabledIcon));
        Paint(button => button.Class(":checked"), DiffPalette.Shown(nameof(DiffPalette.Accent)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":pointerover"), DiffPalette.Shown(nameof(DiffPalette.AccentHover)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":pressed"), DiffPalette.Shown(nameof(DiffPalette.AccentPressed)), nameof(DiffPalette.OnAccent));
        Paint(button => button.Class(":checked").Class(":disabled"), DiffPalette.Shown(nameof(DiffPalette.Hover)), nameof(DiffPalette.DisabledIcon));
    }

    /// <summary>One part of a switch: pressing it turns it on and the part beside it off; pressing the one already on does nothing.</summary>
    internal sealed class SwitchButton : RadioButton
    {
        /// <summary>It looks like a toggle button, not a radio button.</summary>
        protected override Type StyleKeyOverride => typeof(ToggleButton);
    }

    /// <summary>Its child at the right, or nothing when there is no room for all of it: part of a number reads as another number.</summary>
    internal sealed class WholeOrHidden : Decorator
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
