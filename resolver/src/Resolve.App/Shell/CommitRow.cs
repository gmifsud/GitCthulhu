using System.Globalization;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.OutgoingWindow;

namespace Resolve.App.Shell;

/// <summary>
/// One commit in the Outgoing window's list: its place in the graph (<see cref="LaneMark"/>), its short id and its
/// summary cut at the end; the tool tip gives the summary whole, the author and the date.
/// </summary>
internal sealed class CommitRow : DockPanel
{
    /// <summary>How much of an id the list shows.</summary>
    internal const int ShortIdLength = 7;

    /// <param name="lanes">The widest row's count of lanes: every row keeps that room, so the ids line up.</param>
    public CommitRow(OutgoingRow commit, int lanes, bool marked)
    {
        ArgumentNullException.ThrowIfNull(commit);
        Commit = commit;
        Lane = new LaneMark(commit.Lanes, lanes) { Hollow = marked };
        IdText = new TextBlock
        {
            Text = ShortId(commit.Id),
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.AccentText)),
            Margin = new Thickness(4, 0, 8, 0),
            VerticalAlignment = VerticalAlignment.Center,
        };
        SummaryText = new TextBlock
        {
            Text = commit.Summary,
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        SetDock(Lane, Dock.Left);
        SetDock(IdText, Dock.Left);
        Children.Add(Lane);
        Children.Add(IdText);
        Children.Add(SummaryText);
        var date = DateTimeOffset.FromUnixTimeSeconds(commit.Time).ToLocalTime().ToString("d MMM yyyy HH:mm", CultureInfo.InvariantCulture);
        ToolTip.SetTip(this, $"{commit.Summary}\n{commit.Author}, {date}{(commit.Merge ? "\nMerge commit" : string.Empty)}");
    }

    internal OutgoingRow Commit { get; }

    internal LaneMark Lane { get; }

    internal TextBlock IdText { get; }

    internal TextBlock SummaryText { get; }

    internal static string ShortId(string id) => id.Length <= ShortIdLength ? id : id[..ShortIdLength];
}

/// <summary>
/// The graph beside one commit: a dot on the commit's lane, a line for each lane that passes, and one from the dot to
/// each lane it joins above and below. The lanes are worked out by GitCthulhu; this only draws them. A hollow dot marks
/// a commit the note above the code is about.
/// </summary>
internal sealed class LaneMark : Control
{
    internal const double LaneWidth = 12;
    internal const double DotRadius = 3.5;

    private readonly OutgoingLanes _lanes;

    public LaneMark(OutgoingLanes lanes, int laneCount)
    {
        ArgumentNullException.ThrowIfNull(lanes);
        _lanes = lanes;
        Width = Math.Max(1, laneCount) * LaneWidth;
        ClipToBounds = true;
    }

    /// <summary>Drawn as a ring, not a filled dot.</summary>
    internal bool Hollow
    {
        get;
        set
        {
            if (field != value)
            {
                field = value;
                InvalidateVisual();
            }
        }
    }

    /// <summary>The lines this row draws, as (from lane, to lane, part): for tests.</summary>
    internal IReadOnlyList<(int From, int To, string Part)> Lines =>
    [
        .. _lanes.Through.Select(lane => (lane, lane, "through")),
        .. _lanes.Up.Select(lane => (lane, _lanes.Node, "up")),
        .. _lanes.Down.Select(lane => (_lanes.Node, lane, "down")),
    ];

    public override void Render(DrawingContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        var height = Bounds.Height;
        var middle = height / 2;
        var line = new Pen(DiffPalette.DimText, 1.5);
        var node = new Point(X(_lanes.Node), middle);
        foreach (var lane in _lanes.Through)
        {
            context.DrawLine(line, new Point(X(lane), 0), new Point(X(lane), height));
        }
        foreach (var lane in _lanes.Up)
        {
            Join(context, line, new Point(X(lane), 0), node);
        }
        foreach (var lane in _lanes.Down)
        {
            Join(context, line, new Point(X(lane), height), node);
        }
        if (Hollow)
        {
            context.DrawEllipse(DiffPalette.EditorBackground, new Pen(DiffPalette.AccentText, 1.5), node, DotRadius, DotRadius);
        }
        else
        {
            context.DrawEllipse(DiffPalette.AccentText, null, node, DotRadius, DotRadius);
        }
    }

    private static double X(int lane) => (lane * LaneWidth) + (LaneWidth / 2);

    /// <summary>A line from the row's edge to the dot: straight on the dot's own lane, a curve from another.</summary>
    private static void Join(DrawingContext context, Pen pen, Point edge, Point node)
    {
        if (edge.X == node.X)
        {
            context.DrawLine(pen, edge, node);
            return;
        }
        var curve = new StreamGeometry();
        using (var path = curve.Open())
        {
            path.BeginFigure(edge, isFilled: false);
            path.CubicBezierTo(new Point(edge.X, node.Y), new Point(edge.X, node.Y), node);
            path.EndFigure(isClosed: false);
        }
        context.DrawGeometry(null, pen, curve);
    }
}
