using Avalonia.Controls;
using Avalonia.Markup.Xaml.MarkupExtensions;
using Avalonia.Media;

namespace Resolve.App.Shell;

/// <summary>
/// The size and the font of everything that is not code: toolbars, lists, headers, the status line, the menus. GitCthulhu says it
/// with its settings (its interface text size); a window that was told nothing keeps <see cref="DefaultSize"/>. The
/// theme's controls take their size from one of its resources, so <see cref="Lay"/> lays that resource over in the
/// window, as <see cref="WindowTheme"/> does the accent. The quieter texts are a step or two smaller, whatever the size.
/// </summary>
internal static class UiText
{
    /// <summary>The theme's own size, and GitCthulhu's default.</summary>
    internal const double DefaultSize = 14;

    internal const double MinSize = 6, MaxSize = 24;

    /// <summary>Where the theme's controls (buttons, menu items, list items, text boxes) look for their size.</summary>
    private const string ThemeKey = "ControlContentThemeFontSize";

    private const string LabelKey = "ResolveUiLabelSize";
    private const string SmallKey = "ResolveUiSmallSize";

    /// <summary>One step under the size: a title.</summary>
    internal static DynamicResourceExtension Label => new(LabelKey);

    /// <summary>Two steps under the size: a header, a count, a note.</summary>
    internal static DynamicResourceExtension Small => new(SmallKey);

    /// <summary>The size a window draws its interface at for what GitCthulhu said: nothing, or zero, is the default.</summary>
    internal static double SizeFor(int? said) => said is > 0 ? Math.Clamp(said.Value, MinSize, MaxSize) : DefaultSize;

    /// <summary>
    /// Lays the size wherever <paramref name="window"/>'s controls look for one, and for the gear's menu, which finds
    /// the resources of the button it opens from (<paramref name="menuOwner"/>, when the window has one).
    /// </summary>
    /// <param name="font">GitCthulhu's interface font; nothing said is the theme's own.</param>
    internal static void Lay(Window window, IResourceDictionary? menuOwner, int? said, string? font = null)
    {
        var size = SizeFor(said);
        window.FontSize = size;
        // The theme's font after the one said: a family that is not installed here falls through to it.
        window.FontFamily = string.IsNullOrWhiteSpace(font) ? FontFamily.Default : new FontFamily($"{font.Trim()}, {FontFamily.Default.Name}");
        LayInto(window.Resources, size);
        if (menuOwner is not null)
        {
            LayInto(menuOwner, size);
        }
    }

    private static void LayInto(IResourceDictionary resources, double size)
    {
        resources[ThemeKey] = size;
        resources[LabelKey] = Math.Max(size - 1, MinSize);
        resources[SmallKey] = Math.Max(size - 2, MinSize);
    }
}
