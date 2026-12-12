using Avalonia;
using Avalonia.Controls;
using Avalonia.Markup.Xaml.Styling;
using Avalonia.Media;
using Avalonia.Themes.Fluent;

namespace Resolve.App.Tests.Support;

/// <summary>
/// The application's accent, every shade of it, set to one colour (as a red Windows accent supplies it) until
/// disposed; then the application's resources are as they were.
/// </summary>
internal sealed class AppAccent : IDisposable
{
    internal static readonly string[] Keys =
    [
        "SystemAccentColor",
        "SystemAccentColorDark1",
        "SystemAccentColorDark2",
        "SystemAccentColorDark3",
        "SystemAccentColorLight1",
        "SystemAccentColorLight2",
        "SystemAccentColorLight3",
    ];

    private readonly Dictionary<string, object?> _before = [];
    private readonly HashSet<string> _absent = [];

    public AppAccent(Color colour)
    {
        var resources = Application.Current!.Resources;
        foreach (var key in Keys)
        {
            if (resources.TryGetValue(key, out var value))
            {
                _before[key] = value;
            }
            else
            {
                _absent.Add(key);
            }
            resources[key] = colour;
        }
    }

    public void Dispose()
    {
        var resources = Application.Current!.Resources;
        foreach (var key in _absent)
        {
            resources.Remove(key);
        }
        foreach (var (key, value) in _before)
        {
            resources[key] = value;
        }
    }

    /// <summary>Every string key the Fluent theme defines, in every theme variant, and the accent's own.</summary>
    internal static IReadOnlyCollection<string> ThemeKeys()
    {
        var keys = new HashSet<string>(Keys);
        Collect(Application.Current!.Styles.OfType<FluentTheme>().Single().Resources, keys);
        return keys;
    }

    private static void Collect(IResourceProvider? provider, HashSet<string> keys)
    {
        switch (provider)
        {
            case ResourceDictionary dictionary:
                keys.UnionWith(dictionary.Keys.OfType<string>());
                foreach (var merged in dictionary.MergedDictionaries)
                {
                    Collect(merged, keys);
                }
                foreach (var variant in dictionary.ThemeDictionaries.Values)
                {
                    Collect(variant, keys);
                }
                break;
            case ResourceInclude include:
                Collect(include.Loaded, keys);
                break;
        }
    }
}
