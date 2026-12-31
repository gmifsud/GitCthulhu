using System.Text.Json;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Presenters;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Microsoft.Extensions.Time.Testing;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.App.Shell;
using Resolve.App.Tests.Support;
using Resolve.Core.Diff;
using Resolve.Core.OutgoingWindow;

namespace Resolve.App.Tests;

/// <remarks>
/// Every window a test opens is closed when the test ends, whether it passes or not: a window left open can take a
/// later test's keys (see <see cref="DiffWindowTests"/>). The lines fed are written as GitCthulhu's serde writes
/// <c>core_domain/src/outgoing.rs</c>.
/// </remarks>
public sealed class OutgoingWindowTests : IDisposable
{
    private const string A = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
    private const string B = "9f8e7d6c5b4a39281706f5e4d3c2b1a098765432";
    private const string C = "51c0ffee51c0ffee51c0ffee51c0ffee51c0ffee";
    private const string N = "0000aaaa1111bbbb2222cccc3333dddd4444eeee";

    private const string Lease = "src/Tenants/Lease.cs";
    private const string Resolver = "src/Tenants/Resolver.cs";

    private static readonly string[] KeywordInk = ["keyword"];

    private static readonly JsonSerializerOptions Snake = new() { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower };

    private readonly List<Window> _windows = [];

    public void Dispose()
    {
        foreach (var window in _windows)
        {
            window.Close();
        }
    }

    // ---- what GitCthulhu sends ----

    private static object Commit(string id, int node = 0, int[]? up = null, int[]? down = null, int[]? through = null, bool merge = false) => new
    {
        Id = id,
        Summary = $"Summary of {id[..7]}",
        Author = "G",
        Time = 1766700000,
        Merge = merge,
        Lanes = new { Node = node, Up = up ?? [0], Down = down ?? [0], Through = through ?? [] },
    };

    private static string OutgoingLine(long list = 1, string[]? ids = null, string? upstream = "origin/feature/x", bool cut = false, object[]? commits = null)
    {
        commits ??= [.. (ids ?? [A, B, C]).Select(id => Commit(id))];
        object basis = upstream is null ? new { Kind = "no_remote" } : new { Kind = "upstream", Name = upstream };
        return JsonSerializer.Serialize(
            new { Type = "outgoing", List = list, Repository = "Backend", Branch = "feature/x", Basis = basis, Cut = cut, Lanes = 2, Commits = commits },
            Snake);
    }

    /// <summary>What a pull would bring <c>main</c> of Backend from <c>origin/main</c>, fetched at <paramref name="fetchedAt"/>.</summary>
    private static string IncomingLine(long list = 1, string[]? ids = null, long ahead = 0, long? fetchedAt = 1_700_000_000, string? upstream = "origin/main", string? gone = null)
    {
        object[] commits = [.. (ids ?? [A, B, C]).Select(id => Commit(id))];
        object basis = upstream is null ? new { Kind = "no_remote" } : new { Kind = "upstream", Name = upstream };
        return JsonSerializer.Serialize(
            new
            {
                Type = "outgoing",
                List = list,
                Repository = "Backend",
                Branch = "main",
                Basis = basis,
                Cut = false,
                Lanes = 2,
                Commits = commits,
                Direction = "incoming",
                GoneUpstream = gone,
                Ahead = ahead,
                FetchedAt = fetchedAt,
            },
            Snake);
    }

    private static readonly (string Path, string Status)[] SixFiles =
    [
        ("README.md", "modified"),
        (Lease, "added"),
        (Resolver, "modified"),
        ("tests/A.cs", "modified"),
        ("tests/B.cs", "deleted"),
        ("tests/sub/C.cs", "modified"),
    ];

    private static string FilesLine(long list, long selection, params (string Path, string Status)[] files) => JsonSerializer.Serialize(
        new { Type = "files", List = list, Selection = selection, Files = files.Select(file => new { file.Path, file.Status }) },
        Snake);

    private static string ShowLine(
        long list,
        long selection,
        string path,
        string right = "a\nB\nc\n",
        string? note = null,
        string[]? marked = null,
        string[]? actions = null,
        bool canOpen = false)
    {
        var fields = new Dictionary<string, object?>
        {
            ["type"] = "show",
            ["list"] = list,
            ["selection"] = selection,
            ["repository"] = "Backend",
            ["path"] = path,
            ["status"] = "modified",
            ["left_revision"] = "51c0ffe",
            ["right_revision"] = "a1b2c3d",
            ["can_open"] = canOpen,
            ["left_text"] = "a\nb\nc\n",
            ["right_text"] = right,
            ["left_absent"] = false,
            ["right_absent"] = false,
            ["hunks"] = new[] { new { old_start = 2, old_lines = 1, new_start = 2, new_lines = 1, actions = actions ?? [] } },
        };
        // serde leaves these out when there is nothing to say.
        if (note is not null)
        {
            fields["note"] = note;
        }
        if (marked is { Length: > 0 })
        {
            fields["marked"] = marked;
        }
        return JsonSerializer.Serialize(fields);
    }

    private static string PlaceholderLine(long list, long selection, string path, string text) =>
        JsonSerializer.Serialize(new { Type = "placeholder", List = list, Selection = selection, Path = path, Text = text }, Snake);

    private static string StatusLine(string text) => JsonSerializer.Serialize(new { Type = "status", Text = text }, Snake);

    // ---- what the window sent ----

    private static List<JsonElement> Sent(StringWriter output, string? type = null) =>
    [
        .. output.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries)
            .Select(line => JsonDocument.Parse(line).RootElement.Clone())
            .Where(line => type is null || line.GetProperty("type").GetString() == type),
    ];

    private static (long List, long Selection, string[] Ids) Selected(JsonElement line) => (
        line.GetProperty("list").GetInt64(),
        line.GetProperty("selection").GetInt64(),
        [.. line.GetProperty("ids").EnumerateArray().Select(id => id.GetString()!)]);

    private static void AssertSelected(JsonElement line, long list, long selection, params string[] ids)
    {
        var asked = Selected(line);
        Assert.Equal((list, selection), (asked.List, asked.Selection));
        Assert.Equal(ids, asked.Ids);
    }

    private static (long List, long Selection, string Path) Picked(JsonElement line) =>
        (line.GetProperty("list").GetInt64(), line.GetProperty("selection").GetInt64(), line.GetProperty("path").GetString()!);

    // ---- the window ----

    private (OutgoingWindow Window, OpenReader Input) Open(StringWriter output, TimeProvider? clock = null, string? statePath = null, params string[] lines)
    {
        var input = new OpenReader(lines);
        var window = new OutgoingWindow(input, output, TextWriter.Null, clock, statePath);
        if (statePath is null)
        {
            window.Width = 1100;
            window.Height = 700;
        }
        _windows.Add(window);
        window.Show();
        window.UpdateLayout();
        return (window, input);
    }

    /// <summary>Feeds <paramref name="line"/> and a status after it, and waits for the status: the line has been handled by then.</summary>
    private static void Feed(OutgoingWindow window, OpenReader input, string line)
    {
        var mark = $"fed {Guid.NewGuid():N}";
        input.Feed(line);
        input.Feed(StatusLine(mark));
        WindowTesting.Pump(() => window.StatusLine.Text == mark);
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
    }

    /// <summary>
    /// A window with three commits (all selected), the six files of selection 1, and the first file's comparison on
    /// show: every answer GitCthulhu would have given so far.
    /// </summary>
    private (OutgoingWindow Window, OpenReader Input) Loaded(StringWriter output, TimeProvider? clock = null, string? statePath = null)
    {
        var (window, input) = Open(output, clock, statePath);
        Feed(window, input, OutgoingLine());
        Feed(window, input, FilesLine(1, 1, SixFiles));
        Feed(window, input, ShowLine(1, 1, Lease));
        Assert.NotNull(window.Code.View);
        return (window, input);
    }

    [AvaloniaFact]
    public void TheCodeIsDrawnInTheColoursGitCthulhuSendsForTheFileOnShow()
    {
        static string Colours(long selection, string path) => JsonSerializer.Serialize(
            new { Type = "colours", List = 1, Selection = selection, Path = path, Inks = KeywordInk, Left = Array.Empty<int[]>(), Right = new int[][] { [0, 1, 0], [], [] } },
            Snake);
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Assert.False(window.Code.UsesSentColours(DiffSide.New));     // its own, until they come

            // For another selection or another file: other text, so they are not used.
            Feed(window, input, Colours(2, Lease));
            Feed(window, input, Colours(1, Resolver));
            Assert.False(window.Code.UsesSentColours(DiffSide.New));

            Feed(window, input, Colours(1, Lease));
            Assert.True(window.Code.UsesSentColours(DiffSide.New));
            window.Close();
        }
    }

    private static List<string> SelectedIds(OutgoingWindow window) =>
        [.. window.CommitList.Items.OfType<OutgoingRow>().Where(row => window.CommitList.SelectedItems!.Contains(row)).Select(row => row.Id)];

    private static void SelectOnly(OutgoingWindow window, string id)
    {
        window.CommitList.SelectedItem = window.CommitList.Items.OfType<OutgoingRow>().Single(row => row.Id == id);
        Dispatcher.UIThread.RunJobs();
    }

    private static IEnumerable<TreeViewItem> AllItems(ItemsControl parent) =>
        parent.Items.OfType<TreeViewItem>().SelectMany(item => new[] { item }.Concat(AllItems(item)));

    private static TreeViewItem TreeItem(OutgoingWindow window, string path) =>
        AllItems(window.FileTree).Single(item => ((FileTreeNode)item.Tag!).Path == path);

    private static string NameOf(TreeViewItem item) => ((FileTreeNode)item.Tag!).Name;

    private static void Press(OutgoingWindow window, PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None) =>
        WindowTesting.Press(window, window.Code.View!, key, modifiers);

    private static List<CommitRow> CommitRows(OutgoingWindow window)
    {
        window.UpdateLayout();
        return [.. window.CommitList.GetVisualDescendants().OfType<CommitRow>()];
    }

    // ---- the list and its selection ----

    [AvaloniaFact]
    public void EverythingIsSelectedOnTheFirstList()
    {
        using var output = new StringWriter();
        var (window, input) = Open(output);
        using (input)
        {
            Feed(window, input, OutgoingLine());

            Assert.Equal([A, B, C], SelectedIds(window));
            AssertSelected(Assert.Single(Sent(output, "select_commits")), 1, 1, A, B, C);
            // One row per commit: its short id and its summary, the author and date in the tip.
            var rows = CommitRows(window);
            Assert.Equal(["a1b2c3d", "9f8e7d6", "51c0ffe"], rows.Select(row => row.IdText.Text));
            Assert.Equal("Summary of a1b2c3d", rows[0].SummaryText.Text);
            Assert.Contains("G, ", (string)ToolTip.GetTip(rows[0])!, StringComparison.Ordinal);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheTitleSaysWhatIsListed()
    {
        using var output = new StringWriter();
        var (window, input) = Open(output);
        using (input)
        {
            Feed(window, input, OutgoingLine());
            Assert.Equal("Outgoing · Backend · feature/x  →  origin/feature/x", window.TitleText.Text);
            Assert.Equal("3 commits", window.CountText.Text);
            Assert.Equal("Outgoing · Backend · feature/x", window.Title);

            Feed(window, input, OutgoingLine(list: 2, ids: [A], upstream: null, cut: true));
            Assert.Equal("Outgoing · Backend · feature/x · on no remote", window.TitleText.Text);
            Assert.Equal("1 commit · list cut at 1", window.CountText.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ASelectionSurvivesANewList()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            SelectOnly(window, B);

            // A new commit on top, the oldest pushed: the commit that was selected still is, alone.
            Feed(window, input, OutgoingLine(list: 2, ids: [N, A, B]));

            Assert.Equal([B], SelectedIds(window));
            AssertSelected(Sent(output, "select_commits")[^1], 2, window.Selection, B);

            // None of the selected commits is left (an amend gave it another id): all are selected, not none.
            Feed(window, input, OutgoingLine(list: 3, ids: [N, A]));
            Assert.Equal([N, A], SelectedIds(window));
            AssertSelected(Sent(output, "select_commits")[^1], 3, window.Selection, N, A);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ChangingTheSelectionAsksForItsFiles()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            SelectOnly(window, B);

            var asked = Sent(output, "select_commits");
            Assert.Equal(2, asked.Count);
            AssertSelected(asked[0], 1, 1, A, B, C);
            AssertSelected(asked[1], 1, 2, B);
            // The files of the selection before are late now.
            Feed(window, input, FilesLine(1, 1, ("only/late.txt", "added")));
            Assert.Equal(6, window.FileOrder.Count);
            Feed(window, input, FilesLine(1, 2, ("only/now.txt", "added")));
            Assert.Equal(["only/now.txt"], window.FileOrder);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AnIncomingListIsTitledIncomingAndSaysWhenItWasFetched()
    {
        var clock = new FakeTimeProvider(DateTimeOffset.FromUnixTimeSeconds(1_700_000_000 + (12 * 60)));
        using var output = new StringWriter();
        var (window, input) = Open(output, clock);
        using (input)
        {
            Assert.Equal("Outgoing", window.Title);   // until a list says otherwise
            Feed(window, input, IncomingLine());
            Assert.Equal("Incoming · Backend · main  ←  origin/main", window.TitleText.Text);
            Assert.Equal("3 commits · fetched 12 min ago", window.CountText.Text);
            Assert.Equal("Incoming · Backend · main", window.Title);
            Assert.False(window.DivergedText.IsVisible);
            Assert.Equal("Read the incoming commits again (this does not fetch)", ToolTip.GetTip(window.RefreshButton));
            // The commits are selected and asked for as an outgoing list's are.
            Assert.Equal([A, B, C], SelectedIds(window));
            AssertSelected(Assert.Single(Sent(output, "select_commits")), 1, 1, A, B, C);

            // The branch has two commits of its own: said under the title.
            Feed(window, input, IncomingLine(list: 2, ahead: 2));
            Assert.True(window.DivergedText.IsEffectivelyVisible);
            Assert.Equal("main also has 2 commits that origin/main lacks: a pull will merge or rebase", window.DivergedText.Text);

            Feed(window, input, IncomingLine(list: 3, ids: []));
            Assert.True(window.EmptyText.IsEffectivelyVisible);
            Assert.Equal("Nothing incoming: main has everything origin/main had at the last fetch (12 minutes ago)", window.EmptyText.Text);
            Assert.False(window.DivergedText.IsVisible);

            Feed(window, input, IncomingLine(list: 4, ids: [], upstream: null, gone: "origin/main", fetchedAt: null));
            Assert.Equal("Incoming · Backend · main · origin/main is gone", window.TitleText.Text);
            Assert.Equal("Nothing incoming: main follows origin/main, which is no longer on the remote", window.EmptyText.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AnIncomingWindowKeepsAStateOfItsOwn()
    {
        using var temp = new TempState("outgoing-window.json");
        var incomingPath = OutgoingWindowState.IncomingPath(temp.Path);
        Assert.Equal("incoming-window.json", Path.GetFileName(incomingPath));
        File.WriteAllText(temp.Path, "{\"left_width\": 400}");
        using var output = new StringWriter();
        var (window, input) = Open(output, statePath: temp.Path);
        using (input)
        {
            Feed(window, input, IncomingLine());
            window.WrapItem.IsChecked = true;   // a choice that is saved
            window.Close();
        }
        try
        {
            Assert.True(File.Exists(incomingPath));
            Assert.True(OutgoingWindowState.Load(incomingPath).Wrap);
            // The Outgoing window's own state is as it was.
            Assert.False(OutgoingWindowState.Load(temp.Path).Wrap);
            Assert.Equal(400, OutgoingWindowState.Load(temp.Path).LeftWidth, 1);
        }
        finally
        {
            File.Delete(incomingPath);
        }
    }

    [AvaloniaFact]
    public void AnEmptyListSaysNothingOutgoing()
    {
        using var output = new StringWriter();
        var (window, input) = Open(output);
        using (input)
        {
            Feed(window, input, OutgoingLine(ids: []));

            Assert.True(window.EmptyText.IsEffectivelyVisible);
            Assert.Equal("Nothing outgoing: feature/x is level with origin/feature/x", window.EmptyText.Text);
            Assert.False(window.CommitList.IsEffectivelyVisible);
            Assert.False(window.FileTree.IsEffectivelyVisible);
            Assert.Equal("0 commits", window.CountText.Text);
            Assert.Empty(Sent(output, "select_commits"));

            Feed(window, input, OutgoingLine(list: 2, ids: [], upstream: null));
            Assert.Equal("Nothing outgoing: feature/x has no commits that are on no remote", window.EmptyText.Text);

            // Commits again: the panes come back, with all of them selected.
            Feed(window, input, OutgoingLine(list: 3));
            Assert.False(window.EmptyText.IsVisible);
            Assert.True(window.CommitList.IsEffectivelyVisible);
            Assert.Equal([A, B, C], SelectedIds(window));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AnEmptyListAfterCommitsLeavesNothingOnShow()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Feed(window, input, OutgoingLine(list: 2, ids: []));

            Assert.True(window.EmptyText.IsEffectivelyVisible);
            Assert.Empty(window.FileOrder);
            Assert.Null(window.PickedPath);
            // An answer still on its way for the list before is late.
            Feed(window, input, ShowLine(1, 1, Lease));
            Assert.False(window.Code.IsShowing);
            window.Close();
        }
    }

    // ---- the tree ----

    [AvaloniaFact]
    public void TheTreeGroupsFilesByFolder()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            // Folders before files, each by name; a file once, under the folders of its path.
            Assert.Equal(["src", "tests", "README.md"], window.FileTree.Items.OfType<TreeViewItem>().Select(NameOf));
            Assert.Equal(["Tenants"], TreeItem(window, "src").Items.OfType<TreeViewItem>().Select(NameOf));
            Assert.Equal(["Lease.cs", "Resolver.cs"], TreeItem(window, "src/Tenants").Items.OfType<TreeViewItem>().Select(NameOf));
            Assert.Equal(["sub", "A.cs", "B.cs"], TreeItem(window, "tests").Items.OfType<TreeViewItem>().Select(NameOf));
            Assert.Equal([Lease, Resolver, "tests/sub/C.cs", "tests/A.cs", "tests/B.cs", "README.md"], window.FileOrder);

            // A status letter before each file, in the status's ink.
            var lease = Assert.IsType<OutgoingWindow.TreeFileRow>(TreeItem(window, Lease).Header);
            Assert.Equal(("A", "Lease.cs"), (lease.StatusText.Text, lease.NameText.Text));
            Assert.Same(DiffPalette.AddedMark, lease.StatusText.Foreground);
            var deleted = Assert.IsType<OutgoingWindow.TreeFileRow>(TreeItem(window, "tests/B.cs").Header);
            Assert.Equal("D", deleted.StatusText.Text);
            Assert.Same(DiffPalette.RemovedMark, deleted.StatusText.Foreground);

            // The first file in the tree's order is picked and asked for.
            Assert.Equal(Lease, window.PickedPath);
            Assert.Same(TreeItem(window, Lease), window.FileTree.SelectedItem);
            Assert.Equal((1, 1, Lease), Picked(Assert.Single(Sent(output, "pick_file"))));
            Assert.Equal("1/6 files", window.FilesText.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AFoldedFolderShowsItsCount()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            var tests = TreeItem(window, "tests");
            var row = Assert.IsType<OutgoingWindow.TreeFolderRow>(tests.Header);
            Assert.True(tests.IsExpanded);
            Assert.False(row.CountText.IsVisible);

            tests.IsExpanded = false;
            Assert.True(row.CountText.IsVisible);
            Assert.Equal("(3)", row.CountText.Text);   // the one in its sub-folder too

            tests.IsExpanded = true;
            Assert.False(row.CountText.IsVisible);

            // A folder folded stays folded when the tree is rebuilt for another selection.
            tests.IsExpanded = false;
            SelectOnly(window, B);
            Feed(window, input, FilesLine(1, 2, SixFiles));
            var rebuilt = TreeItem(window, "tests");
            Assert.NotSame(tests, rebuilt);
            Assert.False(rebuilt.IsExpanded);
            Assert.True(Assert.IsType<OutgoingWindow.TreeFolderRow>(rebuilt.Header).CountText.IsVisible);
            Assert.True(TreeItem(window, "src").IsExpanded);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ThePickedFileSurvivesANewSelection()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            window.FileTree.SelectedItem = TreeItem(window, "tests/A.cs");
            Assert.Equal("tests/A.cs", window.PickedPath);
            Assert.Equal((1, 1, "tests/A.cs"), Picked(Sent(output, "pick_file")[^1]));

            // The new selection still touches the file: it stays picked, and is asked for again under the new selection.
            SelectOnly(window, B);
            Feed(window, input, FilesLine(1, 2, (Resolver, "modified"), ("tests/A.cs", "modified")));
            Assert.Equal("tests/A.cs", window.PickedPath);
            Assert.Same(TreeItem(window, "tests/A.cs"), window.FileTree.SelectedItem);
            Assert.Equal((1, 2, "tests/A.cs"), Picked(Sent(output, "pick_file")[^1]));

            // The next one does not: the first file of the tree is picked instead.
            SelectOnly(window, C);
            Feed(window, input, FilesLine(1, 3, (Resolver, "modified"), ("README.md", "modified")));
            Assert.Equal(Resolver, window.PickedPath);
            Assert.Equal((1, 3, Resolver), Picked(Sent(output, "pick_file")[^1]));

            // A folder is not a pick.
            var picks = Sent(output, "pick_file").Count;
            window.FileTree.SelectedItem = TreeItem(window, "src");
            Assert.Equal(Resolver, window.PickedPath);
            Assert.Equal(picks, Sent(output, "pick_file").Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ASelectionWithoutFilesSaysSo()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            SelectOnly(window, B);
            Feed(window, input, FilesLine(1, 2));

            Assert.Null(window.PickedPath);
            Assert.False(window.Code.IsShowing);
            Assert.True(window.PlaceholderText.IsVisible);
            Assert.Equal("The selected commits change no files", window.PlaceholderText.Text);
            Assert.Equal(string.Empty, window.FilesText.Text);
            window.Close();
        }
    }

    // ---- the code ----

    [AvaloniaFact]
    public void ALateShowIsDropped()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            string OnShow() => window.Code.Source!.RightText;
            Assert.Equal("a\nB\nc\n", OnShow());

            // Another file is picked: an answer for the one before is late, a show and a placeholder alike.
            window.FileTree.SelectedItem = TreeItem(window, Resolver);
            Feed(window, input, ShowLine(1, 1, Lease, right: "late file\n"));
            Feed(window, input, PlaceholderLine(1, 1, Lease, "late"));
            Assert.Equal("a\nB\nc\n", OnShow());
            Assert.True(window.Code.IsShowing);

            // So is one for another selection, and one for another list.
            Feed(window, input, ShowLine(1, 0, Resolver, right: "late selection\n"));
            Feed(window, input, ShowLine(0, 1, Resolver, right: "late list\n"));
            Assert.Equal("a\nB\nc\n", OnShow());

            // The answer for what was asked last is shown.
            Feed(window, input, ShowLine(1, 1, Resolver, right: "a\nnow\nc\n"));
            Assert.Equal("a\nnow\nc\n", OnShow());
            Assert.Equal(Resolver, window.Code.Source!.Path);
            Assert.Contains("51c0ffe", window.Code.LeftHeader.Text, StringComparison.Ordinal);
            Assert.Contains("a1b2c3d", window.Code.RightHeader.Text, StringComparison.Ordinal);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void APlaceholderTakesTheCodesPlace()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Feed(window, input, PlaceholderLine(1, 1, Lease, "Binary file"));

            Assert.False(window.Code.IsShowing);
            Assert.True(window.PlaceholderText.IsVisible);
            Assert.Equal("Binary file", window.PlaceholderText.Text);
            Assert.False(window.NextChangeButton.IsEnabled);

            Feed(window, input, ShowLine(1, 1, Lease));
            Assert.True(window.Code.IsShowing);
            Assert.False(window.PlaceholderText.IsVisible);
            Assert.True(window.NextChangeButton.IsEnabled);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheNoteStaysWhileTheFileIsOnShow()
    {
        var clock = new FakeTimeProvider();
        using var output = new StringWriter();
        var (window, input) = Loaded(output, clock);
        using (input)
        {
            Assert.False(window.Code.NoteLine.IsVisible);

            Feed(window, input, ShowLine(1, 1, Lease, note: "Includes 1 commit not selected", marked: [B]));
            Assert.True(window.Code.NoteLine.IsEffectivelyVisible);
            Assert.Equal("Includes 1 commit not selected", window.Code.NoteLine.Text);

            // A status comes and goes; the note is not a status and does not expire.
            clock.Advance(OutgoingWindow.StatusLifetime + TimeSpan.FromSeconds(1));
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(string.Empty, window.StatusLine.Text);
            Assert.True(window.Code.NoteLine.IsEffectivelyVisible);
            Assert.Equal("Includes 1 commit not selected", window.Code.NoteLine.Text);

            // It goes with the file: the next comparison has nothing to say, and a placeholder has no code to say it of.
            window.FileTree.SelectedItem = TreeItem(window, Resolver);
            Feed(window, input, ShowLine(1, 1, Resolver));
            Assert.False(window.Code.NoteLine.IsVisible);
            Feed(window, input, ShowLine(1, 1, Resolver, note: "Includes 2 commits not selected"));
            Assert.True(window.Code.NoteLine.IsVisible);
            Feed(window, input, PlaceholderLine(1, 1, Resolver, "Binary file"));
            Assert.False(window.Code.NoteLine.IsVisible);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void MarkedCommitsHaveAHollowDot()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Assert.All(CommitRows(window), row => Assert.False(row.Lane.Hollow));

            Feed(window, input, ShowLine(1, 1, Lease, note: "Includes 1 commit not selected", marked: [B]));
            Assert.Equal([false, true, false], CommitRows(window).Select(row => row.Lane.Hollow));

            // The marks are the shown file's: another file's comparison brings its own, or none.
            window.FileTree.SelectedItem = TreeItem(window, Resolver);
            Feed(window, input, ShowLine(1, 1, Resolver));
            Assert.All(CommitRows(window), row => Assert.False(row.Lane.Hollow));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheGraphDrawsTheLanesItIsGiven()
    {
        using var output = new StringWriter();
        var (window, input) = Open(output);
        using (input)
        {
            // A merge on lane 0 whose second parent runs on lane 1 past the next row, and joins lane 0 again below.
            Feed(window, input, OutgoingLine(commits:
            [
                Commit(A, node: 0, up: [], down: [0, 1], merge: true),
                Commit(B, node: 0, up: [0], down: [0], through: [1]),
                Commit(C, node: 0, up: [0, 1], down: []),
            ]));

            var rows = CommitRows(window);
            Assert.Equal([(0, 0, "down"), (0, 1, "down")], rows[0].Lane.Lines);
            Assert.Equal([(1, 1, "through"), (0, 0, "up"), (0, 0, "down")], rows[1].Lane.Lines);
            Assert.Equal([(0, 0, "up"), (1, 0, "up")], rows[2].Lane.Lines);
            // Every row keeps room for the widest row's lanes, so the ids line up; the rows touch, so the lines join.
            Assert.All(rows, row => Assert.Equal(2 * LaneMark.LaneWidth, row.Lane.Bounds.Width, 1));
            Assert.Single(rows.Select(row => row.IdText.TranslatePoint(default, window)!.Value.X).Distinct());
            var tops = rows.Select(row => row.Lane.TranslatePoint(default, window)!.Value.Y).ToList();
            Assert.Equal(tops[0] + rows[0].Lane.Bounds.Height, tops[1], 1);
            Assert.Contains("Merge commit", (string)ToolTip.GetTip(rows[0])!, StringComparison.Ordinal);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void NoHunkGlyphsAreShown()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            var view = window.Code.View!;
            Assert.Empty(view.VisibleHunkButtons);
            Assert.Equal(0, view.HunkButtonStrip.Width);

            // Even a show that offers actions gets none: these are commits, not the working tree.
            Feed(window, input, ShowLine(1, 1, Lease, actions: ["stage", "discard"]));
            Assert.Empty(view.VisibleHunkButtons);
            Assert.Equal(0, view.HunkButtonStrip.Width);
            // And the keys that stage and discard in the diff window ask for nothing.
            Press(window, PhysicalKey.S, RawInputModifiers.Alt);
            Press(window, PhysicalKey.D, RawInputModifiers.Alt);
            Assert.DoesNotContain(Sent(output), line => line.GetProperty("type").GetString() == "request");
            window.Close();
        }
    }

    // ---- keys ----

    [AvaloniaFact]
    public void CtrlAInTheListSelectsCommitsNotCode()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            SelectOnly(window, B);
            Feed(window, input, FilesLine(1, 2, SixFiles));
            Feed(window, input, ShowLine(1, 2, Lease));
            window.CommitList.ContainerFromIndex(1)!.Focus();

            Press(window, PhysicalKey.A, Keys.Command);

            Assert.Equal([A, B, C], SelectedIds(window));
            Assert.Null(window.Code.View!.Selection);
            AssertSelected(Sent(output, "select_commits")[^1], 1, 3, A, B, C);

            // Ctrl+C there copies the selected commits, one a line.
            Press(window, PhysicalKey.C, Keys.Command);
            var read = window.Clipboard!.TryGetTextAsync();
            WindowTesting.Pump(() => read.IsCompleted);
            Assert.Equal("a1b2c3d Summary of a1b2c3d\n9f8e7d6 Summary of 9f8e7d6\n51c0ffe Summary of 51c0ffe", read.Result);

            // In the code, Ctrl+A selects the code and leaves the commits alone.
            SelectOnly(window, B);
            Feed(window, input, FilesLine(1, 4, SixFiles));
            Feed(window, input, ShowLine(1, 4, Lease));
            window.Code.View!.Focus();
            Press(window, PhysicalKey.A, Keys.Command);
            Assert.NotNull(window.Code.View!.Selection);
            Assert.Equal([B], SelectedIds(window));

            // In the tree, Ctrl+C copies the picked file's path.
            TreeItem(window, Lease).Focus();
            Press(window, PhysicalKey.C, Keys.Command);
            read = window.Clipboard!.TryGetTextAsync();
            WindowTesting.Pump(() => read.IsCompleted);
            Assert.Equal(Lease, read.Result);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void F8WalksFilesThroughFoldedFolders()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            TreeItem(window, "tests").IsExpanded = false;
            TreeItem(window, "tests/sub").IsExpanded = false;

            Press(window, PhysicalKey.F8);
            Assert.Equal(Resolver, window.PickedPath);

            // Into the folded folder, and the folded one inside it: both open.
            Press(window, PhysicalKey.F8);
            Assert.Equal("tests/sub/C.cs", window.PickedPath);
            Assert.True(TreeItem(window, "tests").IsExpanded);
            Assert.True(TreeItem(window, "tests/sub").IsExpanded);
            Assert.Same(TreeItem(window, "tests/sub/C.cs"), window.FileTree.SelectedItem);
            Assert.Equal("3/6 files", window.FilesText.Text);

            Press(window, PhysicalKey.F8);
            Press(window, PhysicalKey.F8);
            Press(window, PhysicalKey.F8);
            Assert.Equal("README.md", window.PickedPath);
            // Past the last, the first; and back.
            Press(window, PhysicalKey.F8);
            Assert.Equal(Lease, window.PickedPath);
            Press(window, PhysicalKey.F8, RawInputModifiers.Shift);
            Assert.Equal("README.md", window.PickedPath);

            Assert.Equal(
                [Lease, Resolver, "tests/sub/C.cs", "tests/A.cs", "tests/B.cs", "README.md", Lease, "README.md"],
                Sent(output, "pick_file").Select(line => Picked(line).Path));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void F7StepsThroughTheChangesAndF4OpensTheFile()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            // Not offered: nothing is sent, and the button says why.
            window.Activate();
            WindowTesting.Pump(() => window.IsActive);
            Press(window, PhysicalKey.F4);
            Assert.Empty(Sent(output, "open_file"));
            Assert.False(window.JumpToSourceButton.IsEnabled);

            Feed(window, input, ShowLine(1, 1, Lease, canOpen: true));
            Press(window, PhysicalKey.F7);
            Assert.Equal(1, window.Code.View!.CurrentRow);
            Press(window, PhysicalKey.F4);
            var opened = Assert.Single(Sent(output, "open_file"));
            Assert.Equal((Lease, 2), (opened.GetProperty("path").GetString(), opened.GetProperty("line").GetInt32()));

            // Ctrl+F finds in the code.
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.True(window.Code.FindBar.IsVisible);
            Assert.True(window.Code.FindBar.Box.IsFocused);
            Press(window, PhysicalKey.Escape);
            Assert.False(window.Code.FindBar.IsVisible);
            window.Close();
        }
    }

    // ---- refresh, state, theme ----

    [AvaloniaFact]
    public void ActivationAsksForARefresh()
    {
        var clock = new FakeTimeProvider();
        using var output = new StringWriter();
        var (window, input) = Loaded(output, clock);
        using (input)
        {
            Assert.Empty(Sent(output, "refresh"));

            window.Activate();
            WindowTesting.Pump(() => window.IsActive);
            Assert.Single(Sent(output, "refresh"));

            // To the front again within the second: no second refresh.
            clock.Advance(TimeSpan.FromMilliseconds(900));
            window.OnActivated();
            Assert.Single(Sent(output, "refresh"));

            clock.Advance(TimeSpan.FromMilliseconds(100));
            window.OnActivated();
            Assert.Equal(2, Sent(output, "refresh").Count);

            // The button always asks.
            window.RefreshButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert.Equal(3, Sent(output, "refresh").Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void BeforeTheFirstListActivationAsksForNothing()
    {
        using var output = new StringWriter();
        var (window, input) = Open(output);
        using (input)
        {
            window.Activate();
            WindowTesting.Pump(() => window.IsActive);
            Assert.Empty(Sent(output));
            window.Close();
            Assert.Equal("closed", Assert.Single(Sent(output)).GetProperty("type").GetString());
        }
    }

    private static Point Centre(Control control, Window window) =>
        control.TranslatePoint(new Point(control.Bounds.Width / 2, control.Bounds.Height / 2), window)!.Value;

    [AvaloniaFact]
    public void PaneSizesAreKept()
    {
        using var temp = new TempState("outgoing-window.json");
        using var output = new StringWriter();
        var (window, input) = Loaded(output, statePath: temp.Path);
        using (input)
        {
            Assert.Equal(320, window.LeftColumnWidth, 1);
            Assert.Equal(240, window.CommitsRowHeight, 1);

            WindowTesting.Drag(window, Centre(window.LeftSplitter, window), 80);
            WindowTesting.Drag(window, Centre(window.CommitsSplitter, window), 0, 60);

            Assert.Equal(400, window.LeftColumnWidth, 1);
            Assert.Equal(300, window.CommitsRowHeight, 1);
            var kept = OutgoingWindowState.Load(temp.Path);   // saved when let go
            Assert.Equal(400, kept.LeftWidth, 1);
            Assert.Equal(300, kept.CommitsHeight, 1);

            // The view's choices are kept with them.
            window.UnifiedSwitchButton.IsChecked = true;
            window.WrapItem.IsChecked = true;
            window.Close();
        }
        var saved = OutgoingWindowState.Load(temp.Path);
        Assert.Equal((DiffMode.Unified, true), (saved.Mode, saved.Wrap));

        // The next window opens as the last one was left.
        var (again, againInput) = Loaded(output, statePath: temp.Path);
        using (againInput)
        {
            Assert.Equal(400, again.LeftColumnWidth, 1);
            Assert.Equal(300, again.CommitsRowHeight, 1);
            Assert.True(again.UnifiedSwitchButton.IsChecked);
            Assert.Equal(RowLayout.OneColumn, again.Code.View!.Rows.Layout);
            again.Close();
        }
    }

    [Fact]
    public void TheStateIsKeptBesideTheDiffWindows()
    {
        Assert.Equal(Path.GetDirectoryName(DiffWindowState.DefaultPath), Path.GetDirectoryName(OutgoingWindowState.DefaultPath));
        Assert.Equal("outgoing-window.json", Path.GetFileName(OutgoingWindowState.DefaultPath));

        using var temp = new TempState("outgoing-window.json");
        File.WriteAllText(temp.Path, "{\"left_width\": 5, \"commits_height\": 333, \"split\": \"wide\", \"mode\": \"unified\"}");
        var state = OutgoingWindowState.Load(temp.Path);
        // Each field on its own: one out of range or of the wrong type takes its default.
        Assert.Equal((320, 333, 0.5, DiffMode.Unified), (state.LeftWidth, state.CommitsHeight, state.Split, state.Mode));
        Assert.Equal(new OutgoingWindowState(), OutgoingWindowState.Load(Path.Join(Path.GetDirectoryName(temp.Path), "missing.json")));
    }

    private static readonly Color Red = Color.Parse("#FF0000");

    private static bool IsRed(object? resource) => resource switch
    {
        ISolidColorBrush brush => IsRed(brush.Color),
        Color colour => (colour.R, colour.G, colour.B) == (Red.R, Red.G, Red.B),   // at any opacity
        _ => false,
    };

    private static Color ColourOf(IBrush? brush) => Assert.IsAssignableFrom<ISolidColorBrush>(brush).Color;

    [AvaloniaFact]
    public void NothingTakesTheSystemAccent()
    {
        using var accent = new AppAccent(Red);
        using var output = new StringWriter();
        var (window, input) = Loaded(output, new FakeTimeProvider());
        using (input)
        {
            window.UnifiedSwitchButton.IsChecked = window.CollapseButton.IsChecked = true;
            window.WrapItem.IsChecked = true;
            Press(window, PhysicalKey.F, Keys.Command);
            window.Code.FindBar.MatchCaseBox.IsChecked = true;
            window.UpdateLayout();

            // Not one of the theme's resources, as the window finds it, is the accent: a control added later is covered.
            var red = AppAccent.ThemeKeys()
                .Where(key => window.TryFindResource(key, window.ActualThemeVariant, out var value) && IsRed(value))
                .Order(StringComparer.Ordinal)
                .ToList();
            Assert.Empty(red);

            // The selected commits and the picked file are in the palette's selection, as the diff window's file is.
            foreach (var item in window.CommitList.GetVisualDescendants().OfType<ListBoxItem>())
            {
                Assert.True(item.IsSelected);
                var presenter = item.GetVisualDescendants().OfType<ContentPresenter>().First(child => child.Name == "PART_ContentPresenter");
                Assert.Same(DiffPalette.Selection, presenter.Background);
            }
            var picked = TreeItem(window, Lease);
            Assert.True(picked.IsSelected);
            Assert.Same(DiffPalette.Selection, picked.GetVisualDescendants().OfType<Border>().First(part => part.Name == "PART_LayoutRoot").Background);

            // The checked toggles take the palette's blue; nothing drawn in the window is the accent.
            foreach (var toggle in new[] { window.UnifiedSwitchButton, window.CollapseButton })
            {
                var presenter = toggle.GetVisualDescendants().OfType<ContentPresenter>().First(part => part.Name == "PART_ContentPresenter");
                Assert.Equal(ColourOf(DiffPalette.Accent), ColourOf(presenter.Background));
            }
            foreach (var part in window.GetVisualDescendants())
            {
                Assert.False(part is Border { Background: var fill } && IsRed(fill), $"{part}");
                Assert.False(part is Border { BorderBrush: var line } && IsRed(line), $"{part}");
                Assert.False(part is ContentPresenter { Background: var back } && IsRed(back), $"{part}");
                Assert.False(part is TextBlock { Foreground: var ink } && IsRed(ink), $"{part}");
            }
            // The window is the diff window's charcoal, and wears GitCthulhu's icon.
            Assert.Same(DiffPalette.EditorBackground, window.Background);
            Assert.NotNull(window.Icon);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void GitCthulhuClosingItsEndClosesTheWindow()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        var closed = false;
        window.Closed += (_, _) => closed = true;

        input.Feed("{\"type\":\"close\"}");
        WindowTesting.Pump(() => closed);

        // Nothing to tell GitCthulhu: it asked.
        Assert.Empty(Sent(output, "closed"));
        input.Dispose();
    }

    [AvaloniaFact]
    public void SettingsSetTheTextSizeAndZoomingHereIsTheFilesOwn()
    {
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Feed(window, input, "{\"type\":\"settings\",\"font_size\":15}");
            Assert.Equal(15, window.Code.View!.FontSize);
            Assert.Empty(Sent(output, "set_font_size"));

            Press(window, PhysicalKey.Equal, Keys.Command);
            Assert.Equal(16.5, window.Code.View!.FontSize, 6);
            Assert.Empty(Sent(output, "set_font_size"));          // the setting stays GitCthulhu's
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheInterfaceSizeAndWrapAreGitCthulhusSettings()
    {
        static string Look(int uiSize, bool wrap) => JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = uiSize, Wrap = wrap }, Snake);
        using var output = new StringWriter();
        var (window, input) = Loaded(output);
        using (input)
        {
            Assert.Equal((14d, 13d, 12d), (window.FontSize, window.TitleText.FontSize, window.FilesText.FontSize));

            Feed(window, input, Look(18, wrap: true));
            Assert.Equal((18d, 17d, 16d, 16d), (window.FontSize, window.TitleText.FontSize, window.FilesText.FontSize, window.RefreshButton.FontSize));
            Assert.Equal(18, window.StatusLine.FontSize);
            Assert.True(window.WrapItem.IsChecked);
            Assert.True(window.Code.View!.Wrap);
            Assert.Empty(Sent(output, "set_wrap"));              // following is not choosing

            window.WrapItem.IsChecked = false;
            var sent = Assert.Single(Sent(output, "set_wrap"));
            Assert.False(sent.GetProperty("wrap").GetBoolean());
            Assert.False(window.Code.View.Wrap);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AnOutgoingWindowThatHadWrapOnBeforeTheSettingOffersItOnce()
    {
        using var output = new StringWriter();
        using var temp = new TempState("outgoing-window.json");
        new OutgoingWindowState(Wrap: true).Save(temp.Path);
        var (window, input) = Loaded(output, statePath: temp.Path);
        using (input)
        {
            Feed(window, input, JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = 14, Wrap = false }, Snake));
            Assert.True(Assert.Single(Sent(output, "set_wrap")).GetProperty("wrap").GetBoolean());
            Assert.True(window.WrapItem.IsChecked);
            Assert.True(OutgoingWindowState.Load(temp.Path).WrapShared);

            Feed(window, input, JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = 14, Wrap = false }, Snake));
            Assert.False(window.WrapItem.IsChecked);
            Assert.Single(Sent(output, "set_wrap"));
            window.Close();
        }
    }
}
