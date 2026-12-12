using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Presenters;
using Avalonia.Controls.Primitives;
using Avalonia.Controls.Templates;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.TextFormatting;
using Avalonia.Styling;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// The diff window GitCthulhu drives over stdin and stdout: a toolbar (step through the changes and the files, and
/// their counts; unified or side by side; collapse unchanged lines; wrap long lines), a file list (with two files or more), the diff
/// view (a find bar while open; a header over each side, or one over a single column; the rows; the change marks) or a
/// placeholder, and a status line. It draws what it is told and sends back what the user asks for; it never runs git,
/// and it never takes focus or comes to the front when a message arrives. Find is in <c>DiffWindow.Find.cs</c>, the
/// remembered state in <c>DiffWindow.State.cs</c>, the palette over the system accent in <c>DiffWindow.Theme.cs</c>.
/// </summary>
public sealed partial class DiffWindow : Window
{
    internal const string AppTitle = "Cthulhu Resolve";
    private const double Gap = 8;
    /// <summary>The width the file list's splitter takes in the layout: the list's margin is the rest of the gap.</summary>
    private const double SplitterWidth = 4;
    /// <summary>The splitter's grab area: the whole gap between the list and the view, over the list's margin too.</summary>
    private const double SplitterGrabWidth = Gap;
    private const double HeaderFontSize = 12;

    /// <summary>How long a status stays unless something replaces it: it may stop being true without word.</summary>
    internal static readonly TimeSpan StatusLifetime = TimeSpan.FromSeconds(5);

    private readonly DiffWindowLink _link;
    private readonly Func<string, Task<bool>> _confirm;
    private readonly TimeProvider _clock;
    private readonly Grid _body;
    /// <summary>The headers, the view in its scroller and the change marks; made with the view.</summary>
    private Grid? _pane;
    /// <summary>The two headers, the left one as wide as the view's old side.</summary>
    private readonly Grid _headers;
    private ToWindow.Show? _show;
    /// <summary>Why the diff on show is not aligned, or null.</summary>
    private string? _note;
    private long? _seq;
    private string _status = string.Empty;
    /// <summary>Counts the shown status down; disposed when it goes, and when the window closes.</summary>
    private ITimer? _statusTimer;
    private long _statusNumber;
    /// <summary>The text size, kept here so a view made later takes it.</summary>
    private double _fontSize = DiffView.DefaultFontSize;
    private bool _selecting;
    private bool _linkClosed;
    private bool _closed;
    /// <summary>Where the window's state is kept, or null to keep nothing.</summary>
    private readonly string? _statePath;
    /// <summary>The state as loaded or last saved: the fields this window does not use yet pass through it.</summary>
    private DiffWindowState _state;
    /// <summary>The file list's width, kept while the list hides.</summary>
    private double _fileListWidth;
    /// <summary>The keys of the folds opened in <see cref="_foldsPath"/>: kept across a reload of it, cleared for another path.</summary>
    private readonly HashSet<int> _expandedFolds = [];
    private string? _foldsPath;
    /// <summary>The colours of the diff on show, kept so a rebuild of its rows does not highlight it again.</summary>
    private RowHighlighter? _colours;
    /// <summary>Every match of the find bar's needle in the document on show, in <see cref="RowFind"/>'s order; empty while the bar is closed.</summary>
    private IReadOnlyList<FindMatch> _allMatches = [];
    /// <summary>The matches as the rows on show have them, in row order: in one column, an equal line's match once.</summary>
    private List<FindMatch> _shownMatches = [];
    /// <summary>The current match, kept by value so a rebuild of the rows finds it again; null for none.</summary>
    private FindMatch? _currentMatch;

    /// <param name="diagnostics">Where bad lines and broken pipes are reported; standard error when null.</param>
    /// <param name="clock">What times a status out; the system clock when null.</param>
    /// <param name="statePath">Where the window's size, place and splits are kept between runs; null keeps nothing.</param>
    public DiffWindow(
        TextReader input,
        TextWriter output,
        Func<string, Task<bool>> confirm,
        TextWriter? diagnostics = null,
        TimeProvider? clock = null,
        string? statePath = null)
    {
        ArgumentNullException.ThrowIfNull(input);
        ArgumentNullException.ThrowIfNull(output);
        ArgumentNullException.ThrowIfNull(confirm);
        _clock = clock ?? TimeProvider.System;
        _link = new DiffWindowLink(input, output, diagnostics ?? Console.Error);
        _confirm = confirm;
        _statePath = statePath;
        _state = statePath is null ? new DiffWindowState() : DiffWindowState.Load(statePath);
        _fileListWidth = _state.FileListWidth;

        Title = AppTitle;
        ShowActivated = false;
        // No smaller than a size the state would keep: a saved size is always one it loads.
        MinWidth = DiffWindowState.MinWidth;
        MinHeight = DiffWindowState.MinHeight;
        ApplyPlace();
        LayPaletteOverAccent();

        FileList = new ListBox
        {
            Margin = new Thickness(0, 0, Gap - SplitterWidth, 0),
            IsVisible = false,
            ItemTemplate = new FuncDataTemplate<WindowFile>((file, _) => file is null ? null : new FileListRow(file)),
        };
        FileList.Styles.Add(new Style(x => x.OfType<ListBoxItem>())
        {
            Setters = { new Setter(ListBoxItem.PaddingProperty, new Thickness(6, 3)) },
        });
        // Over the theme's accent, in every state of a selected row (pointer over, pressed, focused).
        FileList.Styles.Add(new Style(x => x.OfType<ListBoxItem>().Class(":selected").Template().OfType<ContentPresenter>().Name("PART_ContentPresenter"))
        {
            Setters = { new Setter(ContentPresenter.BackgroundProperty, DiffPalette.Selection) },
        });
        FileList.SelectionChanged += OnFileSelected;
        FileListSplitter = new GridSplitter
        {
            Width = SplitterGrabWidth,
            // Reaches back over the list's margin, so the grab is wider than the column it takes and the layout is unchanged.
            Margin = new Thickness(SplitterWidth - SplitterGrabWidth, 0, 0, 0),
            MinWidth = 0,
            ResizeDirection = GridResizeDirection.Columns,
            IsVisible = false,
        };
        // Quiet at rest, the palette's hover under the pointer: styles, so the hover can override the rest.
        FileListSplitter.Styles.Add(new Style(x => x.OfType<GridSplitter>())
        {
            Setters = { new Setter(GridSplitter.BackgroundProperty, Brushes.Transparent) },
        });
        FileListSplitter.Styles.Add(new Style(x => x.OfType<GridSplitter>().Class(":pointerover"))
        {
            Setters = { new Setter(GridSplitter.BackgroundProperty, DiffPalette.Hover) },
        });
        FileListSplitter.DragCompleted += (_, _) => OnFileListResized();
        PlaceholderText = new TextBlock
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.7,
            IsVisible = false,
        };
        StatusLine = new TextBlock { Margin = new Thickness(0, Gap, 0, 0), TextWrapping = TextWrapping.Wrap };
        LeftHeader = Header();
        RightHeader = Header();
        _headers = new Grid { ColumnDefinitions = new ColumnDefinitions("*,*") };
        Grid.SetColumn(RightHeader, 1);
        _headers.Children.Add(LeftHeader);
        _headers.Children.Add(RightHeader);

        // The list, its splitter, then the diff or the placeholder.
        _body = new Grid
        {
            ColumnDefinitions =
            {
                new ColumnDefinition(new GridLength(_fileListWidth)),
                new ColumnDefinition(GridLength.Auto),
                new ColumnDefinition(1, GridUnitType.Star),
            },
            RowDefinitions = new RowDefinitions("*,Auto"),
            Margin = new Thickness(Gap),
        };
        Place(FileList, 0, 0);
        Place(FileListSplitter, 1, 0);
        Place(PlaceholderText, 2, 0);
        Place(StatusLine, 0, 1);
        Grid.SetColumnSpan(StatusLine, 3);
        FindBar = new FindBar(_clock);
        FindBar.SearchRequested += Search;
        FindBar.StepRequested += StepFind;
        FindBar.CloseRequested += CloseFind;
        ShowFileList(false);

        PreviousChangeButton = ToolbarButton("↑", "Previous change (Shift+F7)", () => StepHunk(forward: false));
        NextChangeButton = ToolbarButton("↓", "Next change (F7)", () => StepHunk(forward: true));
        PreviousFileButton = ToolbarButton("←", "Previous file (Shift+F8)", () => StepFile(forward: false));
        NextFileButton = ToolbarButton("→", "Next file (F8)", () => StepFile(forward: true));
        FilesText = ToolbarText();
        DifferencesText = ToolbarText();
        UnifiedButton = ToolbarToggle("Unified", "One column, old lines above new; off, side by side", _state.Mode == DiffMode.Unified);
        CollapseButton = ToolbarToggle("Collapse unchanged", "Fold unchanged lines away from the changes", _state.CollapseUnchanged);
        WrapButton = ToolbarToggle("Wrap", "Wrap long lines to the width of their column", _state.Wrap);
        var toolbar = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 4,
            Margin = new Thickness(Gap, Gap, Gap, 0),
            Children =
            {
                PreviousChangeButton,
                NextChangeButton,
                new Border { Width = Gap * 2 },
                PreviousFileButton,
                FilesText,
                NextFileButton,
                new Border { Width = Gap * 2 },
                DifferencesText,
                new Border { Width = Gap * 2 },
                UnifiedButton,
                CollapseButton,
                WrapButton,
            },
        };
        var root = new Grid { RowDefinitions = new RowDefinitions("Auto,*") };
        Grid.SetRow(_body, 1);
        root.Children.Add(toolbar);
        root.Children.Add(_body);
        Background = DiffPalette.EditorBackground;
        UpdateToolbar();
        Content = root;

        AddHandler(KeyDownEvent, OnKeyDown, RoutingStrategies.Tunnel);
        Opened += (_, _) => _link.Start(Receive, OnInputEnded);
        // Before the window goes, while its size and place can still be read.
        Closing += (_, _) => SaveState();
        Closed += OnClosed;
    }

    /// <summary>The diff view, once the first diff has arrived.</summary>
    internal DiffView? View { get; private set; }

    /// <summary>The document the view was last given.</summary>
    internal DiffDocument? Document { get; private set; }

    /// <summary>The bar of difference marks right of the view, made with it.</summary>
    internal RowChangeMarks? ChangeMarks { get; private set; }

    /// <summary>The left side's label and the file's path, over the old side.</summary>
    internal TextBlock LeftHeader { get; }

    /// <summary>The right side's label and the file's path, over the new side.</summary>
    internal TextBlock RightHeader { get; }

    /// <summary>The files of the diff on show, as <see cref="WindowFile"/>s drawn by <see cref="FileListRow"/>.</summary>
    internal ListBox FileList { get; }

    /// <summary>Between the file list and the diff; it shows and hides with the list.</summary>
    internal GridSplitter FileListSplitter { get; }

    /// <summary>The width the file list's column takes now: 0 while the list hides.</summary>
    internal double FileListColumnWidth => _body.ColumnDefinitions[0].ActualWidth;

    internal TextBlock PlaceholderText { get; }

    internal TextBlock StatusLine { get; }

    internal Button PreviousChangeButton { get; }

    internal Button NextChangeButton { get; }

    internal Button PreviousFileButton { get; }

    internal Button NextFileButton { get; }

    /// <summary>Which file of how many is on show: "2/5 files".</summary>
    internal TextBlock FilesText { get; }

    /// <summary>How many differences the file on show has: "1 difference", "3 differences".</summary>
    internal TextBlock DifferencesText { get; }

    /// <summary>Checked, one column with each change's old lines above its new ones; unchecked, side by side.</summary>
    internal ToggleButton UnifiedButton { get; }

    /// <summary>Checked, unchanged lines away from the changes fold into rows that open when clicked.</summary>
    internal ToggleButton CollapseButton { get; }

    /// <summary>Checked, long lines wrap to the width of their column.</summary>
    internal ToggleButton WrapButton { get; }

    /// <summary>Above the view, while open (Ctrl+F): the needle, the case box, "n of m", previous, next, close.</summary>
    internal FindBar FindBar { get; }

    private void Place(Control control, int column, int row)
    {
        Grid.SetColumn(control, column);
        Grid.SetRow(control, row);
        _body.Children.Add(control);
    }

    private static TextBlock Header() => new()
    {
        Foreground = DiffPalette.Text,
        FontSize = HeaderFontSize,
        Margin = new Thickness(8, 4),
        TextTrimming = TextTrimming.CharacterEllipsis,
    };

    /// <summary>A toolbar button that does what its key does, then gives focus back to the view so the keys keep working.</summary>
    private Button ToolbarButton(string glyph, string tip, Action act)
    {
        var button = new Button { Content = glyph, Padding = new Thickness(8, 2), MinWidth = 0 };
        ToolTip.SetTip(button, tip);
        button.Click += (_, _) =>
        {
            act();
            KeepKeysWorking();
        };
        return button;
    }

    /// <summary>A toolbar toggle for a view choice: a change rebuilds the rows on show and is saved.</summary>
    private ToggleButton ToolbarToggle(string label, string tip, bool isChecked)
    {
        var toggle = new ToggleButton { Content = label, Padding = new Thickness(8, 2), MinWidth = 0, IsChecked = isChecked };
        ToolTip.SetTip(toggle, tip);
        toggle.IsCheckedChanged += (_, _) => OnViewChoiceChanged();
        return toggle;
    }

    private static TextBlock ToolbarText() => new()
    {
        Foreground = DiffPalette.Text,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(4, 0),
    };

    /// <summary>The toolbar's counts and which arrows can act, for the diff on show (none for a placeholder).</summary>
    private void UpdateToolbar()
    {
        var view = _show is not null && View is { IsVisible: true } shown ? shown : null;
        var differences = view?.Rows.DifferenceCount ?? 0;
        // Under a note the sides are not aligned, so there is no count to give: the status line says why.
        DifferencesText.Text = view is null || _note is not null ? string.Empty : differences == 1 ? "1 difference" : $"{differences} differences";
        PreviousChangeButton.IsEnabled = NextChangeButton.IsEnabled = differences > 0;

        var files = _show?.Files ?? [];
        var index = _show is { } show ? files.Select(file => file.Path).ToList().IndexOf(show.Path) : -1;
        FilesText.Text = _show is null ? string.Empty : index < 0 ? $"{files.Count} files" : $"{index + 1}/{files.Count} files";
        PreviousFileButton.IsEnabled = NextFileButton.IsEnabled = files.Count >= 2;

        // A file with one side is one column either way: the toggle keeps the choice it would apply.
        CollapseButton.IsEnabled = WrapButton.IsEnabled = view is not null;
        UnifiedButton.IsEnabled = view is not null && Document is { LeftAbsent: false, RightAbsent: false };
    }

    // ---- GitCthulhu to the window ----

    private void Receive(ToWindow message)
    {
        if (_closed)
        {
            return;
        }
        switch (message)
        {
            case ToWindow.Show show:
                OnShow(show);
                break;
            case ToWindow.Placeholder placeholder:
                OnPlaceholder(placeholder);
                break;
            case ToWindow.Status status:
                SetStatus(status.Text);
                break;
            case ToWindow.Settings settings:
                SetFontSize(settings.FontSize);
                break;
            case ToWindow.Close:
                CloseFromLink();
                break;
        }
    }

    private void OnShow(ToWindow.Show show)
    {
        NewDiff(show.Seq);
        _show = show;
        Title = $"{RepositoryFolder(show.Repository)} — {show.Path}";
        var document = DiffDocument.Create(show.LeftAbsent ? null : show.LeftText, show.RightAbsent ? null : show.RightText, show.Hunks);
        Document = document;
        if (show.Path != _foldsPath)
        {
            _expandedFolds.Clear();
            _foldsPath = show.Path;
        }
        _ = View ?? CreateView();
        _note = document.Note;
        _colours = RowHighlighter.For(show.Path, document);
        if (FindBar.IsVisible)
        {
            // The needle stays; what it finds is the new diff's, from the current row on, without going anywhere.
            _allMatches = RowFind.All(document, FindBar.Needle, FindBar.MatchCase);
            _currentMatch = null;
        }
        ShowRows();
        ShowView(true);
        PlaceholderText.IsVisible = false;
        ListFiles(show);
        UpdateStatus();
        UpdateToolbar();
        KeepKeysWorking();
    }

    /// <summary>
    /// Builds the rows of the diff on show with the window's choices and open folds, and gives them to the view, with
    /// the hunk actions, the change marks and the headers. A reload of the same file, a toggle or an opened fold keeps
    /// the place: the view finds the top and current rows' lines in the new rows.
    /// </summary>
    private void ShowRows()
    {
        if (_show is not { } show || Document is not { } document || View is not { } view)
        {
            return;
        }
        var rows = RowBuilder.Build(document, new ViewOptions(_state.Mode, _state.CollapseUnchanged), _expandedFolds);
        view.Show(document, rows, _colours);
        view.SetHunkActions(document.Note is null ? show.Hunks : []);
        ChangeMarks!.Set(rows);
        SetHeaders(show, document, rows.Layout);
        ShowFindMarks();
    }

    /// <summary>
    /// Two columns: each side's label and the path over it. One column: one header, "left → right  path", or the
    /// existing side's label alone for a file with one side; the right header hides. A renamed file names where it was
    /// on the left: its old path over the left side, or "old → path" in the one header.
    /// </summary>
    private void SetHeaders(ToWindow.Show show, DiffDocument document, RowLayout layout)
    {
        var oneColumn = layout == RowLayout.OneColumn;
        var label = (document.LeftAbsent, document.RightAbsent) switch
        {
            (true, false) => show.RightLabel,
            (false, true) => show.LeftLabel,
            _ => $"{show.LeftLabel} → {show.RightLabel}",
        };
        var leftLabel = oneColumn ? label : show.LeftLabel;
        var leftPath = show.OldPath is not { } oldPath ? show.Path : oneColumn ? $"{oldPath} → {show.Path}" : oldPath;
        LeftHeader.Text = $"{leftLabel}  {leftPath}";
        LeftHeader.TextTrimming = new LabelKeepingTrimming(leftLabel.Length + 2);
        RightHeader.Text = $"{show.RightLabel}  {show.Path}";
        RightHeader.TextTrimming = new LabelKeepingTrimming(show.RightLabel.Length + 2);
        Grid.SetColumnSpan(LeftHeader, oneColumn ? 2 : 1);
        RightHeader.IsVisible = !oneColumn;
    }

    /// <summary>
    /// A header too long for its pane keeps its first <paramref name="labelLength"/> characters (the side's label) and
    /// the end of the path, the file's name, with an ellipsis for the folders between.
    /// </summary>
    private sealed class LabelKeepingTrimming(int labelLength) : TextTrimming
    {
        public override TextCollapsingProperties CreateCollapsingProperties(TextCollapsingCreateInfo createInfo) =>
            new TextLeadingPrefixCharacterEllipsis("\u2026", labelLength, createInfo.Width, createInfo.TextRunProperties, createInfo.FlowDirection);
    }

    /// <summary>A toggle changed: the choice is the window's, applied to the diff on show (if any) and saved.</summary>
    private void OnViewChoiceChanged()
    {
        if (_closed)
        {
            return;
        }
        _state = _state with
        {
            Mode = UnifiedButton.IsChecked == true ? DiffMode.Unified : DiffMode.SideBySide,
            CollapseUnchanged = CollapseButton.IsChecked == true,
            Wrap = WrapButton.IsChecked == true,
        };
        if (View is not null)
        {
            View.Wrap = _state.Wrap;
        }
        ShowRows();
        UpdateToolbar();
        SaveState();
        KeepKeysWorking();
    }

    /// <summary>A fold was clicked (or Entered): its lines show, and stay shown across reloads of this file.</summary>
    private void OnFoldActivated(int key)
    {
        if (_expandedFolds.Add(key))
        {
            ShowRows();
        }
    }

    private void OnPlaceholder(ToWindow.Placeholder placeholder)
    {
        NewDiff(placeholder.Seq);
        // No diff on show: nothing to act on, and no list of files that belongs to it.
        _show = null;
        Title = AppTitle;
        ShowView(false);
        PlaceholderText.Text = placeholder.Text;
        PlaceholderText.IsVisible = true;
        ShowFileList(false);
        UpdateStatus();
        UpdateToolbar();
    }

    /// <summary>The view in a scroller, with the find bar and the headers above it and the change marks right of it.</summary>
    private DiffView CreateView()
    {
        var view = new DiffView { FontSize = _fontSize, Split = _state.Split, Wrap = _state.Wrap };
        view.HunkRequested += (hunk, action) => _ = RequestAsync(hunk, action);
        view.FontSizeRequested += ChangeFontSize;
        view.FoldActivated += OnFoldActivated;
        view.SplitChanged += _ => SaveState();
        // The extent, the viewport and the split all raise it: the left header stays as wide as the old side.
        view.ScrollInvalidated += (_, _) => PlaceHeaders();
        var scroller = new ScrollViewer { Content = view, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
        ChangeMarks = new RowChangeMarks(view);
        var headerBar = new Border { Background = DiffPalette.Gutter };
        _pane = new Grid { RowDefinitions = new RowDefinitions("Auto,Auto,*"), ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        Grid.SetColumnSpan(FindBar, 2);
        Grid.SetRow(headerBar, 1);
        Grid.SetColumnSpan(headerBar, 2);
        Grid.SetRow(_headers, 1);
        Grid.SetRow(scroller, 2);
        Grid.SetRow(ChangeMarks, 2);
        Grid.SetColumn(ChangeMarks, 1);
        _pane.Children.Add(FindBar);
        _pane.Children.Add(headerBar);
        _pane.Children.Add(_headers);
        _pane.Children.Add(scroller);
        _pane.Children.Add(ChangeMarks);
        Place(_pane, 2, 0);
        View = view;
        return view;
    }

    /// <summary>The size GitCthulhu holds, clamped; the view takes it whether or not a diff is on show.</summary>
    private void SetFontSize(double size)
    {
        _fontSize = Math.Clamp(size, DiffView.MinFontSize, DiffView.MaxFontSize);
        if (View is not null)
        {
            View.FontSize = _fontSize;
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

    private void ShowView(bool visible)
    {
        if (View is not null && _pane is not null)
        {
            View.IsVisible = _pane.IsVisible = visible;
        }
    }

    /// <summary>A status belongs to the diff it was sent with: a different diff drops it.</summary>
    private void NewDiff(long seq)
    {
        if (_seq != seq)
        {
            DropStatus();
        }
        _seq = seq;
    }

    /// <summary>Shows <paramref name="text"/> for <see cref="StatusLifetime"/>, unless replaced or dropped first.</summary>
    private void SetStatus(string text)
    {
        DropStatus();
        _status = text;
        var number = _statusNumber;
        // The timer fires off the UI thread, so the dispatcher is taken here (see DiffWindowLink.Start); a status
        // replaced meanwhile has another number and stays.
        var dispatcher = Dispatcher.UIThread;
        _statusTimer = _clock.CreateTimer(
            _ => dispatcher.Post(() => ExpireStatus(number)),
            null,
            StatusLifetime,
            Timeout.InfiniteTimeSpan);
        UpdateStatus();
    }

    private void ExpireStatus(long number)
    {
        if (number != _statusNumber || _closed)
        {
            return;
        }
        DropStatus();
        UpdateStatus();
    }

    /// <summary>No status, and no timer still counting for one.</summary>
    private void DropStatus()
    {
        _statusNumber++;
        _statusTimer?.Dispose();
        _statusTimer = null;
        _status = string.Empty;
    }

    /// <summary>The user asked for something new: the status answered what they did before, so it goes.</summary>
    private void ActedAgain()
    {
        DropStatus();
        UpdateStatus();
    }

    private void UpdateStatus()
    {
        var note = View is { IsVisible: true } ? _note : null;
        StatusLine.Text = note ?? _status;
    }

    /// <summary>Selects the file on show without asking for it; the list shows only with two files or more.</summary>
    private void ListFiles(ToWindow.Show show)
    {
        _selecting = true;
        try
        {
            if (FileList.ItemsSource is not IReadOnlyList<WindowFile> listed || !listed.SequenceEqual(show.Files))
            {
                listed = [.. show.Files];
                FileList.ItemsSource = listed;
            }
            FileList.SelectedItem = listed.FirstOrDefault(file => file.Path == show.Path);
        }
        finally
        {
            _selecting = false;
        }
        ShowFileList(show.Files.Count >= 2);
    }

    /// <summary>The last segment of the repository path, with either separator (GitCthulhu may run on Windows).</summary>
    internal static string RepositoryFolder(string repository)
    {
        var trimmed = repository.TrimEnd('/', '\\');
        var cut = trimmed.LastIndexOfAny(['/', '\\']);
        var folder = cut < 0 ? trimmed : trimmed[(cut + 1)..];
        return folder.Length == 0 ? repository : folder;
    }

    private void OnInputEnded() => CloseFromLink();

    /// <summary>GitCthulhu closed the window (a <c>close</c>, or its end of the pipe): nothing to tell it.</summary>
    private void CloseFromLink()
    {
        if (_closed)
        {
            return;
        }
        _linkClosed = true;
        Close();
    }

    private void OnClosed(object? sender, EventArgs e)
    {
        _closed = true;
        DropStatus();
        FindBar.CancelPendingSearch();
        if (!_linkClosed)
        {
            _link.Send(Protocol.Closed());
        }
    }

    // ---- the window to GitCthulhu ----

    private void OnFileSelected(object? sender, SelectionChangedEventArgs e)
    {
        if (_selecting || _closed || _show is not { } show || FileList.SelectedItem is not WindowFile { Path: var path } || path == show.Path)
        {
            return;
        }
        ActedAgain();
        _link.Send(Protocol.PickFile(show.Seq, path));
    }

    /// <summary>
    /// Sends a hunk request named by the diff it was made on, whatever arrives meanwhile: GitCthulhu drops a stale one.
    /// Discard asks first, in this window; Stage and Unstage lose nothing and do not.
    /// </summary>
    private async Task RequestAsync(int hunk, HunkAction action)
    {
        if (_show is not { } show)
        {
            return;
        }
        if (action == HunkAction.Discard && !await ConfirmAsync($"Discard this hunk from {show.Path}? This cannot be undone."))
        {
            KeepKeysWorking();
            return;
        }
        if (_closed)
        {
            return;
        }
        ActedAgain();
        _link.Send(Protocol.Request(show.Seq, hunk, action));
        KeepKeysWorking();
    }

    /// <summary>One point larger (+1) or smaller (-1), at once, within the limits; GitCthulhu is told only of a change.</summary>
    private void ChangeFontSize(int delta)
    {
        var before = _fontSize;
        SetFontSize(_fontSize + delta);
        if (_fontSize != before && !_closed)
        {
            _link.Send(Protocol.SetFontSize((int)_fontSize));
        }
    }

    /// <summary>The confirmation, read as No if it fails: a dialog that cannot open must not discard, nor end the window.</summary>
    private async Task<bool> ConfirmAsync(string message)
    {
        try
        {
            return await _confirm(message);
        }
#pragma warning disable CA1031 // Whatever the dialog throws, the answer is No and the window carries on.
        catch (Exception error)
#pragma warning restore CA1031
        {
            _link.Diagnose($"The confirmation failed: {error.Message}");
            return false;
        }
    }

    // ---- keys ----

    private void OnKeyDown(object? sender, KeyEventArgs e)
    {
        var command = Keymap.ForDiff(e.Key, e.KeyModifiers);
        if (FindBar.Box.IsFocused)
        {
            // The box keeps its own keys (typing, Ctrl+C, Ctrl+A, Ctrl+V, the arrows, …): only the find keys are the window's there.
            command = (e.Key, e.KeyModifiers) switch
            {
                (Key.Enter, KeyModifiers.None) => DiffCommand.FindNext,
                (Key.Enter, KeyModifiers.Shift) => DiffCommand.FindPrevious,
                _ => command is DiffCommand.Find or DiffCommand.FindNext or DiffCommand.FindPrevious or DiffCommand.CloseFind ? command : null,
            };
        }
        // Esc is the find bar's only: with it closed, the key is not the window's.
        if (command is not { } chosen || (chosen == DiffCommand.CloseFind && !FindBar.IsVisible))
        {
            return;
        }
        e.Handled = true;
        RunCommand(chosen);
    }

    private void RunCommand(DiffCommand command)
    {
        switch (command)
        {
            case DiffCommand.NextHunk:
                StepHunk(forward: true);
                break;
            case DiffCommand.PreviousHunk:
                StepHunk(forward: false);
                break;
            case DiffCommand.NextFile:
                StepFile(forward: true);
                break;
            case DiffCommand.PreviousFile:
                StepFile(forward: false);
                break;
            case DiffCommand.StageOrUnstage:
                ActAtCurrentRow(HunkAction.Stage, HunkAction.Unstage);
                break;
            case DiffCommand.Discard:
                ActAtCurrentRow(HunkAction.Discard);
                break;
            case DiffCommand.FontLarger:
                ChangeFontSize(1);
                break;
            case DiffCommand.FontSmaller:
                ChangeFontSize(-1);
                break;
            case DiffCommand.Copy:
                _ = CopyAsync();
                break;
            case DiffCommand.SelectAll:
                if (View is { IsVisible: true } view)
                {
                    view.SelectAll(view.PointerSide);
                }
                break;
            case DiffCommand.Find:
                OpenFind();
                break;
            case DiffCommand.FindNext:
                StepFind(forward: true);
                break;
            case DiffCommand.FindPrevious:
                StepFind(forward: false);
                break;
            case DiffCommand.CloseFind:
                CloseFind();
                break;
        }
    }

    /// <summary>The view's selected text onto the clipboard; a clipboard that fails is diagnosed, and the window carries on.</summary>
    private async Task CopyAsync()
    {
        if (View is not { IsVisible: true } view)
        {
            return;
        }
        try
        {
            await view.CopyAsync();
        }
#pragma warning disable CA1031 // Whatever the clipboard throws, nothing is lost: the text is still selected.
        catch (Exception error)
#pragma warning restore CA1031
        {
            _link.Diagnose($"The copy failed: {error.Message}");
        }
    }

    /// <summary>
    /// To the first row of the difference after (or before) the one at the current row, or after (before) the current
    /// row; past either end, wrap. It steps through the differences the toolbar counts (the display diff's runs), not
    /// git's hunks: one hunk may hold several.
    /// </summary>
    private void StepHunk(bool forward)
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

    /// <summary>Selects the next (or previous) file in the list, wrapping; the selection asks GitCthulhu for it.</summary>
    private void StepFile(bool forward)
    {
        var count = FileList.ItemCount;
        if (!FileList.IsVisible || count < 2)
        {
            return;
        }
        var index = FileList.SelectedIndex;
        FileList.SelectedIndex = index < 0
            ? (forward ? 0 : count - 1)
            : ((forward ? index + 1 : index - 1) + count) % count;
    }

    /// <summary>The first of <paramref name="wanted"/> that the hunk at the current row offers, if any.</summary>
    private void ActAtCurrentRow(params HunkAction[] wanted)
    {
        if (_show is not { } show || View is not { IsVisible: true } view)
        {
            return;
        }
        var hunk = view.Rows.HunkAt(view.CurrentRow);
        if (hunk < 0 || hunk >= show.Hunks.Count)
        {
            return;
        }
        var offered = show.Hunks[hunk].Actions;
        foreach (var action in wanted)
        {
            if (offered.Contains(action))
            {
                _ = RequestAsync(hunk, action);
                return;
            }
        }
    }

    /// <summary>
    /// A hunk button that took focus is gone once the diff reloads: give focus back to the view so the keys keep
    /// working. Focus in the file list or the view stays where it is. Focus moves inside this window only: it never
    /// activates the window.
    /// </summary>
    private void KeepKeysWorking()
    {
        if (View is not { } view || _closed)
        {
            return;
        }
        var focused = FocusManager?.GetFocusedElement() as Visual;
        var stranded = focused is null
            || !focused.IsAttachedToVisualTree()
            || !((focused as Control)?.IsEffectivelyVisible ?? true)
            || focused is Button;
        if (stranded)
        {
            view.Focus();
        }
    }
}
