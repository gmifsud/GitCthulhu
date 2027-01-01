using System.Diagnostics;
using System.Reflection;
using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Automation.Provider;
using Avalonia.Controls;
using Avalonia.Controls.Documents;
using Avalonia.Headless;
using Avalonia.Headless.XUnit;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Styling;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Avalonia.Controls.Presenters;
using Avalonia.Controls.Primitives;
using Microsoft.Extensions.Time.Testing;
using Resolve.App.Diff;
using Resolve.App.Editor;
using Resolve.App.Shell;
using Resolve.App.Tests.Support;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Tests;

/// <remarks>
/// Every window a test opens is closed when the test ends, whether it passes or not. Avalonia's keyboard device is
/// global: a key pressed on one window goes to whatever element holds focus in any open window, so a window left open
/// can take a later test's keys. Keys are pressed with <see cref="Press"/>, which puts focus in the window first.
/// </remarks>
public sealed class DiffWindowTests : IDisposable
{
    private readonly List<Window> _windows = [];

    public void Dispose()
    {
        foreach (var window in _windows)
        {
            window.Close();
        }
    }

    /// <summary>Shows <paramref name="window"/>, to be closed when the test ends.</summary>
    private T Keep<T>(T window) where T : Window
    {
        _windows.Add(window);
        window.Show();
        return window;
    }

    private static readonly string[] StageOnly = ["stage"];

    private static readonly string[] KeywordInk = ["keyword"];

    private static readonly JsonSerializerOptions Snake = new() { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower };

    /// <summary>A show line as GitCthulhu writes it: one hunk changing line 2 ("b" to "B"), offering <paramref name="actions"/>.</summary>
    private static string ShowLine(
        long seq = 7,
        string path = "src/file.txt",
        string left = "a\nb\nc\n",
        string right = "a\nB\nc\n",
        string[]? actions = null,
        string[]? files = null,
        object[]? hunks = null,
        string repository = "D:\\work\\repo",
        bool leftAbsent = false,
        bool rightAbsent = false,
        object[]? fileEntries = null,
        string? oldPath = null,
        string leftRevision = "Index",
        string rightRevision = "Working tree",
        string? leftBranch = null,
        string? rightBranch = null,
        bool canOpen = false,
        string? cannotOpenReason = null,
        string? status = null) =>
        JsonSerializer.Serialize(
            new
            {
                Type = "show",
                Seq = seq,
                Repository = repository,
                Path = path,
                Status = status ?? (oldPath is null ? "modified" : "renamed"),
                OldPath = oldPath,
                LeftBranch = leftBranch,
                RightBranch = rightBranch,
                LeftRevision = leftRevision,
                RightRevision = rightRevision,
                CanOpen = canOpen,
                CannotOpenReason = cannotOpenReason,
                LeftText = left,
                RightText = right,
                LeftAbsent = leftAbsent,
                RightAbsent = rightAbsent,
                Hunks = hunks ?? [Hunk(2, 1, 2, 1, actions ?? ["stage", "discard"])],
                Files = fileEntries ?? [.. (files ?? [path]).Select(file => new { Path = file, Status = "modified" })],
            },
            Snake);

    /// <summary>A file list entry as GitCthulhu writes it.</summary>
    private static object FileEntry(string path, string status, string? oldPath = null) =>
        oldPath is null ? new { Path = path, Status = status } : new { Path = path, Status = status, OldPath = oldPath };

    /// <summary>The path of the file selected in the list, or null.</summary>
    private static string? SelectedPath(DiffWindow window) => (window.FileList.SelectedItem as WindowFile)?.Path;

    /// <summary>Selects the listed file at <paramref name="path"/>, as a click on it would.</summary>
    private static void Pick(DiffWindow window, string path) =>
        window.FileList.SelectedItem = window.FileList.Items.OfType<WindowFile>().Single(file => file.Path == path);

    private static object Hunk(int oldStart, int oldLines, int newStart, int newLines, string[] actions) =>
        new { OldStart = oldStart, OldLines = oldLines, NewStart = newStart, NewLines = newLines, Actions = actions };

    private static string StatusMessage(long seq, string text) => JsonSerializer.Serialize(new { Type = "status", Seq = seq, Text = text }, Snake);

    /// <summary>The names GitCthulhu sends a theme's colours under (<c>window_colours</c> in gui_app/src/themes.rs).</summary>
    [AvaloniaFact]
    public void EveryColourOfThePaletteHasTheNameGitCthulhuSends()
    {
        string[] sent =
        [
            "accent", "accent_hover", "accent_pressed", "accent_text", "added_line", "added_mark", "added_word", "attribute_name",
            "changed_line", "changed_line_number", "changed_mark", "changed_word", "comment", "constant", "current_row", "current_row_outline",
            "diff_added_line", "diff_removed_line", "dim_text", "disabled_icon", "editor_background", "field_name", "file_list", "filler", "find_current", "find_match", "focus_border",
            "fold_row", "gutter", "hover", "keyword", "line_number", "method_call", "number", "on_accent", "operator", "preprocessor", "pressed",
            "punctuation", "removed_line", "removed_mark", "removed_word", "selection", "separator", "string_literal", "tag_name", "text",
            "type_name", "variable",
        ];
        Assert.Equal(sent, DiffPalette.Names.Order(StringComparer.Ordinal));
    }

    [AvaloniaFact]
    public void AThemesColoursAreShownAtOnceAndGoWithIt()
    {
        static string Settings(object? colours) => JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, Colours = colours }, Snake);
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            var dark = (ColourOf(window.Background), ColourOf(window.FilesText.Foreground), ColourOf(window.NextChangeButton.Foreground));

            try
            {
                input.Feed(Settings(new { editor_background = "#ffffff", file_list = "#f2f3f5", accent_text = "#0a56b8", text = "#1b1c1f", keyword = "#0033b3", accent = "#2b5fb8" }));
                Pump(() => ColourOf(window.Background) == Colors.White);
                window.UpdateLayout();
                Assert.Equal(ThemeVariant.Light, window.ActualThemeVariant);
                Assert.Equal(Color.Parse("#f2f3f5"), ColourOf(window.FileList.Background));
                Assert.Equal(Color.Parse("#0a56b8"), ColourOf(window.FilesText.Foreground));
                Assert.Equal(Color.Parse("#1b1c1f"), ColourOf(window.NextChangeButton.Foreground));
                Assert.Equal(Color.Parse("#2b5fb8"), ColourOf((IBrush?)window.FindResource("ToggleButtonBackgroundChecked")));
                Assert.Equal(Color.Parse("#0033b3"), DiffPalette.SyntaxColourFor("Keywords"));
                Assert.Contains(window.LeftHeader.Children.OfType<TextBlock>(), part => ColourOf(part.Foreground) == Color.Parse("#0a56b8"));

                input.Feed(Settings(null));
                Pump(() => ColourOf(window.Background) == dark.Item1);
                window.UpdateLayout();
                Assert.Equal(dark, (ColourOf(window.Background), ColourOf(window.FilesText.Foreground), ColourOf(window.NextChangeButton.Foreground)));
                Assert.Equal(ThemeVariant.Dark, window.ActualThemeVariant);
            }
            finally
            {
                DiffPalette.Use(null);
            }
        }
    }

    [AvaloniaFact]
    public void TheWindowCarriesGitCthulhusIcon()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            Assert.NotNull(window.Icon);
            using var resource = Avalonia.Platform.AssetLoader.Open(AppIcon.Uri);
            using var bytes = new MemoryStream();
            resource.CopyTo(bytes);
            Assert.Equal(File.ReadAllBytes(GitCthulhusIcon()), bytes.ToArray());
        }
    }

    /// <summary>The icon file GitCthulhu's own executable is built with, found from the test's folder upwards.</summary>
    private static string GitCthulhusIcon()
    {
        for (var folder = new DirectoryInfo(AppContext.BaseDirectory); folder is not null; folder = folder.Parent)
        {
            var icon = Path.Combine(folder.FullName, "app", "assets", "git_cthulhu.ico");
            if (File.Exists(icon))
            {
                return icon;
            }
        }
        throw new FileNotFoundException("app/assets/git_cthulhu.ico is not above the test's folder.");
    }

    private DiffWindow Open(TextReader input, TextWriter output, Func<string, Task<bool>>? confirm = null, TimeProvider? clock = null)
    {
        var window = Keep(new DiffWindow(input, output, confirm ?? (_ => Task.FromResult(true)), TextWriter.Null, clock) { Width = 1000, Height = 600 });
        window.UpdateLayout();
        return window;
    }

    /// <summary>A window keeping its state at <paramref name="statePath"/>, showing <paramref name="lines"/>: it takes its size from the state.</summary>
    private (DiffWindow Window, OpenReader Input) ShowingWithState(StringWriter output, string statePath, params string[] lines)
    {
        var input = new OpenReader(lines);
        var window = Keep(new DiffWindow(input, output, _ => Task.FromResult(true), TextWriter.Null, statePath: statePath));
        window.UpdateLayout();
        Pump(() => window.View is not null);
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
        return (window, input);
    }

    /// <summary>Runs the UI thread's jobs until <paramref name="done"/> holds: the link posts from its own thread.</summary>
    private static void Pump(Func<bool> done) => WindowTesting.Pump(done);

    /// <summary>A window showing <paramref name="lines"/>, whose input then stays open until the reader is disposed.</summary>
    private (DiffWindow Window, OpenReader Input) Showing(StringWriter output, Func<string, Task<bool>>? confirm, params string[] lines) =>
        Showing(output, confirm, null, lines);

    private (DiffWindow Window, OpenReader Input) Showing(StringWriter output, Func<string, Task<bool>>? confirm, TimeProvider? clock, params string[] lines)
    {
        var input = new OpenReader(lines);
        var window = Open(input, output, confirm, clock);
        Pump(() => window.View is not null);
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
        return (window, input);
    }

    private static List<Button> VisibleButtons(Control root) =>
        [.. root.GetVisualDescendants().OfType<Button>().Where(button => button.IsEffectivelyVisible && AutomationProperties.GetName(button) is { Length: > 0 })];

    private static void Click(Button button) => button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

    [AvaloniaFact]
    public void AShowLoadsTheView()
    {
        using var output = new StringWriter();
        var window = Open(new StringReader(ShowLine() + "\n"), output);

        Pump(() => window.View is not null);

        Assert.Equal("repo — src/file.txt", window.Title);
        Assert.Equal(3, window.View!.Rows.Rows.Count);
        Assert.Equal(RegionTint.Changed, window.View.TintAt(1, DiffSide.Old));
        Assert.Equal(RegionTint.Changed, window.View.TintAt(1, DiffSide.New));
        Assert.IsType<ScrollViewer>(window.View.Parent);
        Assert.False(window.FileList.IsVisible);
        Assert.False(window.ShowActivated);
        Assert.Equal(string.Empty, output.ToString());
        window.Close();
    }

    [AvaloniaFact]
    public void AnAbsentSideReachesTheDocument()
    {
        foreach (var (show, leftAbsent, rightAbsent) in new[]
        {
            (ShowLine(left: string.Empty, right: "x\n", hunks: [Hunk(0, 0, 1, 1, StageOnly)], leftAbsent: true), true, false),
            (ShowLine(left: "x\n", right: string.Empty, hunks: [Hunk(1, 1, 0, 0, StageOnly)], rightAbsent: true), false, true),
            (ShowLine(left: string.Empty, right: "x\n", hunks: [Hunk(0, 0, 1, 1, StageOnly)]), false, false),
        })
        {
            using var output = new StringWriter();
            var (window, input) = Showing(output, null, show);
            using (input)
            {
                Assert.Equal((leftAbsent, rightAbsent), (window.Document!.LeftAbsent, window.Document.RightAbsent));
                Assert.Null(window.Document.Note);   // an absent side leaves the hunk actions on
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void EndOfInputCloses()
    {
        using var output = new StringWriter();
        var window = Open(new StringReader(string.Empty), output);
        var closed = false;
        window.Closed += (_, _) => closed = true;

        Pump(() => closed);

        // GitCthulhu closed the pipe itself: nothing is written back.
        Assert.Equal(string.Empty, output.ToString());
    }

    [AvaloniaFact]
    public async Task DiscardAsksThenSends()
    {
        foreach (var answer in new[] { true, false })
        {
            using var output = new StringWriter();
            List<string> asked = [];
            var (window, input) = Showing(output, MergeWindows.Answering(answer, asked), ShowLine());
            using (input)
            {
                Click(VisibleButtons(window.View!).Single(button => AutomationProperties.GetName(button) == "Discard hunk"));
                await Task.Yield();
                Dispatcher.UIThread.RunJobs();

                Assert.Equal(["Discard this hunk from src/file.txt? This cannot be undone."], asked);
                Assert.Equal(answer ? "{\"type\":\"request\",\"seq\":7,\"hunk\":0,\"action\":\"discard\"}\n" : string.Empty, output.ToString());
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public async Task SelectedLinesAreSentWithTheRequest()
    {
        const string lines = ",\"lines\":{\"old\":[2],\"new\":[2]}}\n";
        foreach (var (byKey, discard) in new[] { (true, false), (false, false), (true, true), (false, true) })
        {
            using var output = new StringWriter();
            List<string> asked = [];
            var (window, input) = Showing(output, MergeWindows.Answering(true, asked), ShowLine());
            using (input)
            {
                var view = window.View!;
                view.SelectAll(RowColumn.New);
                Assert.Equal(-1, view.CurrentRow);      // the keys find the selection's hunk without one
                if (byKey)
                {
                    Press(window, discard ? PhysicalKey.D : PhysicalKey.S, Keys.Exit);
                }
                else
                {
                    var name = discard ? "Discard 1 line" : "Stage 1 line";
                    Click(VisibleButtons(view).Single(button => AutomationProperties.GetName(button) == name));
                }

                await Task.Yield();
                Dispatcher.UIThread.RunJobs();

                Assert.Equal(discard ? ["Discard 1 line from src/file.txt? This cannot be undone."] : [], asked);
                Assert.Equal(
                    $"{{\"type\":\"request\",\"seq\":7,\"hunk\":0,\"action\":\"{(discard ? "discard" : "stage")}\"" + lines, output.ToString());
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void PickingAFileSends()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(path: "a.txt", files: ["a.txt", "b.txt", "c.txt"]));
        using (input)
        {
            Assert.True(window.FileList.IsVisible);
            Assert.Equal("a.txt", SelectedPath(window));
            Assert.Equal(string.Empty, output.ToString());   // showing a file never asks for it

            Pick(window, "c.txt");

            Assert.Equal("{\"type\":\"pick_file\",\"seq\":7,\"path\":\"c.txt\"}\n", output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void UnstageNeedsNoConfirmation()
    {
        using var output = new StringWriter();
        List<string> asked = [];
        var (window, input) = Showing(output, MergeWindows.Answering(true, asked), ShowLine(seq: 9, actions: ["unstage"]));
        using (input)
        {
            Assert.Equal(["Unstage hunk"], VisibleButtons(window.View!).Select(button => AutomationProperties.GetName(button)));
            window.View!.GoToRow(1);

            // Alt+S stages or unstages, whichever the hunk at the current row offers.
            Press(window, PhysicalKey.S, Keys.Exit);

            Assert.Empty(asked);
            Assert.Equal("{\"type\":\"request\",\"seq\":9,\"hunk\":0,\"action\":\"unstage\"}\n", output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheUserClosingSaysClosed()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            window.Close();

            Assert.Equal("{\"type\":\"closed\"}\n", output.ToString());
        }
    }

    [AvaloniaFact]
    public void KeysWalkTheHunksAndTheFiles()
    {
        using var output = new StringWriter();
        var show = ShowLine(
            seq: 3,
            path: "b.txt",
            left: "1\n2\n3\n4\n5\n6\n7\n8\n",
            right: "1\nTWO\n3\n4\n5\n6\nSEVEN\n8\n",
            files: ["a.txt", "b.txt"],
            hunks: [Hunk(2, 1, 2, 1, StageOnly), Hunk(7, 1, 7, 1, StageOnly)],
            repository: "/home/me/repo/");
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            Assert.Equal("repo — b.txt", window.Title);
            var view = window.View!;
            view.GoToRow(0);

            void Press(PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None) => DiffWindowTests.Press(window, key, modifiers);

            Press(PhysicalKey.F7);
            Assert.Equal(1, view.CurrentRow);
            Press(PhysicalKey.F7);
            Assert.Equal(6, view.CurrentRow);
            Press(PhysicalKey.F7);                              // past the last difference, wrap
            Assert.Equal(1, view.CurrentRow);
            Press(PhysicalKey.F7, RawInputModifiers.Shift);     // before the first, wrap
            Assert.Equal(6, view.CurrentRow);

            Press(PhysicalKey.F8);                              // past the last file, wrap
            Assert.Equal("{\"type\":\"pick_file\",\"seq\":3,\"path\":\"a.txt\"}\n", output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ArrowsStopAtEachDifferenceInAHunk()
    {
        using var output = new StringWriter();
        // One git hunk (lines 2 to 4) holds two differences: line 2 and line 4 change, line 3 is context between them.
        var show = ShowLine(
            seq: 5,
            left: "1\n2\n3\n4\n5\n6\n",
            right: "1\nTWO\n3\nFOUR\n5\n6\n",
            hunks: [Hunk(2, 3, 2, 3, StageOnly)]);
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            var view = window.View!;
            view.GoToRow(0);
            Assert.Equal("2 differences", window.DifferencesText.Text);

            void Press(PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None) => DiffWindowTests.Press(window, key, modifiers);

            Press(PhysicalKey.F7);
            Assert.Equal(1, view.CurrentRow);
            Press(PhysicalKey.F7);                              // the second difference of the same hunk
            Assert.Equal(3, view.CurrentRow);
            Press(PhysicalKey.F7);                              // past the last, wrap
            Assert.Equal(1, view.CurrentRow);
            Press(PhysicalKey.F7, RawInputModifiers.Shift);     // before the first, wrap
            Assert.Equal(3, view.CurrentRow);
            Click(window.PreviousChangeButton);
            Assert.Equal(1, view.CurrentRow);
            Click(window.NextChangeButton);
            Assert.Equal(3, view.CurrentRow);

            // Alt+S still stages the git hunk that holds the caret.
            Press(PhysicalKey.S, Keys.Exit);
            Assert.Equal("{\"type\":\"request\",\"seq\":5,\"hunk\":0,\"action\":\"stage\"}\n", output.ToString());
            window.Close();
        }
    }

    /// <summary>b.txt of a.txt and b.txt, with two hunks: line 2 and line 7 change.</summary>
    private static string TwoHunksInTheSecondOfTwoFiles(long seq = 3) => ShowLine(
        seq: seq,
        path: "b.txt",
        left: "1\n2\n3\n4\n5\n6\n7\n8\n",
        right: "1\nTWO\n3\n4\n5\n6\nSEVEN\n8\n",
        files: ["a.txt", "b.txt"],
        hunks: [Hunk(2, 1, 2, 1, StageOnly), Hunk(7, 1, 7, 1, StageOnly)],
        canOpen: true);

    [AvaloniaFact]
    public void ToolbarCountsDifferencesAndFiles()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            Assert.Equal("2 differences", window.DifferencesText.Text);
            Assert.Equal("2/2 files", window.FilesText.Text);
            Assert.True(window.PreviousFileButton.IsEnabled);
            Assert.True(window.NextFileButton.IsEnabled);
            Assert.Equal(Avalonia.Media.Color.Parse("#1E1F22"), ((Avalonia.Media.ISolidColorBrush)window.Background!).Color);

            input.Feed(ShowLine(seq: 4));
            Pump(() => window.DifferencesText.Text == "1 difference");

            Assert.Equal("1/1 files", window.FilesText.Text);
            Assert.False(window.PreviousFileButton.IsEnabled);
            Assert.False(window.NextFileButton.IsEnabled);
            Click(window.NextFileButton);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    private static readonly string[] ToolbarNames =
    [
        "Previous change",
        "Next change",
        "Jump to Source",
        "Previous file",
        "Next file",
        "Collapse unchanged",
        "Side by side",
        "Unified",
        "Smaller text",
        "Larger text",
        "Settings",
    ];

    private static double LeftOf(Control control, DiffWindow window) => control.TranslatePoint(default, window)!.Value.X;

    /// <summary>The toolbar's buttons, left to right as drawn.</summary>
    private static List<Button> ToolbarButtons(DiffWindow window) =>
        [.. window.Toolbar.GetVisualDescendants().OfType<Button>().OrderBy(button => LeftOf(button, window))];

    /// <summary>Presses and releases the left button at the middle of <paramref name="control"/>, which may be in a pop-up.</summary>
    private static void MouseClick(Control control)
    {
        var root = TopLevel.GetTopLevel(control)!;
        var at = control.TranslatePoint(new Point(control.Bounds.Width / 2, control.Bounds.Height / 2), root)!.Value;
        root.MouseMove(at);
        root.MouseDown(at, MouseButton.Left);
        root.MouseUp(at, MouseButton.Left);
        Dispatcher.UIThread.RunJobs();
    }

    /// <summary>Opens the gear's menu with the mouse and clicks <paramref name="item"/> in it.</summary>
    private static void Choose(DiffWindow window, MenuItem item)
    {
        MouseClick(window.SettingsButton);
        Assert.True(window.SettingsMenu.IsOpen);
        TopLevel.GetTopLevel(item)!.UpdateLayout();
        MouseClick(item);
        Assert.False(window.SettingsMenu.IsOpen);
    }

    [AvaloniaFact]
    public void TheToolbarHasEveryButtonInOrder()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            Assert.Equal(ToolbarNames, ToolbarButtons(window).Select(AutomationProperties.GetName));
            // The counts sit among them: the files between their arrows, the differences before the switch.
            Assert.InRange(LeftOf(window.FilesText, window), LeftOf(window.PreviousFileButton, window), LeftOf(window.NextFileButton, window));
            Assert.InRange(LeftOf(window.DifferencesText, window), LeftOf(window.CollapseButton, window), LeftOf(window.SideBySideButton, window));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void EveryToolbarButtonHasANameAndATip()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            var buttons = ToolbarButtons(window);
            Assert.All(buttons, button => Assert.False(string.IsNullOrEmpty(AutomationProperties.GetName(button))));
            Assert.All(buttons, button => Assert.True(button.IsEnabled));
            Assert.Equal(ToolbarTips, Tips(window));
            Assert.All(buttons, button => Assert.True(ToolTip.GetShowOnDisabled(button)));
            window.Close();
        }
    }

    /// <summary>The toolbar's tips while every button can be pressed, in the order of <see cref="ToolbarNames"/>.</summary>
    private static readonly string[] ToolbarTips =
    [
        "Previous change (Shift+F7)",
        "Next change (F7)",
        "Open the working copy in your editor (F4)",
        "Previous file (Shift+F8)",
        "Next file (F8)",
        ToolbarParts.CollapseTip,
        "Side by side",
        "Unified",
        ToolbarParts.TextSizeTip("Smaller text", '-'),
        ToolbarParts.TextSizeTip("Larger text", '='),
        "Settings",
    ];

    private static IEnumerable<string?> Tips(DiffWindow window) => ToolbarButtons(window).Select(button => ToolTip.GetTip(button) as string);

    [AvaloniaFact]
    public void ADisabledToolbarButtonSaysWhy()
    {
        const string noDiff = "No diff on show";
        const string noChanges = "No changes in this file";
        const string oneFile = "Only one file";
        const string oneSide = "This file has only one side";
        const string noUnchanged = "This file has no unchanged lines";
        const string notAligned = "The two sides could not be lined up";
        using var output = new StringWriter();
        var input = new OpenReader([]);
        using (input)
        {
            var window = Open(input, output);

            // Each button's tip, where it is not the usual one; exactly those are disabled, and the names stay.
            void Disabled(params (Button Button, string Why)[] expected)
            {
                var buttons = ToolbarButtons(window);
                var usual = buttons.Zip(ToolbarTips);
                Assert.Equal(usual.Select(pair => expected.FirstOrDefault(entry => entry.Button == pair.First).Why ?? pair.Second), Tips(window));
                Assert.Equal(buttons.Select(button => expected.All(entry => entry.Button != button)), buttons.Select(button => button.IsEnabled));
                Assert.Equal(ToolbarNames, buttons.Select(AutomationProperties.GetName));
            }
            void NothingOnShow() => Disabled(
                (window.PreviousChangeButton, noDiff),
                (window.NextChangeButton, noDiff),
                (window.JumpToSourceButton, noDiff),
                (window.PreviousFileButton, noDiff),
                (window.NextFileButton, noDiff),
                (window.CollapseButton, noDiff),
                (window.SideBySideButton, noDiff),
                (window.UnifiedSwitchButton, noDiff));
            void Show(string line)
            {
                var before = window.Document;
                input.Feed(line);
                Pump(() => window.Document != before);
                window.UpdateLayout();
            }

            NothingOnShow();

            Show(TwoHunksInTheSecondOfTwoFiles());
            Disabled();

            // Only renamed: no change to step to.
            Show(ShowLine(right: "a\nb\nc\n", hunks: [], files: ["src/file.txt", "b.txt"], canOpen: true));
            Disabled((window.PreviousChangeButton, noChanges), (window.NextChangeButton, noChanges));

            // Changed while it was read: there may be changes, but none can be found.
            Show(ShowLine(hunks: [Hunk(10, 2, 10, 2, StageOnly)], files: ["src/file.txt", "b.txt"], canOpen: true));
            Disabled(
                (window.PreviousChangeButton, DiffDocument.MismatchNote),
                (window.NextChangeButton, DiffDocument.MismatchNote),
                (window.CollapseButton, notAligned),
                (window.SideBySideButton, notAligned),
                (window.UnifiedSwitchButton, notAligned));

            Show(ShowLine(canOpen: true));
            Disabled((window.PreviousFileButton, oneFile), (window.NextFileButton, oneFile));

            Show(ShowLine(left: string.Empty, hunks: [Hunk(0, 0, 1, 3, StageOnly)], leftAbsent: true, files: ["src/file.txt", "b.txt"], canOpen: true));
            Disabled((window.CollapseButton, noUnchanged), (window.SideBySideButton, oneSide), (window.UnifiedSwitchButton, oneSide));

            Show(ShowLine(right: string.Empty, hunks: [Hunk(1, 3, 0, 0, StageOnly)], rightAbsent: true, files: ["src/file.txt", "b.txt"], canOpen: true));
            Disabled((window.CollapseButton, noUnchanged), (window.SideBySideButton, oneSide), (window.UnifiedSwitchButton, oneSide));

            // A reason is always given, even when GitCthulhu gives none.
            Show(ShowLine(files: ["src/file.txt", "b.txt"]));
            Disabled((window.JumpToSourceButton, "This file cannot be opened"));

            Show(TwoHunksInTheSecondOfTwoFiles());
            Disabled();
            input.Feed(JsonSerializer.Serialize(new { Type = "placeholder", Seq = 9, Text = "Pick one." }, Snake));
            Pump(() => window.PlaceholderText.IsVisible);
            NothingOnShow();
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    /// <summary>Whether a screen reader is told that this part of a switch is the one chosen.</summary>
    private static bool IsSelected(Control part) =>
        Assert.IsAssignableFrom<ISelectionItemProvider>(ControlAutomationPeer.CreatePeerForElement(part)).IsSelected;

    [AvaloniaFact]
    public void TheViewSwitchHasExactlyOneSideOn()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
        using (input)
        {
            void IsOn(bool unified)
            {
                Assert.Equal((!unified, unified), (IsSelected(window.SideBySideButton), IsSelected(window.UnifiedSwitchButton)));
                Assert.Equal((!unified, unified), (window.SideBySideButton.IsChecked, window.UnifiedSwitchButton.IsChecked));
                Assert.Equal(unified ? RowLayout.OneColumn : RowLayout.TwoColumns, window.View!.Rows.Layout);
                Assert.Equal(unified ? DiffMode.Unified : DiffMode.SideBySide, DiffWindowState.Load(temp.Path).Mode);
                Assert.True(window.View.IsFocused);
            }

            MouseClick(window.UnifiedSwitchButton);
            IsOn(unified: true);
            MouseClick(window.UnifiedSwitchButton);                // the one already on: nothing
            IsOn(unified: true);
            MouseClick(window.SideBySideButton);
            IsOn(unified: false);
            MouseClick(window.SideBySideButton);
            IsOn(unified: false);

            // A file with one side: neither can be pressed, and the choice still shows.
            MouseClick(window.UnifiedSwitchButton);
            input.Feed(ShowLine(seq: 8, left: string.Empty, right: "x\ny\n", hunks: [Hunk(0, 0, 1, 2, StageOnly)], leftAbsent: true));
            Pump(() => window.Document!.LeftAbsent);
            Assert.False(window.SideBySideButton.IsEnabled);
            Assert.False(window.UnifiedSwitchButton.IsEnabled);
            IsOn(unified: true);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheGearMenuTogglesWrapAndChangesTheTextSize()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
        using (input)
        {
            var view = window.View!;
            Choose(window, window.WrapItem);
            Assert.True(window.WrapItem.IsChecked);
            Assert.True(view.Wrap);
            Assert.True(DiffWindowState.Load(temp.Path).Wrap);
            Assert.True(view.IsFocused);
            Choose(window, window.WrapItem);
            Assert.False(window.WrapItem.IsChecked);
            Assert.False(view.Wrap);

            Choose(window, window.ResetTextSizeItem);              // not zoomed: nothing changes
            Assert.Equal(12, view.FontSize);
            Choose(window, window.LargerTextItem);
            Assert.Equal(13.2, view.FontSize, 6);
            Choose(window, window.LargerTextItem);
            Choose(window, window.SmallerTextItem);
            Assert.Equal(13.2, view.FontSize, 6);
            Choose(window, window.ResetTextSizeItem);
            Assert.Equal(12, view.FontSize);
            Assert.True(view.IsFocused);
            // A file's zoom is its own: GitCthulhu's setting is not changed, so it is told nothing.
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheGearMenuShowsItsItemsAndKeys()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            Press(window, PhysicalKey.F, Keys.Command);            // the find bar is open too
            MouseClick(window.SettingsButton);
            TopLevel.GetTopLevel(window.WrapItem)!.UpdateLayout();
            Assert.Equal(
                ["Wrap", "-", "Smaller text", "Larger text", "Reset text size"],
                window.SettingsMenu.Items.Select(item => item is MenuItem { Header: string header } ? header : "-"));
            string Key(MenuItem item) => Part<TextBlock>(item, "PART_InputGestureText") is { IsVisible: true, Text: { } text } ? text : string.Empty;
            Assert.Equal(
                (Keymap.CommandKeyName('-', Keymap.Current), Keymap.CommandKeyName('=', Keymap.Current), string.Empty),
                (Key(window.SmallerTextItem), Key(window.LargerTextItem), Key(window.ResetTextSizeItem)));
            // A screen reader hears the key that is drawn, not Avalonia's name for it.
            Assert.All(
                [window.SmallerTextItem, window.LargerTextItem, window.ResetTextSizeItem],
                item => Assert.Equal(Key(item), AutomationProperties.GetAcceleratorKey(item) ?? string.Empty));

            // Esc is the menu's while it is open: the find bar stays, and the keys go back to the view.
            TopLevel.GetTopLevel(window.WrapItem)!.KeyPressQwerty(PhysicalKey.Escape, RawInputModifiers.None);
            Dispatcher.UIThread.RunJobs();
            Assert.False(window.SettingsMenu.IsOpen);
            Assert.True(window.FindBar.IsVisible);
            Assert.True(window.View!.IsFocused);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheWindowsKeysDoNothingWhileTheGearMenuIsOpen()
    {
        using var output = new StringWriter();
        string[] actions = ["stage", "discard"];
        var (window, input) = Showing(output, null, ShowLine(
            left: "1\n2\n3\n4\n5\n6\n7\n8\n",
            right: "1\nTWO\n3\n4\n5\n6\nSEVEN\n8\n",
            hunks: [Hunk(2, 1, 2, 1, actions), Hunk(7, 1, 7, 1, actions)]));
        using (input)
        {
            Press(window, PhysicalKey.F7);                         // on a hunk that all three keys act on
            var row = window.View!.CurrentRow;
            Assert.True(row >= 0);
            MouseClick(window.SettingsButton);
            var menu = TopLevel.GetTopLevel(window.WrapItem)!;
            foreach (var (key, modifiers) in new[]
            {
                (PhysicalKey.S, Keys.Exit),
                (PhysicalKey.D, Keys.Exit),
                (PhysicalKey.F7, RawInputModifiers.None),
            })
            {
                Assert.True(window.SettingsMenu.IsOpen);
                menu.KeyPressQwerty(key, modifiers);
                menu.KeyReleaseQwerty(key, modifiers);
                Dispatcher.UIThread.RunJobs();
                Assert.Equal((row, string.Empty), (window.View.CurrentRow, output.ToString()));
            }

            // Closed, the same keys act again.
            menu.KeyPressQwerty(PhysicalKey.Escape, RawInputModifiers.None);
            Dispatcher.UIThread.RunJobs();
            Press(window, PhysicalKey.S, Keys.Exit);
            Press(window, PhysicalKey.F7);
            Assert.StartsWith("{\"type\":\"request\"", output.ToString(), StringComparison.Ordinal);
            Assert.NotEqual(row, window.View.CurrentRow);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheGearWorksWithNoDiffOnShow()
    {
        using var output = new StringWriter();
        using var input = new OpenReader([]);
        var window = Open(input, output);
        Choose(window, window.WrapItem);
        Choose(window, window.LargerTextItem);
        Assert.Equal(string.Empty, output.ToString());

        input.Feed(ShowLine());
        Pump(() => window.View is not null);
        Assert.True(window.View!.Wrap);
        Assert.Equal(12, window.View.FontSize);     // a zoom made with nothing on show is no file's
        window.Close();
    }

    // ---- Jump to Source ----

    /// <summary>The lines asked for, in order: every line the window sent must open <paramref name="path"/> of show 7.</summary>
    private static List<int> LinesOpened(StringWriter output, string path = "src/file.txt") =>
        [.. output.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(line =>
        {
            using var document = JsonDocument.Parse(line);
            var sent = document.RootElement;
            Assert.Equal("open_file", sent.GetProperty("type").GetString());
            Assert.Equal((7L, path), (sent.GetProperty("seq").GetInt64(), sent.GetProperty("path").GetString()));
            return sent.GetProperty("line").GetInt32();
        })];

    [AvaloniaFact]
    public void F4AndThePencilSendOpenFileWithTheCurrentLine()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, OneChangeIn(200, 100, canOpen: true));
        using (input)
        {
            var view = window.View!;
            var scroller = (ScrollViewer)view.Parent!;
            window.CollapseButton.IsChecked = false;               // every line, so there is something to scroll
            window.UpdateLayout();
            scroller.Offset = default;                             // it kept the first line that was not folded at the top
            Dispatcher.UIThread.RunJobs();
            Assert.True(window.JumpToSourceButton.IsEnabled);
            Assert.Equal("Open the working copy in your editor (F4)", ToolTip.GetTip(window.JumpToSourceButton));

            // No current row: the first visible row's line, at the top and scrolled.
            Press(window, PhysicalKey.F4);
            scroller.Offset = new Vector(0, 40 * view.RowHeight);
            Dispatcher.UIThread.RunJobs();
            Press(window, PhysicalKey.F4);
            Assert.Equal([1, 41], LinesOpened(output));

            // The current row's, with the key and with the button, wherever the view is scrolled.
            Press(window, PhysicalKey.F7);
            Press(window, PhysicalKey.F4);
            scroller.Offset = default;
            Dispatcher.UIThread.RunJobs();
            MouseClick(window.JumpToSourceButton);
            Assert.Equal([1, 41, 100, 100], LinesOpened(output));
            Assert.True(view.IsFocused);

            // In the find box the key is not the window's.
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.True(window.FindBar.Box.IsFocused);
            Press(window, PhysicalKey.F4);
            Assert.Equal(4, LinesOpened(output).Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void HoldingF4OpensTheFileOnce()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(canOpen: true));
        using (input)
        {
            void Hold()
            {
                for (var repeat = 0; repeat < 5; repeat++)
                {
                    window.KeyPressQwerty(PhysicalKey.F4, RawInputModifiers.None);
                }
                Dispatcher.UIThread.RunJobs();
            }

            window.Activate();
            Pump(() => window.IsActive);
            window.View!.Focus();
            Hold();
            Assert.Single(LinesOpened(output));

            // Let go, and pressed again.
            window.KeyReleaseQwerty(PhysicalKey.F4, RawInputModifiers.None);
            Hold();
            Assert.Equal(2, LinesOpened(output).Count);

            // The editor came to the front with the key down: its release went there.
            // The headless platform never takes a window's activation away, so it is told here that it lost it.
            typeof(WindowBase).GetMethod("HandleDeactivated", BindingFlags.Instance | BindingFlags.NonPublic)!.Invoke(window, null);
            Assert.False(window.IsActive);
            window.Activate();
            Pump(() => window.IsActive);
            window.View.Focus();
            Hold();
            Assert.Equal(3, LinesOpened(output).Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AFoldOpensAtTheFirstLineItHides()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, OneChangeIn(200, 100, canOpen: true));
        using (input)
        {
            window.CollapseButton.IsChecked = true;
            var view = window.View!;
            var fold = view.Rows.Rows.Select((row, index) => (row, index)).Last(entry => entry.row is DiffRow.Fold);
            view.GoToRow(fold.index);
            Press(window, PhysicalKey.F4);
            Assert.Equal([((DiffRow.Fold)fold.row).New.Start + 1], LinesOpened(output));
            Assert.True(((DiffRow.Fold)fold.row).New.Start > 100);
            window.Close();
        }
    }

    /// <summary>The line F4 asks for with the change that F7 reaches after <paramref name="steps"/> presses current.</summary>
    private int LineOpenedAtChange(string show, int steps, bool unified = false)
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            window.UnifiedSwitchButton.IsChecked = unified;
            for (var step = 0; step < steps; step++)
            {
                Press(window, PhysicalKey.F7);
            }
            var view = window.View!;
            // F7 stopped on a row with no new line: the case these tests are about.
            Assert.Null(Assert.IsType<DiffRow.Line>(view.Rows.Rows[view.CurrentRow]).New);
            Press(window, PhysicalKey.F4);
            var line = Assert.Single(LinesOpened(output));
            window.Close();
            return line;
        }
    }

    [AvaloniaFact]
    public void F4OnAChangeInUnifiedViewOpensTheNewFilesLine()
    {
        // Five lines added at the top, then line 8 changed: line 13 of the new file.
        var left = Numbered(10);
        var right = "n1\nn2\nn3\nn4\nn5\n" + left.Replace("\nline 8\n", "\nLINE 8\n", StringComparison.Ordinal);
        var show = ShowLine(left: left, right: right, hunks: [Hunk(0, 0, 1, 5, StageOnly), Hunk(8, 1, 13, 1, StageOnly)], canOpen: true);
        Assert.Equal(13, LineOpenedAtChange(show, steps: 2, unified: true));
    }

    [AvaloniaFact]
    public void F4OnADeletionOpensTheNewLineAfterIt()
    {
        // Two lines added before "a", then "b" and "c" (lines 2 and 3) deleted: "d" follows them, at line 4 of the new file.
        var show = ShowLine(
            left: "a\nb\nc\nd\ne\n",
            right: "new\nnew\na\nd\ne\n",
            hunks: [Hunk(0, 0, 1, 2, StageOnly), Hunk(2, 2, 3, 0, StageOnly)],
            canOpen: true);
        Assert.Equal(4, LineOpenedAtChange(show, steps: 2));
    }

    [AvaloniaFact]
    public void F4OnADeletionAtTheEndOpensTheLastLine()
    {
        var show = ShowLine(left: "a\nb\nc\nd\n", right: "a\nb\n", hunks: [Hunk(3, 2, 2, 0, StageOnly)], canOpen: true);
        Assert.Equal(2, LineOpenedAtChange(show, steps: 1));
    }

    [AvaloniaFact]
    public void F4OnAnEmptiedFileOpensItsFirstLine()
    {
        // The new side is there, with no lines: the old file's numbers mean nothing in it.
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(left: "a\nb\nc\n", right: string.Empty, hunks: [Hunk(1, 3, 0, 0, StageOnly)], canOpen: true));
        using (input)
        {
            window.View!.GoToRow(2);
            Press(window, PhysicalKey.F4);
            Assert.Equal([1], LinesOpened(output));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void F4OnADeletedFileOpensTheOldLine()
    {
        // Deleted in the commit on show, and in the working tree again since.
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(
            left: "a\nb\nc\n",
            right: string.Empty,
            hunks: [Hunk(1, 3, 0, 0, StageOnly)],
            rightAbsent: true,
            canOpen: true));
        using (input)
        {
            window.View!.GoToRow(2);
            Press(window, PhysicalKey.F4);
            Assert.Equal([3], LinesOpened(output));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ThePencilIsDisabledWithItsReason()
    {
        const string reason = "The file is not in the working tree";
        const string tip = "Open the working copy in your editor (F4)";
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(cannotOpenReason: reason));
        using (input)
        {
            (bool, object?) Pencil() => (window.JumpToSourceButton.IsEnabled, ToolTip.GetTip(window.JumpToSourceButton));
            Assert.Equal((false, (object?)reason), Pencil());
            Press(window, PhysicalKey.F4);
            Assert.Equal(string.Empty, output.ToString());

            // The same file again, now there; then nothing on show.
            input.Feed(ShowLine(seq: 8, canOpen: true));
            Pump(() => window.JumpToSourceButton.IsEnabled);
            Assert.Equal((true, (object?)tip), Pencil());
            input.Feed(JsonSerializer.Serialize(new { Type = "placeholder", Seq = 9, Text = "Pick one." }, Snake));
            Pump(() => window.PlaceholderText.IsVisible);
            Assert.Equal((false, (object?)"No diff on show"), Pencil());
            window.KeyPressQwerty(PhysicalKey.F4, RawInputModifiers.None);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AnEmptyFileOpensAtItsFirstLine()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(left: string.Empty, right: string.Empty, hunks: [], canOpen: true));
        using (input)
        {
            Press(window, PhysicalKey.F4);
            Assert.Equal([1], LinesOpened(output));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void CollapseIsAToggleAndIsSaved()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
        using (input)
        {
            Assert.True(window.CollapseButton.IsChecked);
            MouseClick(window.CollapseButton);
            Assert.False(window.CollapseButton.IsChecked);
            Assert.Equal(20, window.View!.Rows.Rows.Count);
            Assert.False(DiffWindowState.Load(temp.Path).CollapseUnchanged);
            Assert.True(window.View.IsFocused);
            MouseClick(window.CollapseButton);
            Assert.True(window.CollapseButton.IsChecked);
            Assert.True(window.View.Rows.Rows.Count < 20);
            Assert.True(DiffWindowState.Load(temp.Path).CollapseUnchanged);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheFileCountIsInTheAccentColour()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            Assert.Same(DiffPalette.AccentText, window.FilesText.Foreground);
            Assert.Same(DiffPalette.Text, window.DifferencesText.Foreground);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheIconsReadInEveryState()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            foreach (var button in ToolbarButtons(window))
            {
                var icon = button.GetVisualDescendants().OfType<Avalonia.Controls.Shapes.Path>().Single();
                Assert.Equal(new Size(16, 16), icon.Bounds.Size);
                var presenter = Part<ContentPresenter>(button, "PART_ContentPresenter");
                void Reads(string state)
                {
                    var fill = ColourOf(presenter.Background);
                    var behind = fill.A == 0 ? ColourOf(DiffPalette.EditorBackground) : fill;
                    var ratio = Contrast(ColourOf(icon.Stroke), behind);
                    Assert.True(ratio >= 3, $"{AutomationProperties.GetName(button)} {state}: contrast {ratio:F2} of {icon.Stroke} on {behind}");
                }

                button.IsEnabled = true;
                foreach (var isOn in button is ToggleButton ? new[] { false, true } : [false])
                {
                    SetState(button, ":checked", isOn);
                    Reads($"on {isOn}");
                    Assert.Equal(isOn, ColourOf(presenter.Background).A != 0);   // no fill at rest
                    foreach (var state in new[] { ":pointerover", ":pressed" })
                    {
                        SetState(button, state, true);
                        Reads($"on {isOn} {state}");
                        Assert.NotEqual(0, ColourOf(presenter.Background).A);
                        SetState(button, state, false);
                    }
                    button.IsEnabled = false;
                    button.UpdateLayout();
                    Reads($"on {isOn} disabled");
                    Assert.Equal(isOn, ColourOf(presenter.Background).A != 0);   // a disabled choice still shows
                    button.IsEnabled = true;
                }
            }
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ANarrowToolbarDropsTheDifferenceCountFirst()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            bool CountShows()
            {
                var room = window.DifferencesText.GetVisualParent<Control>()!;
                return new Rect(room.Bounds.Size).Contains(window.DifferencesText.Bounds);
            }
            double RightMargin() => window.ClientSize.Width - LeftOf(window.SettingsButton, window) - window.SettingsButton.Bounds.Width;

            Assert.True(CountShows());
            var margin = RightMargin();

            window.Width = window.MinWidth;
            window.UpdateLayout();
            Dispatcher.UIThread.RunJobs();
            window.UpdateLayout();

            Assert.Equal(DiffWindowState.MinWidth, window.ClientSize.Width);
            Assert.False(CountShows());                            // gone whole: part of a number would be a wrong one
            Assert.Equal(margin, RightMargin(), 3);
            var buttons = ToolbarButtons(window);
            Assert.Equal(ToolbarNames, buttons.Select(AutomationProperties.GetName));
            foreach (var (one, next) in buttons.Zip(buttons.Skip(1)))
            {
                Assert.True(LeftOf(one, window) + one.Bounds.Width <= LeftOf(next, window), AutomationProperties.GetName(next));
            }
            window.Close();
        }
    }

    [AvaloniaFact]
    public void NoDifferenceCountWhileANoteShows()
    {
        using var output = new StringWriter();
        // The hunk runs past the end of both texts: they changed after the diff was taken.
        var (window, input) = Showing(output, null, ShowLine(hunks: [Hunk(10, 2, 10, 2, StageOnly)]));
        using (input)
        {
            Assert.Equal(DiffDocument.MismatchNote, window.StatusLine.Text);
            Assert.Equal(string.Empty, window.DifferencesText.Text);
            Assert.Empty(window.ChangeMarks!.Marks);

            input.Feed(ShowLine(seq: 8));
            Pump(() => window.DifferencesText.Text == "1 difference");

            Assert.Equal(string.Empty, window.StatusLine.Text);
            Assert.Single(window.ChangeMarks.Marks);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ToolbarArrowsWalkHunksAndFiles()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, TwoHunksInTheSecondOfTwoFiles());
        using (input)
        {
            var view = window.View!;
            view.GoToRow(0);
            Assert.Equal("Next change (F7)", Avalonia.Controls.ToolTip.GetTip(window.NextChangeButton));
            Assert.Equal("Previous file (Shift+F8)", Avalonia.Controls.ToolTip.GetTip(window.PreviousFileButton));

            // A pressed button may take focus: the editor gets it back, so the keys keep working.
            window.NextChangeButton.Focus();
            Click(window.NextChangeButton);
            Assert.Equal(1, view.CurrentRow);
            Assert.True(view.IsFocused);
            Click(window.NextChangeButton);
            Assert.Equal(6, view.CurrentRow);
            Click(window.PreviousChangeButton);
            Assert.Equal(1, view.CurrentRow);

            Click(window.NextFileButton);                       // past the last file, wrap
            Assert.Equal("{\"type\":\"pick_file\",\"seq\":3,\"path\":\"a.txt\"}\n", output.ToString());
            window.Close();
        }
    }

    [Fact]
    public void CommandKeysAreNamedAsThePlatformWritesThem()
    {
        Assert.Equal("Ctrl+=", Keymap.CommandKeyName('=', KeyStyle.Standard));
        Assert.Equal("Cmd+-", Keymap.CommandKeyName('-', KeyStyle.Mac));
    }

    [Fact]
    public void DiffKeysFollowEachPlatformsConventions()
    {
        Assert.Equal(DiffCommand.StageOrUnstage, Keymap.ForDiff(Key.S, KeyModifiers.Alt, KeyStyle.Standard));
        Assert.Equal(DiffCommand.Discard, Keymap.ForDiff(Key.D, KeyModifiers.Alt, KeyStyle.Standard));
        Assert.Equal(DiffCommand.PreviousFile, Keymap.ForDiff(Key.F8, KeyModifiers.Shift, KeyStyle.Standard));
        Assert.Null(Keymap.ForDiff(Key.S, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.JumpToSource, Keymap.ForDiff(Key.F4, KeyModifiers.None, KeyStyle.Standard));
        Assert.Equal(DiffCommand.JumpToSource, Keymap.ForDiff(Key.F4, KeyModifiers.None, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.F4, KeyModifiers.Alt, KeyStyle.Standard));       // Alt+F4 closes the window
        Assert.Null(Keymap.ForDiff(Key.F4, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Null(Keymap.ForDiff(Key.F4, KeyModifiers.Shift, KeyStyle.Standard));

        // macOS: Cmd+Option for the Alt chords; Option+letter alone is typing.
        Assert.Equal(DiffCommand.StageOrUnstage, Keymap.ForDiff(Key.S, KeyModifiers.Meta | KeyModifiers.Alt, KeyStyle.Mac));
        Assert.Equal(DiffCommand.Discard, Keymap.ForDiff(Key.D, KeyModifiers.Meta | KeyModifiers.Alt, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.S, KeyModifiers.Alt, KeyStyle.Mac));
        Assert.Equal(DiffCommand.PreviousHunk, Keymap.ForDiff(Key.F7, KeyModifiers.Shift, KeyStyle.Mac));

        // The text size: Ctrl+= and Ctrl+-, the keypad's + and - too; Cmd on macOS, where Ctrl alone is no command.
        Assert.Equal(DiffCommand.FontLarger, Keymap.ForDiff(Key.OemPlus, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FontLarger, Keymap.ForDiff(Key.Add, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FontSmaller, Keymap.ForDiff(Key.OemMinus, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FontSmaller, Keymap.ForDiff(Key.Subtract, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Null(Keymap.ForDiff(Key.OemPlus, KeyModifiers.None, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FontLarger, Keymap.ForDiff(Key.OemPlus, KeyModifiers.Meta, KeyStyle.Mac));
        Assert.Equal(DiffCommand.FontSmaller, Keymap.ForDiff(Key.OemMinus, KeyModifiers.Meta, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.OemPlus, KeyModifiers.Control, KeyStyle.Mac));

        // Copy and select all: Ctrl+C and Ctrl+A, Cmd on macOS.
        Assert.Equal(DiffCommand.Copy, Keymap.ForDiff(Key.C, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.SelectAll, Keymap.ForDiff(Key.A, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.Copy, Keymap.ForDiff(Key.C, KeyModifiers.Meta, KeyStyle.Mac));
        Assert.Equal(DiffCommand.SelectAll, Keymap.ForDiff(Key.A, KeyModifiers.Meta, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.C, KeyModifiers.Control, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.C, KeyModifiers.None, KeyStyle.Standard));

        // Find: Ctrl+F (Cmd+F on macOS), F3 and Shift+F3, Esc.
        Assert.Equal(DiffCommand.Find, Keymap.ForDiff(Key.F, KeyModifiers.Control, KeyStyle.Standard));
        Assert.Equal(DiffCommand.Find, Keymap.ForDiff(Key.F, KeyModifiers.Meta, KeyStyle.Mac));
        Assert.Null(Keymap.ForDiff(Key.F, KeyModifiers.Control, KeyStyle.Mac));
        Assert.Equal(DiffCommand.FindNext, Keymap.ForDiff(Key.F3, KeyModifiers.None, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FindPrevious, Keymap.ForDiff(Key.F3, KeyModifiers.Shift, KeyStyle.Standard));
        Assert.Equal(DiffCommand.FindPrevious, Keymap.ForDiff(Key.F3, KeyModifiers.Shift, KeyStyle.Mac));
        Assert.Equal(DiffCommand.CloseFind, Keymap.ForDiff(Key.Escape, KeyModifiers.None, KeyStyle.Standard));
        Assert.Null(Keymap.ForDiff(Key.Enter, KeyModifiers.None, KeyStyle.Standard));   // the find box's alone
    }

    /// <summary>The clipboard's text, waited for on the UI thread.</summary>
    private static string? ClipboardText(Window window)
    {
        var read = window.Clipboard!.TryGetTextAsync();
        Pump(() => read.IsCompleted);
        return read.Result;
    }

    [AvaloniaFact]
    public void CtrlCPutsTheTextOnTheClipboard()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(left: "a\nb\nc\n", right: "a\nB\nc\n"));
        using (input)
        {
            void Press(PhysicalKey key) => DiffWindowTests.Press(window, key, Keys.Command);

            var set = window.Clipboard!.SetTextAsync("before");
            Pump(() => set.IsCompleted);

            // Nothing selected: nothing copied.
            Press(PhysicalKey.C);
            Assert.Equal("before", ClipboardText(window));

            // Select all takes the new side when the pointer has not been in the old one.
            Press(PhysicalKey.A);
            Assert.Equal(RowColumn.New, window.View!.Selection?.Side);
            Press(PhysicalKey.C);
            Assert.Equal("a\nB\nc", ClipboardText(window));

            // After the pointer was in the old column, the old side.
            var view = window.View!;
            var old = view.TranslatePoint(view.PointAt(0, RowColumn.Old, 0), window)!.Value;
            window.MouseMove(old);
            Press(PhysicalKey.A);
            Press(PhysicalKey.C);
            Assert.Equal("a\nb\nc", ClipboardText(window));
            window.Close();
        }
    }

    // ---- find ----

    /// <summary>
    /// Presses and lets go of a key, then runs what it posted. The key goes to the element focused in this window (the
    /// view when none is), focused again first: a key goes to the focused element of any open window.
    /// </summary>
    private static void Press(DiffWindow window, PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None) =>
        WindowTesting.Press(window, window.View!, key, modifiers);

    /// <summary>Lets the find bar's typing delay pass, once the box has told it of the typing (it posts that).</summary>
    private static void PassSearchDelay(FakeTimeProvider clock)
    {
        Dispatcher.UIThread.RunJobs();
        clock.Advance(FindBar.SearchDelay);
        Dispatcher.UIThread.RunJobs();
    }

    /// <summary>Five matches of "needle" side by side: both sides of the equal line 1, and the changed line 3 (old once, new twice).</summary>
    private static string Needles(long seq = 7) => ShowLine(
        seq: seq,
        left: "needle a\nhay\nneedle b\n",
        right: "needle a\nhay\nneedle B needle\n",
        hunks: [Hunk(3, 1, 3, 1, StageOnly)]);

    [AvaloniaFact]
    public void CtrlFOpensTheBarAndEscReturnsFocusToTheView()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, new FakeTimeProvider(), Needles());
        using (input)
        {
            var view = window.View!;
            view.Focus();
            Assert.False(window.FindBar.IsVisible);

            Press(window, PhysicalKey.F, Keys.Command);

            Assert.True(window.FindBar.IsVisible);
            Assert.True(window.FindBar.Box.IsFocused);

            Press(window, PhysicalKey.Escape);

            Assert.False(window.FindBar.IsVisible);
            Assert.True(view.IsFocused);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TypingSearchesOnceItPauses()
    {
        using var output = new StringWriter();
        var clock = new FakeTimeProvider();
        var (window, input) = Showing(output, null, clock, Needles());
        using (input)
        {
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.Equal(string.Empty, window.FindBar.CountText.Text);   // no needle, no count

            void Type(string text, int thenWaitMilliseconds)
            {
                window.FindBar.Box.Text = text;
                Dispatcher.UIThread.RunJobs();
                clock.Advance(TimeSpan.FromMilliseconds(thenWaitMilliseconds));
                Dispatcher.UIThread.RunJobs();
            }

            Type("need", 100);
            Type("needle", 100);
            Assert.Equal(string.Empty, window.FindBar.CountText.Text);   // still typing
            Assert.True(window.FindBar.SearchPending);

            clock.Advance(TimeSpan.FromMilliseconds(50));
            Dispatcher.UIThread.RunJobs();
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);
            Assert.Equal(0, window.View!.CurrentRow);

            window.FindBar.Box.Text = "needles";
            PassSearchDelay(clock);
            Assert.Equal(FindBar.NoMatches, window.FindBar.CountText.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void NextWrapsAndCounts()
    {
        using var output = new StringWriter();
        var clock = new FakeTimeProvider();
        var (window, input) = Showing(output, null, clock, Needles());
        using (input)
        {
            var view = window.View!;
            window.FindBar.Box.Text = "needle";
            Press(window, PhysicalKey.F, Keys.Command);              // searches at once, from the top
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);

            Press(window, PhysicalKey.F3);
            Assert.Equal("2 of 5", window.FindBar.CountText.Text);
            Assert.Equal(0, view.CurrentRow);                        // the new side of the same row
            Press(window, PhysicalKey.F3);
            Assert.Equal("3 of 5", window.FindBar.CountText.Text);
            Assert.Equal(2, view.CurrentRow);
            Press(window, PhysicalKey.F3);
            Press(window, PhysicalKey.F3);
            Assert.Equal("5 of 5", window.FindBar.CountText.Text);
            Press(window, PhysicalKey.F3);                           // past the last, wrap
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);
            Assert.Equal(0, view.CurrentRow);
            Press(window, PhysicalKey.F3, RawInputModifiers.Shift);  // and back
            Assert.Equal("5 of 5", window.FindBar.CountText.Text);
            Assert.Equal(2, view.CurrentRow);

            // The buttons do the same, and the box keeps the focus.
            Click(window.FindBar.PreviousButton);
            Assert.Equal("4 of 5", window.FindBar.CountText.Text);
            Click(window.FindBar.NextButton);
            Assert.Equal("5 of 5", window.FindBar.CountText.Text);

            // Match case: "needle" is not "Needle".
            window.FindBar.Box.Text = "Needle";
            PassSearchDelay(clock);
            Assert.Equal("3 of 5", window.FindBar.CountText.Text);   // the first at or after the current row
            window.FindBar.MatchCaseBox.IsChecked = true;
            Assert.Equal(FindBar.NoMatches, window.FindBar.CountText.Text);
            window.FindBar.MatchCaseBox.IsChecked = false;
            window.FindBar.Box.Text = "needle";
            PassSearchDelay(clock);

            // Unified shows the equal line once: its match counts once. The current match, the old line's, stays current.
            window.UnifiedSwitchButton.IsChecked = true;
            Assert.Equal("2 of 4", window.FindBar.CountText.Text);
            Press(window, PhysicalKey.F3, RawInputModifiers.Shift);
            Assert.Equal("1 of 4", window.FindBar.CountText.Text);
            Assert.Equal(0, view.CurrentRow);
            Press(window, PhysicalKey.F3);
            Assert.Equal(RowKind.Removed, ((DiffRow.Line)view.Rows.Rows[view.CurrentRow]).Kind);   // old lines first, in row order
            Press(window, PhysicalKey.F3);
            Assert.Equal("3 of 4", window.FindBar.CountText.Text);
            Assert.Equal(RowKind.Added, ((DiffRow.Line)view.Rows.Rows[view.CurrentRow]).Kind);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AMatchInAFoldExpandsIt()
    {
        using var output = new StringWriter();
        // Line 50 of 100 changed: lines 1 to 46 and 54 to 100 fold (collapse is on by default).
        var (window, input) = Showing(output, null, new FakeTimeProvider(), OneChangeIn(100, 50));
        using (input)
        {
            var view = window.View!;
            Assert.IsType<DiffRow.Fold>(view.Rows.Rows[0]);
            window.FindBar.Box.Text = "line 20";

            Press(window, PhysicalKey.F, Keys.Command);

            Assert.IsType<DiffRow.Line>(view.Rows.Rows[0]);         // the fold opened
            Assert.IsType<DiffRow.Fold>(view.Rows.Rows[^1]);        // the other did not
            Assert.Equal(view.Rows.RowOfNewLine(19), view.CurrentRow);
            Assert.Equal(19, view.CurrentRow);
            Assert.Equal("1 of 2", window.FindBar.CountText.Text);   // its old side and its new side

            // In the last fold: it opens too, and stays open when the bar closes.
            window.FindBar.Box.Text = "line 90";
            Press(window, PhysicalKey.Enter);
            Assert.Equal(view.Rows.RowOfOldLine(89), view.CurrentRow);
            Assert.All(view.Rows.Rows, row => Assert.IsType<DiffRow.Line>(row));
            Press(window, PhysicalKey.Escape);
            Assert.Equal(100, view.Rows.Rows.Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ANewDiffKeepsTheNeedle()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, new FakeTimeProvider(), Needles());
        using (input)
        {
            var view = window.View!;
            window.FindBar.Box.Text = "needle";
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);

            // Another file: the needle stays and finds what is in it.
            input.Feed(ShowLine(seq: 8, path: "b.txt", left: "needle\n", right: "needle x\nneedle\n", hunks: [Hunk(0, 0, 1, 1, StageOnly)]));
            Pump(() => window.Title?.EndsWith("b.txt", StringComparison.Ordinal) == true);
            Assert.Equal("needle", window.FindBar.Needle);
            Assert.True(window.FindBar.IsVisible);
            Assert.EndsWith(" of 3", window.FindBar.CountText.Text, StringComparison.Ordinal);

            // Closed, the marks go; opened again, the needle is still there and finds again.
            Press(window, PhysicalKey.Escape);
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.Equal("needle", window.FindBar.Box.Text);
            Assert.Equal("1 of 3", window.FindBar.CountText.Text);

            // A selection within one line becomes the needle.
            Press(window, PhysicalKey.Escape);
            view.SelectAll(RowColumn.Old);                           // "needle", one line
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.Equal("needle", window.FindBar.Box.Text);
            Press(window, PhysicalKey.Escape);
            view.SelectAll(RowColumn.New);                           // two lines: the needle stays
            window.FindBar.Box.Text = "x";
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.Equal("x", window.FindBar.Box.Text);
            Assert.Equal("1 of 1", window.FindBar.CountText.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void EnterInTheFindBoxIsNotSwallowed()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, new FakeTimeProvider(), Needles());
        using (input)
        {
            var view = window.View!;
            Press(window, PhysicalKey.F, Keys.Command);
            window.KeyTextInput("needle");
            Assert.Equal("needle", window.FindBar.Box.Text);

            // Enter runs the waiting search at once and goes to its first match; again, to the next.
            Press(window, PhysicalKey.Enter);
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);
            Press(window, PhysicalKey.Enter);
            Assert.Equal("2 of 5", window.FindBar.CountText.Text);
            Press(window, PhysicalKey.Enter, RawInputModifiers.Shift);
            Assert.Equal("1 of 5", window.FindBar.CountText.Text);
            Assert.True(window.FindBar.Box.IsFocused);

            // Ctrl+A and Ctrl+C are the box's: they select and copy its text, not the diff's.
            var set = window.Clipboard!.SetTextAsync("before");
            Pump(() => set.IsCompleted);
            Press(window, PhysicalKey.A, Keys.Command);
            Press(window, PhysicalKey.C, Keys.Command);
            Assert.Null(view.Selection);
            Assert.Equal("needle", ClipboardText(window));

            // Ctrl+F in the box selects its text, so typing replaces it.
            window.FindBar.Box.SelectionStart = window.FindBar.Box.SelectionEnd = 0;
            Press(window, PhysicalKey.F, Keys.Command);
            window.KeyTextInput("hay");
            Assert.Equal("hay", window.FindBar.Box.Text);
            Press(window, PhysicalKey.Enter);
            Assert.Equal("1 of 2", window.FindBar.CountText.Text);   // both sides of the equal line
            Assert.Equal(1, view.CurrentRow);
            window.Close();
        }
    }

    private static string SettingsLine(int fontSize, string? fontFamily = null) =>
        JsonSerializer.Serialize(new { Type = "settings", FontSize = fontSize, FontFamily = fontFamily }, Snake);

    /// <summary>A show of <paramref name="count"/> lines, the second changed: long enough to scroll.</summary>
    private static string LongShow(int count = 400)
    {
        var left = string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}\n"));
        return ShowLine(left: left, right: left.Replace("line 2\n", "LINE 2\n", StringComparison.Ordinal));
    }

    /// <summary>A show whose second line is far wider than the window.</summary>
    private static string WideShow() =>
        ShowLine(left: "a\n" + new string('x', 600) + "\nc\n", right: "a\n" + new string('y', 600) + "\nc\n");

    [AvaloniaFact]
    public void TheScrollBarsStayOnShowAndDraggingOneScrolls()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, WideShow());
        using (input)
        {
            var view = window.View!;
            var scroller = (ScrollViewer)view.Parent!;
            var across = window.HorizontalBar!;

            Assert.True(across.IsVisible);
            Assert.False(across.AllowAutoHide);
            Assert.False(window.VerticalBar!.IsVisible);                // three lines: nothing to scroll down to
            Assert.Equal(scroller.Extent.Width - scroller.Viewport.Width, across.Maximum, 1);
            Assert.True(across.Bounds.Height >= 8, $"the bar is {across.Bounds.Height} px tall");

            across.Value = 240;
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(240, scroller.Offset.X, 1);

            // And the bar follows the text when it is scrolled another way.
            scroller.Offset = new Vector(96, 0);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(96, across.Value, 1);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ALongFileShownWholeHasTheBarDownTheSideOnly()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, LongShow());
        using (input)
        {
            var view = window.View!;
            Assert.False(window.VerticalBar!.IsVisible);                // folded, the few rows fit
            MouseClick(window.CollapseButton);                          // every line of the file
            window.UpdateLayout();
            Assert.Equal(400, view.Rows.Rows.Count);
            Assert.True(window.VerticalBar.IsVisible);
            Assert.False(window.HorizontalBar!.IsVisible, $"extent {view.Extent}, viewport {view.Viewport}, bounds {view.Bounds}");
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheCodeIsDrawnInTheColoursGitCthulhuSendsForTheDiffOnShow()
    {
        static string Colours(long seq, int[][] left, int[][] right) =>
            JsonSerializer.Serialize(new { Type = "colours", Seq = seq, Inks = KeywordInk, Left = left, Right = right }, Snake);
        int[][] three = [[0, 1, 0], [], []];
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, SettingsLine(13), ShowLine(seq: 7, path: "src/a.cs"));
        using (input)
        {
            Assert.False(window.UsesSentColours(DiffSide.New));          // its own, until they come

            // For a diff that is not the one on show: other text, so they are not used.
            input.Feed(Colours(6, three, three));
            input.Feed(StatusMessage(7, "older"));
            Pump(() => window.StatusLine.Text == "older");
            Assert.False(window.UsesSentColours(DiffSide.New));

            input.Feed(Colours(7, three, three));
            Pump(() => window.UsesSentColours(DiffSide.New));
            Assert.True(window.UsesSentColours(DiffSide.Old));

            // The file is read again and only its right side changed: the left keeps its colours meanwhile.
            input.Feed(ShowLine(seq: 8, path: "src/a.cs", right: "a\nB\nc\nd\n"));
            Pump(() => !window.UsesSentColours(DiffSide.New));
            Assert.True(window.UsesSentColours(DiffSide.Old));

            // Another file: nothing is kept.
            input.Feed(ShowLine(seq: 9, path: "src/b.cs"));
            Pump(() => !window.UsesSentColours(DiffSide.Old));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheSettingsChooseTheLineUnderChangedText()
    {
        static string Line(object? wordLine) => JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, WordLine = wordLine }, Snake);
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, Line(new { Width = 1, Style = "dashed", Strength = 40 }), WideShow());
        using (input)
        {
            Assert.Equal(new WordLine(1, "dashed", 40), window.View!.WordLine);   // told before the view was made

            input.Feed(Line(new { Width = 3, Style = "dotted", Strength = 70 }));
            Pump(() => window.View.WordLine == new WordLine(3, "dotted", 70));

            // A line that does not say it is from a GitCthulhu where nothing is chosen: the line of before.
            input.Feed(JsonSerializer.Serialize(new { Type = "settings", FontSize = 12 }, Snake));
            Pump(() => window.View.WordLine == WordLine.Plain);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheSettingTurnsTheStayingBarsOff()
    {
        static string Bars(bool stay) => JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, StaticScrollBars = stay }, Snake);
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, Bars(false), WideShow());
        using (input)
        {
            var scroller = (ScrollViewer)window.View!.Parent!;
            Assert.False(window.HorizontalBar!.IsVisible, $"static {window.StaticScrollBars}");
            Assert.Equal(ScrollBarVisibility.Auto, scroller.HorizontalScrollBarVisibility);   // the usual ones that hide

            input.Feed(Bars(true));
            Pump(() => window.HorizontalBar.IsVisible);
            Assert.Equal(ScrollBarVisibility.Hidden, scroller.HorizontalScrollBarVisibility);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheTextSizeButtonsZoomTheFileOnShowAlone()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, SettingsLine(10), ShowLine(seq: 7, path: "src/a.txt"));
        using (input)
        {
            MouseClick(window.LargerTextButton);
            Assert.Equal(11, window.View!.FontSize, 6);
            MouseClick(window.SmallerTextButton);
            MouseClick(window.SmallerTextButton);
            Assert.Equal(9, window.View.FontSize, 6);

            // Another file starts at the size of the settings; the first has its zoom when it is back.
            input.Feed(ShowLine(seq: 8, path: "src/b.txt"));
            Pump(() => window.View.FontSize == 10);
            input.Feed(ShowLine(seq: 9, path: "src/a.txt"));
            Pump(() => Math.Abs(window.View.FontSize - 9) < 0.001);

            // A new size in Settings rescales it and keeps its zoom.
            input.Feed(SettingsLine(20));
            Pump(() => Math.Abs(window.View.FontSize - 18) < 0.001);
            Assert.Equal(string.Empty, output.ToString());        // the setting is GitCthulhu's: nothing to tell
            window.Close();
        }
    }

    [AvaloniaFact]
    public void SettingsSetTheViewTextFont()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, SettingsLine(16, "Zed Mono"), ShowLine());
        using (input)
        {
            Assert.Equal("Zed Mono", window.View!.TextFont);

            input.Feed(SettingsLine(16));
            Pump(() => window.View.TextFont is null);
            Assert.Equal(16, window.View.FontSize);
        }
    }

    [AvaloniaFact]
    public void SettingsSetTheViewFontSize()
    {
        using var output = new StringWriter();
        // Before any diff: the view made later takes the size.
        var (window, input) = Showing(output, null, SettingsLine(16), ShowLine());
        using (input)
        {
            Assert.Equal(16, window.View!.FontSize);

            input.Feed(SettingsLine(18));
            Pump(() => window.View.FontSize == 18);

            // A placeholder on show: the hidden view still takes it.
            input.Feed(JsonSerializer.Serialize(new { Type = "placeholder", Seq = 8, Text = "Pick one." }, Snake));
            input.Feed(SettingsLine(10));
            Pump(() => window.View.FontSize == 10);

            Assert.Equal(string.Empty, output.ToString());   // GitCthulhu's own size is not sent back
            window.Close();
        }
    }

    [AvaloniaFact]
    public void CtrlWheelZoomsTheFileOnShow()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, LongShow());
        using (input)
        {
            window.CollapseButton.IsChecked = false;               // every line, so there is something to scroll
            window.UpdateLayout();
            var view = window.View!;
            var scroller = (ScrollViewer)view.Parent!;
            var over = view.TranslatePoint(new Point(100, 100), window)!.Value;

            window.MouseWheel(over, new Vector(0, 1), Keys.Command);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(13.2, view.FontSize, 6);
            Assert.Equal(0, scroller.Offset.Y);                   // it zooms and does not scroll
            window.MouseWheel(over, new Vector(0, -1), Keys.Command);
            window.MouseWheel(over, new Vector(0, -1), Keys.Command);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(10.8, view.FontSize, 6);
            Assert.Equal(string.Empty, output.ToString());

            // Without the modifier the wheel scrolls, as before.
            window.MouseWheel(over, new Vector(0, -1));
            Dispatcher.UIThread.RunJobs();
            Assert.True(scroller.Offset.Y > 0);
            Assert.Equal(10.8, view.FontSize, 6);

            // The keys do the same.
            Press(window, PhysicalKey.Equal, Keys.Command);
            Assert.Equal(12, view.FontSize);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheFontStopsAtItsLimits()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, SettingsLine(24), LongShow());
        using (input)
        {
            var view = window.View!;
            var over = view.TranslatePoint(new Point(100, 100), window)!.Value;
            void Press(PhysicalKey key) => DiffWindowTests.Press(window, key, Keys.Command);

            Press(PhysicalKey.Equal);
            window.MouseWheel(over, new Vector(0, 1), Keys.Command);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(24, view.FontSize);
            Assert.Equal(0, window.ZoomSteps);                     // a step that shows nothing is not kept

            input.Feed(SettingsLine(6));
            Pump(() => view.FontSize == 6);
            Press(PhysicalKey.Minus);
            window.MouseWheel(over, new Vector(0, -1), Keys.Command);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal(6, view.FontSize);
            Assert.Equal(0, window.ZoomSteps);

            Press(PhysicalKey.Equal);
            Assert.Equal(6.6, view.FontSize, 6);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void StatusAndPlaceholderShowTheirText()
    {
        using var output = new StringWriter();
        var status = JsonSerializer.Serialize(new { Type = "status", Seq = 7, Text = "The diff changed: try again" }, Snake);
        var placeholder = JsonSerializer.Serialize(new { Type = "placeholder", Seq = 8, Text = "Binary file: no text diff." }, Snake);
        var input = new OpenReader([ShowLine(), "not json", status, placeholder]);
        using (input)
        {
            var window = Open(input, output);

            Pump(() => window.PlaceholderText.IsVisible);

            Assert.Equal("Binary file: no text diff.", window.PlaceholderText.Text);
            Assert.False(window.View!.IsVisible);
            Assert.False(window.FileList.IsVisible);
            Assert.Equal(string.Empty, window.StatusLine.Text);   // a new diff drops the old one's status
            Assert.True(window.IsVisible);                        // a malformed line never closes the window
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AStatusShowsUntilTheNextDiff()
    {
        using var output = new StringWriter();
        var status = JsonSerializer.Serialize(new { Type = "status", Seq = 7, Text = "The diff changed: try again" }, Snake);
        var (window, input) = Showing(output, null, ShowLine(), status);
        using (input)
        {
            Pump(() => window.StatusLine.Text == "The diff changed: try again");
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AStatusClearsAfterFiveSecondsUnlessReplaced()
    {
        using var output = new StringWriter();
        var clock = new FakeTimeProvider();
        var (window, input) = Showing(output, null, clock, ShowLine(), StatusMessage(7, "Another git action is running"));
        using (input)
        {
            Pump(() => window.StatusLine.Text == "Another git action is running");

            void Wait(int seconds)
            {
                clock.Advance(TimeSpan.FromSeconds(seconds));
                Dispatcher.UIThread.RunJobs();
            }

            Wait(3);
            Assert.Equal("Another git action is running", window.StatusLine.Text);
            // A second status, at the same diff (the show that would have dropped the first was the same diff, so not sent).
            input.Feed(StatusMessage(7, "The diff changed: try again"));
            Pump(() => window.StatusLine.Text == "The diff changed: try again");
            Wait(3);                                                  // past the first one's five seconds
            Assert.Equal("The diff changed: try again", window.StatusLine.Text);
            Wait(2);                                                  // the second one's five seconds
            Assert.Equal(string.Empty, window.StatusLine.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AStatusShowsOverTheNoteUntilItExpires()
    {
        using var output = new StringWriter();
        var clock = new FakeTimeProvider();
        // The hunk runs past the end of both texts, so the note shows.
        var (window, input) = Showing(output, null, clock, ShowLine(hunks: [Hunk(10, 2, 10, 2, StageOnly)]));
        using (input)
        {
            Assert.Equal(DiffDocument.MismatchNote, window.StatusLine.Text);

            input.Feed(StatusMessage(7, "The editor did not start"));
            Pump(() => window.StatusLine.Text == "The editor did not start");
            clock.Advance(DiffWindow.StatusLifetime);
            Dispatcher.UIThread.RunJobs();

            Assert.Equal(DiffDocument.MismatchNote, window.StatusLine.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AStatusClearsWhenTheUserActsAgain()
    {
        using var output = new StringWriter();
        var clock = new FakeTimeProvider();
        var show = ShowLine(path: "a.txt", files: ["a.txt", "b.txt"], actions: StageOnly);
        var (window, input) = Showing(output, null, clock, show, StatusMessage(7, "Another git action is running"));
        using (input)
        {
            Pump(() => window.StatusLine.Text == "Another git action is running");

            Click(VisibleButtons(window.View!).Single(button => AutomationProperties.GetName(button) == "Stage hunk"));
            Dispatcher.UIThread.RunJobs();

            Assert.Equal("{\"type\":\"request\",\"seq\":7,\"hunk\":0,\"action\":\"stage\"}\n", output.ToString());
            Assert.Equal(string.Empty, window.StatusLine.Text);       // its answer, if any, comes on its own

            input.Feed(StatusMessage(7, "The diff changed: try again"));
            Pump(() => window.StatusLine.Text == "The diff changed: try again");
            Pick(window, "b.txt");

            Assert.EndsWith("{\"type\":\"pick_file\",\"seq\":7,\"path\":\"b.txt\"}\n", output.ToString(), StringComparison.Ordinal);
            Assert.Equal(string.Empty, window.StatusLine.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public async Task TheSecondHunksActionsNameTheSecondHunk()
    {
        using var output = new StringWriter();
        var show = ShowLine(
            seq: 11,
            left: "1\n2\n3\n4\n5\n6\n7\n8\n",
            right: "1\nTWO\n3\n4\n5\n6\nSEVEN\n8\n",
            hunks: [Hunk(2, 1, 2, 1, ["stage", "discard"]), Hunk(7, 1, 7, 1, ["stage", "discard"])]);
        var (window, input) = Showing(output, MergeWindows.Answering(true, []), show);
        using (input)
        {
            var view = window.View!;
            var discards = VisibleButtons(view).Where(button => AutomationProperties.GetName(button) == "Discard hunk").ToList();
            Assert.Equal(2, discards.Count);

            // The second hunk's button: the lower of the two.
            Click(discards.OrderBy(button => button.TranslatePoint(default, view)!.Value.Y).Last());
            await Task.Yield();
            Dispatcher.UIThread.RunJobs();
            Assert.Equal("{\"type\":\"request\",\"seq\":11,\"hunk\":1,\"action\":\"discard\"}\n", output.ToString());

            view.GoToRow(view.Rows.FirstRowOfHunk(1));
            Press(window, PhysicalKey.D, Keys.Exit);
            await Task.Yield();
            Dispatcher.UIThread.RunJobs();

            Assert.Equal(
                "{\"type\":\"request\",\"seq\":11,\"hunk\":1,\"action\":\"discard\"}\n"
                + "{\"type\":\"request\",\"seq\":11,\"hunk\":1,\"action\":\"discard\"}\n",
                output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void HunkKeysDoNothingWithoutACurrentRow()
    {
        using var output = new StringWriter();
        List<string> asked = [];
        var (window, input) = Showing(output, MergeWindows.Answering(true, asked), ShowLine());
        using (input)
        {
            Assert.Equal(-1, window.View!.CurrentRow);

            Press(window, PhysicalKey.S, Keys.Exit);
            Press(window, PhysicalKey.D, Keys.Exit);

            Assert.Empty(asked);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    /// <summary>What a header draws, after its trimming: each text with its brush, left to right, none over another.</summary>
    private static List<(string Text, IBrush? Ink)> Drawn(PaneHeader header)
    {
        header.UpdateLayout();
        var texts = header.Children.OfType<TextBlock>().Where(text => text.Bounds.Width > 0).ToList();
        var edge = header.Lock.Bounds.Right;
        Assert.True(header.Lock.Bounds.Width > 0);
        foreach (var text in texts)
        {
            Assert.True(text.Bounds.X >= edge, $"\"{text.Text}\" starts at {text.Bounds.X}, before {edge}");
            edge = text.Bounds.Right;
        }
        Assert.True(edge <= header.Bounds.Width + 0.01, $"the header draws to {edge} of {header.Bounds.Width}");
        return [.. texts.Select(text => (Shown(text), text.Foreground))];
    }

    [AvaloniaFact]
    public void HeadersShowLockBranchRevisionAndPath()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(leftBranch: "main", rightBranch: "main"));
        using (input)
        {
            foreach (var (header, revision) in new[] { (window.LeftHeader, "Index"), (window.RightHeader, "Working tree") })
            {
                Assert.Equal(
                    [("main", DiffPalette.Text), (" · ", DiffPalette.Text), (revision, DiffPalette.AccentText), ("src/file.txt", DiffPalette.DimText)],
                    Drawn(header));
                // Drawn in lines like the toolbar's icons, not filled: it must not outweigh the branch beside it.
                var padlock = Assert.Single(header.Lock.GetVisualDescendants().OfType<Avalonia.Controls.Shapes.Path>());
                Assert.Equal((DiffPalette.Text, null), (padlock.Stroke, padlock.Fill));
            }

            input.Feed(ShowLine(seq: 8, path: "src/other.txt", leftRevision: "HEAD", rightRevision: "Index", leftBranch: "detached e810867", rightBranch: "detached e810867"));
            Pump(() => window.RightHeader.Text == "detached e810867 · Index  src/other.txt");

            Assert.Equal("detached e810867 · HEAD  src/other.txt", window.LeftHeader.Text);
            window.Close();
        }
    }

    /// <summary>The status a header draws after its path: the word and its ink, or null when it names none.</summary>
    private static (string Word, IBrush? Ink)? StatusOf(PaneHeader header)
    {
        if (header.Status is not { Child: TextBlock word } mark)
        {
            return null;
        }
        header.UpdateLayout();
        Assert.True(mark.Bounds.Width > 0, "the status has no room");
        var before = header.Children.OfType<TextBlock>().Where(text => text.Bounds.Width > 0).Max(text => text.Bounds.Right);
        Assert.True(mark.Bounds.X >= before, $"the status starts at {mark.Bounds.X}, before {before}");
        Assert.True(mark.Bounds.Right <= header.Bounds.Width + 0.01, $"the status draws to {mark.Bounds.Right} of {header.Bounds.Width}");
        return (word.Text!, word.Foreground);
    }

    [AvaloniaFact]
    public void TheNewerSidesHeaderNamesTheFilesStatus()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            // One file, one status: over the side that could be the file itself.
            Assert.Null(StatusOf(window.LeftHeader));
            Assert.Equal(("Modified", DiffPalette.ChangedMark), StatusOf(window.RightHeader));
            Assert.Equal("Working tree  src/file.txt, modified", AutomationProperties.GetName(window.RightHeader));
            Assert.Equal("Index  src/file.txt", AutomationProperties.GetName(window.LeftHeader));

            foreach (var (status, word, ink) in new[]
            {
                ("conflicted", "Conflicted", DiffPalette.Text),
                ("added", "Added", DiffPalette.AddedMark),
                ("untracked", "Untracked", DiffPalette.AddedMark),
                ("deleted", "Deleted", DiffPalette.RemovedMark),
                ("renamed", "Renamed", DiffPalette.ChangedMark),
            })
            {
                input.Feed(ShowLine(seq: 8, status: status));
                Pump(() => StatusOf(window.RightHeader)?.Word == word);
                Assert.Equal((word, ink), StatusOf(window.RightHeader));
            }

            // One column: the one header says it.
            window.UnifiedSwitchButton.IsChecked = true;
            Assert.Equal(("Renamed", DiffPalette.ChangedMark), StatusOf(window.LeftHeader));
            window.UnifiedSwitchButton.IsChecked = false;

            // Without the room, the status goes before a letter of the path does. A screen reader still gets it.
            input.Feed(ShowLine(seq: 9, path: "src/a-long-folder-name/another-folder/file.txt"));
            Pump(() => window.RightHeader.Text.EndsWith("another-folder/file.txt", StringComparison.Ordinal));
            window.RightHeader.UpdateLayout();
            Assert.Equal(0, window.RightHeader.Status!.Bounds.Width);
            Assert.EndsWith(", modified", AutomationProperties.GetName(window.RightHeader), StringComparison.Ordinal);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AHeaderWithoutABranchShowsRevisionAndPath()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine(leftRevision: "e810867^", rightRevision: "e810867"));
        using (input)
        {
            Assert.Equal([("e810867^", DiffPalette.AccentText), ("src/file.txt", DiffPalette.DimText)], Drawn(window.LeftHeader));
            Assert.Equal([("e810867", DiffPalette.AccentText), ("src/file.txt", DiffPalette.DimText)], Drawn(window.RightHeader));

            // A version that does not exist is on no branch, whatever its side was sent with.
            input.Feed(ShowLine(seq: 8, leftRevision: "(none)", leftBranch: "main", rightBranch: "main"));
            Pump(() => window.RightHeader.Text == "main · Working tree  src/file.txt");
            Assert.Equal([("(none)", DiffPalette.AccentText), ("src/file.txt", DiffPalette.DimText)], Drawn(window.LeftHeader));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ALongBranchNeverHidesTheRevisionOrFileName()
    {
        using var output = new StringWriter();
        var branch = "feature/" + string.Join('-', Enumerable.Repeat("a-very-long-branch-name", 20));
        var folder = string.Join('/', Enumerable.Repeat("a-very-long-folder-name", 20));
        var (window, input) = Showing(output, null, ShowLine(path: folder + "/Deep.cs", leftBranch: branch, rightBranch: branch));
        using (input)
        {
            // The folder goes before any of the branch; the branch keeps its start.
            foreach (var (header, revision) in new[] { (window.LeftHeader, "Index"), (window.RightHeader, "Working tree") })
            {
                var drawn = Drawn(header).ConvertAll(part => part.Text);
                Assert.Equal(4, drawn.Count);
                Assert.StartsWith("feature/a-", drawn[0], StringComparison.Ordinal);
                Assert.EndsWith("…", drawn[0], StringComparison.Ordinal);
                Assert.Equal([" · ", revision, "…/Deep.cs"], drawn[1..]);
            }

            // One column, two long branches: both give way, neither revision does.
            input.Feed(ShowLine(seq: 8, path: folder + "/Deep.cs", leftBranch: branch, rightBranch: "other/" + branch));
            Pump(() => window.RightHeader.Text.StartsWith("other/", StringComparison.Ordinal));
            window.UnifiedSwitchButton.IsChecked = true;
            window.UpdateLayout();
            var one = Drawn(window.LeftHeader).ConvertAll(part => part.Text);
            Assert.Equal(8, one.Count);
            Assert.StartsWith("feature/", one[0], StringComparison.Ordinal);
            Assert.StartsWith("other/", one[4], StringComparison.Ordinal);
            Assert.Equal((" · ", "Index", " → ", " · ", "Working tree", "…/Deep.cs"), (one[1], one[2], one[3], one[5], one[6], one[7]));
            window.SideBySideButton.IsChecked = true;

            // A branch that is short stays whole while the folder can give way.
            input.Feed(ShowLine(seq: 9, path: folder + "/Deep.cs", leftBranch: "main", rightBranch: "main"));
            Pump(() => window.RightHeader.Text.StartsWith("main", StringComparison.Ordinal));
            var kept = Drawn(window.RightHeader).ConvertAll(part => part.Text);
            Assert.Equal(["main", " · ", "Working tree"], kept[..3]);
            Assert.StartsWith("…", kept[3], StringComparison.Ordinal);
            Assert.EndsWith("name/Deep.cs", kept[3], StringComparison.Ordinal);

            // Next to no room: the branch goes altogether, then the file's name is cut; the revision stays whole.
            window.View!.Split = 0.9;
            window.UpdateLayout();
            var fixedParts = window.RightHeader.Lock.DesiredSize.Width + window.RightHeader.Children.OfType<TextBlock>().Single(part => part.Text == "Working tree").Bounds.Width;
            foreach (var room in new[] { 60.0, 10.0 })
            {
                window.RightHeader.Width = fixedParts + room;
                var narrow = Drawn(window.RightHeader).ConvertAll(part => part.Text);
                Assert.Equal("Working tree", narrow[0]);
                Assert.DoesNotContain("/Deep.cs", narrow[^1], StringComparison.Ordinal);
            }
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheLockSaysWhyTheSideIsReadOnly()
    {
        const string committed = "Read-only: a committed version";
        const string staged = "Read-only: the staged version";
        const string files = "Read-only: the diff window does not edit files";
        foreach (var (left, right, leftTip, rightTip) in new[]
        {
            ("e810867^", "e810867", committed, committed),
            ("HEAD", "Index", committed, staged),
            ("Index", "Working tree", staged, files),
            ("(none)", "Working tree", "Read-only: there is no version on this side", files),
        })
        {
            using var output = new StringWriter();
            var (window, input) = Showing(output, null, ShowLine(leftRevision: left, rightRevision: right));
            using (input)
            {
                Assert.Equal((leftTip, rightTip), (ToolTip.GetTip(window.LeftHeader.Lock), ToolTip.GetTip(window.RightHeader.Lock)));

                // The whole icon answers the pointer, the holes in its shape included.
                window.MouseMove(window.LeftHeader.Lock.TranslatePoint(new Point(1, 1), window)!.Value);
                Assert.True(window.LeftHeader.Lock.IsPointerOver);

                // One header for both sides: the newer side is the one a reader might expect to edit.
                window.UnifiedSwitchButton.IsChecked = true;
                Assert.Equal(rightTip, ToolTip.GetTip(window.LeftHeader.Lock));
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void TheOneColumnHeaderNamesBothRevisions()
    {
        foreach (var (leftBranch, rightBranch, text) in new[]
        {
            ("main", "main", "main · e810867^ → e810867  src/file.txt"),
            ("main", "feature/orders", "main · e810867^ → feature/orders · e810867  src/file.txt"),
            ((string?)null, (string?)null, "e810867^ → e810867  src/file.txt"),
        })
        {
            using var output = new StringWriter();
            var (window, input) = Showing(output, null, ShowLine(leftRevision: "e810867^", rightRevision: "e810867", leftBranch: leftBranch, rightBranch: rightBranch));
            using (input)
            {
                window.UnifiedSwitchButton.IsChecked = true;
                window.UpdateLayout();
                Assert.Equal(text, window.LeftHeader.Text);
                Assert.Equal(
                    ["e810867^", "e810867"],
                    Drawn(window.LeftHeader).Where(part => part.Ink == DiffPalette.AccentText).Select(part => part.Text));
                Assert.False(window.RightHeader.IsVisible);
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void TheTitleNamesTheBranch()
    {
        foreach (var (leftBranch, rightBranch, title) in new[]
        {
            ("main", "feature/orders", "repo · feature/orders — src/file.txt"),
            ("main", (string?)null, "repo · main — src/file.txt"),
            (null, null, "repo — src/file.txt"),
        })
        {
            using var output = new StringWriter();
            var (window, input) = Showing(output, null, ShowLine(leftBranch: leftBranch, rightBranch: rightBranch));
            using (input)
            {
                Assert.Equal(title, window.Title);
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void AHeaderShowsItsWholeTextOnHover()
    {
        using var output = new StringWriter();
        var path = string.Join('/', Enumerable.Repeat("a-very-long-folder-name", 20)) + "/Deep.cs";
        var (window, input) = Showing(output, null, ShowLine(path: path, leftBranch: "main", rightBranch: "main"));
        using (input)
        {
            foreach (var header in new[] { window.LeftHeader, window.RightHeader })
            {
                Assert.Equal(AutomationProperties.GetName(header), ToolTip.GetTip(header));
                // The gap before the path answers too, not only the letters; the lock keeps its own tip.
                // The path is the last of the texts; the status, where there is one, comes after it.
                var before = header.Children.OfType<TextBlock>().Last().Bounds.X + 1;
                window.MouseMove(header.TranslatePoint(new Point(before, 1), window)!.Value);
                Assert.True(header.IsPointerOver);
                Assert.False(header.Lock.IsPointerOver);
                Assert.NotEqual(ToolTip.GetTip(header), ToolTip.GetTip(header.Lock));
            }
            Assert.Equal($"main · Index  {path}", ToolTip.GetTip(window.LeftHeader));

            // It follows the header: another file, then one column.
            input.Feed(ShowLine(seq: 8, leftBranch: "main", rightBranch: "main"));
            Pump(() => window.RightHeader.Text == "main · Working tree  src/file.txt");
            // The whole of it has the file's status, where the header says it.
            Assert.Equal("main · Working tree  src/file.txt, modified", ToolTip.GetTip(window.RightHeader));
            window.UnifiedSwitchButton.IsChecked = true;
            Assert.Equal("main · Index → Working tree  src/file.txt, modified", ToolTip.GetTip(window.LeftHeader));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AHeaderIsOneTextToAScreenReader()
    {
        using var output = new StringWriter();
        var path = string.Join('/', Enumerable.Repeat("a-very-long-folder-name", 20)) + "/Deep.cs";
        var (window, input) = Showing(output, null, ShowLine(path: path, leftBranch: "main", rightBranch: "main"));
        using (input)
        {
            var peer = ControlAutomationPeer.CreatePeerForElement(window.LeftHeader);
            Assert.Equal($"main · Index  {path}", peer.GetName());     // whole, though the header draws it cut
            Assert.Equal(AutomationControlType.Text, peer.GetAutomationControlType());
            Assert.True(peer.IsContentElement());
            Assert.Equal("Read-only: the staged version", peer.GetHelpText());     // not the name again, from the tool tip
            // Its parts are not read again one by one.
            Assert.All(window.LeftHeader.Children, part => Assert.False(ControlAutomationPeer.CreatePeerForElement(part).IsControlElement()));
            window.Close();
        }
    }

    [Fact]
    public void TheHeadersReadOnTheirBackground()
    {
        foreach (var ink in new[] { DiffPalette.Text, DiffPalette.AccentText, DiffPalette.DimText })
        {
            var ratio = Contrast(ColourOf(ink), ColourOf(DiffPalette.Gutter));
            Assert.True(ratio >= 4.5, $"{ink}: contrast {ratio:F2}");
        }
    }

    [AvaloniaFact]
    public void ARenamedFileShowsItsOldNameOnTheLeft()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var show = ShowLine(path: "src/new.txt", oldPath: "lib/old.txt", files: ["src/new.txt", "src/other.txt"], leftBranch: "main", rightBranch: "main");
        var (window, input) = ShowingWithState(output, temp.Path, show);
        using (input)
        {
            // Side by side: the left header names the file where it was, the right where it is.
            Assert.Equal("main · Index  lib/old.txt", window.LeftHeader.Text);
            Assert.Equal("main · Working tree  src/new.txt", window.RightHeader.Text);
            Assert.Equal("lib/old.txt", Drawn(window.LeftHeader)[^1].Text);
            Assert.Equal("src/new.txt", Drawn(window.RightHeader)[^1].Text);

            // Unified: one header with both names.
            window.UnifiedSwitchButton.IsChecked = true;
            Assert.Equal("main · Index → Working tree  lib/old.txt → src/new.txt", window.LeftHeader.Text);
            Assert.Equal("lib/old.txt → src/new.txt", Drawn(window.LeftHeader)[^1].Text);
            Assert.False(window.RightHeader.IsVisible);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ACommitRenameWithNoListShowsItsOldName()
    {
        using var output = new StringWriter();
        var show = ShowLine(path: "src/new.txt", oldPath: "src/old.txt", leftRevision: "abc1234^", rightRevision: "abc1234", leftBranch: "feature/orders", rightBranch: "feature/orders");
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            Assert.False(window.FileList.IsVisible);
            Assert.Equal("feature/orders · abc1234^  src/old.txt", window.LeftHeader.Text);
            Assert.Equal("feature/orders · abc1234  src/new.txt", window.RightHeader.Text);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ALongPathKeepsItsRevisionAndFileNameInTheHeaders()
    {
        using var output = new StringWriter();
        var path = string.Join('/', Enumerable.Repeat("a-very-long-folder-name", 20)) + "/Deep.cs";
        var (window, input) = Showing(output, null, ShowLine(path: path));
        using (input)
        {
            window.UpdateLayout();

            // Folders go from the middle: the side's revision and the file's name stay.
            foreach (var (header, revision) in new[] { (window.LeftHeader, "Index"), (window.RightHeader, "Working tree") })
            {
                var drawn = Drawn(header).ConvertAll(part => part.Text);
                Assert.Equal(2, drawn.Count);
                Assert.Equal(revision, drawn[0]);
                Assert.StartsWith("…", drawn[1], StringComparison.Ordinal);
                Assert.EndsWith("/Deep.cs", drawn[1], StringComparison.Ordinal);
            }
            window.Close();
        }
    }

    [AvaloniaFact]
    public void HeadersSitOverTheirSidesAndMarksRightOfTheView()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            var view = window.View!;
            var scroller = (ScrollViewer)view.Parent!;
            double X(Control control) => control.TranslatePoint(default, window)!.Value.X;
            var divider = X(view) + view.DividerCentre!.Value;

            Assert.Equal(X(view), X(window.LeftHeader) - window.LeftHeader.Margin.Left, 1);
            Assert.InRange(X(window.RightHeader) - window.RightHeader.Margin.Left, divider - 4, divider + 4);
            // The scroll bar that stays sits between the text and the marks, when there is anything to scroll.
            var bar = window.VerticalBar!.IsVisible ? window.VerticalBar.Bounds.Width : 0;
            Assert.Equal(X(scroller) + scroller.Bounds.Width + bar, X(window.ChangeMarks!), 1);
            Assert.Equal(RowChangeMarks.BarWidth, window.ChangeMarks!.Bounds.Width, 3);

            // The right header follows the divider when the split changes.
            view.Split = 0.3;
            window.UpdateLayout();
            divider = X(view) + view.DividerCentre!.Value;
            Assert.InRange(X(window.RightHeader) - window.RightHeader.Margin.Left, divider - 4, divider + 4);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AReloadKeepsThePlace()
    {
        using var output = new StringWriter();
        // Ten lines (51 to 60) are gone from the working tree and line 900 changed: new line n sits on row n + 10 past them.
        var lines = Enumerable.Range(1, 1_000).Select(number => $"line {number}").ToList();
        var index = string.Concat(lines.Select(line => line + "\n"));
        var kept = lines.Where((_, at) => at is < 50 or >= 60).ToList();
        var tree = string.Concat(kept.Select(line => (line == "line 900" ? "LINE 900" : line) + "\n"));
        var before = ShowLine(
            seq: 7,
            left: index,
            right: tree,
            hunks: [Hunk(51, 10, 50, 0, StageOnly), Hunk(900, 1, 890, 1, StageOnly)]);
        var (window, input) = Showing(output, null, before);
        using (input)
        {
            window.CollapseButton.IsChecked = false;               // every line: row numbers follow line numbers
            window.UpdateLayout();
            var view = window.View!;
            var scroller = (ScrollViewer)view.Parent!;
            scroller.Offset = new Vector(0, view.Rows.RowOfNewLine(300) * view.RowHeight);
            window.UpdateLayout();
            view.GoToRow(view.Rows.RowOfNewLine(310));
            window.UpdateLayout();
            Assert.Equal(310, view.VisibleRows.From);
            Assert.Equal(320, view.CurrentRow);

            // The first hunk is staged: the index loses the ten lines, and only the change at line 900 is left.
            var stagedIndex = string.Concat(kept.Select(line => line + "\n"));
            input.Feed(ShowLine(seq: 8, left: stagedIndex, right: tree, hunks: [Hunk(890, 1, 890, 1, StageOnly)]));
            Pump(() => view.Rows.Rows.Count == 990);
            window.UpdateLayout();

            Assert.Equal(view.Rows.RowOfNewLine(300), view.VisibleRows.From);
            Assert.Equal(300, view.VisibleRows.From);
            Assert.Equal(view.Rows.RowOfNewLine(310), view.CurrentRow);
            Assert.Equal(310, view.CurrentRow);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ACollapsedReloadKeepsTheTopAndCurrentLines()
    {
        using var output = new StringWriter();
        // Line 300 and lines 700 to 799 changed, far apart: collapse (the default) folds what lies between.
        var index = Numbered(1_000);
        var tree = string.Concat(Enumerable.Range(1, 1_000).Select(number => (number == 300 || number is >= 700 and < 800 ? $"LINE {number}" : $"line {number}") + "\n"));
        var before = ShowLine(seq: 7, left: index, right: tree, hunks: [Hunk(300, 1, 300, 1, StageOnly), Hunk(700, 100, 700, 100, StageOnly)]);
        var (window, input) = Showing(output, null, before);
        using (input)
        {
            var view = window.View!;
            Assert.True(window.CollapseButton.IsChecked);
            var scroller = (ScrollViewer)view.Parent!;
            scroller.Offset = new Vector(0, view.Rows.RowOfNewLine(709) * view.RowHeight);
            window.UpdateLayout();
            view.GoToRow(view.Rows.RowOfNewLine(719));             // a changed line, in view
            window.UpdateLayout();
            Assert.Equal(view.Rows.RowOfNewLine(709), view.VisibleRows.From);
            Assert.Equal(RowKind.Changed, ((DiffRow.Line)view.Rows.Rows[view.CurrentRow]).Kind);

            // The change at line 300 is staged: its fold shapes go, and every row above line 709 moves up.
            var stagedIndex = index.Replace("\nline 300\n", "\nLINE 300\n", StringComparison.Ordinal);
            var rowsBefore = view.Rows.Rows.Count;
            var topBefore = view.VisibleRows.From;
            input.Feed(ShowLine(seq: 8, left: stagedIndex, right: tree, hunks: [Hunk(700, 100, 700, 100, StageOnly)]));
            Pump(() => view.Rows.Rows.Count != rowsBefore);
            window.UpdateLayout();

            Assert.True(view.Rows.RowOfNewLine(709) < topBefore, "the rows above moved");
            Assert.Equal(view.Rows.RowOfNewLine(709), view.VisibleRows.From);
            Assert.Equal(view.Rows.RowOfNewLine(719), view.CurrentRow);
            window.Close();
        }
    }

    /// <summary>Lines "line 1" to "line <paramref name="count"/>".</summary>
    private static string Numbered(int count) => string.Concat(Enumerable.Range(1, count).Select(number => $"line {number}\n"));

    /// <summary>A show of <paramref name="count"/> lines with line <paramref name="changed"/> (1-based) changed, one hunk.</summary>
    private static string OneChangeIn(int count, int changed, long seq = 7, string path = "src/file.txt", bool canOpen = false)
    {
        var left = Numbered(count);
        var right = left.Replace($"\nline {changed}\n", $"\nLINE {changed}\n", StringComparison.Ordinal);
        return ShowLine(seq: seq, path: path, left: left, right: right, hunks: [Hunk(changed, 1, changed, 1, StageOnly)], canOpen: canOpen);
    }

    /// <summary>Presses and lets go at <paramref name="x"/> across the middle of the view's row <paramref name="row"/>.</summary>
    private static void ClickRow(DiffWindow window, int row, double x = 20)
    {
        var view = window.View!;
        var point = view.TranslatePoint(new Point(x, (row + 0.5) * view.RowHeight - ((ScrollViewer)view.Parent!).Offset.Y), window)!.Value;
        window.MouseDown(point, MouseButton.Left);
        window.MouseUp(point, MouseButton.Left);
        Dispatcher.UIThread.RunJobs();
    }

    [AvaloniaFact]
    public void ExpandedFoldsSurviveAReload()
    {
        using var output = new StringWriter();
        // Line 50 of 100 changed: lines 1 to 46 and 54 to 100 fold (collapse is on by default).
        var (window, input) = Showing(output, null, OneChangeIn(100, 50, path: "a.txt"));
        using (input)
        {
            var view = window.View!;
            Assert.Equal(9, view.Rows.Rows.Count);
            Assert.Equal(0, Assert.IsType<DiffRow.Fold>(view.Rows.Rows[0]).Key);

            ClickRow(window, 0);

            Assert.Equal(54, view.Rows.Rows.Count);
            Assert.Equal(10, view.Rows.RowOfNewLine(10));

            // The same file again (a new seq, new texts): the fold stays open, the other stays shut.
            input.Feed(OneChangeIn(100, 51, seq: 8, path: "a.txt"));
            Pump(() => view.Rows.Rows.Count == 55);
            Assert.All(view.Rows.Rows.Take(48), row => Assert.IsType<DiffRow.Line>(row));
            Assert.IsType<DiffRow.Fold>(view.Rows.Rows[^1]);

            // Another file forgets them, and coming back does not bring them back.
            input.Feed(OneChangeIn(100, 50, seq: 9, path: "b.txt"));
            Pump(() => view.Rows.Rows.Count == 9);
            input.Feed(OneChangeIn(100, 50, seq: 10, path: "a.txt"));
            Pump(() => window.Title?.EndsWith("a.txt", StringComparison.Ordinal) == true);
            Assert.Equal(9, view.Rows.Rows.Count);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TogglingUnifiedKeepsTheCurrentLine()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        // Line 10 of 20 changed. Side by side and collapsed: a fold, 3 rows, the change, 3 rows, a fold.
        var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
        using (input)
        {
            var view = window.View!;
            Assert.False(window.UnifiedSwitchButton.IsChecked);
            Assert.True(window.CollapseButton.IsChecked);
            Assert.True(window.UnifiedSwitchButton.IsEnabled);
            view.GoToRow(view.Rows.RowOfNewLine(11));
            Assert.Equal(6, view.CurrentRow);

            window.UnifiedSwitchButton.IsChecked = true;

            Assert.Equal(RowLayout.OneColumn, view.Rows.Layout);
            Assert.Equal(7, view.CurrentRow);                                  // one row lower: the change takes two
            Assert.Equal(view.Rows.RowOfNewLine(11), view.CurrentRow);
            Assert.Equal(DiffMode.Unified, DiffWindowState.Load(temp.Path).Mode);
            Assert.Equal("Index → Working tree  src/file.txt", window.LeftHeader.Text);
            Assert.False(window.RightHeader.IsVisible);

            // The changed line: its new side in unified, the paired row side by side.
            view.GoToRow(view.Rows.RowOfNewLine(9));
            Assert.Equal(RowKind.Added, ((DiffRow.Line)view.Rows.Rows[view.CurrentRow]).Kind);
            window.SideBySideButton.IsChecked = true;

            Assert.Equal(RowLayout.TwoColumns, view.Rows.Layout);
            Assert.Equal(4, view.CurrentRow);
            Assert.Equal(DiffMode.SideBySide, DiffWindowState.Load(temp.Path).Mode);
            Assert.Equal("Index  src/file.txt", window.LeftHeader.Text);
            Assert.True(window.RightHeader.IsVisible);

            // Collapse off: every line, the current one kept.
            window.CollapseButton.IsChecked = false;
            Assert.Equal(20, view.Rows.Rows.Count);
            Assert.Equal(9, view.CurrentRow);
            Assert.False(DiffWindowState.Load(temp.Path).CollapseUnchanged);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheWrapItemAppliesAndIsSaved()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
        using (input)
        {
            var view = window.View!;
            Assert.False(window.WrapItem.IsChecked);                    // off by default
            Assert.False(view.Wrap);
            view.GoToRow(view.Rows.RowOfNewLine(11));
            var current = view.CurrentRow;

            window.WrapItem.IsChecked = true;

            Assert.True(view.Wrap);
            Assert.Equal(current, view.CurrentRow);
            Assert.True(DiffWindowState.Load(temp.Path).Wrap);

            window.WrapItem.IsChecked = false;
            Assert.False(view.Wrap);
            Assert.False(DiffWindowState.Load(temp.Path).Wrap);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AFileWithOneSideHasOneHeaderAndNoUnifiedChoice()
    {
        foreach (var (show, header) in new[]
        {
            (ShowLine(left: string.Empty, right: "x\ny\n", hunks: [Hunk(0, 0, 1, 2, StageOnly)], leftAbsent: true), "Working tree  src/file.txt"),
            (ShowLine(left: "x\ny\n", right: string.Empty, hunks: [Hunk(1, 2, 0, 0, StageOnly)], rightAbsent: true), "Index  src/file.txt"),
        })
        {
            using var output = new StringWriter();
            var (window, input) = Showing(output, null, show);
            using (input)
            {
                Assert.Equal(RowLayout.OneColumn, window.View!.Rows.Layout);
                Assert.Equal(header, window.LeftHeader.Text);
                Assert.False(window.RightHeader.IsVisible);
                Assert.False(window.UnifiedSwitchButton.IsEnabled);
                Assert.False(window.UnifiedSwitchButton.IsChecked);             // shown as it would be for a file with two sides
                Assert.False(window.CollapseButton.IsEnabled);                  // every line is a change: nothing to fold
                Assert.True(window.CollapseButton.IsChecked);

                // The header spans the view.
                window.UpdateLayout();
                Assert.True(window.LeftHeader.Bounds.Width > window.View!.Bounds.Width / 2);
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void ADisabledChoiceStillShowsAndAppliesToTheNextFile()
    {
        foreach (var cannotChange in new[]
        {
            ShowLine(seq: 8, hunks: [Hunk(10, 2, 10, 2, StageOnly)]),
            ShowLine(seq: 8, left: string.Empty, hunks: [Hunk(0, 0, 1, 3, StageOnly)], leftAbsent: true),
        })
        {
            using var output = new StringWriter();
            using var temp = new TempState();
            var (window, input) = ShowingWithState(output, temp.Path, OneChangeIn(20, 10));
            using (input)
            {
                MouseClick(window.UnifiedSwitchButton);
                Assert.True(window.CollapseButton.IsChecked);

                input.Feed(cannotChange);
                Pump(() => !window.CollapseButton.IsEnabled);
                MouseClick(window.CollapseButton);
                MouseClick(window.SideBySideButton);
                Assert.Equal((true, true, false), (window.CollapseButton.IsChecked, window.UnifiedSwitchButton.IsChecked, window.SideBySideButton.IsChecked));

                input.Feed(OneChangeIn(20, 10, seq: 9));
                Pump(() => window.CollapseButton.IsEnabled);
                Assert.True(window.UnifiedSwitchButton.IsEnabled);
                Assert.Equal(RowLayout.OneColumn, window.View!.Rows.Layout);
                Assert.Contains(window.View.Rows.Rows, row => row is DiffRow.Fold);
                window.Close();
            }
        }
    }

    [AvaloniaFact]
    public void TheTogglesWaitForADiff()
    {
        using var output = new StringWriter();
        var placeholder = JsonSerializer.Serialize(new { Type = "placeholder", Seq = 8, Text = "Pick one." }, Snake);
        using (var nothing = new OpenReader([]))
        {
            var window = Open(nothing, output);
            Assert.False(window.UnifiedSwitchButton.IsEnabled);
            Assert.False(window.CollapseButton.IsEnabled);
            Assert.True(window.WrapItem.IsEnabled);                   // the window's own choice, diff or not
            window.Close();
        }

        var (shown, input) = Showing(output, null, ShowLine(), placeholder);
        using (input)
        {
            Pump(() => shown.PlaceholderText.IsVisible);
            Assert.False(shown.UnifiedSwitchButton.IsEnabled);
            Assert.False(shown.CollapseButton.IsEnabled);
            Assert.True(shown.WrapItem.IsEnabled);
            shown.Close();
        }
    }

    [Fact]
    public void SplitGivesNameAndFolder()
    {
        Assert.Equal(("C.cs", "a/b"), FileListRow.Split("a/b/C.cs"));
        Assert.Equal(("README.md", string.Empty), FileListRow.Split("README.md"));
        Assert.Equal(("C.cs", "a\\b"), FileListRow.Split("a\\b\\C.cs"));
        Assert.Equal(("C.cs", "a\\b/c"), FileListRow.Split("a\\b/c/C.cs"));
    }

    private static List<FileListRow> ListedRows(DiffWindow window) =>
        [.. window.FileList.GetVisualDescendants().OfType<FileListRow>().OrderBy(row => row.TranslatePoint(default, window)!.Value.Y)];

    /// <summary>The text a text block draws, after its trimming.</summary>
    private static string Shown(TextBlock block) =>
        string.Concat(block.TextLayout.TextLines.SelectMany(line => line.TextRuns).Select(run => run.Text.ToString()));

    [AvaloniaFact]
    public void TheListShowsNameThenFolder()
    {
        using var output = new StringWriter();
        var longFolder = string.Join('/', Enumerable.Repeat("a-very-long-folder-name", 20));
        var show = ShowLine(
            path: "src/app/Main.cs",
            fileEntries:
            [
                FileEntry("src/app/Main.cs", "modified"),
                FileEntry("README.md", "added"),
                FileEntry("lib/New.cs", "renamed", "lib/Old.cs"),
                FileEntry($"{longFolder}/Deep.cs", "modified"),
            ]);
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            var rows = ListedRows(window);

            Assert.Equal(["Main.cs", "README.md", "New.cs", "Deep.cs"], rows.Select(row => row.NameText.Text));
            Assert.Equal(["src/app", string.Empty, "lib", longFolder], rows.Select(row => row.FolderText.Text));
            // A long folder is cut from the front: its end, next to the name, stays.
            var deep = Shown(rows[3].FolderText);
            Assert.StartsWith("\u2026", deep, StringComparison.Ordinal);
            Assert.True(deep.Length > 1, deep);
            Assert.EndsWith(deep[1..], longFolder, StringComparison.Ordinal);
            Assert.All(rows, row => Assert.True(row.FolderText.Opacity < 1));   // dimmed
            double X(Control control) => control.TranslatePoint(default, window)!.Value.X;
            Assert.True(X(rows[0].NameText) + rows[0].NameText.Bounds.Width <= X(rows[0].FolderText));   // name, then folder
            // A long folder is cut to the list's width, not drawn past it.
            Assert.True(X(rows[3].FolderText) + rows[3].FolderText.Bounds.Width <= X(window.FileList) + window.FileList.Bounds.Width);

            Assert.Equal("src/app/Main.cs", ToolTip.GetTip(rows[0]));
            Assert.Equal("lib/New.cs\nrenamed from lib/Old.cs", ToolTip.GetTip(rows[2]));

            // The selected file takes the diff window's selection colour, not the theme's accent.
            var selected = Assert.IsType<ListBoxItem>(window.FileList.ContainerFromIndex(0));
            Assert.True(selected.IsSelected);
            var presenter = selected.GetVisualDescendants().OfType<ContentPresenter>().First(child => child.Name == "PART_ContentPresenter");
            Assert.Same(DiffPalette.Selection, presenter.Background);
            window.Close();
        }
    }

    private static readonly Color Red = Color.Parse("#FF0000");

    private static Color ColourOf(IBrush? brush) => Assert.IsAssignableFrom<ISolidColorBrush>(brush).Color;

    private static bool IsRed(object? resource) => resource switch
    {
        ISolidColorBrush brush => IsRed(brush.Color),
        Color colour => (colour.R, colour.G, colour.B) == (Red.R, Red.G, Red.B),   // at any opacity
        _ => false,
    };

    /// <summary>WCAG 2's contrast ratio of two opaque colours.</summary>
    private static double Contrast(Color a, Color b)
    {
        static double Channel(byte value)
        {
            var c = value / 255.0;
            return c <= 0.03928 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
        }
        static double Luminance(Color c) => (0.2126 * Channel(c.R)) + (0.7152 * Channel(c.G)) + (0.0722 * Channel(c.B));
        var (light, dark) = (Math.Max(Luminance(a), Luminance(b)), Math.Min(Luminance(a), Luminance(b)));
        return (light + 0.05) / (dark + 0.05);
    }

    private static T Part<T>(Control control, string name) where T : Control =>
        control.GetVisualDescendants().OfType<T>().First(part => part.Name == name);

    /// <summary>Puts <paramref name="control"/> in or out of a state the pointer gives it (":pointerover", ":pressed").</summary>
    private static void SetState(Control control, string state, bool on)
    {
        ((IPseudoClasses)control.Classes).Set(state, on);
        control.UpdateLayout();
    }

    [AvaloniaFact]
    public void NothingTakesTheSystemAccent()
    {
        using var accent = new AppAccent(Red);
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, new FakeTimeProvider(), ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (input)
        {
            window.UnifiedSwitchButton.IsChecked = window.CollapseButton.IsChecked = true;
            window.WrapItem.IsChecked = true;
            Press(window, PhysicalKey.F, Keys.Command);
            Assert.True(window.FindBar.Box.IsFocused);
            window.FindBar.MatchCaseBox.IsChecked = true;
            window.UpdateLayout();

            // Not one of the theme's resources, as the window finds it, is the accent: a control added later is covered.
            var red = AppAccent.ThemeKeys()
                .Where(key => window.TryFindResource(key, window.ActualThemeVariant, out var value) && IsRed(value))
                .Order(StringComparer.Ordinal)
                .ToList();
            Assert.Empty(red);

            // The checked toggles, in each state the pointer gives them, take the palette's blues, readable under their text.
            foreach (var toggle in new[] { window.UnifiedSwitchButton, window.CollapseButton })
            {
                var presenter = Part<ContentPresenter>(toggle, "PART_ContentPresenter");
                foreach (var (state, colour) in new[] { ((string?)null, DiffPalette.Accent), (":pointerover", DiffPalette.AccentHover), (":pressed", DiffPalette.AccentPressed) })
                {
                    if (state is not null)
                    {
                        SetState(toggle, state, true);
                    }
                    Assert.Equal(ColourOf(colour), ColourOf(presenter.Background));
                    var ratio = Contrast(ColourOf(presenter.Foreground), ColourOf(presenter.Background));
                    Assert.True(ratio >= 4.5, $"{AutomationProperties.GetName(toggle)} {state ?? "checked"}: contrast {ratio:F2}");
                    if (state is not null)
                    {
                        SetState(toggle, state, false);
                    }
                }
            }

            // The gear's menu opens in a pop-up of its own, its wrap item ticked: still not the accent.
            MouseClick(window.SettingsButton);
            var popup = TopLevel.GetTopLevel(window.WrapItem)!;
            popup.UpdateLayout();
            Assert.True(window.WrapItem.IsChecked);
            Assert.DoesNotContain(AppAccent.ThemeKeys(), key => window.WrapItem.TryFindResource(key, window.ActualThemeVariant, out var value) && IsRed(value));
            var menu = window.WrapItem.FindAncestorOfType<MenuFlyoutPresenter>()!;
            foreach (var state in new[] { ":selected", ":pointerover", ":pressed" })
            {
                SetState(window.WrapItem, state, true);
                foreach (var part in menu.GetVisualDescendants())
                {
                    Assert.False(IsRed(part.GetValue(TextElement.ForegroundProperty)), $"{state} {part}");
                    Assert.False(part is Border { Background: var fill } && IsRed(fill), $"{state} {part}");
                    Assert.False(part is ContentPresenter { Background: var back } && IsRed(back), $"{state} {part}");
                }
                SetState(window.WrapItem, state, false);
            }
            window.SettingsMenu.Hide();
            Press(window, PhysicalKey.F, Keys.Command);

            // The find box's focus border and the case box's checked fill.
            Assert.Equal(ColourOf(DiffPalette.FocusBorder), ColourOf(Part<Border>(window.FindBar.Box, "PART_BorderElement").BorderBrush));
            var box = Part<Border>(window.FindBar.MatchCaseBox, "NormalRectangle");
            Assert.Equal(ColourOf(DiffPalette.Accent), ColourOf(box.Background));
            SetState(window.FindBar.MatchCaseBox, ":pointerover", true);
            Assert.Equal(ColourOf(DiffPalette.AccentHover), ColourOf(box.Background));
            SetState(window.FindBar.MatchCaseBox, ":pointerover", false);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AStatusLetterPerFile()
    {
        using var output = new StringWriter();
        var show = ShowLine(
            path: "a",
            fileEntries:
            [
                FileEntry("a", "added"),
                FileEntry("m", "modified"),
                FileEntry("d", "deleted"),
                FileEntry("r", "renamed", "q"),
                FileEntry("u", "untracked"),
                FileEntry("c", "conflicted"),
            ]);
        var (window, input) = Showing(output, null, show);
        using (input)
        {
            var rows = ListedRows(window);

            Assert.Equal(["A", "M", "D", "R", "U", "!"], rows.Select(row => row.StatusText.Text));
            Assert.Same(DiffPalette.AddedMark, rows[0].StatusText.Foreground);
            Assert.Same(DiffPalette.ChangedMark, rows[1].StatusText.Foreground);
            Assert.Same(DiffPalette.RemovedMark, rows[2].StatusText.Foreground);
            // Every letter, the widest too, keeps a gap before its name, and the names line up.
            double X(Control control) => control.TranslatePoint(default, window)!.Value.X;
            Assert.All(rows, row => Assert.True(
                X(row.StatusText) + row.StatusText.TextLayout.WidthIncludingTrailingWhitespace + 4 <= X(row.NameText),
                $"{row.StatusText.Text} ends {X(row.NameText) - X(row.StatusText) - row.StatusText.TextLayout.WidthIncludingTrailingWhitespace} px before its name"));
            Assert.Single(rows.Select(row => X(row.NameText)).Distinct());
            window.Close();
        }
    }

    /// <summary>Presses at <paramref name="from"/>, moves by <paramref name="dx"/> and lets go there.</summary>
    private static void Drag(DiffWindow window, Point from, double dx) => WindowTesting.Drag(window, from, dx);

    private static Point SplitterCentre(DiffWindow window) =>
        window.FileListSplitter.TranslatePoint(new Point(window.FileListSplitter.Bounds.Width / 2, window.FileListSplitter.Bounds.Height / 2), window)!.Value;

    [AvaloniaFact]
    public void DraggingTheSplitterWidensTheList()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var statePath = temp.Path;
        var (window, input) = ShowingWithState(output, statePath, ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (input)
        {
            Assert.True(window.FileListSplitter.IsVisible);
            Assert.Equal(260, window.FileListColumnWidth, 1);
            Assert.Equal(8, window.FileListSplitter.Bounds.Width, 1);

            Drag(window, SplitterCentre(window), 100);

            Assert.Equal(360, window.FileListColumnWidth, 1);
            Assert.Equal(360, DiffWindowState.Load(statePath).FileListWidth, 1);   // saved when let go

            Drag(window, SplitterCentre(window), -1000);
            Assert.Equal(120, window.FileListColumnWidth, 1);                       // no narrower than its minimum
            Drag(window, SplitterCentre(window), 240);
            Assert.Equal(360, window.FileListColumnWidth, 1);

            // Under two files the list hides with its splitter, and comes back as wide as it was.
            input.Feed(ShowLine(seq: 8, path: "a.txt"));
            Pump(() => !window.FileList.IsVisible);
            window.UpdateLayout();
            Assert.False(window.FileListSplitter.IsVisible);
            Assert.Equal(0, window.FileListColumnWidth, 1);

            input.Feed(ShowLine(seq: 9, path: "a.txt", files: ["a.txt", "b.txt"]));
            Pump(() => window.FileList.IsVisible);
            window.UpdateLayout();
            Assert.True(window.FileListSplitter.IsVisible);
            Assert.Equal(360, window.FileListColumnWidth, 1);
            window.Close();
        }
    }

    [AvaloniaFact]
    public void TheSplitterCanBeGrabbedAnywhereInItsEightPixels()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (input)
        {
            var splitter = window.FileListSplitter;
            double X(Control control) => control.TranslatePoint(default, window)!.Value.X;
            double ListRight() => X(window.FileList) + window.FileList.Bounds.Width;
            Assert.Equal(8, splitter.Bounds.Width, 1);
            // The grab area is the whole gap between the list and the view: neither moves for it.
            Assert.Equal(260 - 4, window.FileList.Bounds.Width, 1);
            Assert.Equal(ListRight(), X(splitter), 1);
            Assert.Equal(X(splitter) + 8, X((Control)window.View!.Parent!), 1);

            var top = splitter.TranslatePoint(new Point(0, splitter.Bounds.Height / 2), window)!.Value;
            var width = window.FileListColumnWidth;
            foreach (var offset in new[] { 0.5, 2, 4, 6, 7.5 })
            {
                Drag(window, top + new Point(offset, 0), 20);
                Assert.True(window.FileListColumnWidth > width + 10, $"a drag from {offset} px into the splitter left the list {window.FileListColumnWidth} px wide");
                width = window.FileListColumnWidth;
                top = splitter.TranslatePoint(new Point(0, splitter.Bounds.Height / 2), window)!.Value;
            }

            // Quiet at rest, the palette's hover under the pointer.
            window.MouseMove(top + new Point(-40, 0));
            Assert.Equal(Colors.Transparent, ColourOf(splitter.Background));
            window.MouseMove(top + new Point(1, 0));
            Assert.Equal(ColourOf(DiffPalette.Hover), ColourOf(splitter.Background));
            window.Close();
        }
    }

    [AvaloniaFact]
    public void ClosingSavesTheState()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var statePath = temp.Path;
        new DiffWindowState(1000, 700, Mode: DiffMode.Unified, CollapseUnchanged: false, Wrap: true).Save(statePath);
        var (window, input) = ShowingWithState(output, statePath, ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (input)
        {
            // The saved choices apply on open; a toggle saves at once.
            var view = window.View!;
            Assert.Equal(RowLayout.OneColumn, view.Rows.Layout);
            Assert.True(window.UnifiedSwitchButton.IsChecked);
            Assert.False(window.CollapseButton.IsChecked);
            Assert.True(window.WrapItem.IsChecked);
            Assert.True(view.Wrap);
            window.SideBySideButton.IsChecked = true;
            Assert.Equal(DiffMode.SideBySide, DiffWindowState.Load(statePath).Mode);
            window.Width = 1100;
            window.Height = 750;
            window.UpdateLayout();
            Dispatcher.UIThread.RunJobs();
            window.UpdateLayout();

            // A divider drag saves at once.
            var divider = view.TranslatePoint(new Point(view.DividerCentre!.Value, 5), window)!.Value;
            Drag(window, divider, -100);
            Assert.True(view.Split < 0.5);
            Assert.Equal(view.Split, DiffWindowState.Load(statePath).Split, 6);

            var place = window.Position;
            window.Close();

            var saved = DiffWindowState.Load(statePath);
            Assert.Equal(1100, saved.Width, 1);
            Assert.Equal(750, saved.Height, 1);
            Assert.Equal((place.X, place.Y), (saved.X, saved.Y));
            Assert.False(saved.Maximised);
            Assert.Equal(view.Split, saved.Split, 6);
            Assert.Equal((DiffMode.SideBySide, false, true), (saved.Mode, saved.CollapseUnchanged, saved.Wrap));
        }
    }

    [AvaloniaFact]
    public void TheWindowOpensAtItsSavedSizeAndSplit()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var statePath = temp.Path;
        new DiffWindowState(900, 650, X: 40, Y: 50, FileListWidth: 300, Split: 0.3).Save(statePath);
        var (window, input) = ShowingWithState(output, statePath, ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (input)
        {
            Assert.Equal(new Size(900, 650), window.ClientSize);
            Assert.Equal(new PixelPoint(40, 50), window.Position);
            Assert.Equal(300, window.FileListColumnWidth, 1);
            Assert.Equal(0.3, window.View!.Split, 6);
            window.Close();
        }

        // Without a state path the window keeps nothing and opens at the defaults.
        var (plain, plainInput) = Showing(output, null, ShowLine(path: "a.txt", files: ["a.txt", "b.txt"]));
        using (plainInput)
        {
            Assert.Equal(260, plain.FileListColumnWidth, 1);
            Assert.Equal(0.5, plain.View!.Split, 6);
            plain.Close();
        }
    }

    // ---- the interface text size and wrap, GitCthulhu's settings ----

    private static string LookLine(int uiSize, bool? wrap = null) => wrap is bool said
        ? JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = uiSize, Wrap = said }, Snake)
        : JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = uiSize }, Snake);

    private const string WrapOnLine = "{\"type\":\"set_wrap\",\"wrap\":true}\n";

    [AvaloniaFact]
    public void TheToolbarTheListAndTheStatusAreTheInterfaceSizeGitCthulhuSays()
    {
        using var output = new StringWriter();
        var (window, input) = Showing(output, null, ShowLine());
        using (input)
        {
            // Told nothing: the theme's size, and the quieter texts two under it.
            Assert.Equal((14d, 14d, 12d, 14d), (window.FontSize, window.StatusLine.FontSize, window.FilesText.FontSize, window.JumpToSourceButton.FontSize));
            Assert.Equal(12, TextElement.GetFontSize(window.LeftHeader));

            input.Feed(LookLine(18));
            Pump(() => window.FontSize == 18);
            Dispatcher.UIThread.RunJobs();
            Assert.Equal((18d, 16d, 18d), (window.StatusLine.FontSize, window.FilesText.FontSize, window.JumpToSourceButton.FontSize));
            Assert.Equal(16, TextElement.GetFontSize(window.LeftHeader));
            // The gear's menu opens in a pop-up, and finds its size where the button it opens from keeps it.
            Assert.True(window.SettingsButton.TryFindResource("ControlContentThemeFontSize", out var menu));
            Assert.Equal(18d, menu);
            Assert.Equal(12, window.View!.FontSize);            // code keeps its own size

            // GitCthulhu's interface font, ahead of the theme's own; without one, the theme's again.
            input.Feed(JsonSerializer.Serialize(new { Type = "settings", FontSize = 12, UiSize = 18, UiFont = "Segoe UI" }, Snake));
            Pump(() => window.FontFamily.FamilyNames[0] == "Segoe UI");
            Assert.Equal("Segoe UI", window.StatusLine.FontFamily.FamilyNames[0]);
            Assert.Equal(18, window.FontSize);

            // Out of range is the nearest size that can be drawn; nothing said is the default again.
            input.Feed(LookLine(90));
            Pump(() => window.FontSize == 24);
            input.Feed(LookLine(0));
            Pump(() => window.FontSize == 14);
            Assert.Equal(FontFamily.Default, window.FontFamily);
            Assert.Equal(string.Empty, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void WrapFollowsGitCthulhusSettingAndAChoiceHereIsSentToIt()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        var (window, input) = ShowingWithState(output, temp.Path, LookLine(14, wrap: true), OneChangeIn(20, 10));
        using (input)
        {
            Pump(() => window.WrapItem.IsChecked);
            Assert.True(window.View!.Wrap);
            Assert.Equal((true, true), (DiffWindowState.Load(temp.Path).Wrap, DiffWindowState.Load(temp.Path).WrapShared));

            input.Feed(LookLine(14, wrap: false));
            Pump(() => !window.WrapItem.IsChecked);
            Assert.False(window.View.Wrap);
            Assert.Equal(string.Empty, output.ToString());      // following is not choosing: nothing goes back

            Choose(window, window.WrapItem);
            Assert.True(window.View.Wrap);
            Assert.Equal(WrapOnLine, output.ToString());
            window.Close();
        }
    }

    [AvaloniaFact]
    public void AWindowThatHadWrapOnBeforeTheSettingOffersItOnce()
    {
        using var output = new StringWriter();
        using var temp = new TempState();
        new DiffWindowState(Wrap: true).Save(temp.Path);
        var (window, input) = ShowingWithState(output, temp.Path, LookLine(14, wrap: false), OneChangeIn(20, 10));
        using (input)
        {
            Pump(() => output.ToString().Length > 0);
            Assert.Equal(WrapOnLine, output.ToString());
            Assert.True(window.WrapItem.IsChecked);             // kept, and offered to the setting
            Assert.True(window.View!.Wrap);
            Assert.True(DiffWindowState.Load(temp.Path).WrapShared);

            // Said again, the setting is the choice: the window follows and offers nothing more.
            input.Feed(LookLine(14, wrap: false));
            Pump(() => !window.WrapItem.IsChecked);
            Assert.Equal(WrapOnLine, output.ToString());
            window.Close();
        }

        // The next window starts from the state as it was last said, and follows without offering.
        using var second = new StringWriter();
        new DiffWindowState(Wrap: true, WrapShared: true).Save(temp.Path);
        var (later, laterInput) = ShowingWithState(second, temp.Path, LookLine(14, wrap: false), OneChangeIn(20, 10));
        using (laterInput)
        {
            Pump(() => !later.WrapItem.IsChecked);
            Assert.Equal(string.Empty, second.ToString());
            later.Close();
        }
    }
}
