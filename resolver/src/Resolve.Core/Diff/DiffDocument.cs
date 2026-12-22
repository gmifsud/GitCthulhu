using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;
using Resolve.Core.Resolution;

namespace Resolve.Core.Diff;

/// <summary>
/// Two texts and git's hunks, split into lines, runs and changed words: everything a row builder needs, with no editor.
/// Never throws for hunks that disagree with the texts: <see cref="Note"/> is set and the runs are left empty.
/// </summary>
public sealed class DiffDocument
{
    public const string MismatchNote = "The file changed while it was read: refresh to align it.";

    private const char VisibleCarriageReturn = '␍';

    private DiffDocument(
        bool leftAbsent,
        bool rightAbsent,
        IReadOnlyList<string> oldLines,
        IReadOnlyList<string> newLines,
        IReadOnlyList<(LineRange Old, LineRange New)> hunks,
        IReadOnlyList<Run> runs,
        IReadOnlyList<WordSpan> oldWords,
        IReadOnlyList<WordSpan> newWords,
        string? note,
        bool oldEndsOpen,
        bool newEndsOpen)
    {
        LeftAbsent = leftAbsent;
        RightAbsent = rightAbsent;
        OldLines = oldLines;
        NewLines = newLines;
        Hunks = hunks;
        Runs = runs;
        OldWords = oldWords;
        NewWords = newWords;
        Note = note;
        OldEndsOpen = oldEndsOpen;
        NewEndsOpen = newEndsOpen;
    }

    public bool LeftAbsent { get; }

    public bool RightAbsent { get; }

    /// <summary>Split on <c>'\n'</c> only, a trailing <c>'\r'</c> removed, a lone <c>'\r'</c> shown as <c>'␍'</c>.</summary>
    public IReadOnlyList<string> OldLines { get; }

    public IReadOnlyList<string> NewLines { get; }

    /// <summary>Whether the old text's last line has no newline.</summary>
    public bool OldEndsOpen { get; }

    /// <summary>Whether the new text's last line has no newline.</summary>
    public bool NewEndsOpen { get; }

    /// <summary>Git's hunks as 0-based half-open ranges; empty when <see cref="Note"/> is set.</summary>
    public IReadOnlyList<(LineRange Old, LineRange New)> Hunks { get; }

    /// <summary>Inside hunks, <see cref="RunKind.Equal"/> included, in order; empty when <see cref="Note"/> is set.</summary>
    public IReadOnlyList<Run> Runs { get; }

    public IReadOnlyList<WordSpan> OldWords { get; }

    public IReadOnlyList<WordSpan> NewWords { get; }

    /// <summary><see cref="MismatchNote"/> when the hunks do not fit the texts, otherwise null.</summary>
    public string? Note { get; }

    /// <param name="leftText">The left text; null when that side is absent (an added file).</param>
    /// <param name="rightText">The right text; null when that side is absent (a deleted file).</param>
    /// <param name="hunks">Git's hunks. They are checked against the line counts, an absent side counting zero lines.</param>
    public static DiffDocument Create(string? leftText, string? rightText, IReadOnlyList<WindowHunk> hunks)
    {
        ArgumentNullException.ThrowIfNull(hunks);
        var oldLines = SplitLines(leftText);
        var newLines = SplitLines(rightText);
        var blocks = Protocol.Blocks(hunks);
        try
        {
            _ = LineMap.Build(blocks, oldLines.Length, newLines.Length);
        }
        catch (ArgumentException)
        {
            return new DiffDocument(leftText is null, rightText is null, oldLines, newLines, [], [], [], [], MismatchNote, false, false);
        }

        List<Run> runs = [];
        List<WordSpan> oldWords = [], newWords = [];
        foreach (var (side, result) in blocks)
        {
            var view = DisplayDiff.Of(
                oldLines[side.Start..side.End], side.Start, newLines[result.Start..result.End], result.Start);
            if (view.Runs.All(run => run.Kind == RunKind.Equal))
            {
                // Git saw a difference the display diff cannot: only a line ending, or the final newline. Tint it whole.
                runs.Add(new Run(side, result, RunKind.Changed));
            }
            else
            {
                runs.AddRange(view.Runs);
                oldWords.AddRange(view.OldWords);
                newWords.AddRange(view.NewWords);
            }
        }

        return new DiffDocument(leftText is null, rightText is null, oldLines, newLines, [.. blocks], runs, oldWords, newWords, null, EndsOpen(leftText), EndsOpen(rightText));
    }

    private static bool EndsOpen(string? text) => !string.IsNullOrEmpty(text) && !text.EndsWith('\n');

    private static string[] SplitLines(string? text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return [];
        }

        var lines = new string[LineMap.LineCount(text)];
        var start = 0;
        for (var index = 0; index < lines.Length; index++)
        {
            var end = text.IndexOf('\n', start);
            if (end < 0)
            {
                end = text.Length;
            }

            var length = end - start;
            if (length > 0 && text[end - 1] == '\r')
            {
                length--;
            }

            lines[index] = text.Substring(start, length).Replace('\r', VisibleCarriageReturn);
            start = end + 1;
        }

        return lines;
    }
}
