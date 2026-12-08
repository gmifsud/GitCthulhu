using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Resolve.App.Editor;
using Resolve.App.Panes;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// The diff window GitCthulhu drives over stdin and stdout: a file list (with two files or more), the two read-only
/// panes or a placeholder, and a status line. It draws what it is told and sends back what the user asks for; it never
/// runs git, and it never takes focus or comes to the front when a message arrives.
/// </summary>
public sealed class DiffWindow : Window
{
    internal const string AppTitle = "Cthulhu Resolve";
    private const double Gap = 8;
    private const double FileListWidth = 200;

    /// <summary>How long a status stays unless something replaces it: it may stop being true without word.</summary>
    internal static readonly TimeSpan StatusLifetime = TimeSpan.FromSeconds(5);

    private readonly DiffWindowLink _link;
    private readonly Func<string, Task<bool>> _confirm;
    private readonly TimeProvider _clock;
    private readonly Grid _body;
    private ToWindow.Show? _show;
    private long? _seq;
    private string _status = string.Empty;
    /// <summary>Counts the shown status down; disposed when it goes, and when the window closes.</summary>
    private ITimer? _statusTimer;
    private long _statusNumber;
    private bool _selecting;
    private bool _linkClosed;
    private bool _closed;

    /// <param name="diagnostics">Where bad lines and broken pipes are reported; standard error when null.</param>
    /// <param name="clock">What times a status out; the system clock when null.</param>
    public DiffWindow(TextReader input, TextWriter output, Func<string, Task<bool>> confirm, TextWriter? diagnostics = null, TimeProvider? clock = null)
    {
        ArgumentNullException.ThrowIfNull(input);
        ArgumentNullException.ThrowIfNull(output);
        ArgumentNullException.ThrowIfNull(confirm);
        _clock = clock ?? TimeProvider.System;
        _link = new DiffWindowLink(input, output, diagnostics ?? Console.Error);
        _confirm = confirm;

        Title = AppTitle;
        Width = 1200;
        Height = 800;
        ShowActivated = false;

        FileList = new ListBox { Margin = new Thickness(0, 0, Gap, 0), IsVisible = false };
        FileList.SelectionChanged += OnFileSelected;
        PlaceholderText = new TextBlock
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.7,
            IsVisible = false,
        };
        StatusLine = new TextBlock { Margin = new Thickness(0, Gap, 0, 0), TextWrapping = TextWrapping.Wrap };

        _body = new Grid { ColumnDefinitions = new ColumnDefinitions("200,*"), RowDefinitions = new RowDefinitions("*,Auto"), Margin = new Thickness(Gap) };
        Place(FileList, 0, 0);
        Place(PlaceholderText, 1, 0);
        Place(StatusLine, 0, 1);
        Grid.SetColumnSpan(StatusLine, 2);
        ShowFileList(false);
        Content = _body;

        AddHandler(KeyDownEvent, OnKeyDown, RoutingStrategies.Tunnel);
        Opened += (_, _) => _link.Start(Receive, OnInputEnded);
        Closed += OnClosed;
    }

    /// <summary>The panes, once the first diff has arrived.</summary>
    internal TwoPaneView? View { get; private set; }

    internal ListBox FileList { get; }

    internal TextBlock PlaceholderText { get; }

    internal TextBlock StatusLine { get; }

    private void Place(Control control, int column, int row)
    {
        Grid.SetColumn(control, column);
        Grid.SetRow(control, row);
        _body.Children.Add(control);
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
        if (View is null)
        {
            View = new TwoPaneView(show);
            View.HunkRequested += (hunk, action) => _ = RequestAsync(hunk, action);
            Place(View, 1, 0);
        }
        else
        {
            View.Load(show);
        }
        View.IsVisible = true;
        PlaceholderText.IsVisible = false;
        ListFiles(show);
        UpdateStatus();
        KeepKeysWorking();
    }

    private void OnPlaceholder(ToWindow.Placeholder placeholder)
    {
        NewDiff(placeholder.Seq);
        // No diff on show: nothing to act on, and no list of files that belongs to it.
        _show = null;
        Title = AppTitle;
        if (View is not null)
        {
            View.IsVisible = false;
        }
        PlaceholderText.Text = placeholder.Text;
        PlaceholderText.IsVisible = true;
        ShowFileList(false);
        UpdateStatus();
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
        // The timer fires off the UI thread; a status replaced meanwhile has another number and stays.
        _statusTimer = _clock.CreateTimer(
            _ => Dispatcher.UIThread.Post(() => ExpireStatus(number)),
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
        var note = View is { IsVisible: true } view ? view.Note : null;
        StatusLine.Text = note ?? _status;
    }

    /// <summary>Selects the file on show without asking for it; the list shows only with two files or more.</summary>
    private void ListFiles(ToWindow.Show show)
    {
        _selecting = true;
        try
        {
            if (FileList.ItemsSource is not IReadOnlyList<string> listed || !listed.SequenceEqual(show.Files))
            {
                FileList.ItemsSource = show.Files.ToArray();
            }
            FileList.SelectedItem = show.Files.Contains(show.Path) ? show.Path : null;
        }
        finally
        {
            _selecting = false;
        }
        ShowFileList(show.Files.Count >= 2);
    }

    private void ShowFileList(bool visible)
    {
        FileList.IsVisible = visible;
        _body.ColumnDefinitions[0].Width = new GridLength(visible ? FileListWidth : 0);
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
        if (!_linkClosed)
        {
            _link.Send(Protocol.Closed());
        }
    }

    // ---- the window to GitCthulhu ----

    private void OnFileSelected(object? sender, SelectionChangedEventArgs e)
    {
        if (_selecting || _closed || _show is not { } show || FileList.SelectedItem is not string path || path == show.Path)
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
        if (Keymap.ForDiff(e.Key, e.KeyModifiers) is not { } command)
        {
            return;
        }
        e.Handled = true;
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
                ActAtCaret(HunkAction.Stage, HunkAction.Unstage);
                break;
            case DiffCommand.Discard:
                ActAtCaret(HunkAction.Discard);
                break;
        }
    }

    /// <summary>To the hunk after (or before) the one at the caret, or after (before) the caret's line; past either end, wrap.</summary>
    private void StepHunk(bool forward)
    {
        if (View is not { IsVisible: true } view || view.HunkCount == 0)
        {
            return;
        }
        var line = view.Right.CaretLine;
        var current = view.HunkAt(line);
        var count = view.HunkCount;
        int target;
        if (current >= 0)
        {
            target = ((forward ? current + 1 : current - 1) + count) % count;
        }
        else if (forward)
        {
            target = Enumerable.Range(0, count).FirstOrDefault(index => view.HunkLine(index) > line, 0);
        }
        else
        {
            target = Enumerable.Range(0, count).LastOrDefault(index => view.HunkLine(index) < line, count - 1);
        }
        view.GoToHunk(target);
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

    /// <summary>The first of <paramref name="wanted"/> that the hunk at the right pane's caret offers, if any.</summary>
    private void ActAtCaret(params HunkAction[] wanted)
    {
        if (_show is not { } show || View is not { IsVisible: true } view)
        {
            return;
        }
        var hunk = view.HunkAt(view.Right.CaretLine);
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
    /// A hunk button that took focus is gone once the diff reloads: give focus back to the right pane so the keys keep
    /// working. Focus in the file list, a pane or a search box stays where it is. Focus moves inside this window only:
    /// it never activates the window.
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
        if (stranded && view.Right is AvaloniaEditSurface right)
        {
            right.Focus();
        }
    }
}
