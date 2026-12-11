using Avalonia.Media;
using AvaloniaEdit.Rendering;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Editor;

/// <summary>
/// Fills the changed words of the visible lines, over the line tints. Spans are kept sorted by line, so each visible
/// line finds its own by binary search: O(visible lines × log spans + visible spans), never O(spans) (ADR 0007).
/// </summary>
internal sealed class WordBackground : IBackgroundRenderer
{
    private WordSpan[] _spans = [];
    private IBrush _wash = DiffPalette.ChangedWord;

    public KnownLayer Layer => KnownLayer.Background;

    internal IReadOnlyList<WordSpan> Spans => _spans;

    public void Set(IReadOnlyList<WordSpan> spans, IBrush wash)
    {
        ArgumentNullException.ThrowIfNull(spans);
        ArgumentNullException.ThrowIfNull(wash);
        var sorted = spans.Where(span => span.Length > 0).ToArray();
        Array.Sort(sorted, static (a, b) => a.Line != b.Line ? a.Line.CompareTo(b.Line) : a.Column.CompareTo(b.Column));
        _spans = sorted;
        _wash = wash;
    }

    public void Draw(TextView textView, DrawingContext drawingContext)
    {
        if (_spans.Length == 0 || !textView.VisualLinesValid)
        {
            return;
        }
        foreach (var visual in textView.VisualLines)
        {
            var line = visual.FirstDocumentLine;
            for (var index = FirstOn(line.LineNumber - 1); index < _spans.Length && _spans[index].Line == line.LineNumber - 1; index++)
            {
                // Clamped to the line's text: a span never reaches into the line break or past a text that changed.
                var span = _spans[index];
                var start = Math.Min(span.Column, line.Length);
                var end = Math.Min(span.Column + span.Length, line.Length);
                if (end <= start)
                {
                    continue;
                }
                foreach (var rect in BackgroundGeometryBuilder.GetRectsFromVisualSegment(
                    textView, visual, visual.GetVisualColumn(start), visual.GetVisualColumn(end)))
                {
                    drawingContext.FillRectangle(_wash, rect);
                }
            }
        }
    }

    /// <summary>The index of the first span on <paramref name="line"/> or after it.</summary>
    private int FirstOn(int line)
    {
        int low = 0, high = _spans.Length;
        while (low < high)
        {
            var middle = (low + high) / 2;
            if (_spans[middle].Line < line)
            {
                low = middle + 1;
            }
            else
            {
                high = middle;
            }
        }
        return low;
    }
}
