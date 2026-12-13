using Avalonia.Controls;
using Avalonia.Controls.Documents;
using Avalonia.Controls.Shapes;
using Avalonia.Media;

namespace Resolve.App.Shell;

/// <summary>The diff window's icons: shapes it draws itself, on a 16 by 16 grid, with no icon font.</summary>
internal static class Icons
{
    private const double GridSize = 16;

    /// <summary>A closed padlock: a body with a shackle over it.</summary>
    public static Geometry Lock => Geometry.Parse("M3,7 H4 V5 A4,4 0 0 1 12,5 V7 H13 V15 H3 Z M6,7 H10 V5 A2,2 0 0 0 6,5 Z");

    // The toolbar's, drawn as lines. Straight ones run through the middle of a pixel, so they are sharp at the default scale.
    public static Geometry ArrowUp => Geometry.Parse("M7.5,13 V3 M3.5,7 L7.5,3 L11.5,7");

    public static Geometry ArrowDown => Geometry.Parse("M7.5,3 V13 M3.5,9 L7.5,13 L11.5,9");

    public static Geometry ArrowLeft => Geometry.Parse("M13,7.5 H3 M7,3.5 L3,7.5 L7,11.5");

    public static Geometry ArrowRight => Geometry.Parse("M3,7.5 H13 M9,3.5 L13,7.5 L9,11.5");

    /// <summary>A pencil, its point at the lower left.</summary>
    public static Geometry Pencil => Geometry.Parse("M2.5,13.5 L3.3,10.1 L10.6,2.8 L13.2,5.4 L5.9,12.7 Z M8.8,4.6 L11.4,7.2");

    /// <summary>Two chevrons that close on each other.</summary>
    public static Geometry Collapse => Geometry.Parse("M4,2.5 L7.5,6 L11,2.5 M4,12.5 L7.5,9 L11,12.5");

    /// <summary>A pane split in two columns.</summary>
    public static Geometry SideBySide => Geometry.Parse("M2.5,3.5 H12.5 V12.5 H2.5 Z M7.5,3.5 V12.5");

    /// <summary>A pane of one column.</summary>
    public static Geometry Unified => Geometry.Parse("M2.5,3.5 H12.5 V12.5 H2.5 Z");

    /// <summary>A cog of eight teeth with a round hole.</summary>
    public static Geometry Gear => Geometry.Parse(
        "M6.4,3 L6.6,1.6 L8.4,1.6 L8.6,3 L9.8,3.5 L11.1,2.7 L12.3,3.9 L11.5,5.2 L12,6.4 L13.4,6.6 L13.4,8.4 L12,8.6 "
        + "L11.5,9.8 L12.3,11.1 L11.1,12.3 L9.8,11.5 L8.6,12 L8.4,13.4 L6.6,13.4 L6.4,12 L5.2,11.5 L3.9,12.3 L2.7,11.1 "
        + "L3.5,9.8 L3,8.6 L1.6,8.4 L1.6,6.6 L3,6.4 L3.5,5.2 L2.7,3.9 L3.9,2.7 L5.2,3.5 Z "
        + "M5.5,7.5 A2,2 0 1 1 9.5,7.5 A2,2 0 1 1 5.5,7.5 Z");

    /// <summary><paramref name="shape"/> drawn as lines at its own size on the grid, in the text colour around it.</summary>
    public static Control Line(Geometry shape)
    {
        var icon = new Avalonia.Controls.Shapes.Path
        {
            Data = shape,
            Width = GridSize,
            Height = GridSize,
            StrokeThickness = 1.1,
            StrokeLineCap = PenLineCap.Round,
            StrokeJoin = PenLineJoin.Round,
        };
        icon[!Shape.StrokeProperty] = icon[!TextElement.ForegroundProperty];
        return icon;
    }

    /// <summary><paramref name="shape"/> fitted in a square of <paramref name="size"/>, filled with the text colour around it.</summary>
    public static Control Of(Geometry shape, double size)
    {
        var icon = new Avalonia.Controls.Shapes.Path { Data = shape, Width = size, Height = size, Stretch = Stretch.Uniform };
        icon[!Shape.FillProperty] = icon[!TextElement.ForegroundProperty];
        return icon;
    }
}
