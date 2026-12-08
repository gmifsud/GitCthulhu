using Resolve.Core.DiffWindow;
using Resolve.Core.Merge;

namespace Resolve.Core.Tests;

public class DiffWindowProtocolTests
{
    // The exact line the Rust side writes for its `show()` test message.
    private const string RustShow =
        "{\"type\":\"show\",\"seq\":1,\"repository\":\"repo\",\"path\":\"a.txt\",\"left_label\":\"HEAD\",\"right_label\":\"Index\"," +
        "\"left_text\":\"one\\ntwo\\n\",\"right_text\":\"one\\n\"," +
        "\"hunks\":[{\"old_start\":1,\"old_lines\":2,\"new_start\":1,\"new_lines\":1,\"actions\":[\"unstage\"]}]," +
        "\"files\":[\"a.txt\"]}";

    [Fact]
    public void ParsesShow()
    {
        var show = Assert.IsType<ToWindow.Show>(Protocol.Parse(RustShow));
        Assert.Equal(1, show.Seq);
        Assert.Equal("repo", show.Repository);
        Assert.Equal("a.txt", show.Path);
        Assert.Equal("HEAD", show.LeftLabel);
        Assert.Equal("Index", show.RightLabel);
        Assert.Equal("one\ntwo\n", show.LeftText);
        Assert.Equal("one\n", show.RightText);
        var hunk = Assert.Single(show.Hunks);
        Assert.Equal((1, 2, 1, 1), (hunk.OldStart, hunk.OldLines, hunk.NewStart, hunk.NewLines));
        Assert.Equal([HunkAction.Unstage], hunk.Actions);
        Assert.Equal(["a.txt"], show.Files);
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
        Assert.Equal("{\"type\":\"pick_file\",\"seq\":5,\"path\":\"src/a.rs\"}", Protocol.PickFile(5, "src/a.rs"));
        Assert.Equal("{\"type\":\"hello\",\"protocol\":1}", Protocol.Hello());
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
        var line = "{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\"," +
            "\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[null],\"files\":[]}";
        Assert.Throws<FormatException>(() => Protocol.Parse(line));
    }

    [Theory]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\",\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[],\"files\":null}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\",\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\",\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":null}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\",\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[{\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":[]}],\"files\":[]}")]
    [InlineData("{\"type\":\"show\",\"seq\":1,\"repository\":\"r\",\"path\":\"a\",\"left_label\":\"l\",\"right_label\":\"r\",\"left_text\":\"\",\"right_text\":\"\",\"hunks\":[{\"old_start\":1,\"old_lines\":1,\"new_start\":1,\"new_lines\":1,\"actions\":[\"explode\"]}],\"files\":[]}")]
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
