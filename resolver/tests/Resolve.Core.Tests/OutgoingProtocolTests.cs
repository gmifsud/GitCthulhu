using Resolve.Core.DiffWindow;
using Resolve.Core.OutgoingWindow;

namespace Resolve.Core.Tests;

/// <summary>The lines are written as serde writes <c>core_domain/src/outgoing.rs</c>: optional fields left out when empty.</summary>
public class OutgoingProtocolTests
{
    [Fact]
    public void ParsesOutgoingWithAnUpstream()
    {
        var list = Assert.IsType<ToOutgoing.Outgoing>(OutgoingProtocol.Parse(
            "{\"type\":\"outgoing\",\"list\":3,\"repository\":\"Backend\",\"branch\":\"feature/x\"," +
            "\"basis\":{\"kind\":\"upstream\",\"name\":\"origin/feature/x\"},\"cut\":true,\"lanes\":2,\"commits\":[" +
            "{\"id\":\"a1\",\"summary\":\"Merge main\",\"author\":\"G\",\"time\":1766700000,\"merge\":true," +
            "\"lanes\":{\"node\":0,\"up\":[],\"down\":[0,1],\"through\":[]}}," +
            "{\"id\":\"b2\",\"summary\":\"Fix\",\"author\":\"H\",\"time\":1766600000,\"merge\":false," +
            "\"lanes\":{\"node\":1,\"up\":[1],\"down\":[1],\"through\":[0]}}]}"));

        Assert.Equal(3, list.List);
        Assert.Equal("Backend", list.Repository);
        Assert.Equal("feature/x", list.Branch);
        Assert.Equal(new OutgoingBasis(OutgoingBasis.Upstream, "origin/feature/x"), list.Basis);
        Assert.True(list.Cut);
        Assert.Equal(2, list.Lanes);
        Assert.Equal(["a1", "b2"], list.Commits.Select(commit => commit.Id));
        var merge = list.Commits[0];
        Assert.Equal(("Merge main", "G", 1766700000L, true), (merge.Summary, merge.Author, merge.Time, merge.Merge));
        Assert.Equal(0, merge.Lanes.Node);
        Assert.Equal([0, 1], merge.Lanes.Down);
        var second = list.Commits[1].Lanes;
        Assert.Equal((1, 1, 1, 0), (second.Node, second.Up.Single(), second.Down.Single(), second.Through.Single()));
    }

    [Fact]
    public void ParsesOutgoingOnNoRemoteWithoutABranch()
    {
        var list = Assert.IsType<ToOutgoing.Outgoing>(OutgoingProtocol.Parse(
            "{\"type\":\"outgoing\",\"list\":1,\"repository\":\"r\",\"basis\":{\"kind\":\"no_remote\"},\"cut\":false,\"lanes\":0,\"commits\":[]}"));

        Assert.Null(list.Branch);
        Assert.Equal(OutgoingBasis.NoRemote, list.Basis.Kind);
        Assert.Null(list.Basis.Name);
        Assert.Empty(list.Commits);
    }

    [Theory]
    [InlineData("{\"kind\":\"sideways\"}")]
    [InlineData("{\"kind\":\"upstream\"}")]
    public void AnUnknownBasisIsNotALine(string basis)
    {
        Assert.Throws<FormatException>(() => OutgoingProtocol.Parse(
            "{\"type\":\"outgoing\",\"list\":1,\"repository\":\"r\",\"basis\":" + basis + ",\"cut\":false,\"lanes\":0,\"commits\":[]}"));
    }

    [Fact]
    public void ParsesFiles()
    {
        var files = Assert.IsType<ToOutgoing.Files>(OutgoingProtocol.Parse(
            "{\"type\":\"files\",\"list\":3,\"selection\":5,\"files\":[" +
            "{\"path\":\"src/a.cs\",\"status\":\"added\"},{\"path\":\"src/b.cs\",\"status\":\"renamed\",\"old_path\":\"src/c.cs\"}]}"));

        Assert.Equal((3, 5), (files.List, files.Selection));
        Assert.Equal([new WindowFile("src/a.cs", FileStatus.Added), new WindowFile("src/b.cs", FileStatus.Renamed, "src/c.cs")], files.Entries);
    }

    private const string RustShow =
        "{\"type\":\"show\",\"list\":3,\"selection\":5,\"repository\":\"Backend\",\"path\":\"src/b.cs\",\"status\":\"renamed\"," +
        "\"old_path\":\"src/c.cs\",\"left_revision\":\"51c0ffe\",\"right_revision\":\"a1b2c3d\",\"can_open\":false," +
        "\"cannot_open_reason\":\"Not in this worktree\",\"left_text\":\"one\\ntwo\\n\",\"right_text\":\"one\\n\"," +
        "\"left_absent\":false,\"right_absent\":false," +
        "\"hunks\":[{\"old_start\":1,\"old_lines\":2,\"new_start\":1,\"new_lines\":1,\"actions\":[]}]," +
        "\"note\":\"Includes 1 commit not selected\",\"marked\":[\"9f8e7d6\"]}";

    [Fact]
    public void ParsesShow()
    {
        var show = Assert.IsType<ToOutgoing.Show>(OutgoingProtocol.Parse(RustShow));

        Assert.Equal((3, 5), (show.List, show.Selection));
        Assert.Equal(("Backend", "src/b.cs", "src/c.cs"), (show.Repository, show.Path, show.OldPath));
        Assert.Equal(FileStatus.Renamed, show.Status);
        Assert.Equal(("51c0ffe", "a1b2c3d"), (show.LeftRevision, show.RightRevision));
        Assert.False(show.CanOpen);
        Assert.Equal("Not in this worktree", show.CannotOpenReason);
        Assert.Equal(("one\ntwo\n", "one\n"), (show.LeftText, show.RightText));
        var hunk = Assert.Single(show.Hunks);
        Assert.Equal((1, 2, 1, 1), (hunk.OldStart, hunk.OldLines, hunk.NewStart, hunk.NewLines));
        Assert.Empty(hunk.Actions);
        Assert.Equal("Includes 1 commit not selected", show.Note);
        Assert.Equal(["9f8e7d6"], show.Marked);
    }

    [Fact]
    public void AShowWithNothingToSayLeavesItsOptionalFieldsOut()
    {
        var show = Assert.IsType<ToOutgoing.Show>(OutgoingProtocol.Parse(
            "{\"type\":\"show\",\"list\":1,\"selection\":1,\"repository\":\"r\",\"path\":\"a\",\"status\":\"added\"," +
            "\"left_revision\":\"(none)\",\"right_revision\":\"a1b2c3d\",\"can_open\":true,\"left_text\":\"\",\"right_text\":\"x\\n\"," +
            "\"left_absent\":true,\"right_absent\":false,\"hunks\":[]}"));

        Assert.Null(show.OldPath);
        Assert.Null(show.CannotOpenReason);
        Assert.Null(show.Note);
        Assert.Null(show.Marked);
        Assert.True(show.LeftAbsent);
    }

    [Fact]
    public void ParsesPlaceholderStatusSettingsAndClose()
    {
        var placeholder = Assert.IsType<ToOutgoing.Placeholder>(OutgoingProtocol.Parse(
            "{\"type\":\"placeholder\",\"list\":3,\"selection\":5,\"path\":\"logo.png\",\"text\":\"Binary file\"}"));
        Assert.Equal((3, 5, "logo.png", "Binary file"), (placeholder.List, placeholder.Selection, placeholder.Path, placeholder.Text));

        var colours = Assert.IsType<ToOutgoing.ShowColours>(OutgoingProtocol.Parse(
            "{\"type\":\"colours\",\"list\":3,\"selection\":5,\"path\":\"a.rs\",\"inks\":[\"keyword\"],\"left\":[],\"right\":[[0,2,0]]}"));
        Assert.Equal((3, 5, "a.rs"), (colours.List, colours.Selection, colours.Path));
        Assert.Equal([[0, 2, 0]], colours.Code.Right);
        Assert.Throws<FormatException>(() => OutgoingProtocol.Parse(
            "{\"type\":\"colours\",\"list\":3,\"selection\":5,\"path\":\"a.rs\",\"inks\":[null],\"left\":[],\"right\":[]}"));

        Assert.Equal("Read again", Assert.IsType<ToOutgoing.Status>(OutgoingProtocol.Parse("{\"type\":\"status\",\"text\":\"Read again\"}")).Text);

        var bare = Assert.IsType<ToOutgoing.Settings>(OutgoingProtocol.Parse("{\"type\":\"settings\",\"font_size\":14}"));
        Assert.Equal((14, null, null), (bare.FontSize, bare.FontFamily, bare.Colours));
        Assert.True(bare.StaticScrollBars);                              // an older GitCthulhu sends no such field
        Assert.False(Assert.IsType<ToOutgoing.Settings>(OutgoingProtocol.Parse(
            "{\"type\":\"settings\",\"font_size\":14,\"static_scroll_bars\":false}")).StaticScrollBars);
        var full = Assert.IsType<ToOutgoing.Settings>(OutgoingProtocol.Parse(
            "{\"type\":\"settings\",\"font_size\":11,\"font_family\":\"Consolas\",\"colours\":{\"text\":\"#ffffff\"}}"));
        Assert.Equal("Consolas", full.FontFamily);
        Assert.Equal((null, null), (bare.UiSize, bare.Wrap));               // nor these: the window keeps its own
        var sized = Assert.IsType<ToOutgoing.Settings>(OutgoingProtocol.Parse("{\"type\":\"settings\",\"font_size\":13,\"ui_size\":16,\"wrap\":true}"));
        Assert.Equal((16, true), (sized.UiSize, sized.Wrap));
        Assert.Equal("#ffffff", full.Colours!["text"]);

        Assert.IsType<ToOutgoing.Close>(OutgoingProtocol.Parse("{\"type\":\"close\"}"));
    }

    [Theory]
    [InlineData("{\"type\":\"surprise\"}")]
    [InlineData("{\"list\":1}")]
    [InlineData("[1]")]
    public void AnUnknownLineIsNull(string line) => Assert.Null(OutgoingProtocol.Parse(line));

    [Theory]
    [InlineData("not json")]
    [InlineData("{\"type\":\"files\",\"list\":1,\"selection\":1}")]
    [InlineData("{\"type\":\"files\",\"list\":1,\"selection\":1,\"files\":[null]}")]
    [InlineData("{\"type\":\"files\",\"list\":1,\"selection\":1,\"files\":[{\"path\":\"a\",\"status\":\"sideways\"}]}")]
    [InlineData("{\"type\":\"placeholder\",\"list\":1,\"selection\":1,\"text\":\"no path\"}")]
    [InlineData("{\"type\":\"outgoing\",\"list\":1,\"repository\":\"r\",\"basis\":{\"kind\":\"no_remote\"},\"cut\":false,\"lanes\":0,\"commits\":[null]}")]
    public void ABadLineIsAFormatException(string line) => Assert.Throws<FormatException>(() => OutgoingProtocol.Parse(line));

    [Fact]
    public void WritesWhatTheRustSideReads()
    {
        Assert.Equal("{\"type\":\"hello\",\"protocol\":1}", OutgoingProtocol.Hello());
        Assert.Equal("{\"type\":\"select_commits\",\"list\":3,\"selection\":5,\"ids\":[\"a1\",\"b2\"]}", OutgoingProtocol.SelectCommits(3, 5, ["a1", "b2"]));
        Assert.Equal("{\"type\":\"select_commits\",\"list\":3,\"selection\":6,\"ids\":[]}", OutgoingProtocol.SelectCommits(3, 6, []));
        Assert.Equal("{\"type\":\"pick_file\",\"list\":3,\"selection\":5,\"path\":\"src/a b.cs\"}", OutgoingProtocol.PickFile(3, 5, "src/a b.cs"));
        Assert.Equal("{\"type\":\"open_file\",\"path\":\"src/a.cs\",\"line\":12}", OutgoingProtocol.OpenFile("src/a.cs", 12));
        Assert.Equal("{\"type\":\"refresh\"}", OutgoingProtocol.Refresh());
        Assert.Equal("{\"type\":\"set_wrap\",\"wrap\":true}", OutgoingProtocol.SetWrap(true));
        Assert.Equal("{\"type\":\"closed\"}", OutgoingProtocol.Closed());
    }
}
