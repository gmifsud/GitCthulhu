using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Diff;

public enum RowKind
{
    Equal,
    Added,
    Removed,
    Changed,
}

public enum RowLayout
{
    TwoColumns,
    OneColumn,
}

/// <summary>One side of a line row: the 0-based line of that text and the changed words on it.</summary>
public readonly record struct RowSide(int Line, IReadOnlyList<WordSpan> Words);

public abstract record DiffRow
{
    /// <summary><see cref="Hunk"/> and <see cref="Difference"/> index <see cref="DiffDocument.Hunks"/> and its non-Equal runs; -1 for none.</summary>
    public sealed record Line(RowSide? Old, RowSide? New, RowKind Kind, int Hunk, int Difference) : DiffRow;

    /// <summary>Hidden equal lines; <see cref="Key"/> is <c>Old.Start</c>, stable across rebuilds of the same texts.</summary>
    public sealed record Fold(LineRange Old, LineRange New) : DiffRow
    {
        public int Key => Old.Start;

        public int Count => Old.End - Old.Start;
    }
}

/// <summary>The rows a renderer draws, with lookups built once from them: every lookup is O(1) or O(log n).</summary>
public sealed class RowList
{
    private readonly int[] _differenceStart;
    private readonly int[] _hunkStart;
    private readonly int[] _rowOfOldLine;
    private readonly int[] _rowOfNewLine;
    private readonly int[] _foldRows;
    /// <summary>The rows with lines of the new text, in order: shown on the row, or hidden in a fold.</summary>
    private readonly int[] _newRows;

    public RowList(RowLayout layout, IReadOnlyList<DiffRow> rows)
    {
        ArgumentNullException.ThrowIfNull(rows);
        Layout = layout;
        Rows = rows;

        List<int> differenceStart = [], hunkStart = [], foldRows = [], newRows = [];
        var maxOld = -1;
        var maxNew = -1;
        for (var index = 0; index < rows.Count; index++)
        {
            if (rows[index] is not DiffRow.Line line)
            {
                if (rows[index] is DiffRow.Fold)
                {
                    foldRows.Add(index);
                    newRows.Add(index);
                }

                continue;
            }

            Note(differenceStart, line.Difference, index);
            Note(hunkStart, line.Hunk, index);
            maxOld = Math.Max(maxOld, line.Old?.Line ?? -1);
            maxNew = Math.Max(maxNew, line.New?.Line ?? -1);
            if (line.New is not null)
            {
                newRows.Add(index);
            }
        }

        _differenceStart = [.. differenceStart];
        _hunkStart = [.. hunkStart];
        _foldRows = [.. foldRows];
        _newRows = [.. newRows];
        _rowOfOldLine = new int[maxOld + 1];
        _rowOfNewLine = new int[maxNew + 1];
        Array.Fill(_rowOfOldLine, -1);
        Array.Fill(_rowOfNewLine, -1);
        for (var index = 0; index < rows.Count; index++)
        {
            if (rows[index] is not DiffRow.Line line)
            {
                continue;
            }

            if (line.Old is { Line: >= 0 } old)
            {
                _rowOfOldLine[old.Line] = index;
            }

            if (line.New is { Line: >= 0 } added)
            {
                _rowOfNewLine[added.Line] = index;
            }
        }
    }

    public RowLayout Layout { get; }

    public IReadOnlyList<DiffRow> Rows { get; }

    public int DifferenceCount => _differenceStart.Length;

    public int HunkCount => _hunkStart.Length;

    public int FirstRowOfDifference(int difference) => At(_differenceStart, difference);

    public int FirstRowOfHunk(int hunk) => At(_hunkStart, hunk);

    /// <summary>The difference the row belongs to, or -1.</summary>
    public int DifferenceAt(int row) => InRange(row) && Rows[row] is DiffRow.Line line ? line.Difference : -1;

    /// <summary>The hunk the row belongs to, or -1.</summary>
    public int HunkAt(int row) => InRange(row) && Rows[row] is DiffRow.Line line ? line.Hunk : -1;

    /// <summary>The row showing that 0-based line of the new text; -1 when hidden in a fold or not present.</summary>
    public int RowOfNewLine(int line) => At(_rowOfNewLine, line);

    /// <summary>The row showing that 0-based line of the old text; -1 when hidden in a fold or not present.</summary>
    public int RowOfOldLine(int line) => At(_rowOfOldLine, line);

    /// <summary>The fold row hiding that 0-based line of the new text; -1 when no fold hides it.</summary>
    public int FoldContainingNewLine(int line) => FoldContaining(line, fold => fold.New);

    /// <summary>The fold row hiding that 0-based line of the old text; -1 when no fold hides it.</summary>
    public int FoldContainingOldLine(int line) => FoldContaining(line, fold => fold.Old);

    /// <summary>
    /// The 0-based line of the new text at the row (a fold's is the first it hides); for a row without one, the next
    /// row's that has one, else the nearest before it. Null when no row has one.
    /// </summary>
    public int? NearestNewLine(int row)
    {
        if (_newRows.Length == 0)
        {
            return null;
        }

        var at = Array.BinarySearch(_newRows, row);
        var nearest = _newRows[Math.Min(at < 0 ? ~at : at, _newRows.Length - 1)];
        return Rows[nearest] is DiffRow.Fold fold ? fold.New.Start : ((DiffRow.Line)Rows[nearest]).New!.Value.Line;
    }

    /// <summary>
    /// The index of the next difference, wrapping; -1 when there are none. From inside difference d it is d±1;
    /// from outside it is the first difference starting after the row (forward) or the last starting before it (backward).
    /// </summary>
    public int NextDifference(int row, bool forward)
    {
        var count = _differenceStart.Length;
        if (count == 0)
        {
            return -1;
        }

        var current = DifferenceAt(row);
        if (current >= 0)
        {
            return forward ? (current + 1) % count : (current + count - 1) % count;
        }

        // Binary search: the number of differences starting before the row.
        var before = Array.BinarySearch(_differenceStart, row);
        before = before < 0 ? ~before : before;
        if (forward)
        {
            // Starts are distinct from row here (row is outside every difference), so `before` is the first one after it.
            return before % count;
        }

        return (before + count - 1) % count;
    }

    /// <summary>Binary search over the fold rows, whose ranges ascend in both texts: the last starting at or before the line, if it holds it.</summary>
    private int FoldContaining(int line, Func<DiffRow.Fold, LineRange> range)
    {
        int low = 0, high = _foldRows.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (range((DiffRow.Fold)Rows[_foldRows[middle]]).Start <= line)
            {
                low = middle + 1;
            }
            else
            {
                high = middle;
            }
        }

        if (low == 0)
        {
            return -1;
        }

        var row = _foldRows[low - 1];
        return line < range((DiffRow.Fold)Rows[row]).End ? row : -1;
    }

    private static void Note(List<int> starts, int index, int row)
    {
        if (index < 0)
        {
            return;
        }

        while (starts.Count <= index)
        {
            starts.Add(-1);
        }

        if (starts[index] < 0)
        {
            starts[index] = row;
        }
    }

    private static int At(int[] values, int index) => index >= 0 && index < values.Length ? values[index] : -1;

    private bool InRange(int row) => row >= 0 && row < Rows.Count;
}
