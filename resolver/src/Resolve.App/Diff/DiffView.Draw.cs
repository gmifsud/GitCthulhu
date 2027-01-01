using System.Globalization;
using System.Text;
using Avalonia;
using Avalonia.Media;
using Avalonia.Media.Immutable;
using Avalonia.Media.TextFormatting;
using Avalonia.Utilities;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Diff;

/// <summary>
/// Drawing: column geometry, metrics, the per-row text layouts and their cache, row heights while wrapping, numbers,
/// tints, changed words and fold rows. Equal rows are untinted. An added line is green and a removed one red; a changed
/// row is red on its old side and green on its new one, with its changed words in the stronger red or green. The
/// numbers of a row that is not equal take the brighter colour.
/// </summary>
public sealed partial class DiffView
{
    internal const double NumberMargin = 6;
    private const double TextPadding = 4;
    private const double DividerWidth = 6;
    private const double RowPadding = 2;
    private const int TabWidth = 4;
    private const double OutlineThickness = 1;
    // A changed line's edge, inside the text's padding. The line under a changed word is as Settings has it: WordLine.
    private const double EdgeWidth = 3;
    private const string Ellipsis = "…";

    private const string OwnFonts = "DejaVu Sans Mono, Cascadia Code, Consolas, Menlo, monospace";
    private static readonly Dictionary<Color, IBrush> ColourBrushes = [];
    private static readonly IReadOnlyList<WordSpan> NoWords = [];

    private double _charWidth;
    private double _numberWidth;
    private int _longestColumns;
    // This frame's and the last frame's layouts and number texts: what the last frame drew and this one does not is
    // disposed when this one ends, so the caches never hold more than one screen. A layout depends on its column's
    // width only while wrapping, and a new width, split or wrap clears them.
    private Dictionary<(int Row, DiffSide Side), SideText> _layouts = [];
    private Dictionary<(int Row, DiffSide Side), SideText> _nextLayouts = [];
    private Dictionary<(int Line, IBrush Brush), FormattedText> _numbers = [];
    private Dictionary<(int Line, IBrush Brush), FormattedText> _nextNumbers = [];

    /// <summary>
    /// A side's drawn text (cut, tabs expanded) and its layout; where each source character up to the cut starts in the
    /// drawn text (null when they agree), and how many source characters were drawn.
    /// </summary>
    private readonly record struct SideText(string Text, TextLayout Layout, int[]? ColumnOf, int SourceLength);

    /// <summary>
    /// Where the columns sit across the view. In one column the text is the "new" text column and the old one is empty.
    /// <see cref="TextWidth"/> is the width the split shares out. The hunk buttons' strip is part of the gutter: in two
    /// columns at the left of the new number's field, in one after both numbers; no width when no hunk offers an action.
    /// </summary>
    private readonly record struct Columns(
        double OldNumberX,
        double NewNumberX,
        double StripX,
        double StripWidth,
        double OldTextX,
        double OldTextWidth,
        double NewTextX,
        double NewTextWidth,
        double TextWidth,
        double? DividerCentre);

    /// <summary>The drawn text and layout of the row's side, if this frame laid it out; for tests.</summary>
    internal (string Text, TextLayout Layout)? LaidOut(int row, DiffSide side) =>
        _layouts.TryGetValue((row, side), out var text) ? (text.Text, text.Layout) : null;

    /// <summary>The width of each line number field, wide enough for the largest line number of either text; for tests.</summary>
    internal double NumberWidth => _numberWidth;

    /// <summary>Where the hunk buttons' strip sits across the view, and its width: 0 when no hunk offers an action; for tests.</summary>
    internal (double X, double Width) HunkButtonStrip => (Geometry().StripX, ButtonStripWidth);

    /// <summary>Where the new number's field starts across the view; for tests.</summary>
    internal double NewNumberX => Geometry().NewNumberX;

    /// <summary>The text column of <paramref name="side"/> across the view; for tests.</summary>
    internal (double X, double Width) TextColumnOf(RowColumn side) => TextColumn(Geometry(), side);

    /// <summary>How many times the current row's outline has been drawn: once per frame showing it.</summary>
    internal int CurrentRowOutlinesDrawn { get; private set; }

    /// <summary>How many selection bands have been drawn: only visible rows draw theirs.</summary>
    internal int SelectionBandsDrawn { get; private set; }

    /// <summary>How many changed lines' edges, and how many lines under changed words, the draws so far drew.</summary>
    internal int EdgesDrawn { get; private set; }

    internal int WordUnderlinesDrawn { get; private set; }

    /// <summary>How many marks those lines were drawn as: one for a whole line, one for each dash or dot in view of another.</summary>
    internal int WordMarksDrawn { get; private set; }

    /// <summary>The tint of the row's side: its kind's, when the row is a line row with a line on that side; null otherwise.</summary>
    internal RegionTint? TintAt(int row, DiffSide side) =>
        SideOf(row, side) is not null ? TintOf(((DiffRow.Line)Rows.Rows[row]).Kind) : null;

    /// <summary>The changed words on the row's side, in columns of its source line.</summary>
    internal IReadOnlyList<WordSpan> WordsAt(int row, DiffSide side) => SideOf(row, side)?.Words ?? NoWords;

    /// <summary>Whether the row's side has a number drawn in the brighter colour: a line on that side of a non-Equal row.</summary>
    internal bool NumberIsBright(int row, DiffSide side) =>
        SideOf(row, side) is not null && ((DiffRow.Line)Rows.Rows[row]).Kind != RowKind.Equal;

    /// <summary>
    /// The colour behind the row's side: red for what went (the old side), green for what came (the new), each the
    /// colour and strength chosen under Settings. Null where <see cref="TintAt"/> is.
    /// </summary>
    internal IBrush? WashAt(int row, DiffSide side) => TintAt(row, side) is null ? null : LineWash(side);

    /// <summary>
    /// The edge at the left of the row's side, in its change's colour, a shade that is plain on the wash. Null where
    /// <see cref="TintAt"/> is.
    /// </summary>
    internal IBrush? EdgeAt(int row, DiffSide side) => TintAt(row, side) is null ? null : WordMark(side);

    internal static IBrush LineWash(DiffSide side) => side == DiffSide.Old ? DiffPalette.DiffRemovedLine : DiffPalette.DiffAddedLine;

    /// <summary>The line under a changed word, and a changed line's edge: red on the old side, green on the new, plain on that side's wash.</summary>
    internal static IBrush WordMark(DiffSide side) =>
        DiffPalette.OnWash(side == DiffSide.Old ? DiffPalette.RemovedMark : DiffPalette.AddedMark, LineWash(side), GlanceContrast);

    /// <summary>What code has on a changed line's wash at least: its text, and each of its syntax colours.</summary>
    internal const double TextContrast = 4.5;
    internal const double GlanceContrast = 3.0;

    internal static RegionTint? TintOf(RowKind kind) => kind switch
    {
        RowKind.Added => RegionTint.Added,
        RowKind.Removed => RegionTint.Removed,
        RowKind.Changed => RegionTint.Changed,
        _ => null,
    };

    public override void Render(DrawingContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        var size = Bounds.Size;
        var columns = Geometry();
        context.FillRectangle(DiffPalette.EditorBackground, new Rect(size));
        context.FillRectangle(DiffPalette.Gutter, new Rect(columns.OldNumberX, 0, _numberWidth, size.Height));
        context.FillRectangle(DiffPalette.Gutter, new Rect(columns.NewNumberX, 0, _numberWidth, size.Height));
        context.FillRectangle(DiffPalette.Gutter, new Rect(columns.StripX, 0, columns.StripWidth, size.Height));
        var (from, to) = VisibleRows;
        for (var row = from; row < to; row++)
        {
            var y = TopOf(row) - _offset.Y;
            switch (Rows.Rows[row])
            {
                case DiffRow.Line line:
                    DrawLine(context, columns, row, line, y, HeightOf(row));
                    break;
                case DiffRow.Fold fold:
                    DrawFold(context, row, fold, y);
                    break;
            }
        }

        // The divider runs down every line row and the space below the last row; fold rows span both columns and have none.
        if (columns.DividerCentre is double centre)
        {
            var below = TopOf(to) - _offset.Y;
            context.FillRectangle(DiffPalette.Gutter, new Rect(centre - (DividerWidth / 2), below, DividerWidth, Math.Max(0, size.Height - below)));
        }

        EndFrame();
    }

    private Columns Geometry()
    {
        var width = _viewport.Width;
        var strip = ButtonStripWidth;
        if (Rows.Layout == RowLayout.OneColumn)
        {
            var text = Math.Max(0, width - (2 * _numberWidth) - strip);
            return new Columns(0, _numberWidth, 2 * _numberWidth, strip, 0, 0, (2 * _numberWidth) + strip, text, text, null);
        }

        var shared = Math.Max(0, width - (2 * _numberWidth) - strip - DividerWidth);
        var old = shared * _split;
        var dividerX = _numberWidth + old;
        var stripX = dividerX + DividerWidth;
        var newNumberX = stripX + strip;
        return new Columns(0, newNumberX, stripX, strip, _numberWidth, old, newNumberX + _numberWidth, shared - old, shared, dividerX + (DividerWidth / 2));
    }

    /// <summary>The chosen font, then the window's own for what it lacks. A name with a comma or a # would read as several families or a file, so it is not used.</summary>
    internal static Typeface TypefaceFor(string? font) =>
        new(string.IsNullOrWhiteSpace(font) || font.AsSpan().IndexOfAny(',', '#') >= 0 ? OwnFonts : $"{font}, {OwnFonts}");

    /// <summary>Row height, character width and number field width: once per font or rows.</summary>
    private void UpdateMetrics()
    {
        using (var probe = new TextLayout("0", _typeface, _fontSize, DiffPalette.Text))
        {
            _charWidth = probe.WidthIncludingTrailingWhitespace;
            RowHeight = Math.Ceiling(probe.Height) + RowPadding;
        }

        var largest = Math.Max(_document.OldLines.Count, _document.NewLines.Count);
        _numberWidth = (DigitsOf(Math.Max(1, largest)) * _charWidth) + (2 * NumberMargin);
    }

    /// <summary>How many times the lines of a document have been scanned for the longest: once per document shown.</summary>
    internal int LongestColumnScans { get; private set; }

    /// <summary>The most columns a drawn line of either text takes: a scan of every line, so once per document, not per font.</summary>
    private int LongestColumns(DiffDocument document)
    {
        LongestColumnScans++;
        var longest = 0;
        foreach (var lines in new[] { document.OldLines, document.NewLines })
        {
            foreach (var line in lines)
            {
                longest = Math.Max(longest, DrawnColumns(line));
            }
        }

        return longest;
    }

    /// <summary>The row's height laid out at the column widths: its taller side's, and at least one line's (fold rows and fillers are one line).</summary>
    private double MeasuredHeight(int row, Columns columns)
    {
        if (Rows.Rows[row] is not DiffRow.Line line)
        {
            return RowHeight;
        }

        if (Rows.Layout == RowLayout.OneColumn)
        {
            return (line.New ?? line.Old) is { } shown
                ? SideHeight(row, line.New is null ? DiffSide.Old : DiffSide.New, shown.Line, columns.NewTextWidth)
                : RowHeight;
        }

        return Math.Max(
            line.Old is { } old ? SideHeight(row, DiffSide.Old, old.Line, columns.OldTextWidth) : RowHeight,
            line.New is { } added ? SideHeight(row, DiffSide.New, added.Line, columns.NewTextWidth) : RowHeight);
    }

    /// <summary>The height one side's text takes in a column of <paramref name="width"/>; one line's for what <see cref="DrawText"/> does not draw.</summary>
    private double SideHeight(int row, DiffSide side, int line, double width)
    {
        var lines = side == DiffSide.Old ? _document.OldLines : _document.NewLines;
        if (line < 0 || line >= lines.Count || width <= 0)
        {
            return RowHeight;
        }

        return Math.Max(RowHeight, Math.Ceiling(LayoutOf(row, side, line, width).Layout.Height) + RowPadding);
    }

    private void DrawLine(DrawingContext context, Columns columns, int row, DiffRow.Line line, double y, double height)
    {
        if (row == _currentRow)
        {
            context.FillRectangle(DiffPalette.CurrentRow, new Rect(0, y, _viewport.Width, height));
        }

        var bright = line.Kind != RowKind.Equal;
        if (line.Old is { } old)
        {
            DrawNumber(context, columns.OldNumberX, old.Line, y, bright);
        }

        if (line.New is { } added)
        {
            DrawNumber(context, columns.NewNumberX, added.Line, y, bright);
        }

        if (Rows.Layout == RowLayout.OneColumn)
        {
            if ((line.New ?? line.Old) is { } shown)
            {
                DrawText(context, row, line.New is null ? DiffSide.Old : DiffSide.New, shown, columns.NewTextX, columns.NewTextWidth, y, height);
            }
        }
        else
        {
            DrawSide(context, row, DiffSide.Old, line.Old, columns.OldTextX, columns.OldTextWidth, y, height);
            DrawSide(context, row, DiffSide.New, line.New, columns.NewTextX, columns.NewTextWidth, y, height);
            if (columns.DividerCentre is double centre)
            {
                context.FillRectangle(DiffPalette.Gutter, new Rect(centre - (DividerWidth / 2), y, DividerWidth, height));
            }
        }

        if (row == _currentRow)
        {
            DrawCurrentRowOutline(context, y, height);
        }
    }

    /// <summary>A line across the top and the bottom of the current row, over its tints, so a tinted current row shows.</summary>
    private void DrawCurrentRowOutline(DrawingContext context, double y, double height)
    {
        context.FillRectangle(DiffPalette.CurrentRowOutline, new Rect(0, y, _viewport.Width, OutlineThickness));
        context.FillRectangle(DiffPalette.CurrentRowOutline, new Rect(0, y + height - OutlineThickness, _viewport.Width, OutlineThickness));
        CurrentRowOutlinesDrawn++;
    }

    /// <summary>One side's text column of a two-column row: its text, or the filler where the row has no line on that side.</summary>
    private void DrawSide(DrawingContext context, int row, DiffSide side, RowSide? rowSide, double x, double width, double y, double height)
    {
        if (rowSide is { } present)
        {
            DrawText(context, row, side, present, x, width, y, height);
        }
        else
        {
            context.FillRectangle(DiffPalette.Filler, new Rect(x, y, width, height));
        }
    }

    /// <summary>One side's text column: its band and edge, the lines under its changed words, then its text, its first line where an unwrapped one would sit.</summary>
    private void DrawText(DrawingContext context, int row, DiffSide side, RowSide rowSide, double x, double width, double y, double height)
    {
        var lines = side == DiffSide.Old ? _document.OldLines : _document.NewLines;
        if (rowSide.Line < 0 || rowSide.Line >= lines.Count || width <= 0)
        {
            return;
        }

        if (WashAt(row, side) is { } wash)
        {
            context.FillRectangle(wash, new Rect(x, y, width, height));
        }

        if (EdgeAt(row, side) is { } edge)
        {
            context.FillRectangle(edge, new Rect(x, y, Math.Min(EdgeWidth, width), height));
            EdgesDrawn++;
        }

        var text = LayoutOf(row, side, rowSide.Line, width);
        var layout = text.Layout;
        var origin = TextOrigin(layout, x, y);
        using (context.PushClip(new Rect(x, y, width, height)))
        {
            foreach (var word in rowSide.Words)
            {
                // Clamped to the drawn source (never the "…"), mapped through the tab expansion.
                var start = Math.Clamp(word.Column, 0, text.SourceLength);
                var end = Math.Clamp(word.Column + word.Length, start, text.SourceLength);
                if (text.ColumnOf is { } columnOf)
                {
                    (start, end) = (columnOf[start], columnOf[end]);
                }

                WordUnderlinesDrawn += DrawUnderlines(context, layout, origin, y, start, end, WordMark(side));
            }

            DrawFindMarks(context, text, origin, x, width, y, side, rowSide.Line);
            if (SelectedColumns(row, side) is var (from, to))
            {
                // Past the drawn source, the "…" too: it stands for the rest of the line.
                SelectionBandsDrawn += DrawBands(context, layout, origin, y, DrawnColumn(text, from), DrawnColumn(text, to), DiffPalette.Selection);
            }

            layout.Draw(context, origin);
        }
    }

    /// <summary>
    /// Fills the drawn characters <paramref name="start"/> to <paramref name="end"/>: unwrapped, to the row's height;
    /// wrapped, to the height of each line they lie on. How many bands it filled.
    /// </summary>
    private int DrawBands(DrawingContext context, TextLayout layout, Point origin, double y, int start, int end, IBrush brush)
    {
        if (end <= start)
        {
            return 0;
        }

        var bands = 0;
        foreach (var rect in layout.HitTestTextRange(start, end - start))
        {
            var band = _wrap
                ? new Rect(origin.X + rect.X, origin.Y + rect.Y, rect.Width, rect.Height)
                : new Rect(origin.X + rect.X, y, rect.Width, RowHeight);
            context.FillRectangle(brush, band);
            bands++;
        }

        return bands;
    }

    private static readonly Dictionary<(Color Colour, double Opacity), IBrush> FaintBrushes = [];

    /// <summary><paramref name="brush"/>'s colour at <paramref name="opacity"/>: the colour itself stays the change's.</summary>
    private static IBrush Faint(IBrush brush, double opacity)
    {
        if (opacity >= 1)
        {
            return brush;
        }

        var key = (DiffPalette.Colour(brush), opacity);
        if (!FaintBrushes.TryGetValue(key, out var faint))
        {
            faint = new ImmutableSolidColorBrush(key.Item1, opacity);
            FaintBrushes[key] = faint;
        }

        return faint;
    }

    /// <summary>
    /// A line under the drawn characters <paramref name="start"/> to <paramref name="end"/>: unwrapped, at the row's
    /// foot; wrapped, at the foot of each line they lie on. As thick, dashed and strong as <see cref="WordLine"/> says,
    /// and none at no strength. Dashes and dots keep step with the left of the text, so words side by side share one
    /// rhythm, and only those in view are drawn. How many lines it drew.
    /// </summary>
    private int DrawUnderlines(DrawingContext context, TextLayout layout, Point origin, double y, int start, int end, IBrush brush)
    {
        if (end <= start || _wordLine.Opacity <= 0)
        {
            return 0;
        }

        var thickness = _wordLine.Thickness;
        var marks = _wordLine.Marks;
        brush = Faint(brush, _wordLine.Opacity);

        var lines = 0;
        foreach (var rect in layout.HitTestTextRange(start, end - start))
        {
            var foot = _wrap ? origin.Y + rect.Y + rect.Height : y + RowHeight;
            lines++;
            if (marks is not var (on, off))
            {
                context.FillRectangle(brush, new Rect(origin.X + rect.X, foot - thickness, rect.Width, thickness));
                WordMarksDrawn++;
                continue;
            }

            // In the text's own measure, from its left: the part of the line that is in view.
            var period = on + off;
            var (from, to) = (Math.Max(rect.X, -origin.X), Math.Min(rect.X + rect.Width, Bounds.Width - origin.X));
            for (var step = Math.Floor(from / period); step * period < to; step++)
            {
                var (left, right) = (Math.Max(step * period, from), Math.Min((step * period) + on, to));
                if (right > left)
                {
                    context.FillRectangle(brush, new Rect(origin.X + left, foot - thickness, right - left, thickness));
                    WordMarksDrawn++;
                }
            }
        }

        return lines;
    }

    /// <summary>Where a side's text is drawn in a column at <paramref name="x"/> of a row at <paramref name="y"/> (both in view coordinates): its first line where an unwrapped one would sit.</summary>
    private Point TextOrigin(TextLayout layout, double x, double y)
    {
        var lineHeight = _wrap && layout.TextLines.Count > 0 ? layout.TextLines[0].Height : layout.Height;
        return new Point(x + TextPadding - _offset.X, y + ((RowHeight - lineHeight) / 2));
    }

    /// <summary>The source columns of the row's side that the selection covers, the end past the line meaning its end; null when it covers none.</summary>
    private (int From, int To)? SelectedColumns(int row, DiffSide side)
    {
        if (_selection is not { IsEmpty: false } selection
            || (Rows.Layout == RowLayout.TwoColumns && (selection.Side == RowColumn.Old) != (side == DiffSide.Old)))
        {
            return null;
        }

        var (start, end) = (selection.Start, selection.End);
        if (row < start.Row || row > end.Row)
        {
            return null;
        }

        return (row == start.Row ? Math.Max(0, start.Column) : 0, row == end.Row ? end.Column : int.MaxValue);
    }

    /// <summary>The text column of <paramref name="side"/> in view coordinates: in one column, the one text column.</summary>
    private (double X, double Width) TextColumn(Columns columns, RowColumn side) =>
        Rows.Layout == RowLayout.TwoColumns && side == RowColumn.Old
            ? (columns.OldTextX, columns.OldTextWidth)
            : (columns.NewTextX, columns.NewTextWidth);

    /// <summary>
    /// The source column the point hits on the row's line in <paramref name="side"/>'s column, through its layout: the
    /// caret position nearest the point, or with <paramref name="under"/> the character under it. 0 on a filler or a
    /// fold row. Lays out that one row at most.
    /// </summary>
    private int ColumnAt(Point point, int row, RowColumn side, bool under)
    {
        var (x, width) = TextColumn(Geometry(), side);
        if (Shown(row, side) is not { } shown || SourceLine(shown.Side, shown.Row.Line) is not { } line || width <= 0)
        {
            return 0;
        }

        var text = LayoutOf(row, shown.Side, shown.Row.Line, width);
        var origin = TextOrigin(text.Layout, x, TopOf(row) - _offset.Y);
        var hit = text.Layout.HitTestPoint(new Point(point.X - origin.X, point.Y - origin.Y));
        return SourceColumn(text, under ? hit.CharacterHit.FirstCharacterIndex : hit.TextPosition, line.Length, under);
    }

    /// <summary>The point in view coordinates at the source <paramref name="column"/> of the row's line in <paramref name="side"/>'s column, half a pixel in, on its line's middle; for tests.</summary>
    internal Point PointAt(int row, RowColumn side, int column)
    {
        var (x, width) = TextColumn(Geometry(), side);
        var shown = Shown(row, side) ?? throw new ArgumentException("No line there.", nameof(row));
        var text = LayoutOf(row, shown.Side, shown.Row.Line, width);
        var origin = TextOrigin(text.Layout, x, TopOf(row) - _offset.Y);
        var rect = text.Layout.HitTestTextPosition(DrawnColumn(text, column));
        return new Point(origin.X + rect.X + 0.5, origin.Y + rect.Y + (rect.Height / 2));
    }

    /// <summary>Where a source column (up to the line's end; past it, the end) starts in the drawn text; past the drawn source, the drawn end.</summary>
    private static int DrawnColumn(SideText text, int column)
    {
        if (column > text.SourceLength)
        {
            return text.Text.Length;
        }

        var source = Math.Max(0, column);
        return text.ColumnOf?[source] ?? source;
    }

    /// <summary>
    /// The source column of a drawn position: inside a tab, the nearer edge (or with <paramref name="under"/> the tab);
    /// on or past the "…", the line's end, <paramref name="lineLength"/>.
    /// </summary>
    private static int SourceColumn(SideText text, int drawn, int lineLength, bool under)
    {
        if (text.ColumnOf is not { } columnOf)
        {
            return drawn <= text.SourceLength ? Math.Max(0, drawn) : lineLength;
        }

        if (drawn > columnOf[text.SourceLength])
        {
            return lineLength;
        }

        var index = Array.BinarySearch(columnOf, 0, text.SourceLength + 1, Math.Max(0, drawn));
        if (index >= 0)
        {
            return index;
        }

        // Between two source characters' starts: inside a tab's spaces.
        index = ~index;
        return under || drawn - columnOf[index - 1] <= columnOf[index] - drawn ? index - 1 : index;
    }

    private void DrawNumber(DrawingContext context, double fieldX, int line, double y, bool bright)
    {
        var text = NumberText(line + 1, bright ? DiffPalette.ChangedLineNumber : DiffPalette.LineNumber);
        context.DrawText(text, new Point(fieldX + _numberWidth - NumberMargin - text.Width, y + ((RowHeight - text.Height) / 2)));
    }

    private void DrawFold(DrawingContext context, int row, DiffRow.Fold fold, double y)
    {
        context.FillRectangle(row == _currentRow ? DiffPalette.CurrentRow : DiffPalette.FoldRow, new Rect(0, y, _viewport.Width, RowHeight));
        var label = new FormattedText(
            string.Create(CultureInfo.InvariantCulture, $"⋯ {fold.Count} unchanged lines"),
            CultureInfo.InvariantCulture,
            FlowDirection.LeftToRight,
            _typeface,
            _fontSize,
            DiffPalette.ChangedLineNumber);
        context.DrawText(label, new Point((_viewport.Width - label.Width) / 2, y + ((RowHeight - label.Height) / 2)));
    }

    /// <summary>
    /// The side's layout in a text column of <paramref name="width"/>, from the last frame when it was drawn then; kept
    /// for the next frame either way.
    /// </summary>
    private SideText LayoutOf(int row, DiffSide side, int line, double width)
    {
        var key = (row, side);
        if (!_nextLayouts.TryGetValue(key, out var text))
        {
            if (!_layouts.Remove(key, out text))
            {
                text = CreateLayout(side, line, width, WashAt(row, side));
                LayoutsCreated++;
            }

            _nextLayouts[key] = text;
        }

        return text;
    }

    private FormattedText NumberText(int number, IBrush brush)
    {
        var key = (number, brush);
        if (!_nextNumbers.TryGetValue(key, out var text))
        {
            if (!_numbers.Remove(key, out text))
            {
                text = new FormattedText(
                    number.ToString(CultureInfo.InvariantCulture),
                    CultureInfo.InvariantCulture,
                    FlowDirection.LeftToRight,
                    _typeface,
                    _fontSize,
                    brush);
            }

            _nextNumbers[key] = text;
        }

        return text;
    }

    /// <summary>Disposes what the last frame drew and this one did not, and keeps this frame's for the next.</summary>
    private void EndFrame()
    {
        foreach (var text in _layouts.Values)
        {
            text.Layout.Dispose();
        }

        _layouts.Clear();
        _numbers.Clear();
        (_layouts, _nextLayouts) = (_nextLayouts, _layouts);
        (_numbers, _nextNumbers) = (_nextNumbers, _numbers);
    }

    /// <summary>Drops every cached layout and number: the rows, the font or (while wrapping) a column's width changed.</summary>
    private void ClearLayouts()
    {
        foreach (var text in _layouts.Values.Concat(_nextLayouts.Values))
        {
            text.Layout.Dispose();
        }

        _layouts.Clear();
        _nextLayouts.Clear();
        _numbers.Clear();
        _nextNumbers.Clear();
    }

    /// <summary>
    /// The line cut to <see cref="DrawnLineLimit"/> characters then "…", tabs expanded, in its syntax colours; wrapped to
    /// a text column of <paramref name="width"/> while wrapping.
    /// </summary>
    private SideText CreateLayout(DiffSide side, int line, double width, IBrush? wash)
    {
        var source = (side == DiffSide.Old ? _document.OldLines : _document.NewLines)[line];
        var (text, columnOf) = DrawnText(source);
        var sourceLength = Math.Min(source.Length, DrawnLineLimit);
        var spans = _colours?.ColoursOf(side, line) ?? [];
        var layout = new TextLayout(
            text,
            _typeface,
            _fontSize,
            wash is null ? DiffPalette.Text : DiffPalette.OnWash(DiffPalette.Text, wash, TextContrast),
            textWrapping: _wrap ? TextWrapping.Wrap : TextWrapping.NoWrap,
            maxWidth: _wrap ? Math.Max(1, width - (2 * TextPadding)) : double.PositiveInfinity,
            textStyleOverrides: spans.Count == 0 ? null : StyleOverrides(spans, columnOf, sourceLength, text.Length, wash));
        return new SideText(text, layout, columnOf, sourceLength);
    }

    /// <summary>
    /// The drawn text, and where each source character up to the cut starts in it (one more entry for the end); null
    /// when the two agree (no tab).
    /// </summary>
    private static (string Text, int[]? ColumnOf) DrawnText(string source)
    {
        var cut = source.Length > DrawnLineLimit ? string.Concat(source.AsSpan(0, DrawnLineLimit), Ellipsis) : source;
        if (!cut.Contains('\t', StringComparison.Ordinal))
        {
            return (cut, null);
        }

        var columnOf = new int[cut.Length + 1];
        var drawn = new StringBuilder(cut.Length + 8);
        for (var index = 0; index < cut.Length; index++)
        {
            columnOf[index] = drawn.Length;
            if (cut[index] == '\t')
            {
                drawn.Append(' ', TabWidth - (drawn.Length % TabWidth));
            }
            else
            {
                drawn.Append(cut[index]);
            }
        }

        columnOf[cut.Length] = drawn.Length;
        return (drawn.ToString(), columnOf);
    }

    /// <summary>The columns <see cref="DrawnText"/> gives the line, without building it.</summary>
    private static int DrawnColumns(string source)
    {
        var length = Math.Min(source.Length, DrawnLineLimit);
        var columns = 0;
        for (var index = 0; index < length; index++)
        {
            columns = source[index] == '\t' ? columns + TabWidth - (columns % TabWidth) : columns + 1;
        }

        return source.Length > DrawnLineLimit ? columns + 1 : columns;
    }

    /// <summary>
    /// Colour spans as non-overlapping text run overrides: applied in order so later spans win, clamped to the drawn
    /// source (never the "…"), mapped through the tab expansion.
    /// </summary>
    private ValueSpan<TextRunProperties>[] StyleOverrides(IReadOnlyList<ColourSpan> spans, int[]? columnOf, int sourceLength, int drawnLength, IBrush? wash)
    {
        var colourOf = new int[drawnLength];
        Array.Fill(colourOf, -1);
        for (var index = 0; index < spans.Count; index++)
        {
            var start = Math.Clamp(spans[index].Start, 0, sourceLength);
            var end = Math.Clamp(spans[index].Start + spans[index].Length, start, sourceLength);
            if (columnOf is not null)
            {
                (start, end) = (columnOf[start], columnOf[end]);
            }

            Array.Fill(colourOf, index, start, end - start);
        }

        List<ValueSpan<TextRunProperties>> overrides = [];
        for (var start = 0; start < drawnLength;)
        {
            var end = start + 1;
            while (end < drawnLength && colourOf[end] == colourOf[start])
            {
                end++;
            }

            if (colourOf[start] >= 0)
            {
                var brush = BrushOf(spans[colourOf[start]].Colour);
                // On a changed line a colour too near the wash's is a shade lighter or darker: a red word on a red line.
                brush = wash is null ? brush : DiffPalette.OnWash(brush, wash, GlanceContrast);
                overrides.Add(new ValueSpan<TextRunProperties>(
                    start,
                    end - start,
                    new GenericTextRunProperties(_typeface, _fontSize, foregroundBrush: brush)));
            }

            start = end;
        }

        return [.. overrides];
    }

    private static IBrush BrushOf(Color colour)
    {
        if (!ColourBrushes.TryGetValue(colour, out var brush))
        {
            brush = new ImmutableSolidColorBrush(colour);
            ColourBrushes[colour] = brush;
        }

        return brush;
    }

    /// <summary>The row's side when the row is a line row with a line on that side; null otherwise.</summary>
    private RowSide? SideOf(int row, DiffSide side) =>
        row >= 0 && row < Rows.Rows.Count && Rows.Rows[row] is DiffRow.Line line
            ? side == DiffSide.Old ? line.Old : line.New
            : null;

    private static int DigitsOf(int number)
    {
        var digits = 1;
        for (; number >= 10; number /= 10)
        {
            digits++;
        }

        return digits;
    }
}
