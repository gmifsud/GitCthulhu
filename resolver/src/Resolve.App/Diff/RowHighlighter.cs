using Avalonia.Media;
using AvaloniaEdit.Document;
using AvaloniaEdit.Highlighting;
using Resolve.App.Editor;
using Resolve.Core.Diff;

namespace Resolve.App.Diff;

public enum DiffSide
{
    Old,
    New,
}

/// <summary>A run of one syntax colour inside a line; <paramref name="Start"/> is a column of that line.</summary>
public readonly record struct ColourSpan(int Start, int Length, Color Colour);

public interface IRowColours
{
    /// <summary>The coloured spans of the zero-based <paramref name="line"/>; nested ones come innermost last. Empty outside the text.</summary>
    IReadOnlyList<ColourSpan> ColoursOf(DiffSide side, int line);
}

/// <summary>
/// Syntax colours per line from AvaloniaEdit's highlighting engine, with no editor control. UI thread only
/// (<see cref="DocumentHighlighter"/> requires it).
/// </summary>
public sealed class RowHighlighter : IRowColours
{
    /// <summary>Highlighting definitions are shared singletons: each is retuned once for each version of the diff palette.</summary>
    private static readonly Dictionary<IHighlightingDefinition, int> Retuned = [];

    private readonly SideHighlight _old;
    private readonly SideHighlight _new;

    private RowHighlighter(IHighlightingDefinition definition, DiffDocument document)
    {
        _old = new SideHighlight(document.OldLines, definition);
        _new = new SideHighlight(document.NewLines, definition);
    }

    /// <summary>Null when no definition claims the path's extension, or it cannot load (AvaloniaEdit's TeX).</summary>
    public static RowHighlighter? For(string path, DiffDocument document)
    {
        ArgumentNullException.ThrowIfNull(path);
        ArgumentNullException.ThrowIfNull(document);
        var definition = DefinitionFor(Path.GetExtension(path));
        return definition is not null && Retune(definition) ? new RowHighlighter(definition, document) : null;
    }

    public IReadOnlyList<ColourSpan> ColoursOf(DiffSide side, int line) =>
        (side == DiffSide.Old ? _old : _new).ColoursOf(line);

    internal static IHighlightingDefinition? DefinitionFor(string extension) => extension.ToUpperInvariant() switch
    {
        "" => null,
        ".TS" or ".TSX" or ".JSX" or ".MJS" or ".CJS" => HighlightingManager.Instance.GetDefinition("JavaScript"),
        // "MarkDownWithFontSize" claims .md too, and wins the lookup by extension.
        ".MD" => HighlightingManager.Instance.GetDefinition("MarkDown"),
        _ => HighlightingManager.Instance.GetDefinitionByExtension(extension),
    };

    /// <summary>
    /// Recolours every colour the definition can paint with (its named colours, and every colour its rule sets reach,
    /// embedded languages' included) for the diff window's background: the palette's colour where its name has one, otherwise
    /// the text colour; never a background, and never bold (JetBrains uses none). Style stays. False when the definition cannot load:
    /// AvaloniaEdit 12.0.0's own TeX definition has no main rule set.
    /// </summary>
    internal static bool Retune(IHighlightingDefinition definition)
    {
        lock (Retuned)
        {
            if (Retuned.TryGetValue(definition, out var version) && version == DiffPalette.Version)
            {
                return true;
            }
            List<HighlightingColor> colours;
            try
            {
                colours = AllColoursOf(definition);
            }
            catch (HighlightingDefinitionInvalidException)
            {
                return false;
            }
            foreach (var colour in colours)
            {
                colour.Foreground = DiffPalette.SyntaxColourFor(colour.Name) is { } syntax ? new SimpleHighlightingBrush(syntax) : null;
                colour.Background = null;
                colour.FontWeight = null;
            }
            Retuned[definition] = DiffPalette.Version;
            return true;
        }
    }

    /// <summary>The named colours, then every colour the rule sets reach; each rule set is walked once.</summary>
    private static List<HighlightingColor> AllColoursOf(IHighlightingDefinition definition)
    {
        var colours = new List<HighlightingColor>(definition.NamedHighlightingColors);
        var seen = new HashSet<HighlightingRuleSet>(ReferenceEqualityComparer.Instance);
        var pending = new Stack<HighlightingRuleSet>();
        pending.Push(definition.MainRuleSet);
        while (pending.TryPop(out var ruleSet))
        {
            if (ruleSet is null || !seen.Add(ruleSet))
            {
                continue;
            }
            foreach (var rule in ruleSet.Rules)
            {
                colours.Add(rule.Color);
            }
            foreach (var span in ruleSet.Spans)
            {
                colours.Add(span.SpanColor);
                colours.Add(span.StartColor);
                colours.Add(span.EndColor);
                pending.Push(span.RuleSet);
            }
        }
        colours.RemoveAll(colour => colour is null);
        return colours;
    }

    /// <summary>One side's lines as a document with its own highlighter; built on first use.</summary>
    private sealed class SideHighlight(IReadOnlyList<string> lines, IHighlightingDefinition definition)
    {
        private TextDocument? _document;
        private DocumentHighlighter? _highlighter;

        public List<ColourSpan> ColoursOf(int line)
        {
            if (line < 0 || line >= lines.Count)
            {
                return [];
            }
            _document ??= new TextDocument(string.Join('\n', lines));
            _highlighter ??= new DocumentHighlighter(_document, definition);
            var documentLine = _document.GetLineByNumber(line + 1);
            var highlighted = _highlighter.HighlightLine(line + 1);
            List<ColourSpan> spans = [];
            foreach (var section in highlighted.Sections)
            {
                if (section.Color.Foreground?.GetBrush(null!) is not ISolidColorBrush brush)
                {
                    continue;
                }
                var start = Math.Max(0, section.Offset - documentLine.Offset);
                var end = Math.Min(documentLine.Length, section.Offset + section.Length - documentLine.Offset);
                if (end > start)
                {
                    spans.Add(new ColourSpan(start, end - start, brush.Color));
                }
            }
            return spans;
        }
    }
}
