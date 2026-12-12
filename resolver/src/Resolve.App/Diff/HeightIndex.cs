using System.Numerics;

namespace Resolve.App.Diff;

/// <summary>
/// The tops of rows of differing heights, for wrapped rows: a Fenwick tree of the heights, so a row's top, the row at
/// a height and a change of one row's height each take O(log n), and building it with one estimate for every row takes
/// O(n) (ADR 0007).
/// </summary>
internal sealed class HeightIndex
{
    private readonly double[] _heights;
    // 1-based: _tree[i] sums the heights of rows i - (i & -i) .. i - 1.
    private readonly double[] _tree;
    // The largest power of two no greater than the row count: where the descent of RowAt starts.
    private readonly int _topStep;

    public HeightIndex(int rows, double estimate)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(rows);
        _heights = new double[rows];
        Array.Fill(_heights, estimate);
        _tree = new double[rows + 1];
        for (var index = 1; index <= rows; index++)
        {
            Steps++;
            _tree[index] += estimate;
            var parent = index + (index & -index);
            if (parent <= rows)
            {
                _tree[parent] += _tree[index];
            }
        }

        _topStep = rows == 0 ? 0 : 1 << (31 - BitOperations.LeadingZeroCount((uint)rows));
        Total = rows * estimate;
    }

    /// <summary>Every row's height together.</summary>
    public double Total { get; private set; }

    /// <summary>How many steps the index has taken, one per tree node touched: n to build, at most log2 n + 1 per call; for tests.</summary>
    internal long Steps { get; private set; }

    public double HeightOf(int row) => _heights[row];

    public void Set(int row, double height)
    {
        var delta = height - _heights[row];
        if (delta == 0)
        {
            return;
        }

        _heights[row] = height;
        Total += delta;
        for (var index = row + 1; index < _tree.Length; index += index & -index)
        {
            Steps++;
            _tree[index] += delta;
        }
    }

    /// <summary>The heights of the rows above <paramref name="row"/> together: 0 for the first row, <see cref="Total"/> for the row count.</summary>
    public double TopOf(int row)
    {
        var top = 0.0;
        for (var index = row; index > 0; index -= index & -index)
        {
            Steps++;
            top += _tree[index];
        }

        return top;
    }

    /// <summary>The row <paramref name="y"/> falls in: 0 above the first row, the row count at or below the last row's bottom.</summary>
    public int RowAt(double y)
    {
        var row = 0;
        for (var step = _topStep; step > 0; step >>= 1)
        {
            Steps++;
            var next = row + step;
            if (next < _tree.Length && _tree[next] <= y)
            {
                row = next;
                y -= _tree[next];
            }
        }

        return row;
    }
}
