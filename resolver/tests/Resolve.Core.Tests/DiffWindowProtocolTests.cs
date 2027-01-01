using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Tests;

public class DiffWindowProtocolTests
{
    // The line the Rust side writes for its `show()` test message, without the labels a GitCthulhu before they were
    // dropped still sends (see LabelsFromAnOlderGitCthulhuAreIgnored).
    private const string RustShow =
        "{\"type\":\"show\",\"seq\":1,\"repository\":\"repo\",\"path\":\"a.txt\",\"status\":\"modified\",\"old_path\":null," +
        "\"left_revision\":\"HEAD\",\"right_revision\":\"Index\",\"can_open\":false," +
        "\"left_text\":\"one\\ntwo\\n\",\"right_text\":\"one\\n\",\"left_absent\":false,\"right_absent\":false," +
        "\"hunks\":[{\"old_start\":1,\"old_lines\":2,\"new_start\":1,\"new_lines\":1,\"actions\":[\"unstage\"]}]," +
        "\"files\":[{\"path\":\"a.txt\",\"status\":\"modified\"}]}";

    [Fact]
    public void ParsesShow()
    {
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(RustShow));
        Assert.Equal(1, show.Seq);
        Assert.Equal("repo", show.Repository);
        Assert.Equal("a.txt", show.Path);
        Assert.Equal("HEAD", show.LeftRevision);
        Assert.Equal("Index", show.RightRevision);
        Assert.Equal("one\ntwo\n", show.LeftText);
        Assert.Equal("one\n", show.RightText);
        var hunk = Assert.Single(show.Hunks);
        Assert.Equal((1, 2, 1, 1), (hunk.OldStart, hunk.OldLines, hunk.NewStart, hunk.NewLines));
        Assert.Equal([HunkAction.Unstage], hunk.Actions);
        Assert.Equal([new WindowFile("a.txt", FileStatus.Modified, null)], show.Files);
        Assert.Equal(FileStatus.Modified, show.Status);
        Assert.Null(show.OldPath);
        Assert.False(show.LeftAbsent);
        Assert.False(show.RightAbsent);
    }

    [Fact]
    public void LabelsFromAnOlderGitCthulhuAreIgnored()
    {
        // Other words than the revisions', so that one read for the other would show.
        var line = RustShow.Replace("\"left_revision\"", "\"left_label\":\"old\",\"right_label\":\"new\",\"left_revision\"", StringComparison.Ordinal);
        Assert.Contains("left_label", line, StringComparison.Ordinal);
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(line));
        Assert.Equal(("HEAD", "Index"), (show.LeftRevision, show.RightRevision));
        Assert.Equal((1, "a.txt", "one\ntwo\n"), (show.Seq, show.Path, show.LeftText));
    }

    [Fact]
    public void ShowParsesBranchesRevisionsAndCanOpen()
    {
        // Where the Rust side writes them: the branches before the revisions, the reason after can_open.
        var line = RustShow
            .Replace("\"left_revision\"", "\"left_branch\":\"main\",\"right_branch\":\"feature/orders\",\"left_revision\"", StringComparison.Ordinal)
            .Replace("\"can_open\":false,", "\"can_open\":false,\"cannot_open_reason\":\"gone\",", StringComparison.Ordinal);
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(line));
        Assert.Equal(("main", "feature/orders"), (show.LeftBranch, show.RightBranch));
        Assert.Equal(("HEAD", "Index"), (show.LeftRevision, show.RightRevision));
        Assert.False(show.CanOpen);
        Assert.Equal("gone", show.CannotOpenReason);

        var open = Assert.IsType<ToWindow.Show>(Protocol.Parse(RustShow.Replace("\"can_open\":false", "\"can_open\":true", StringComparison.Ordinal)));
        Assert.True(open.CanOpen);
    }

    [Fact]
    public void AShowWithoutBranchesParses()
    {
        Assert.DoesNotContain("_branch", RustShow, StringComparison.Ordinal);
        Assert.DoesNotContain("cannot_open_reason", RustShow, StringComparison.Ordinal);
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(RustShow));
        Assert.Null(show.LeftBranch);
        Assert.Null(show.RightBranch);
        Assert.Null(show.CannotOpenReason);
        Assert.Equal(("HEAD", "Index"), (show.LeftRevision, show.RightRevision));
    }

    [Theory]
    [InlineData("\"left_revision\":\"HEAD\",")]
    [InlineData("\"right_revision\":\"Index\",")]
    [InlineData("\"can_open\":false,")]
    public void AShowWithoutRevisionsOrCanOpenIsRefused(string part)
    {
        Assert.Contains(part, RustShow, StringComparison.Ordinal);
        Assert.Throws<FormatException>(() => Protocol.Parse(RustShow.Replace(part, string.Empty, StringComparison.Ordinal)));
    }

    [Fact]
    public void ShowWithoutOldPathParses()
    {
        var line = RustShow.Replace("\"old_path\":null,", "", StringComparison.Ordinal);
        Assert.DoesNotContain("old_path", line, StringComparison.Ordinal);
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(line));
        Assert.Null(show.OldPath);
        Assert.Equal("a.txt", show.Path);
    }

    [Fact]
    public void ShowParsesFilesStatusAndAbsentSides()
    {
        var line = "{\"type\":\"show\",\"seq\":2,\"repository\":\"r\",\"path\":\"new.txt\",\"status\":\"renamed\",\"old_path\":\"old.txt\"," +
            "\"left_revision\":\"c^\",\"right_revision\":\"c\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"x\\n\",\"left_absent\":true,\"right_absent\":false," +
            "\"hunks\":[],\"files\":[{\"path\":\"new.txt\",\"status\":\"renamed\",\"old_path\":\"old.txt\"}," +
            "{\"path\":\"gone.txt\",\"status\":\"deleted\"},{\"path\":\"u.txt\",\"status\":\"untracked\"}," +
            "{\"path\":\"c.txt\",\"status\":\"conflicted\"},{\"path\":\"a.txt\",\"status\":\"added\"}]}";
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(line));
        Assert.Equal(FileStatus.Renamed, show.Status);
        Assert.Equal("old.txt", show.OldPath);
        Assert.True(show.LeftAbsent);
        Assert.False(show.RightAbsent);
        Assert.Equal(
            [
                new WindowFile("new.txt", FileStatus.Renamed, "old.txt"),
                new WindowFile("gone.txt", FileStatus.Deleted, null),
                new WindowFile("u.txt", FileStatus.Untracked, null),
                new WindowFile("c.txt", FileStatus.Conflicted, null),
                new WindowFile("a.txt", FileStatus.Added, null),
            ],
            show.Files);
    }

    [Theory]
    [InlineData("\"status\":\"modified\",", "")]
    [InlineData("\"status\":\"modified\",", "\"status\":null,")]
    [InlineData("\"status\":\"modified\",", "\"status\":\"copied\",")]
    [InlineData("{\"path\":\"a.txt\",\"status\":\"modified\"}", "{\"path\":\"a.txt\"}")]
    [InlineData("\"files\":[{\"path\":\"a.txt\",\"status\":\"modified\"}]", "\"files\":[\"a.txt\"]")]
    public void AShowWithoutStatusIsRefused(string part, string replacement)
    {
        Assert.Contains(part, RustShow, StringComparison.Ordinal);
        Assert.Throws<FormatException>(() => Protocol.Parse(RustShow.Replace(part, replacement, StringComparison.Ordinal)));
    }

    [Fact]
    public void HelloSaysTheVersion()
    {
        Assert.Equal(4, Protocol.Version);
        Assert.Equal("{\"type\":\"hello\",\"protocol\":4}", Protocol.Hello());
    }

    [Fact]
    public void ParsesPlaceholderStatusClose()
    {
        var placeholder = Assert.IsType<ToWindow.Placeholder>(Protocol.Parse("{\"type\":\"placeholder\",\"seq\":2,\"text\":\"Pick one.\"}"));
        Assert.Equal((2L, "Pick one."), (placeholder.Seq, placeholder.Text));
        var status = Assert.IsType<ToWindow.Status>(Protocol.Parse("{\"type\":\"status\",\"seq\":3,\"text\":\"The diff changed: try again\"}"));
        Assert.Equal((3L, "The diff changed: try again"), (status.Seq, status.Text));
        Assert.IsType<ToWindow.Close>(Protocol.Parse("{\"type\":\"close\"}"));
    }

    [Fact]
    public void TheFontSizeTravelsBothWays()
    {
        // The exact lines the Rust side writes and reads.
        var settings = Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":14}"));
        Assert.Equal(14, settings.FontSize);
        Assert.Null(settings.FontFamily);
        var named = Protocol.Parse("{\"type\":\"settings\",\"font_size\":14,\"font_family\":\"Zed Mono\"}");
        Assert.Equal("Zed Mono", Assert.IsType<ToWindow.Settings>(named).FontFamily);
        Assert.Throws<FormatException>(() => Protocol.Parse("{\"type\":\"settings\"}"));
    }

    [Fact]
    public void TheUiSizeAndWrapComeWithTheSettings()
    {
        // The exact line the Rust side writes.
        var settings = Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":13,\"ui_size\":16,\"wrap\":true}"));
        Assert.Equal((13, 16, true), (settings.FontSize, settings.UiSize, settings.Wrap));
        // A GitCthulhu of before them says neither: the window keeps its own.
        var older = Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":14}"));
        Assert.Null(older.UiSize);
        Assert.Null(older.Wrap);
        Assert.Equal("{\"type\":\"set_wrap\",\"wrap\":true}", Protocol.SetWrap(true));
        Assert.Equal("{\"type\":\"set_wrap\",\"wrap\":false}", Protocol.SetWrap(false));
    }

    [Fact]
    public void TheCodesColoursAreALineOfTheirOwn()
    {
        // The line the Rust side's test writes.
        var colours = Assert.IsType<ToWindow.ShowColours>(Protocol.Parse(
            "{\"type\":\"colours\",\"seq\":7,\"inks\":[\"keyword\",\"comment\"],\"left\":[[0,3,0],[]],\"right\":[[0,3,0,4,9,1]]}"));
        Assert.Equal(7, colours.Seq);
        Assert.Equal(["keyword", "comment"], colours.Code.Inks);
        Assert.Equal([[0, 3, 0], []], colours.Code.Left);
        Assert.Equal([[0, 3, 0, 4, 9, 1]], colours.Code.Right);

        Assert.Throws<FormatException>(() => Protocol.Parse("{\"type\":\"colours\",\"seq\":7,\"inks\":[],\"left\":[null],\"right\":[]}"));
        Assert.Throws<FormatException>(() => Protocol.Parse("{\"type\":\"colours\",\"seq\":7,\"inks\":[],\"left\":[]}"));
    }

    [Fact]
    public void TheLineUnderChangedTextIsTheOneOfBeforeUnlessTheSettingsSayOtherwise()
    {
        // An older GitCthulhu, and one where nothing was chosen, sends no such field.
        Assert.Null(Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":14}")).WordLine);
        Assert.Equal((2, 1.0, null), (WordLine.Plain.Thickness, WordLine.Plain.Opacity, WordLine.Plain.Marks));

        // The exact line GitCthulhu writes.
        var chosen = Assert.IsType<ToWindow.Settings>(Protocol.Parse(
            "{\"type\":\"settings\",\"font_size\":13,\"ui_size\":14,\"wrap\":false,\"word_line\":{\"width\":1,\"style\":\"dotted\",\"strength\":40}}")).WordLine;
        Assert.Equal(new WordLine(1, "dotted", 40), chosen);
        Assert.Equal((1, 0.4, (1.0, 2.0)), (chosen!.Thickness, chosen.Opacity, chosen.Marks));
        Assert.Equal((6.0, 4.0), new WordLine(2, "dashed").Marks);
        Assert.Null(new WordLine(2, "solid").Marks);

        // A part not said is as before; a number out of range is drawn within it, and a style not known is a whole line.
        var part = Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":13,\"word_line\":{\"style\":\"dashed\"}}")).WordLine;
        Assert.Equal(new WordLine(2, "dashed", 100), part);
        var odd = new WordLine(9, "wavy", 250);
        Assert.Equal((3, 1.0, null), (odd.Thickness, odd.Opacity, odd.Marks));
        Assert.Equal((1, 0.0), (new WordLine(0, null, -5).Thickness, new WordLine(0, null, -5).Opacity));
    }

    [Fact]
    public void TheScrollBarsStayUnlessTheSettingsSayOtherwise()
    {
        // An older GitCthulhu sends no such field: the bars stay.
        Assert.True(Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":14}")).StaticScrollBars);
        var off = Protocol.Parse("{\"type\":\"settings\",\"font_size\":14,\"static_scroll_bars\":false}");
        Assert.False(Assert.IsType<ToWindow.Settings>(off).StaticScrollBars);
    }

    [Fact]
    public void AThemesColoursComeWithTheSettings()
    {
        var themed = Protocol.Parse("{\"type\":\"settings\",\"font_size\":14,\"colours\":{\"gutter\":\"#f2f3f5\"}}");
        Assert.Equal("#f2f3f5", Assert.IsType<ToWindow.Settings>(themed).Colours!["gutter"]);
        Assert.Null(Assert.IsType<ToWindow.Settings>(Protocol.Parse("{\"type\":\"settings\",\"font_size\":14}")).Colours);
    }

    [Fact]
    public void UnknownTypeIsNull()
    {
        Assert.Null(Protocol.Parse("{\"type\":\"surprise\",\"seq\":1}"));
    }

    [Fact]
    public void MalformedJsonThrowsFormatException()
    {
        Assert.Throws<FormatException>(() => Protocol.Parse("{\"type\":"));
    }

    [Fact]
    public void RequestIsOneSnakeCaseLine()
    {
        Assert.Equal("{\"type\":\"request\",\"seq\":4,\"hunk\":2,\"action\":\"discard\"}", Protocol.Request(4, 2, HunkAction.Discard));
        Assert.Equal(
            "{\"type\":\"request\",\"seq\":4,\"hunk\":2,\"action\":\"stage\",\"lines\":{\"old\":[3],\"new\":[3,4]}}",
            Protocol.Request(4, 2, HunkAction.Stage, new LineChoice([3], [3, 4])));
        Assert.Equal("{\"type\":\"pick_file\",\"seq\":5,\"path\":\"src/a.rs\"}", Protocol.PickFile(5, "src/a.rs"));
        Assert.Equal("{\"type\":\"open_file\",\"seq\":6,\"path\":\"src/a.rs\",\"line\":12}", Protocol.OpenFile(6, "src/a.rs", 12));
        Assert.Equal("{\"type\":\"closed\"}", Protocol.Closed());
        Assert.DoesNotContain('\n', Protocol.PickFile(6, "a\nb"));
    }

    [Fact]
    public void BlocksFromGitHunks()
    {
        var blocks = Protocol.Blocks(
        [
            new WindowHunk(10, 3, 12, 4, [HunkAction.Stage]),
            new WindowHunk(5, 0, 6, 2, [HunkAction.Stage]),
        ]);
        Assert.Equal(2, blocks.Count);
        Assert.Equal((new LineRange(9, 12), new LineRange(11, 15)), blocks[0]);
        Assert.Equal((new LineRange(5, 5), new LineRange(5, 7)), blocks[1]);
    }

    [Fact]
    public void ShowMissingLeftTextThrows()
    {
        var line = RustShow.Replace("\"left_text\":\"one\\ntwo\\n\",", string.Empty, StringComparison.Ordinal);
        Assert.Throws<FormatException>(() => Protocol.Parse(line));
    }

    [Fact]
    public void ShowWithNullHunkThrows()
    {
        var line = "{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false," +
            "\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[null],\"files\":[]}";
        Assert.Throws<FormatException>(() => Protocol.Parse(line));
    }

    [Theory]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[],\"files\":null}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":null}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[{\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":[]}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"modified\",\"old_path\":null,\"left_revision\":\"l\",\"right_revision\":\"r\",\"can_open\":false,\"left_text\":\"\",\"right_text\":\"\",\"left_absent\":false,\"right_absent\":false,\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":[\"explode\"]}],\"files\":[]}")]
    [InlineData("{\"type\":\"status\",\"text\":\"x\"}")]
    [InlineData("{\"type\":\"status\",\"seq\":1,\"text\":null}")]
    public void MissingOrNullRequiredFieldsThrow(string line)
    {
        Assert.Throws<FormatException>(() => Protocol.Parse(line));
    }

    [Fact]
    public void PlaceholderMissingTextThrows()
    {
        Assert.Throws<FormatException>(() => Protocol.Parse("{\"type\":\"placeholder\",\"seq\":2}"));
    }

    [Theory]
    [InlineData("[]")]
    [InlineData("{\"seq\":1}")]
    public void NonObjectOrTypelessLinesAreNull(string line)
    {
        Assert.Null(Protocol.Parse(line));
    }
}
