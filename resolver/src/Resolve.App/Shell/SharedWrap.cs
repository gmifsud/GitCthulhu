namespace Resolve.App.Shell;

/// <summary>
/// Wrap is one choice for GitCthulhu's settings and every window. A window used to keep its own; the first time
/// GitCthulhu says the shared one, a window that had wrap on while the setting is off offers its own, once, so the
/// choice made before the setting was there is not lost. After that the window follows.
/// </summary>
internal static class SharedWrap
{
    /// <summary>
    /// What the window shows, and whether it offers its own choice to GitCthulhu, when GitCthulhu says
    /// <paramref name="said"/> to a window that has <paramref name="own"/> and has (or has not) followed before.
    /// </summary>
    internal static (bool Wrap, bool Offer) Follow(bool said, bool own, bool followedBefore) =>
        !followedBefore && own && !said ? (true, true) : (said, false);
}
