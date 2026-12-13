using Avalonia.Media;
using Avalonia.Media.Immutable;

namespace Resolve.App.Editor;

/// <summary>
/// The diff window's JetBrains-like dark colours. Only the diff window uses them: the merge window keeps its own look.
/// Brushes are created once and immutable (spike S1 finding 5).
/// </summary>
internal static class DiffPalette
{
    internal static readonly IBrush EditorBackground = Brush("#1E1F22");
    internal static readonly IBrush Gutter = Brush("#2B2D30");
    internal static readonly IBrush Text = Brush("#BCBEC4");
    // Text beside what matters more: a header's path. Above 4.5:1 on the gutter, which the headers lie on.
    internal static readonly IBrush DimText = Brush("#9DA0A8");
    internal static readonly IBrush LineNumber = Brush("#4B5059");
    internal static readonly IBrush ChangedLineNumber = Brush("#A1A3AB");
    internal static readonly IBrush AddedLine = Brush("#294436");
    internal static readonly IBrush ChangedLine = Brush("#2A3A55");
    internal static readonly IBrush RemovedLine = Brush("#3A3D41");
    internal static readonly IBrush AddedWord = Brush("#3E6B4B");
    internal static readonly IBrush ChangedWord = Brush("#3D5A8A");
    internal static readonly IBrush RemovedWord = Brush("#55595F");
    // The change-mark bar's marks: the line washes are too dark to see at two pixels on the editor background.
    internal static readonly IBrush AddedMark = Brush("#5FB865");
    internal static readonly IBrush ChangedMark = Brush("#5A8DD6");
    internal static readonly IBrush RemovedMark = Brush("#868A91");
    // The row view's surfaces: a side with no line on that row, a fold row, the current row, selected text and find matches.
    internal static readonly IBrush Filler = Brush("#25262A");
    internal static readonly IBrush FoldRow = Brush("#2B2D30");
    internal static readonly IBrush CurrentRow = Brush("#26282E");
    // The current row's outline, drawn over the tints so a tinted current row still shows.
    internal static readonly IBrush CurrentRowOutline = Brush("#45484F");
    internal static readonly IBrush Selection = Brush("#214283");
    internal static readonly IBrush FindMatch = Brush("#32593D");
    // The match find went to: another hue than the others, no lighter, so every syntax colour reads on it as well.
    internal static readonly IBrush FindCurrent = Brush("#5E4A16");
    // In place of the system accent (DiffWindow.Theme.cs): a checked toggle's or box's fill, at rest, under the pointer
    // and pressed (the selection's blue; white text on each is above 4.5:1), a focused box's border, and accent text.
    internal static readonly IBrush Accent = Selection;
    internal static readonly IBrush AccentHover = Brush("#2A53A3");
    internal static readonly IBrush AccentPressed = Brush("#1A356B");
    internal static readonly IBrush FocusBorder = Brush("#3574F0");
    internal static readonly IBrush AccentText = Brush("#589DF6");
    // An icon on the accent, at rest, under the pointer or pressed.
    internal static readonly IBrush OnAccent = Brush("#FFFFFF");
    // A quiet surface under the pointer (the file list's splitter, a toolbar button, a menu item), and pressed.
    internal static readonly IBrush Hover = Brush("#393B40");
    internal static readonly IBrush Pressed = Brush("#45484F");
    // A thin line between things: the toolbar's groups, the switch's and the menu's border.
    internal static readonly IBrush Separator = Brush("#45484F");
    // An icon that cannot be pressed now: dimmer than the text, and still above 3:1 on every surface it lies on.
    internal static readonly IBrush DisabledIcon = Brush("#868A91");

    private static readonly Color Keyword = Color.Parse("#CF8E6D");
    private static readonly Color StringLiteral = Color.Parse("#6AAB73");
    private static readonly Color Comment = Color.Parse("#7A7E85");
    private static readonly Color Number = Color.Parse("#2AACB8");
    private static readonly Color Preprocessor = Color.Parse("#B3AE60");
    private static readonly Color MethodCall = Color.Parse("#56A8F5");
    private static readonly Color FieldName = Color.Parse("#C77DBB");
    private static readonly Color TagName = Color.Parse("#D5B778");
    private static readonly Color AttributeName = Color.Parse("#BABABA");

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
        "String" or "Char" or "Character" or "Regex" or "AttributeValue" => StringLiteral,
        "Number" or "NumberLiteral" or "Digits" => Number,
        "Preprocessor" => Preprocessor,
        "MethodCall" or "MethodName" => MethodCall,
        "Visibility" or "Modifiers" or "ParameterModifiers" or "ThisOrBaseReference" or "TrueFalse" or "GetSetAddRemove" or "Null" or "Bool" => Keyword,
        "FieldName" => FieldName,
        "XmlTag" => TagName,
        "AttributeName" => AttributeName,
        _ when name.Contains("Comment", StringComparison.OrdinalIgnoreCase) => Comment,
        _ when name.StartsWith("Heading", StringComparison.Ordinal) => Keyword,
        _ when name.Contains("Keyword", StringComparison.OrdinalIgnoreCase) => Keyword,
        _ => null,
    };

    private static ImmutableSolidColorBrush Brush(string colour) => new(Color.Parse(colour));
}
