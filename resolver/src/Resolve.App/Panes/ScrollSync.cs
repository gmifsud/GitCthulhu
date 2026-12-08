using Resolve.App.Editor;

namespace Resolve.App.Panes;

/// <summary>Scroll positions as fractional lines, shared by the panes that follow one another through a line map.</summary>
internal static class ScrollSync
{
    private const double ScrollEpsilon = 0.5;

    /// <summary>The top of the viewport as a line number with a fractional part for a partly scrolled line.</summary>
    internal static double FractionalLine(AvaloniaEditSurface surface)
    {
        var line = surface.YToLine(surface.VerticalOffset);
        var height = surface.LineToY(line + 1) - surface.LineToY(line);
        return height <= 0 ? line : line + ((surface.VerticalOffset - surface.LineToY(line)) / height);
    }

    /// <summary>Scrolls <paramref name="surface"/> so the fractional <paramref name="line"/> is at the top, unless it is there already.</summary>
    internal static void Follow(AvaloniaEditSurface surface, double line)
    {
        var whole = (int)Math.Floor(line);
        var target = surface.LineToY(whole) + ((line - whole) * (surface.LineToY(whole + 1) - surface.LineToY(whole)));
        if (Math.Abs(target - surface.VerticalOffset) > ScrollEpsilon)
        {
            surface.ScrollTo(target);
        }
    }
}
