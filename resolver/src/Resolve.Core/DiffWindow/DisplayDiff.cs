using System.Text.RegularExpressions;
using Resolve.Core.Diff;
using Resolve.Core.Merge;

namespace Resolve.Core.DiffWindow;

/// <summary>How a run of lines differs between the two sides.</summary>
public enum RunKind
{
    Equal,
    Removed,
    Added,
    Changed,
}

/// <summary>A run of lines: absolute zero-based document lines, end exclusive.</summary>
public readonly record struct Run(LineRange Old, LineRange New, RunKind Kind);

/// <summary>A changed word: absolute zero-based line, column and length in characters.</summary>
public readonly record struct WordSpan(int Line, int Column, int Length);

/// <summary>One hunk split into line runs and changed words, for drawing only.</summary>
public sealed record HunkView(
    IReadOnlyList<Run> Runs,
    IReadOnlyList<WordSpan> OldWords,
    IReadOnlyList<WordSpan> NewWords);

public static partial class DisplayDiff
{
    /// <summary>Lines longer than this (either side of a pair) get no word spans.</summary>
    public const int WordDiffLimit = 2000;

    /// <summary>Splits a hunk's lines (without terminators) into runs and changed words.</summary>
    public static HunkView Of(
        IReadOnlyList<string> oldLines, int oldStart, IReadOnlyList<string> newLines, int newStart)
    {
        ArgumentNullException.ThrowIfNull(oldLines);
        ArgumentNullException.ThrowIfNull(newLines);

        var ids = new Dictionary<string, int>(StringComparer.Ordinal);
        var edits = LineDiff.Compute(Intern(oldLines, ids), Intern(newLines, ids), DiffAlgorithm.Histogram);

        var runs = new List<Run>();
        var oldWords = new List<WordSpan>();
        var newWords = new List<WordSpan>();
        int a = 0, b = 0;
        foreach (var edit in edits)
        {
            if (edit.AStart > a)
            {
                runs.Add(MakeRun(a, edit.AStart, b, edit.BStart, oldStart, newStart, RunKind.Equal));
            }

            var oldCount = edit.AEnd - edit.AStart;
            var newCount = edit.BEnd - edit.BStart;
            var kind = oldCount == 0 ? RunKind.Added : newCount == 0 ? RunKind.Removed : RunKind.Changed;
            runs.Add(MakeRun(edit.AStart, edit.AEnd, edit.BStart, edit.BEnd, oldStart, newStart, kind));

            if (kind == RunKind.Changed)
            {
                for (var i = 0; i < Math.Min(oldCount, newCount); i++)
                {
                    WordDiff(
                        oldLines[edit.AStart + i], oldStart + edit.AStart + i,
                        newLines[edit.BStart + i], newStart + edit.BStart + i,
                        oldWords, newWords);
                }
            }

            a = edit.AEnd;
            b = edit.BEnd;
        }

        if (a < oldLines.Count)
        {
            runs.Add(MakeRun(a, oldLines.Count, b, newLines.Count, oldStart, newStart, RunKind.Equal));
        }

        return new HunkView(runs, oldWords, newWords);
    }

    private static Run MakeRun(int a0, int a1, int b0, int b1, int oldStart, int newStart, RunKind kind) =>
        new(new LineRange(oldStart + a0, oldStart + a1), new LineRange(newStart + b0, newStart + b1), kind);

    private static int[] Intern(IReadOnlyList<string> items, Dictionary<string, int> ids)
    {
        var result = new int[items.Count];
        for (var i = 0; i < items.Count; i++)
        {
            if (!ids.TryGetValue(items[i], out var id))
            {
                id = ids.Count;
                ids[items[i]] = id;
            }

            result[i] = id;
        }

        return result;
    }

    private static void WordDiff(
        string oldLine, int oldLineNo, string newLine, int newLineNo,
        List<WordSpan> oldWords, List<WordSpan> newWords)
    {
        if (oldLine.Length > WordDiffLimit || newLine.Length > WordDiffLimit)
        {
            return;
        }

        var oldTokens = Tokenise(oldLine);
        var newTokens = Tokenise(newLine);
        var ids = new Dictionary<string, int>(StringComparer.Ordinal);
        var edits = LineDiff.Compute(
            Intern(oldTokens.Select(t => t.Text).ToList(), ids),
            Intern(newTokens.Select(t => t.Text).ToList(), ids),
            DiffAlgorithm.Histogram);

        foreach (var edit in edits)
        {
            AddSpan(oldTokens, edit.AStart, edit.AEnd, oldLineNo, oldWords);
            AddSpan(newTokens, edit.BStart, edit.BEnd, newLineNo, newWords);
        }
    }

    private static void AddSpan(
        List<(string Text, int Column)> tokens, int start, int end, int line, List<WordSpan> into)
    {
        if (end <= start)
        {
            return;
        }

        var column = tokens[start].Column;
        var last = tokens[end - 1];
        into.Add(new WordSpan(line, column, last.Column + last.Text.Length - column));
    }

    private static List<(string Text, int Column)> Tokenise(string line)
    {
        var tokens = new List<(string, int)>();
        foreach (Match m in TokenPattern().Matches(line))
        {
            tokens.Add((m.Value, m.Index));
        }

        return tokens;
    }

    [GeneratedRegex(@"[\p{L}\p{N}_]+|\s+|.", RegexOptions.Singleline | RegexOptions.CultureInvariant)]
    private static partial Regex TokenPattern();
}
