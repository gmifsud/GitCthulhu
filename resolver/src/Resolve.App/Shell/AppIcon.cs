using Avalonia.Controls;
using Avalonia.Platform;

namespace Resolve.App.Shell;

/// <summary>GitCthulhu's own icon, so its diff window is known as part of it in the title bar and the taskbar.</summary>
internal static class AppIcon
{
    /// <summary>Linked into this assembly from <c>app/assets/git_cthulhu.ico</c>, the file GitCthulhu is built with.</summary>
    internal static readonly Uri Uri = new("avares://cthulhu-resolve/Assets/git_cthulhu.ico");

    internal static WindowIcon Load()
    {
        using var stream = AssetLoader.Open(Uri);
        return new WindowIcon(stream);
    }
}
