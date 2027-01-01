using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Media;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// One file's comparison as a code pane shows it: the two texts (an absent side is a version that does not exist), the
/// hunks between them, and what the headers name each side by. A hunk's actions are its buttons; none, for a pane that
/// only reads.
/// </summary>
internal sealed record CodeSource(
    string Path,
    FileStatus Status,
    string LeftRevision,
    string RightRevision,
    string LeftText,
    string RightText,
    bool LeftAbsent,
    bool RightAbsent,
    IReadOnlyList<WindowHunk> Hunks,
    string? OldPath = null,
    string? LeftBranch = null,
    string? RightBranch = null);

/// <summary>
/// The code view the diff window and the Outgoing window share: a find bar while open; a header over each side, or one
/// over a single column; a note line while there is something lasting to say; the rows in a scroller; the change marks.
/// It holds the view's choices (mode, collapse, wrap, text size and font), the folds opened in the file on show, and
/// find. It is hidden until the first comparison arrives. Find is in <c>CodePane.Find.cs</c>.
/// Its scroll bars are its own while <see cref="StaticScrollBars"/> is on: one right of the rows and one under them,
/// each there whenever there is something to scroll its way, so a long line can be seen to go on and be dragged to.
/// Off, the scroller's own bars come and go with the pointer.
/// </summary>
internal sealed partial class CodePane : Grid
{
    /// <summary>The two headers, the left one as wide as the view's old side.</summary>
    private readonly Grid _headers;
    private CodeSource? _source;
    private DiffMode _mode;
    private bool _collapseUnchanged;
    private bool _wrap;
    /// <summary>The split a view made later starts with.</summary>
    private readonly double _split;
    /// <summary>The text size, kept here so a view made later takes it.</summary>
    private double _fontSize = DiffView.DefaultFontSize;
    private readonly Dictionary<string, int> _zooms = new(StringComparer.Ordinal);
    private string? _textFont;
    /// <summary>The keys of the folds opened in <see cref="_foldsPath"/>: kept across a reload of it, cleared for another path.</summary>
    private readonly HashSet<int> _expandedFolds = [];
    private string? _foldsPath;
    /// <summary>The colours of the diff on show, kept so a rebuild of its rows does not highlight it again.</summary>
    private IRowColours? _colours;
    /// <summary>What GitCthulhu sent of them, if it fits; a reload keeps it for the sides that did not change.</summary>
    private SentColours? _sent;
    private bool _staticScrollBars = true;
    /// <summary>The line under changed text, kept here so a view made later takes it.</summary>
    private WordLine _wordLine = WordLine.Plain;
    private ScrollViewer? _scroller;
    /// <summary>True while the bars are being set from the scroller: they do not scroll it back.</summary>
    private bool _placingBars;

    /// <param name="clock">What times the find bar's delay after typing.</param>
    public CodePane(TimeProvider clock, DiffMode mode, bool collapseUnchanged, bool wrap, double split)
    {
        _mode = mode;
        _collapseUnchanged = collapseUnchanged;
        _wrap = wrap;
        _split = split;
        IsVisible = false;
        RowDefinitions = new RowDefinitions("Auto,Auto,Auto,*,Auto");
        ColumnDefinitions = new ColumnDefinitions("*,Auto,Auto");

        FindBar = new FindBar(clock);
        FindBar.SearchRequested += Search;
        FindBar.StepRequested += StepFind;
        FindBar.CloseRequested += CloseFind;
        LeftHeader = new PaneHeader();
        RightHeader = new PaneHeader();
        _headers = new Grid { ColumnDefinitions = new ColumnDefinitions("*,*") };
        SetColumn(RightHeader, 1);
        _headers.Children.Add(LeftHeader);
        _headers.Children.Add(RightHeader);
        var headerBar = new Border { [!Border.BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Gutter)) };
        NoteLine = new TextBlock
        {
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.AccentText)),
            [!TextBlock.BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Gutter)),
            [!TextBlock.FontSizeProperty] = UiText.Small,
            Padding = new Thickness(8, 0, 8, 4),
            TextWrapping = TextWrapping.Wrap,
            IsVisible = false,
        };
        SetColumnSpan(FindBar, 3);
        SetRow(headerBar, 1);
        SetColumnSpan(headerBar, 3);
        SetRow(_headers, 1);
        SetRow(NoteLine, 2);
        SetColumnSpan(NoteLine, 3);
        Children.Add(FindBar);
        Children.Add(headerBar);
        Children.Add(_headers);
        Children.Add(NoteLine);
    }

    /// <summary>A hunk's button, or its key, asked for the action on the hunk.</summary>
    public event Action<int, HunkAction>? HunkRequested;

    /// <summary>Ctrl and the wheel asked for the text one point larger (+1) or smaller (-1).</summary>
    public event Action<int>? FontSizeRequested;

    /// <summary>The user moved the divider between the two sides.</summary>
    public event Action? SplitChanged;

    /// <summary>The diff view, once the first comparison has arrived.</summary>
    internal DiffView? View { get; private set; }

    /// <summary>The document the view was last given.</summary>
    internal DiffDocument? Document { get; private set; }

    /// <summary>The bar of difference marks right of the view, made with it.</summary>
    internal RowChangeMarks? ChangeMarks { get; private set; }

    /// <summary>The pane's own bar right of the rows, made with the view: on show while the bars are static and the rows are taller than the view.</summary>
    internal ScrollBar? VerticalBar { get; private set; }

    /// <summary>The pane's own bar under the rows, made with the view: on show while the bars are static and a line is wider than its column.</summary>
    internal ScrollBar? HorizontalBar { get; private set; }

    /// <summary>The line under changed text, as Settings has it.</summary>
    internal WordLine WordLine
    {
        get => _wordLine;
        set
        {
            _wordLine = value;
            if (View is not null)
            {
                View.WordLine = value;
            }
        }
    }

    /// <summary>
    /// Whether the scroll bars stay on show (the pane's own, beside the rows) or come and go with the pointer (the
    /// scroller's, over the rows). On until told otherwise.
    /// </summary>
    internal bool StaticScrollBars
    {
        get => _staticScrollBars;
        set
        {
            if (value == _staticScrollBars)
            {
                return;
            }
            _staticScrollBars = value;
            PlaceScrollBars();
        }
    }

    /// <summary>Which code the left side is, over the old side; over both in one column.</summary>
    internal PaneHeader LeftHeader { get; }

    /// <summary>Which code the right side is, over the new side; hidden in one column.</summary>
    internal PaneHeader RightHeader { get; }

    /// <summary>Above the headers, while open (Ctrl+F): the needle, the case box, "n of m", previous, next, close.</summary>
    internal FindBar FindBar { get; }

    /// <summary>Between the headers and the code, while <see cref="SetNote"/> has something to say.</summary>
    internal TextBlock NoteLine { get; }

    /// <summary>The comparison on show; null before the first and after <see cref="Clear"/>.</summary>
    internal CodeSource? Source => _source;

    /// <summary>Why the comparison last shown is not aligned, or null.</summary>
    internal string? AlignmentNote { get; private set; }

    /// <summary>Whether the code is on show, not hidden behind a placeholder.</summary>
    internal bool IsShowing => View is { IsVisible: true };

    /// <summary>The share of the width the old side takes: the view's, or the one a view made later starts with.</summary>
    internal double Split => View?.Split ?? _split;

    /// <summary>How far a file may be zoomed out and in, in steps of a tenth of <see cref="FontSize"/>.</summary>
    internal const int MinZoomSteps = -8, MaxZoomSteps = 30;

    /// <summary>
    /// The size of code as Settings has it, clamped: one size for every file. What is drawn is this size zoomed as
    /// the file on show is (<see cref="ShownFontSize"/>).
    /// </summary>
    internal double FontSize
    {
        get => _fontSize;
        set
        {
            _fontSize = Math.Clamp(value, DiffView.MinFontSize, DiffView.MaxFontSize);
            ApplyFontSize();
        }
    }

    /// <summary>The zoom of the file on show, in steps; each file keeps its own while the window is open.</summary>
    internal int ZoomSteps => _zooms.GetValueOrDefault(_source?.Path ?? string.Empty);

    /// <summary>The size the code on show is drawn at: <see cref="FontSize"/> zoomed as this file is.</summary>
    internal double ShownFontSize =>
        Math.Clamp(_fontSize * (1 + (ZoomSteps / 10.0)), DiffView.MinFontSize, DiffView.MaxFontSize);

    /// <summary>Zooms the file on show in (+1) or out (-1) by a step; other files and the setting stay as they are.</summary>
    internal void Zoom(int by)
    {
        var (before, steps) = (ShownFontSize, ZoomSteps);
        SetZoom(Math.Clamp(steps + by, MinZoomSteps, MaxZoomSteps));
        if (ShownFontSize == before)
        {
            // At the largest or smallest size already: a step that shows nothing is not kept, or it would take as
            // many unseen steps to come back.
            SetZoom(steps);
        }
    }

    /// <summary>The file on show back at the size of the settings.</summary>
    internal void ResetZoom() => SetZoom(0);

    private void SetZoom(int steps)
    {
        var path = _source?.Path ?? string.Empty;
        if (steps == 0)
        {
            _zooms.Remove(path);
        }
        else
        {
            _zooms[path] = steps;
        }
        ApplyFontSize();
    }

    private void ApplyFontSize()
    {
        if (View is not null)
        {
            View.FontSize = ShownFontSize;
        }
    }

    /// <summary>An installed font for the text; null or empty for the view's own.</summary>
    internal string? TextFont
    {
        get => _textFont;
        set
        {
            _textFont = value;
            if (View is not null)
            {
                View.TextFont = value;
            }
        }
    }

    /// <summary>Shows <paramref name="source"/>: a reload of the same path keeps its open folds and its place.</summary>
    internal void Show(CodeSource source)
    {
        ArgumentNullException.ThrowIfNull(source);
        var samePath = _source?.Path == source.Path;
        _source = source;
        ApplyFontSize();          // this file's own zoom
        var document = DiffDocument.Create(source.LeftAbsent ? null : source.LeftText, source.RightAbsent ? null : source.RightText, source.Hunks);
        Document = document;
        if (source.Path != _foldsPath)
        {
            _expandedFolds.Clear();
            _foldsPath = source.Path;
        }
        _ = View ?? CreateView();
        AlignmentNote = document.Note;
        Colour(source, document, samePath ? _sent : null);
        if (FindBar.IsVisible)
        {
            // The needle stays; what it finds is the new diff's, from the current row on, without going anywhere.
            _allMatches = RowFind.All(document, FindBar.Needle, FindBar.MatchCase);
            _currentMatch = null;
        }
        ShowRows();
        SetShown(true);
    }

    /// <summary>Nothing is on show any more (a placeholder took its place): the pane hides, and its choices wait for the next comparison.</summary>
    internal void Clear()
    {
        _source = null;
        SetShown(false);
    }

    /// <summary>What stays true while the file is on show, said above the code; null or empty says nothing.</summary>
    internal void SetNote(string? note)
    {
        NoteLine.Text = note ?? string.Empty;
        NoteLine.IsVisible = !string.IsNullOrEmpty(note);
    }

    /// <summary>The view's choices, applied to the comparison on show, if any.</summary>
    internal void SetChoices(DiffMode mode, bool collapseUnchanged, bool wrap)
    {
        _mode = mode;
        _collapseUnchanged = collapseUnchanged;
        _wrap = wrap;
        if (View is not null)
        {
            View.Wrap = wrap;
        }
        ShowRows();
    }

    /// <summary>The palette changed: what is on show is coloured again and keeps its place.</summary>
    internal void Rehighlight()
    {
        if (_source is { } source && Document is { } document)
        {
            Colour(source, document, _sent);
            ShowRows();
        }
    }

    /// <summary>
    /// GitCthulhu's colours for the comparison on show: drawn in place of the window's own on each side they fit.
    /// False, and nothing changes, when nothing is on show or they fit neither side.
    /// </summary>
    internal bool UseColours(CodeColours sent)
    {
        ArgumentNullException.ThrowIfNull(sent);
        if (_source is not { } source || Document is not { } document
            || SentColours.For(sent, document, RowHighlighter.For(source.Path, document)) is not { } colours)
        {
            return false;
        }
        _sent = colours;
        _colours = colours;
        ShowRows();
        return true;
    }

    /// <summary>Whether the side on show is drawn in the colours GitCthulhu sent.</summary>
    internal bool UsesSentColours(DiffSide side) => _source is not null && (_sent?.Covers(side) ?? false);

    /// <summary>The window's own colours for the document, under those of <paramref name="sent"/> that still fit it.</summary>
    private void Colour(CodeSource source, DiffDocument document, SentColours? sent)
    {
        var own = RowHighlighter.For(source.Path, document);
        _sent = sent?.KeptFor(document, own);
        _colours = (IRowColours?)_sent ?? own;
    }

    /// <summary>
    /// To the first row of the difference after (or before) the one at the current row, or after (before) the current
    /// row; past either end, wrap. It steps through the differences the toolbar counts (the display diff's runs), not
    /// git's hunks: one hunk may hold several.
    /// </summary>
    internal void StepHunk(bool forward)
    {
        if (View is not { IsVisible: true } view)
        {
            return;
        }
        var target = view.Rows.NextDifference(view.CurrentRow, forward);
        if (target >= 0)
        {
            view.GoToRow(view.Rows.FirstRowOfDifference(target));
        }
    }

    /// <summary>Every line of the side the pointer was last in.</summary>
    internal void SelectAll()
    {
        if (View is { IsVisible: true } view)
        {
            view.SelectAll(view.PointerSide);
        }
    }

    /// <summary>The view's selected text onto the clipboard; whatever the clipboard throws is the caller's to report.</summary>
    internal Task CopyAsync() => View is { IsVisible: true } view ? view.CopyAsync() : Task.CompletedTask;

    /// <summary>
    /// Builds the rows of the comparison on show with the pane's choices and open folds, and gives them to the view,
    /// with the hunk actions, the change marks and the headers. A reload of the same file, a toggle or an opened fold
    /// keeps the place: the view finds the top and current rows' lines in the new rows.
    /// </summary>
    private void ShowRows()
    {
        if (_source is not { } source || Document is not { } document || View is not { } view)
        {
            return;
        }
        var rows = RowBuilder.Build(document, new ViewOptions(_mode, _collapseUnchanged), _expandedFolds);
        view.Show(document, rows, _colours);
        view.SetHunkActions(document.Note is null ? source.Hunks : []);
        ChangeMarks!.Set(rows);
        SetHeaders(source, document, rows.Layout);
        ShowFindMarks();
    }

    /// <summary>A fold was clicked (or Entered): its lines show, and stay shown across reloads of this file.</summary>
    private void OnFoldActivated(int key)
    {
        if (_expandedFolds.Add(key))
        {
            ShowRows();
        }
    }

    /// <summary>The view in a scroller under the headers, and the change marks right of it.</summary>
    private DiffView CreateView()
    {
        var view = new DiffView { FontSize = ShownFontSize, TextFont = _textFont, Split = _split, Wrap = _wrap, WordLine = _wordLine };
        view.HunkRequested += (hunk, action) => HunkRequested?.Invoke(hunk, action);
        view.FontSizeRequested += delta => FontSizeRequested?.Invoke(delta);
        view.FoldActivated += OnFoldActivated;
        view.SplitChanged += _ => SplitChanged?.Invoke();
        // The extent, the viewport and the split all raise it: the left header stays as wide as the old side.
        view.ScrollInvalidated += (_, _) => PlaceHeaders();
        var scroller = new ScrollViewer { Content = view };
        _scroller = scroller;
        VerticalBar = OwnBar(Avalonia.Layout.Orientation.Vertical);
        HorizontalBar = OwnBar(Avalonia.Layout.Orientation.Horizontal);
        // The scroller says when the wheel or a key moved the rows; the view, when its extent or its viewport changed.
        scroller.ScrollChanged += (_, _) => PlaceScrollBars();
        view.ScrollInvalidated += (_, _) => PlaceScrollBars();
        ChangeMarks = new RowChangeMarks(view);
        SetRow(scroller, 3);
        SetRow(VerticalBar, 3);
        SetColumn(VerticalBar, 1);
        SetRow(ChangeMarks, 3);
        SetColumn(ChangeMarks, 2);
        SetRow(HorizontalBar, 4);
        Children.Add(scroller);
        Children.Add(VerticalBar);
        Children.Add(ChangeMarks);
        Children.Add(HorizontalBar);
        View = view;
        PlaceScrollBars();
        return view;
    }

    /// <summary>One of the pane's own bars: always whole, never fading, and dragging it scrolls the rows.</summary>
    private ScrollBar OwnBar(Avalonia.Layout.Orientation orientation)
    {
        var bar = new ScrollBar { Orientation = orientation, AllowAutoHide = false, Visibility = ScrollBarVisibility.Hidden, Focusable = false };
        bar.ValueChanged += (_, _) =>
        {
            if (!_placingBars && _scroller is { } scroller && VerticalBar is { } vertical && HorizontalBar is { } horizontal)
            {
                scroller.Offset = new Vector(horizontal.Value, vertical.Value);
            }
        };
        return bar;
    }

    /// <summary>
    /// Static: the scroller's own bars are hidden (it still scrolls) and the pane's show where the rows are, each only
    /// while there is something to scroll its way. Otherwise the scroller's bars are back and the pane's are gone.
    /// </summary>
    private void PlaceScrollBars()
    {
        if (_scroller is not { } scroller || View is not { } view || VerticalBar is not { } vertical || HorizontalBar is not { } horizontal)
        {
            return;
        }
        var visibility = _staticScrollBars ? ScrollBarVisibility.Hidden : ScrollBarVisibility.Auto;
        scroller.HorizontalScrollBarVisibility = visibility;
        scroller.VerticalScrollBarVisibility = visibility;
        _placingBars = true;
        try
        {
            Place(vertical, view.Extent.Height, view.Viewport.Height, view.Offset.Y, view.ScrollSize.Height);
            Place(horizontal, view.Extent.Width, view.Viewport.Width, view.Offset.X, view.ScrollSize.Width);
        }
        finally
        {
            _placingBars = false;
        }

        void Place(ScrollBar bar, double extent, double viewport, double offset, double step)
        {
            // Under half a pixel is rounding, not something to scroll to.
            var most = extent - viewport >= 0.5 ? extent - viewport : 0;
            // A scroll bar decides for itself whether it shows, from this: Auto is "while there is somewhere to go".
            bar.Visibility = _staticScrollBars ? ScrollBarVisibility.Auto : ScrollBarVisibility.Hidden;
            bar.Maximum = most;
            bar.ViewportSize = viewport;
            bar.SmallChange = step;
            bar.LargeChange = viewport;
            bar.Value = Math.Clamp(offset, 0, most);
        }
    }

    private void PlaceHeaders()
    {
        var width = View?.DividerCentre is double centre ? new GridLength(centre) : new GridLength(1, GridUnitType.Star);
        if (_headers.ColumnDefinitions[0].Width != width)
        {
            _headers.ColumnDefinitions[0].Width = width;
        }
    }

    private void SetShown(bool visible)
    {
        if (View is not null)
        {
            View.IsVisible = IsVisible = visible;
        }
    }

    /// <summary>
    /// Two columns: each side's branch, revision and path over it. One column: one header, "branch · left → right  path",
    /// with both branches only when they differ, or the existing side alone for a file with one side; the right header
    /// hides. A renamed file names where it was on the left: its old path over the left side, or "old → path" in the
    /// one header. The file's status stands after the path, once: over the newer side, or in the one header.
    /// </summary>
    private void SetHeaders(CodeSource source, DiffDocument document, RowLayout layout)
    {
        var left = HeaderSide.Of(source.LeftBranch, source.LeftRevision);
        var right = HeaderSide.Of(source.RightBranch, source.RightRevision);
        var oneColumn = layout == RowLayout.OneColumn;
        if (oneColumn)
        {
            HeaderSide[] sides = (document.LeftAbsent, document.RightAbsent) switch
            {
                (true, false) => [right],
                (false, true) => [left],
                _ => [left, right.Branch == left.Branch ? right with { Branch = null } : right],
            };
            LeftHeader.Set(sides, source.OldPath is { } oldPath ? $"{oldPath} → {source.Path}" : source.Path, source.Status);
        }
        else
        {
            LeftHeader.Set([left], source.OldPath ?? source.Path);
        }
        RightHeader.Set([right], source.Path, source.Status);
        SetColumnSpan(LeftHeader, oneColumn ? 2 : 1);
        RightHeader.IsVisible = !oneColumn;
    }
}
