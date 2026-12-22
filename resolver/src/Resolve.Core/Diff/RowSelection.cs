using System.Text;

namespace Resolve.Core.Diff;

/// <summary>A text column of the rows: in <see cref="RowLayout.OneColumn"/> rows, the side the row shows.</summary>
public enum RowColumn
{
    Old,
    New,
}

/// <summary>
/// A place in the rows: a row and a character index into that row's source line (before tab expansion, never cut for
/// drawing). A column past the end of the line means its end; on a filler or a fold row it means nothing.
/// </summary>
public readonly record struct RowPosition(int Row, int Column);

/// <summary>
/// Selected text of one side, from <see cref="Anchor"/> (where it started) to <see cref="Caret"/> (where it ends), in
/// either order. In <see cref="RowLayout.OneColumn"/> <see cref="Side"/> is nominal: each row gives the side it shows.
/// </summary>
public sealed record RowSelection(RowColumn Side, RowPosition Anchor, RowPosition Caret)
{
    /// <summary>The earlier of the two ends.</summary>
    public RowPosition Start => IsBackwards ? Caret : Anchor;

    /// <summary>The later of the two ends.</summary>
    public RowPosition End => IsBackwards ? Anchor : Caret;

    /// <summary>Whether the two ends are the same place: nothing is selected.</summary>
    public bool IsEmpty => Anchor == Caret;

    private bool IsBackwards => Caret.Row < Anchor.Row || (Caret.Row == Anchor.Row && Caret.Column < Anchor.Column);

    /// <summary>
    /// The selected text of that side, lines joined by "\n", skipping fillers and fold rows; whole lines from the document, not the drawn cut.
    /// </summary>
    /// <remarks>
    /// Ending at column 0 of a later row takes the line before it whole, followed by "\n": selecting lines by dragging to
    /// the next row's start copies them with their line break. O(selected rows).
    /// </remarks>
    public string TextIn(DiffDocument document, RowList rows)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(rows);
        var count = rows.Rows.Count;
        if (count == 0 || IsEmpty)
        {
            return string.Empty;
        }

        var (start, end) = (Start, End);
        var first = Math.Clamp(start.Row, 0, count - 1);
        var last = Math.Clamp(end.Row, 0, count - 1);
        var text = new StringBuilder();
        var any = false;
        for (var row = first; row <= last; row++)
        {
            if (row == last && row > first && end.Column <= 0)
            {
                if (any)
                {
                    text.Append('\n');
                }

                break;
            }

            if (LineOf(document, rows, row) is not { } line)
            {
                continue;
            }

            var from = row == first ? Math.Clamp(start.Column, 0, line.Length) : 0;
            var to = row == last ? Math.Clamp(end.Column, from, line.Length) : line.Length;
            if (any)
            {
                text.Append('\n');
            }

            text.Append(line, from, to - from);
            any = true;
        }

        return text.ToString();
    }

    /// <summary>The source line the row shows in the selection's column; null for a filler or a fold row.</summary>
    internal string? LineOf(DiffDocument document, RowList rows, int row)
    {
        if (row < 0 || row >= rows.Rows.Count || rows.Rows[row] is not DiffRow.Line line)
        {
            return null;
        }

        var (side, lines) = rows.Layout == RowLayout.OneColumn
            ? line.New is { } shown ? (shown, document.NewLines) : (line.Old, document.OldLines)
            : Side == RowColumn.Old ? (line.Old, document.OldLines) : (line.New, document.NewLines);
        return side is { } present && present.Line >= 0 && present.Line < lines.Count ? lines[present.Line] : null;
    }
}
