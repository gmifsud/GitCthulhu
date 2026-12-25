using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Styling;
using Resolve.App.Diff;
using Resolve.App.Editor;

namespace Resolve.App.Shell;

/// <summary>The palette over the system accent (<see cref="WindowTheme"/>), and GitCthulhu's colours.</summary>
public sealed partial class DiffWindow
{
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
    }

    /// <summary>Lays the palette, as it is now, wherever this window's controls look for a colour.</summary>
    private void LayPalette() => WindowTheme.Lay(this, SettingsButton.Resources);
}
