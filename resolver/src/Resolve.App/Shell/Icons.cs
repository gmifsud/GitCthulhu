using Avalonia.Controls;
using Avalonia.Controls.Documents;
using Avalonia.Controls.Shapes;
using Avalonia.Media;

namespace Resolve.App.Shell;

/// <summary>The diff window's icons: shapes it draws itself, on a 16 by 16 grid, with no icon font.</summary>
internal static class Icons
{
    /// <summary>A closed padlock: a body with a shackle over it.</summary>
    public static Geometry Lock => Geometry.Parse("M3,7 H4 V5 A4,4 0 0 1 12,5 V7 H13 V15 H3 Z M6,7 H10 V5 A2,2 0 0 0 6,5 Z");

    /// <summary><paramref name="shape"/> fitted in a square of <paramref name="size"/>, filled with the text colour around it.</summary>
    public static Control Of(Geometry shape, double size)
    {
        var icon = new Avalonia.Controls.Shapes.Path { Data = shape, Width = size, Height = size, Stretch = Stretch.Uniform };
        icon[!Shape.FillProperty] = icon[!TextElement.ForegroundProperty];
        return icon;
    }
}
