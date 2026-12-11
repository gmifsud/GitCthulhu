using System.Globalization;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.App.Panes;

/// <summary>One non-equal region as a band sees it: its lines in the side pane, its lines in RESULT, and its tint.</summary>
internal readonly record struct BandBlock(LineRange Side, LineRange Result, RegionTint Tint);

/// <summary>
/// The connector between a side pane and RESULT: one cubic-Bézier quad per non-equal block that is on screen in
/// either pane. Blocks are ordered, so a binary search finds the first candidate and a walk stops at the first block
/// past both viewports: O(log n + visible), never O(blocks) (ADR 0007).
/// </summary>
internal sealed class BandCanvas : Control
{
    private static readonly IPen[] Outlines = [.. Enum.GetValues<RegionTint>().Select(tint => (IPen)new Pen(RegionBackground.InkFor(tint), 1))];

    internal const double NumberMargin = 6;
    private const double NumberFontSize = 12;
    private const int MinimumDigits = 3;
    private const double BandArea = 24;   // the connectors' room between the two number fields

    private static readonly Typeface NumberTypeface = new("DejaVu Sans Mono, Cascadia Code, Consolas, Menlo, monospace");

    private readonly IEditorSurface _side;
    private readonly IEditorSurface _result;
    private readonly bool _sideIsLeft;
    private BandBlock[] _blocks = [];
    private IReadOnlyList<Run> _runs = [];
    private double _digitWidth = double.NaN;
    // The last frame's number texts, and this frame's being gathered; swapped after each frame, so neither reallocates.
    private Dictionary<(int Line, IBrush Brush), FormattedText> _texts = [];
    private Dictionary<(int Line, IBrush Brush), FormattedText> _nextTexts = [];

    public BandCanvas(IEditorSurface side, IEditorSurface result, bool sideIsLeft)
    {
        ArgumentNullException.ThrowIfNull(side);
        ArgumentNullException.ThrowIfNull(result);
        _side = side;
        _result = result;
        _sideIsLeft = sideIsLeft;
        ClipToBounds = true;
        IsHitTestVisible = false;
    }

    /// <summary>Whether the band also paints a gutter with both panes' line numbers (the diff window); the merge window leaves it off.</summary>
    internal bool ShowNumbers { get; init; }

    /// <summary>The display diff's runs: numbers of lines inside a non-Equal run are drawn brighter. Empty means every number is normal.</summary>
    internal IReadOnlyList<Run> Runs
    {
        get => _runs;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            _runs = value;
            InvalidateMeasure();
            InvalidateVisual();
        }
    }

    internal IReadOnlyList<BandBlock> Blocks => _blocks;

    /// <summary>How many number texts this band has laid out: a frame that shows only numbers already on show lays out none.</summary>
    internal int NumberTextsCreated { get; private set; }

    /// <summary>The width of one side's number field: the digits of the larger side's last line number, at least three, plus a margin each side. Short files keep a compact gutter.</summary>
    internal double NumberFieldWidth =>
        (Math.Max(MinimumDigits, DigitsOf(Math.Max(NumberedCount(_side), NumberedCount(_result)))) * DigitWidth) + (2 * NumberMargin);

    /// <summary>The width of one digit at the number font, measured once: the font never changes.</summary>
    private double DigitWidth
    {
        get
        {
            if (double.IsNaN(_digitWidth))
            {
                _digitWidth = NumberWidth(8);
            }
            return _digitWidth;
        }
    }

    private static int DigitsOf(int number)
    {
        var digits = 1;
        for (; number >= 10; number /= 10)
        {
            digits++;
        }
        return digits;
    }

    /// <summary>The width of the number's text at the number font.</summary>
    internal static double NumberWidth(int line) => NumberText(line, DiffPalette.LineNumber).Width;

    /// <summary>
    /// The number's text in <paramref name="brush"/>, from the last frame's texts when it was on show then; kept for the
    /// next frame either way. Scrolling a line lays out only the numbers it brings into view, and the cache never holds
    /// more than one screen of numbers. Number texts do not depend on the field's width, so nothing else invalidates them.
    /// </summary>
    private FormattedText CachedNumberText(int line, IBrush brush)
    {
        var key = (line, brush);
        if (!_texts.TryGetValue(key, out var text) && !_nextTexts.TryGetValue(key, out text))
        {
            text = NumberText(line, brush);
            NumberTextsCreated++;
        }
        _nextTexts[key] = text;
        return text;
    }

    private static FormattedText NumberText(int line, IBrush brush) => new(
        line.ToString(CultureInfo.InvariantCulture),
        CultureInfo.InvariantCulture,
        FlowDirection.LeftToRight,
        NumberTypeface,
        NumberFontSize,
        brush);

    /// <summary>The lines of the pane's file: a text ending in a line break has an empty last editor line that is not one of them.</summary>
    private static int NumberedCount(IEditorSurface pane) => pane is not AvaloniaEditSurface surface
        ? 0
        : surface.LineCount > 1 && surface.LineLength(surface.LineCount - 1) == 0 ? surface.LineCount - 1 : surface.LineCount;

    /// <summary>The numbers that would be drawn now: one per visible line of each pane (1-based), with the line's top on the canvas and whether it is in a changed run. Empty unless <see cref="ShowNumbers"/>.</summary>
    internal IEnumerable<(int Line, bool Left, double Y, bool Changed)> Numbers()
    {
        if (!ShowNumbers)
        {
            yield break;
        }
        foreach (var number in NumbersOf(_side, _sideIsLeft, static run => run.Old))
        {
            yield return number;
        }
        foreach (var number in NumbersOf(_result, !_sideIsLeft, static run => run.New))
        {
            yield return number;
        }
    }

    private IEnumerable<(int Line, bool Left, double Y, bool Changed)> NumbersOf(IEditorSurface pane, bool left, Func<Run, LineRange> range)
    {
        if (pane is not AvaloniaEditSurface)
        {
            yield break;
        }
        var count = NumberedCount(pane);
        var top = pane.VerticalOffset;
        var first = pane.YToLine(top);
        var last = Math.Min(pane.YToLine(top + pane.ViewportHeight), count - 1);
        for (var line = first; line <= last; line++)
        {
            yield return (line + 1, left, pane.LineToY(line) - top, IsChanged(line, range));
        }
    }

    /// <summary>True when <paramref name="line"/> is inside a non-Equal run, found by binary search: runs are ordered and their ends never decrease.</summary>
    private bool IsChanged(int line, Func<Run, LineRange> range)
    {
        int low = 0, high = _runs.Count;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (range(_runs[middle]).End > line)
            {
                high = middle;
            }
            else
            {
                low = middle + 1;
            }
        }
        // Empty ranges (an Added run's old side) never contain a line, and an Equal run may sit first at this end.
        for (var index = low; index < _runs.Count && range(_runs[index]).Start <= line; index++)
        {
            if (_runs[index].Kind != RunKind.Equal && range(_runs[index]).End > line)
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>Blocks that would be drawn right now: on screen in the side pane or in RESULT.</summary>
    internal int VisibleBlockCount => VisibleBlocks().Count();

    /// <summary>Replaces the blocks; they must be ordered by both side start and result start.</summary>
    internal void SetBlocks(IReadOnlyList<BandBlock> blocks)
    {
        ArgumentNullException.ThrowIfNull(blocks);
        _blocks = [.. blocks];
        InvalidateVisual();
    }

    /// <summary>Where a band's four corners sit on the canvas, each clamped to the canvas height.</summary>
    internal readonly record struct Quad(double SideStart, double SideEnd, double ResultStart, double ResultEnd, RegionTint Tint);

    /// <summary>The quads that would be drawn now. With sync off the panes can be far apart, so endpoints clamp to the viewport.</summary>
    internal IEnumerable<Quad> Quads()
    {
        var sideTop = _side.VerticalOffset;
        var resultTop = _result.VerticalOffset;
        var height = Bounds.Height;
        double Clamp(double y) => Math.Clamp(y, 0, height);
        foreach (var block in VisibleBlocks())
        {
            var sideStart = _side.LineToY(block.Side.Start) - sideTop;
            var sideEnd = Math.Max(_side.LineToY(block.Side.End) - sideTop, sideStart + 1);
            var resultStart = _result.LineToY(block.Result.Start) - resultTop;
            var resultEnd = Math.Max(_result.LineToY(block.Result.End) - resultTop, resultStart + 1);
            yield return new Quad(Clamp(sideStart), Clamp(sideEnd), Clamp(resultStart), Clamp(resultEnd), block.Tint);
        }
    }

    protected override Size MeasureOverride(Size availableSize) =>
        ShowNumbers ? new Size((2 * NumberFieldWidth) + BandArea, 0) : base.MeasureOverride(availableSize);

    public override void Render(DrawingContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        var (sideX, resultX) = _sideIsLeft ? (0.0, Bounds.Width) : (Bounds.Width, 0.0);
        var middle = Bounds.Width / 2;
        if (ShowNumbers)
        {
            context.DrawRectangle(DiffPalette.Gutter, null, new Rect(Bounds.Size));
        }
        foreach (var quad in Quads())
        {
            var geometry = new StreamGeometry();
            using (var figure = geometry.Open())
            {
                figure.BeginFigure(new Point(sideX, quad.SideStart), true);
                figure.CubicBezierTo(new Point(middle, quad.SideStart), new Point(middle, quad.ResultStart), new Point(resultX, quad.ResultStart));
                figure.LineTo(new Point(resultX, quad.ResultEnd));
                figure.CubicBezierTo(new Point(middle, quad.ResultEnd), new Point(middle, quad.SideEnd), new Point(sideX, quad.SideEnd));
                figure.EndFigure(true);
            }
            context.DrawGeometry(RegionBackground.WashFor(quad.Tint), Outlines[(int)quad.Tint], geometry);
        }
        if (ShowNumbers)
        {
            DrawNumbers(context);
        }
    }

    /// <summary>The left pane's numbers right-aligned in a field at the left edge, the right pane's left-aligned in one at the right edge.</summary>
    private void DrawNumbers(DrawingContext context)
    {
        var lineHeight = _side.LineToY(1);
        var field = NumberFieldWidth;
        foreach (var (line, left, y, changed) in Numbers())
        {
            var text = CachedNumberText(line, changed ? DiffPalette.ChangedLineNumber : DiffPalette.LineNumber);
            var x = left ? field - NumberMargin - text.Width : Bounds.Width - field + NumberMargin;
            context.DrawText(text, new Point(x, y + ((lineHeight - text.Height) / 2)));
        }
        _texts.Clear();
        (_texts, _nextTexts) = (_nextTexts, _texts);
    }

    /// <summary>
    /// Blocks on screen in the side pane or in RESULT: one window scan per pane (binary search, then walk while on
    /// screen), united by block index. O(log n + visible) however far apart the panes are scrolled.
    /// </summary>
    private IEnumerable<BandBlock> VisibleBlocks()
    {
        var (sideFrom, sideTo) = Window(_side, static block => block.Side);
        var (resultFrom, resultTo) = Window(_result, static block => block.Result);
        for (var index = sideFrom; index < sideTo; index++)
        {
            yield return _blocks[index];
        }
        for (var index = resultFrom; index < resultTo; index++)
        {
            if (index < sideFrom || index >= sideTo)
            {
                yield return _blocks[index];
            }
        }
    }

    /// <summary>The contiguous index range of blocks whose range in <paramref name="pane"/> touches its viewport.</summary>
    private (int From, int To) Window(IEditorSurface pane, Func<BandBlock, LineRange> range)
    {
        var first = pane.YToLine(pane.VerticalOffset);
        var last = pane.YToLine(pane.VerticalOffset + pane.ViewportHeight);
        int low = 0, high = _blocks.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (range(_blocks[middle]).End >= first)
            {
                high = middle;
            }
            else
            {
                low = middle + 1;
            }
        }
        var to = low;
        while (to < _blocks.Length && range(_blocks[to]).Start <= last)
        {
            to++;
        }
        return (low, to);
    }
}
