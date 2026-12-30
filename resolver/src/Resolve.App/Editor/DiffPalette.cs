using System.Runtime.CompilerServices;
using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Markup.Xaml.MarkupExtensions;
using Avalonia.Media;
using Avalonia.Media.Immutable;

namespace Resolve.App.Editor;

/// <summary>
/// The diff window's colours: JetBrains-like dark ones, or those of the theme GitCthulhu sends (<see cref="Use"/>). Only
/// the diff window uses them: the merge window keeps its own look. Brushes are immutable (spike S1 finding 5), so a
/// theme brings new ones: drawing asks here each time, and a control takes one by <see cref="Shown"/>, which follows.
/// </summary>
internal static class DiffPalette
{
    /// <summary>What a colour not sent is, and every colour until a theme is.</summary>
    private static readonly Dictionary<string, IBrush> Dark = new()
    {
        [nameof(EditorBackground)] = Brush("#1E1F22"),
        [nameof(Gutter)] = Brush("#2B2D30"),
        [nameof(FileList)] = Brush("#2B2B2B"),
        [nameof(Text)] = Brush("#BCBEC4"),
        [nameof(DimText)] = Brush("#9DA0A8"),
        [nameof(LineNumber)] = Brush("#4B5059"),
        [nameof(ChangedLineNumber)] = Brush("#A1A3AB"),
        [nameof(AddedLine)] = Brush("#294436"),
        [nameof(ChangedLine)] = Brush("#2A3A55"),
        [nameof(RemovedLine)] = Brush("#4A2B2E"),
        [nameof(DiffAddedLine)] = Brush("#3F6C44"),
        [nameof(DiffRemovedLine)] = Brush("#7F4644"),
        [nameof(AddedWord)] = Brush("#3E6B4B"),
        [nameof(ChangedWord)] = Brush("#3D5A8A"),
        [nameof(RemovedWord)] = Brush("#6E373C"),
        [nameof(AddedMark)] = Brush("#5FB865"),
        [nameof(ChangedMark)] = Brush("#5A8DD6"),
        [nameof(RemovedMark)] = Brush("#E06C66"),
        [nameof(Filler)] = Brush("#25262A"),
        [nameof(FoldRow)] = Brush("#2B2D30"),
        [nameof(CurrentRow)] = Brush("#26282E"),
        [nameof(CurrentRowOutline)] = Brush("#45484F"),
        [nameof(Selection)] = Brush("#214283"),
        [nameof(FindMatch)] = Brush("#32593D"),
        [nameof(FindCurrent)] = Brush("#5E4A16"),
        [nameof(Accent)] = Brush("#214283"),
        [nameof(AccentHover)] = Brush("#2A53A3"),
        [nameof(AccentPressed)] = Brush("#1A356B"),
        [nameof(FocusBorder)] = Brush("#3574F0"),
        [nameof(AccentText)] = Brush("#589DF6"),
        [nameof(OnAccent)] = Brush("#FFFFFF"),
        [nameof(Hover)] = Brush("#393B40"),
        [nameof(Pressed)] = Brush("#45484F"),
        [nameof(Separator)] = Brush("#45484F"),
        [nameof(DisabledIcon)] = Brush("#868A91"),
        [nameof(Keyword)] = Brush("#CF8E6D"),
        [nameof(StringLiteral)] = Brush("#6AAB73"),
        [nameof(Comment)] = Brush("#7A7E85"),
        [nameof(Number)] = Brush("#2AACB8"),
        [nameof(Preprocessor)] = Brush("#B3AE60"),
        [nameof(MethodCall)] = Brush("#56A8F5"),
        [nameof(FieldName)] = Brush("#C77DBB"),
        [nameof(TagName)] = Brush("#D5B778"),
        [nameof(AttributeName)] = Brush("#BABABA"),
        [nameof(TypeName)] = Brush("#5FBFB0"),
        [nameof(Variable)] = Brush("#BCBEC4"),
        [nameof(Constant)] = Brush("#C77DBB"),
        [nameof(Operator)] = Brush("#BCBEC4"),
        [nameof(Punctuation)] = Brush("#BCBEC4"),
    };

    /// <summary>Each colour's name on the wire, such as "editor_background", to its name here.</summary>
    private static readonly Dictionary<string, string> Sent =
        Dark.Keys.ToDictionary(JsonNamingPolicy.SnakeCaseLower.ConvertName, name => name, StringComparer.Ordinal);

    private static Dictionary<string, IBrush> _now = Dark;

    internal static IBrush EditorBackground => Of();
    internal static IBrush Gutter => Of();
    internal static IBrush FileList => Of();
    internal static IBrush Text => Of();
    // Text beside what matters more: a header's path. Above 4.5:1 on the gutter, which the headers lie on.
    internal static IBrush DimText => Of();
    internal static IBrush LineNumber => Of();
    internal static IBrush ChangedLineNumber => Of();
    internal static IBrush AddedLine => Of();
    internal static IBrush ChangedLine => Of();
    internal static IBrush RemovedLine => Of();
    // Behind an added and a removed line of a diff: the colour and strength chosen under Settings, stronger than the
    // merge window's washes above. Code on one is drawn through OnWash, so a red word reads on a red line.
    internal static IBrush DiffAddedLine => Of();
    internal static IBrush DiffRemovedLine => Of();
    internal static IBrush AddedWord => Of();
    internal static IBrush ChangedWord => Of();
    internal static IBrush RemovedWord => Of();
    // The change-mark bar's marks: the line washes are too dark to see at two pixels on the editor background.
    internal static IBrush AddedMark => Of();
    internal static IBrush ChangedMark => Of();
    internal static IBrush RemovedMark => Of();
    // The row view's surfaces: a side with no line on that row, a fold row, the current row, selected text and find matches.
    internal static IBrush Filler => Of();
    internal static IBrush FoldRow => Of();
    internal static IBrush CurrentRow => Of();
    // The current row's outline, drawn over the tints so a tinted current row still shows.
    internal static IBrush CurrentRowOutline => Of();
    internal static IBrush Selection => Of();
    internal static IBrush FindMatch => Of();
    // The match find went to: another hue than the others, no lighter, so every syntax colour reads on it as well.
    internal static IBrush FindCurrent => Of();
    // In place of the system accent (WindowTheme.cs): a checked toggle's or box's fill, at rest, under the pointer
    // and pressed (the selection's blue; white text on each is above 4.5:1), a focused box's border, and accent text.
    internal static IBrush Accent => Of();
    internal static IBrush AccentHover => Of();
    internal static IBrush AccentPressed => Of();
    internal static IBrush FocusBorder => Of();
    internal static IBrush AccentText => Of();
    // An icon on the accent, at rest, under the pointer or pressed.
    internal static IBrush OnAccent => Of();
    // A quiet surface under the pointer (the file list's splitter, a toolbar button, a menu item), and pressed.
    internal static IBrush Hover => Of();
    internal static IBrush Pressed => Of();
    // A thin line between things: the toolbar's groups, the switch's and the menu's border.
    internal static IBrush Separator => Of();
    // An icon that cannot be pressed now: dimmer than the text, and still above 3:1 on every surface it lies on.
    internal static IBrush DisabledIcon => Of();

    private static IBrush Keyword => Of();
    private static IBrush StringLiteral => Of();
    private static IBrush Comment => Of();
    private static IBrush Number => Of();
    private static IBrush Preprocessor => Of();
    private static IBrush MethodCall => Of();
    private static IBrush FieldName => Of();
    private static IBrush TagName => Of();
    private static IBrush AttributeName => Of();
    // Kinds of word only GitCthulhu's colouring tells apart: the window's own highlighting has none of them.
    private static IBrush TypeName => Of();
    private static IBrush Variable => Of();
    private static IBrush Constant => Of();
    private static IBrush Operator => Of();
    private static IBrush Punctuation => Of();

    /// <summary>Goes up with every change of the colours, for what keeps them.</summary>
    internal static int Version { get; private set; }

    /// <summary>The names <see cref="Use"/> knows.</summary>
    internal static IReadOnlyCollection<string> Names => Sent.Keys;

    /// <summary>
    /// Takes a theme's colours by their wire names, or the dark ones for null. A name not known, or a colour that is
    /// none, is passed over. False when nothing changed.
    /// </summary>
    internal static bool Use(IReadOnlyDictionary<string, string>? colours)
    {
        var next = new Dictionary<string, IBrush>(Dark);
        foreach (var (sent, value) in colours ?? new Dictionary<string, string>())
        {
            if (Sent.TryGetValue(sent, out var name) && Color.TryParse(value, out var colour))
            {
                next[name] = new ImmutableSolidColorBrush(colour);
            }
        }
        if (next.All(entry => Colour(entry.Value) == Colour(_now[entry.Key])))
        {
            return false;
        }
        _now = next;
        Lifted.Clear();
        Version++;
        return true;
    }

    /// <summary>The colour <paramref name="name"/> (<c>nameof</c> one of the above) for a control: it follows the theme.</summary>
    internal static DynamicResourceExtension Shown(string name) => new(ResourceKey(name));

    /// <summary>Puts every colour where <see cref="Shown"/> finds it.</summary>
    internal static void LayInto(IResourceDictionary resources)
    {
        foreach (var (name, brush) in _now)
        {
            resources[ResourceKey(name)] = brush;
        }
    }

    internal static Color Colour(IBrush brush) => ((ISolidColorBrush)brush).Color;

    private static readonly Dictionary<(Color Ink, Color Wash, double Least), IBrush> Lifted = [];

    /// <summary>
    /// <paramref name="ink"/> as it is drawn on <paramref name="wash"/>: itself where its contrast there is
    /// <paramref name="least"/> or more, else the nearest shade towards white or black (whichever reads better on the
    /// wash) that has it. As GitCthulhu's own Diff pane shades its colours.
    /// </summary>
    internal static IBrush OnWash(IBrush ink, IBrush wash, double least)
    {
        var key = (Colour(ink), Colour(wash), least);
        if (!Lifted.TryGetValue(key, out var lifted))
        {
            var end = Contrast(Colors.Black, key.Item2) >= Contrast(Colors.White, key.Item2) ? Colors.Black : Colors.White;
            var shade = end;
            for (var step = 0; step <= LiftSteps; step++)
            {
                var part = step / (double)LiftSteps;
                var tried = Color.FromRgb(Mixed(key.Item1.R, end.R, part), Mixed(key.Item1.G, end.G, part), Mixed(key.Item1.B, end.B, part));
                if (Contrast(tried, key.Item2) >= least)
                {
                    shade = tried;
                    break;
                }
            }

            lifted = shade == key.Item1 ? ink : new ImmutableSolidColorBrush(shade);
            Lifted[key] = lifted;
        }

        return lifted;
    }

    private const int LiftSteps = 50;

    private static byte Mixed(byte from, byte to, double part) => (byte)Math.Round(from + ((to - from) * part));

    /// <summary>The WCAG contrast of two colours, 1 to 21.</summary>
    internal static double Contrast(Color one, Color other)
    {
        var (light, dark) = (Math.Max(Luminance(one), Luminance(other)), Math.Min(Luminance(one), Luminance(other)));
        return (light + 0.05) / (dark + 0.05);
    }

    private static double Luminance(Color colour)
    {
        static double Linear(byte channel)
        {
            var value = channel / 255.0;
            return value <= 0.04045 ? value / 12.92 : Math.Pow((value + 0.055) / 1.055, 2.4);
        }

        return (0.2126 * Linear(colour.R)) + (0.7152 * Linear(colour.G)) + (0.0722 * Linear(colour.B));
    }

    private static string ResourceKey(string name) => "Diff" + name;

    private static IBrush Of([CallerMemberName] string name = "") => _now[name];

    /// <summary>
    /// The syntax colour for a highlighting colour's name, or null for none: the text then takes the editor's own
    /// colour, because the definitions' other colours were chosen for a light background and do not read on this one.
    /// Any name containing "Keyword" (in any case, so "JavaScriptKeyWords" too) is a keyword, and so are C#'s keyword
    /// groups named otherwise (Visibility, Modifiers, …) and Json's literals; any starting with "Heading" (Markdown's)
    /// is drawn as one. Any name containing "Comment" (C#'s DocComment too) is a comment. The XML names are
    /// AvaloniaEdit 12's XML-Mode.xshd's; FieldName is its Json.xshd's.
    /// </summary>
    internal static Color? SyntaxColourFor(string? name) => name switch
    {
        null => null,
        "String" or "Char" or "Character" or "Regex" or "AttributeValue" => Colour(StringLiteral),
        "Number" or "NumberLiteral" or "Digits" => Colour(Number),
        "Preprocessor" => Colour(Preprocessor),
        "MethodCall" or "MethodName" => Colour(MethodCall),
        "Visibility" or "Modifiers" or "ParameterModifiers" or "ThisOrBaseReference" or "TrueFalse" or "GetSetAddRemove" or "Null" or "Bool" => Colour(Keyword),
        "FieldName" => Colour(FieldName),
        "XmlTag" => Colour(TagName),
        "AttributeName" => Colour(AttributeName),
        _ when name.Contains("Comment", StringComparison.OrdinalIgnoreCase) => Colour(Comment),
        _ when name.StartsWith("Heading", StringComparison.Ordinal) => Colour(Keyword),
        _ when name.Contains("Keyword", StringComparison.OrdinalIgnoreCase) => Colour(Keyword),
        _ => null,
    };

    /// <summary>The syntax colours, by the names they are sent under.</summary>
    private static readonly HashSet<string> SyntaxNames =
    [
        nameof(Keyword), nameof(StringLiteral), nameof(Comment), nameof(Number), nameof(Preprocessor),
        nameof(MethodCall), nameof(FieldName), nameof(TagName), nameof(AttributeName),
        nameof(TypeName), nameof(Variable), nameof(Constant), nameof(Operator), nameof(Punctuation),
    ];

    /// <summary>
    /// The syntax colour sent under <paramref name="ink"/> (<c>keyword</c>, <c>string_literal</c>), as the theme has it
    /// now; null for a name that is not a syntax colour's.
    /// </summary>
    internal static Color? SyntaxColourOfSent(string ink) =>
        Sent.TryGetValue(ink, out var name) && SyntaxNames.Contains(name) ? Colour(_now[name]) : null;

    private static ImmutableSolidColorBrush Brush(string colour) => new(Color.Parse(colour));
}
