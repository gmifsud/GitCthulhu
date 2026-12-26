using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Presenters;
using Avalonia.Controls.Primitives;
using Avalonia.Controls.Templates;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Styling;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;
using Resolve.Core.OutgoingWindow;

namespace Resolve.App.Shell;

/// <summary>
/// The Outgoing window GitCthulhu drives over stdin and stdout: what a branch would push. A title line (repository,
/// branch, what the commits are measured against, how many, Refresh); at the left the commits, any number of them
/// selected, over the files of the selected commits as one tree of folders; at the right the picked file's comparison
/// in the diff window's <see cref="CodePane"/>, read-only. It draws what it is told and asks for what the user picks;
/// it never runs git nor starts a program. A late answer, for a list, a selection or a file that is no longer the
/// current one, is dropped. The tree is in <c>OutgoingWindow.Tree.cs</c>, the toolbar and the title in
/// <c>OutgoingWindow.Toolbar.cs</c>, the remembered state in <c>OutgoingWindow.State.cs</c>.
/// </summary>
public sealed partial class OutgoingWindow : Window
{
    internal const string AppTitle = "Outgoing";
    private const double Gap = 8;
    private const double SplitterSize = 6;
    private const double CommitRowHeight = 24;

    /// <summary>How long a status stays unless something replaces it: it may stop being true without word.</summary>
    internal static readonly TimeSpan StatusLifetime = DiffWindow.StatusLifetime;

    /// <summary>The least time between two refreshes asked for by the window coming to the front.</summary>
    internal static readonly TimeSpan RefreshInterval = TimeSpan.FromSeconds(1);

    private readonly WindowLink<ToOutgoing> _link;
    private readonly TimeProvider _clock;
    private readonly CodePane _code;
    /// <summary>The commits, the tree and the code: hidden while there is nothing outgoing.</summary>
    private readonly Grid _panes;
    private readonly Grid _left;
    /// <summary>The list on show; null before the first.</summary>
    private ToOutgoing.Outgoing? _outgoing;
    /// <summary>The window's own count of selections: an answer carrying another is late.</summary>
    private long _selection;
    /// <summary>The comparison on show, or null: before the first, and under a placeholder.</summary>
    private ToOutgoing.Show? _show;
    /// <summary>The commits the note above the code is about.</summary>
    private HashSet<string> _marked = [];
    /// <summary>Set while the window itself changes a selection: nothing is asked for.</summary>
    private bool _selecting;
    private string _status = string.Empty;
    private ITimer? _statusTimer;
    private long _statusNumber;
    /// <summary>When a refresh was last asked for, by the clock's own count; null before the first.</summary>
    private long? _refreshedAt;
    /// <summary>The key that jumped to the source, until it is let go: held down it repeats, and each jump starts an editor.</summary>
    private Key? _heldJumpKey;
    private bool _linkClosed;
    private bool _closed;
    private readonly string? _statePath;
    private OutgoingWindowState _state;

    /// <param name="diagnostics">Where bad lines and broken pipes are reported; standard error when null.</param>
    /// <param name="clock">What times a status out and spaces the refreshes; the system clock when null.</param>
    /// <param name="statePath">Where the window's size, place and splits are kept between runs; null keeps nothing.</param>
    public OutgoingWindow(
        TextReader input,
        TextWriter output,
        TextWriter? diagnostics = null,
        TimeProvider? clock = null,
        string? statePath = null)
    {
        ArgumentNullException.ThrowIfNull(input);
        ArgumentNullException.ThrowIfNull(output);
        _clock = clock ?? TimeProvider.System;
        _link = new WindowLink<ToOutgoing>("outgoing-window", OutgoingProtocol.Parse, input, output, diagnostics ?? Console.Error);
        _statePath = statePath;
        _state = statePath is null ? new OutgoingWindowState() : OutgoingWindowState.Load(statePath);

        Title = AppTitle;
        Icon = AppIcon.Load();
        ShowActivated = false;
        MinWidth = OutgoingWindowState.MinWidth;
        MinHeight = OutgoingWindowState.MinHeight;
        ApplyPlace();

        CommitList = new ListBox
        {
            SelectionMode = SelectionMode.Multiple,
            [!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.FileList)),
            ItemTemplate = new FuncDataTemplate<OutgoingRow>((commit, _) =>
                commit is null ? null : new CommitRow(commit, _outgoing?.Lanes ?? 1, _marked.Contains(commit.Id))),
        };
        // No gap between the rows: the graph's lines run from one into the next.
        CommitList.Styles.Add(new Style(x => x.OfType<ListBoxItem>())
        {
            Setters =
            {
                new Setter(ListBoxItem.PaddingProperty, new Thickness(6, 0)),
                new Setter(ListBoxItem.MinHeightProperty, CommitRowHeight),
                new Setter(ListBoxItem.HeightProperty, CommitRowHeight),
                new Setter(ListBoxItem.VerticalContentAlignmentProperty, VerticalAlignment.Stretch),
            },
        });
        // Over the theme's accent, in every state of a selected row (pointer over, pressed, focused).
        CommitList.Styles.Add(new Style(x => x.OfType<ListBoxItem>().Class(":selected").Template().OfType<ContentPresenter>().Name("PART_ContentPresenter"))
        {
            Setters = { new Setter(ContentPresenter.BackgroundProperty, DiffPalette.Shown(nameof(DiffPalette.Selection))) },
        });
        CommitList.SelectionChanged += OnCommitsSelected;

        FileTree = CreateFileTree();
        CommitsSplitter = Splitter(GridResizeDirection.Rows);
        LeftSplitter = Splitter(GridResizeDirection.Columns);

        PlaceholderText = Centred();
        EmptyText = Centred();
        StatusLine = new TextBlock { Margin = new Thickness(0, Gap, 0, 0), TextWrapping = TextWrapping.Wrap };

        _code = new CodePane(_clock, _state.Mode, _state.CollapseUnchanged, _state.Wrap, _state.Split);
        _code.FontSizeRequested += ChangeFontSize;
        _code.SplitChanged += SaveState;

        CreateToolbar();
        var title = LayOutTitle();

        // The commits over the tree, a splitter between them.
        _left = new Grid
        {
            RowDefinitions =
            {
                new RowDefinition(new GridLength(_state.CommitsHeight)) { MinHeight = OutgoingWindowState.MinCommitsHeight },
                new RowDefinition(GridLength.Auto),
                new RowDefinition(1, GridUnitType.Star) { MinHeight = OutgoingWindowState.MinCommitsHeight },
            },
        };
        Grid.SetRow(CommitsSplitter, 1);
        Grid.SetRow(FileTree, 2);
        _left.Children.Add(CommitList);
        _left.Children.Add(CommitsSplitter);
        _left.Children.Add(FileTree);

        // The toolbar over the code or its placeholder.
        var right = new Grid { RowDefinitions = new RowDefinitions("Auto,*") };
        Grid.SetRow(_code, 1);
        Grid.SetRow(PlaceholderText, 1);
        right.Children.Add(Toolbar);
        right.Children.Add(_code);
        right.Children.Add(PlaceholderText);

        _panes = new Grid
        {
            ColumnDefinitions =
            {
                new ColumnDefinition(new GridLength(_state.LeftWidth)) { MinWidth = OutgoingWindowState.MinLeftWidth },
                new ColumnDefinition(GridLength.Auto),
                new ColumnDefinition(1, GridUnitType.Star) { MinWidth = OutgoingWindowState.MinLeftWidth },
            },
        };
        Grid.SetColumn(LeftSplitter, 1);
        Grid.SetColumn(right, 2);
        _panes.Children.Add(_left);
        _panes.Children.Add(LeftSplitter);
        _panes.Children.Add(right);

        var root = new Grid { RowDefinitions = new RowDefinitions("Auto,*,Auto"), Margin = new Thickness(Gap, Gap / 2, Gap, Gap) };
        Grid.SetRow(_panes, 1);
        Grid.SetRow(EmptyText, 1);
        Grid.SetRow(StatusLine, 2);
        root.Children.Add(title);
        root.Children.Add(_panes);
        root.Children.Add(EmptyText);
        root.Children.Add(StatusLine);
        this[!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.EditorBackground));
        LayPalette();
        ShowPlaceholder("Waiting for GitCthulhu…");
        UpdateTitle();
        UpdateToolbar();
        Content = root;

        AddHandler(KeyDownEvent, OnKeyDown, RoutingStrategies.Tunnel);
        AddHandler(KeyUpEvent, OnKeyUp, RoutingStrategies.Tunnel);
        Activated += (_, _) => OnActivated();
        // A key let go while another window is in front is let go there.
        Deactivated += (_, _) => _heldJumpKey = null;
        Opened += (_, _) => _link.Start(Receive, CloseFromLink);
        // Before the window goes, while its size and place can still be read.
        Closing += (_, _) => SaveState();
        Closed += OnClosed;
    }

    /// <summary>The commits, newest first, as <see cref="OutgoingRow"/>s drawn by <see cref="CommitRow"/>; any number selected.</summary>
    internal ListBox CommitList { get; }

    /// <summary>Between the commits and the tree.</summary>
    internal GridSplitter CommitsSplitter { get; }

    /// <summary>Between the left column and the code.</summary>
    internal GridSplitter LeftSplitter { get; }

    /// <summary>The width the left column takes now, and the height the commit list does.</summary>
    internal double LeftColumnWidth => _panes.ColumnDefinitions[0].ActualWidth;

    internal double CommitsRowHeight => _left.RowDefinitions[0].ActualHeight;

    /// <summary>The code, its find bar, its headers and its note line.</summary>
    internal CodePane Code => _code;

    /// <summary>In place of the code: nothing picked yet, a binary file, a read that failed.</summary>
    internal TextBlock PlaceholderText { get; }

    /// <summary>In place of the panes, while there is nothing outgoing.</summary>
    internal TextBlock EmptyText { get; }

    internal TextBlock StatusLine { get; }

    /// <summary>The number of the selection last asked for.</summary>
    internal long Selection => _selection;

    private static TextBlock Centred() => new()
    {
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
        TextWrapping = TextWrapping.Wrap,
        Opacity = 0.7,
        IsVisible = false,
    };

    /// <summary>A splitter that is quiet at rest and takes the palette's hover under the pointer; letting it go keeps the sizes.</summary>
    private GridSplitter Splitter(GridResizeDirection direction)
    {
        var splitter = new GridSplitter { ResizeDirection = direction, MinWidth = 0, MinHeight = 0 };
        if (direction == GridResizeDirection.Columns)
        {
            splitter.Width = SplitterSize;
        }
        else
        {
            splitter.Height = SplitterSize;
        }
        splitter.Styles.Add(new Style(x => x.OfType<GridSplitter>())
        {
            Setters = { new Setter(GridSplitter.BackgroundProperty, Brushes.Transparent) },
        });
        splitter.Styles.Add(new Style(x => x.OfType<GridSplitter>().Class(":pointerover"))
        {
            Setters = { new Setter(GridSplitter.BackgroundProperty, DiffPalette.Shown(nameof(DiffPalette.Hover))) },
        });
        splitter.DragCompleted += (_, _) => SaveState();
        return splitter;
    }

    // ---- GitCthulhu to the window ----

    private void Receive(ToOutgoing message)
    {
        if (_closed)
        {
            return;
        }
        switch (message)
        {
            case ToOutgoing.Outgoing outgoing:
                OnOutgoing(outgoing);
                break;
            case ToOutgoing.Files files when IsCurrent(files.List, files.Selection):
                OnFiles(files.Entries);
                break;
            case ToOutgoing.Show show when IsCurrent(show.List, show.Selection) && show.Path == _pickedPath:
                OnShow(show);
                break;
            case ToOutgoing.Placeholder placeholder when IsCurrent(placeholder.List, placeholder.Selection) && placeholder.Path == _pickedPath:
                _show = null;
                SetMarked([]);
                ShowPlaceholder(placeholder.Text);
                UpdateToolbar();
                break;
            // Colours for code that is no longer the one on show are for other text.
            case ToOutgoing.ShowColours colours when IsCurrent(colours.List, colours.Selection) && colours.Path == _pickedPath && _show is not null:
                _code.UseColours(colours.Code);
                break;
            case ToOutgoing.Status status:
                SetStatus(status.Text);
                break;
            case ToOutgoing.Settings settings:
                _code.FontSize = settings.FontSize;
                _code.TextFont = settings.FontFamily;
                _code.StaticScrollBars = settings.StaticScrollBars;
                SetColours(settings.Colours);
                break;
            case ToOutgoing.Close:
                CloseFromLink();
                break;
        }
    }

    /// <summary>Whether an answer is for the list on show and the selection last asked for: any other is late.</summary>
    private bool IsCurrent(long list, long selection) => _outgoing?.List == list && _selection == selection;

    /// <summary>
    /// A new list. The commits selected before and still there stay selected; the first time, or when none of them is
    /// left, all are. Then the selection is asked for, as the list is new even if the ids are not.
    /// </summary>
    private void OnOutgoing(ToOutgoing.Outgoing outgoing)
    {
        var first = _outgoing is null;
        var before = SelectedIds().ToHashSet(StringComparer.Ordinal);
        _outgoing = outgoing;
        _marked = [];
        UpdateTitle();
        var empty = outgoing.Commits.Count == 0;
        _panes.IsVisible = !empty;
        EmptyText.IsVisible = empty;
        EmptyText.Text = empty ? NothingOutgoing(outgoing) : string.Empty;

        _selecting = true;
        try
        {
            CommitList.ItemsSource = outgoing.Commits;
            var kept = first ? [] : outgoing.Commits.Where(commit => before.Contains(commit.Id)).ToList();
            if (kept.Count == 0)
            {
                CommitList.SelectAll();
            }
            else
            {
                foreach (var commit in kept)
                {
                    CommitList.SelectedItems!.Add(commit);
                }
            }
        }
        finally
        {
            _selecting = false;
        }
        if (empty)
        {
            // Nothing to ask for, and nothing of an earlier list to leave on show.
            _selection++;
            _show = null;
            _pickedPath = null;
            ShowFiles([]);
            ShowPlaceholder(string.Empty);
            UpdateToolbar();
            return;
        }
        AskForSelection();
    }

    private static string NothingOutgoing(ToOutgoing.Outgoing outgoing)
    {
        var branch = outgoing.Branch ?? DetachedHead;
        return outgoing.Basis.Kind == OutgoingBasis.Upstream
            ? $"Nothing outgoing: {branch} is level with {outgoing.Basis.Name}"
            : $"Nothing outgoing: {branch} has no commits that are on no remote";
    }

    /// <summary>The ids of the selected commits, in the list's order.</summary>
    private List<string> SelectedIds()
    {
        var selected = CommitList.SelectedItems?.OfType<OutgoingRow>().Select(commit => commit.Id).ToHashSet(StringComparer.Ordinal) ?? [];
        return _outgoing is null ? [] : [.. _outgoing.Commits.Select(commit => commit.Id).Where(selected.Contains)];
    }

    private void OnShow(ToOutgoing.Show show)
    {
        _show = show;
        // Read-only: whatever came with the hunks, none has a button here.
        IReadOnlyList<WindowHunk> hunks = [.. show.Hunks.Select(hunk => hunk.Actions.Count == 0 ? hunk : hunk with { Actions = [] })];
        _code.Show(new CodeSource(
            show.Path,
            show.Status,
            show.LeftRevision,
            show.RightRevision,
            show.LeftText,
            show.RightText,
            show.LeftAbsent,
            show.RightAbsent,
            hunks,
            show.OldPath));
        _code.SetNote(show.Note);
        SetMarked(show.Marked ?? []);
        PlaceholderText.IsVisible = false;
        UpdateStatus();
        UpdateToolbar();
        KeepKeysWorking();
    }

    /// <summary>The text in place of the code, and no note: the note was about the code.</summary>
    private void ShowPlaceholder(string text)
    {
        _code.Clear();
        _code.SetNote(null);
        PlaceholderText.Text = text;
        PlaceholderText.IsVisible = true;
        UpdateStatus();
    }

    /// <summary>The commits the note is about get a hollow dot; the others a filled one.</summary>
    private void SetMarked(IReadOnlyList<string> ids)
    {
        _marked = [.. ids];
        foreach (var row in CommitList.GetVisualDescendants().OfType<CommitRow>())
        {
            row.Lane.Hollow = _marked.Contains(row.Commit.Id);
        }
    }

    // ---- the window to GitCthulhu ----

    private void OnCommitsSelected(object? sender, SelectionChangedEventArgs e)
    {
        if (_selecting || _closed || _outgoing is null)
        {
            return;
        }
        ActedAgain();
        AskForSelection();
    }

    /// <summary>Asks for the files of the commits selected now, under the next selection number.</summary>
    private void AskForSelection()
    {
        if (_outgoing is not { } outgoing)
        {
            return;
        }
        _selection++;
        _link.Send(OutgoingProtocol.SelectCommits(outgoing.List, _selection, SelectedIds()));
    }

    /// <summary>The Refresh button: always asks.</summary>
    private void Refresh()
    {
        if (_closed)
        {
            return;
        }
        _refreshedAt = _clock.GetTimestamp();
        _link.Send(OutgoingProtocol.Refresh());
    }

    /// <summary>The window came to the front: the branch may have moved meanwhile. At most one refresh per <see cref="RefreshInterval"/>.</summary>
    internal void OnActivated()
    {
        // Before the first list there is nothing to read again: GitCthulhu is still sending it.
        if (_closed || _outgoing is null)
        {
            return;
        }
        if (_refreshedAt is { } at && _clock.GetElapsedTime(at) < RefreshInterval)
        {
            return;
        }
        Refresh();
    }

    /// <summary>Asks GitCthulhu to open the working copy of the file on show in the user's editor, at the view's line.</summary>
    private void JumpToSource()
    {
        if (_closed || _show is not { CanOpen: true } show || _code.View is not { } view || !_code.IsShowing)
        {
            return;
        }
        ActedAgain();
        _link.Send(OutgoingProtocol.OpenFile(show.Path, view.LineToOpen + 1));
    }

    /// <summary>One point larger (+1) or smaller (-1).</summary>
    private void ChangeFontSize(int delta) => RequestFontSize(_code.FontSize + delta);

    /// <summary>The size asked for, at once, within the limits; GitCthulhu is told only of a change.</summary>
    private void RequestFontSize(double size)
    {
        var before = _code.FontSize;
        _code.FontSize = size;
        if (_code.FontSize != before && !_closed)
        {
            _link.Send(OutgoingProtocol.SetFontSize((int)_code.FontSize));
        }
    }

    // ---- status ----

    /// <summary>Shows <paramref name="text"/> for <see cref="StatusLifetime"/>, unless replaced or dropped first.</summary>
    private void SetStatus(string text)
    {
        DropStatus();
        _status = text;
        var number = _statusNumber;
        // The timer fires off the UI thread, so the dispatcher is taken here (see WindowLink.Start); a status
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

    /// <summary>The status while there is one; otherwise why the code on show is not aligned, which stays true.</summary>
    private void UpdateStatus()
    {
        var note = _code.IsShowing ? _code.AlignmentNote : null;
        StatusLine.Text = _status.Length > 0 ? _status : note ?? string.Empty;
    }

    // ---- closing ----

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
        _code.FindBar.CancelPendingSearch();
        if (!_linkClosed)
        {
            _link.Send(OutgoingProtocol.Closed());
        }
    }

    // ---- keys ----

    /// <summary>Which of the three panes a key is for: the one that holds the focus, the code when none does.</summary>
    private enum Pane
    {
        Commits,
        Files,
        Code,
    }

    private Pane FocusedPane()
    {
        var focused = FocusManager?.GetFocusedElement() as Visual;
        return focused switch
        {
            not null when focused == CommitList || CommitList.IsVisualAncestorOf(focused) => Pane.Commits,
            not null when focused == FileTree || FileTree.IsVisualAncestorOf(focused) => Pane.Files,
            _ => Pane.Code,
        };
    }

    private void OnKeyDown(object? sender, KeyEventArgs e)
    {
        var command = Keymap.ForDiff(e.Key, e.KeyModifiers);
        if (_code.FindBar.Box.IsFocused)
        {
            // The box keeps its own keys (typing, Ctrl+C, Ctrl+A, Ctrl+V, the arrows, …): only the find keys are the window's there.
            command = (e.Key, e.KeyModifiers) switch
            {
                (Key.Enter, KeyModifiers.None) => DiffCommand.FindNext,
                (Key.Enter, KeyModifiers.Shift) => DiffCommand.FindPrevious,
                _ => command is DiffCommand.Find or DiffCommand.FindNext or DiffCommand.FindPrevious or DiffCommand.CloseFind ? command : null,
            };
        }
        // Nothing here stages or discards; Esc is the find bar's only.
        if (command is not { } chosen
            || chosen is DiffCommand.StageOrUnstage or DiffCommand.Discard
            || (chosen == DiffCommand.CloseFind && !_code.FindBar.IsVisible))
        {
            return;
        }
        e.Handled = true;
        if (chosen == DiffCommand.JumpToSource)
        {
            if (_heldJumpKey == e.Key)
            {
                return;
            }
            _heldJumpKey = e.Key;
        }
        RunCommand(chosen);
    }

    private void OnKeyUp(object? sender, KeyEventArgs e)
    {
        if (e.Key == _heldJumpKey)
        {
            _heldJumpKey = null;
        }
    }

    private void RunCommand(DiffCommand command)
    {
        switch (command)
        {
            case DiffCommand.NextHunk:
                _code.StepHunk(forward: true);
                break;
            case DiffCommand.PreviousHunk:
                _code.StepHunk(forward: false);
                break;
            case DiffCommand.NextFile:
                StepFile(forward: true);
                break;
            case DiffCommand.PreviousFile:
                StepFile(forward: false);
                break;
            case DiffCommand.JumpToSource:
                JumpToSource();
                break;
            case DiffCommand.FontLarger:
                ChangeFontSize(1);
                break;
            case DiffCommand.FontSmaller:
                ChangeFontSize(-1);
                break;
            case DiffCommand.Copy:
                _ = CopyAsync(FocusedPane());
                break;
            case DiffCommand.SelectAll:
                SelectAll(FocusedPane());
                break;
            case DiffCommand.Find:
                _code.OpenFind();
                break;
            case DiffCommand.FindNext:
                _code.StepFind(forward: true);
                break;
            case DiffCommand.FindPrevious:
                _code.StepFind(forward: false);
                break;
            case DiffCommand.CloseFind:
                _code.CloseFind();
                break;
        }
    }

    /// <summary>Every commit in the list, every line of the code's side; the tree picks one file at a time, so nothing there.</summary>
    private void SelectAll(Pane pane)
    {
        switch (pane)
        {
            case Pane.Commits:
                CommitList.SelectAll();
                break;
            case Pane.Code:
                _code.SelectAll();
                break;
        }
    }

    /// <summary>
    /// The selected commits as "id summary" lines, the picked file's path, or the code's selected text; a clipboard
    /// that fails is diagnosed, and the window carries on.
    /// </summary>
    private async Task CopyAsync(Pane pane)
    {
        try
        {
            switch (pane)
            {
                case Pane.Commits:
                    var selected = SelectedIds().ToHashSet(StringComparer.Ordinal);
                    var lines = _outgoing?.Commits.Where(commit => selected.Contains(commit.Id)).Select(commit => $"{CommitRow.ShortId(commit.Id)} {commit.Summary}") ?? [];
                    await SetClipboardAsync(string.Join('\n', lines));
                    break;
                case Pane.Files:
                    await SetClipboardAsync((FileTree.SelectedItem as TreeViewItem)?.Tag is FileTreeNode node ? node.Path : string.Empty);
                    break;
                default:
                    await _code.CopyAsync();
                    break;
            }
        }
#pragma warning disable CA1031 // Whatever the clipboard throws, nothing is lost: the selection is still there.
        catch (Exception error)
#pragma warning restore CA1031
        {
            _link.Diagnose($"The copy failed: {error.Message}");
        }
    }

    private Task SetClipboardAsync(string text) =>
        text.Length == 0 || Clipboard is not { } clipboard ? Task.CompletedTask : clipboard.SetTextAsync(text);

    /// <summary>
    /// A toolbar button that took focus keeps it from the keys' pane: give focus back to the view. Focus in the list,
    /// the tree or the view stays where it is. Focus moves inside this window only: it never activates the window.
    /// </summary>
    private void KeepKeysWorking()
    {
        if (_code.View is not { } view || _closed)
        {
            return;
        }
        var focused = FocusManager?.GetFocusedElement() as Visual;
        var stranded = focused is null
            || !focused.IsAttachedToVisualTree()
            || !((focused as Control)?.IsEffectivelyVisible ?? true)
            || focused is Button;
        if (stranded && view.IsEffectivelyVisible)
        {
            view.Focus();
        }
    }
}
