using System.Text;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Diff;

/// <summary>
/// Syntax colours worked out by GitCthulhu and sent after the diff, so the code reads here as it does in its own panes.
/// A side is drawn from what was sent only while that fits the side's lines: the same count of lines, every run inside
/// its line and of a known ink. A side that does not fit is coloured by the window's own highlighter, as is everything
/// until the colours come, and so is a line GitCthulhu leaves plain for its length (<see cref="LongLine"/>).
/// </summary>
public sealed class SentColours : IRowColours
{
    private const int RunLength = 3;

    /// <summary>
    /// GitCthulhu does not colour a line of more UTF-8 bytes than this (<c>LONG_LINE</c> in gui_app/src/code_colours.rs):
    /// one alone can take its grammar seconds. The window's own highlighter colours it instead.
    /// </summary>
    internal const int LongLine = 2000;

    private readonly IReadOnlyList<string> _inks;
    private readonly Side? _old;
    private readonly Side? _new;
    private readonly IRowColours? _own;

    private SentColours(IReadOnlyList<string> inks, Side? old, Side? @new, IRowColours? own)
    {
        _inks = inks;
        _old = old;
        _new = @new;
        _own = own;
    }

    /// <summary>The colours <paramref name="sent"/> for <paramref name="document"/>, or null when neither side fits it.</summary>
    /// <param name="own">What colours a side that does not fit; null leaves it plain.</param>
    public static SentColours? For(CodeColours sent, DiffDocument document, IRowColours? own)
    {
        ArgumentNullException.ThrowIfNull(sent);
        ArgumentNullException.ThrowIfNull(document);
        var old = Side.Fitting(sent.Left, document.OldLines, sent.Inks.Count);
        var @new = Side.Fitting(sent.Right, document.NewLines, sent.Inks.Count);
        return old is null && @new is null ? null : new SentColours(sent.Inks, old, @new, own);
    }

    /// <summary>
    /// These colours for a newer version of the same file: a side whose lines did not change keeps them, so a reload
    /// does not flash the window's own colours while the new ones are on their way. Null when neither side kept its lines.
    /// </summary>
    public SentColours? KeptFor(DiffDocument document, IRowColours? own)
    {
        ArgumentNullException.ThrowIfNull(document);
        var old = _old is { } o && o.Lines.SequenceEqual(document.OldLines) ? o : null;
        var @new = _new is { } n && n.Lines.SequenceEqual(document.NewLines) ? n : null;
        return old is null && @new is null ? null : new SentColours(_inks, old, @new, own);
    }

    /// <summary>Whether the side is drawn from what was sent.</summary>
    public bool Covers(DiffSide side) => (side == DiffSide.Old ? _old : _new) is not null;

    public IReadOnlyList<ColourSpan> ColoursOf(DiffSide side, int line)
    {
        if ((side == DiffSide.Old ? _old : _new) is not { } sent)
        {
            return _own?.ColoursOf(side, line) ?? [];
        }
        if (line < 0 || line >= sent.Runs.Count)
        {
            return [];
        }
        var runs = sent.Runs[line];
        if (runs.Count == 0 && IsLong(sent.Lines[line]))
        {
            return _own?.ColoursOf(side, line) ?? [];
        }
        List<ColourSpan> spans = new(runs.Count / RunLength);
        for (var at = 0; at + RunLength <= runs.Count; at += RunLength)
        {
            // An ink the palette has no colour for stays the colour of the text.
            if (DiffPalette.SyntaxColourOfSent(_inks[runs[at + 2]]) is { } colour)
            {
                spans.Add(new ColourSpan(runs[at], runs[at + 1], colour));
            }
        }
        return spans;
    }

    // A character is at most three bytes for each UTF-16 unit, so a shorter line is not counted at all.
    private static bool IsLong(string line) => line.Length > LongLine / 3 && Encoding.UTF8.GetByteCount(line) > LongLine;

    private sealed record Side(IReadOnlyList<IReadOnlyList<int>> Runs, IReadOnlyList<string> Lines)
    {
        public static Side? Fitting(IReadOnlyList<IReadOnlyList<int>> runs, IReadOnlyList<string> lines, int inks)
        {
            if (runs.Count != lines.Count)
            {
                return null;
            }
            for (var line = 0; line < runs.Count; line++)
            {
                var of = runs[line];
                if (of.Count % RunLength != 0)
                {
                    return null;
                }
                for (var at = 0; at < of.Count; at += RunLength)
                {
                    var (start, length, ink) = (of[at], of[at + 1], of[at + 2]);
                    if (start < 0 || length < 0 || start > lines[line].Length - length || ink < 0 || ink >= inks)
                    {
                        return null;
                    }
                }
            }
            return new Side(runs, lines);
        }
    }
}
