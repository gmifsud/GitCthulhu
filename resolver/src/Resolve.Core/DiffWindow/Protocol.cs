using System.Text.Json;
using System.Text.Json.Serialization;
using Resolve.Core.Merge;

namespace Resolve.Core.DiffWindow;

/// <summary>What a hunk's buttons can do. Serialised as snake_case strings.</summary>
public enum HunkAction
{
    Stage,
    Unstage,
    Discard,
}

/// <summary>How a file in the window differs. Serialised as snake_case strings.</summary>
public enum FileStatus
{
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// <summary>One entry of the window's file list; <paramref name="OldPath"/> is where a renamed file was (left out of the line when there is none).</summary>
public sealed record WindowFile(string Path, FileStatus Status, string? OldPath = null);

/// <summary>One hunk of the diff on show, with the 1-based ranges from its <c>@@</c> header.</summary>
public sealed record WindowHunk(int OldStart, int OldLines, int NewStart, int NewLines, IReadOnlyList<HunkAction> Actions);

/// <summary>Changed lines of a hunk, by their 1-based numbers in the old text and in the new one.</summary>
public sealed record LineChoice(IReadOnlyList<int> Old, IReadOnlyList<int> New);

/// <summary>
/// The colours of the code on both sides of a comparison, as GitCthulhu's own panes draw it. A line is its runs flat,
/// three numbers each: the run's first character in the line, how many it covers, and which of <paramref name="Inks"/>
/// it is. The inks are the wire names of the syntax colours in a settings' <c>colours</c> (<c>keyword</c>).
/// </summary>
/// <summary>
/// The line under changed text, as chosen under GitCthulhu's Settings: how thick, whether whole, dashed or dotted, and
/// how much of the change's colour it has. Its colour is not a choice. A part not said is as it was before the line
/// could be chosen: two pixels, whole, all of the colour. The Rust side is <c>WordLine</c> in <c>core_domain/src/look.rs</c>.
/// </summary>
/// <param name="Width">In pixels; drawn within 1 to 3 (<see cref="Thickness"/>).</param>
/// <param name="Style"><c>dashed</c> or <c>dotted</c>; anything else, <c>solid</c> and null too, is a whole line.</param>
/// <param name="Strength">In hundredths; 0 is no line.</param>
public sealed record WordLine(int Width = 2, string? Style = null, int Strength = 100)
{
    public static WordLine Plain { get; } = new();

    public int Thickness => Math.Clamp(Width, 1, 3);

    /// <summary>From 0, no line, to 1.</summary>
    public double Opacity => Math.Clamp(Strength, 0, 100) / 100.0;

    /// <summary>How long each mark is and how far it is to the next, as GitCthulhu's own Diff pane has them; null for a whole line.</summary>
    public (double On, double Off)? Marks => Style switch
    {
        "dashed" => (Thickness * 3, Thickness * 2),
        "dotted" => (Thickness, Thickness * 2),
        _ => null,
    };
}

public sealed record CodeColours(
    IReadOnlyList<string> Inks,
    IReadOnlyList<IReadOnlyList<int>> Left,
    IReadOnlyList<IReadOnlyList<int>> Right)
{
    /// <summary>False when a list or one of its elements is null, which the serialiser does not look for.</summary>
    internal bool IsWhole() =>
        Inks is not null && Left is not null && Right is not null
        && Inks.All(ink => ink is not null) && Left.All(line => line is not null) && Right.All(line => line is not null);
}

/// <summary>
/// GitCthulhu to the window. In a <see cref="Show"/>, an absent side (<c>LeftAbsent</c>, <c>RightAbsent</c>) is a version
/// that does not exist, such as the left of an added file; its text is empty. A show's <c>OldPath</c> (where a renamed
/// file was) may be left out of the line, as in <see cref="WindowFile"/>; it is last only because a C# default must be.
/// A side's revision is its version's short name (<c>e810867^</c>, <c>Index</c>); its branch is left out when none is
/// known to hold it. <c>CannotOpenReason</c> says why <c>CanOpen</c> is false.
/// </summary>
public abstract record ToWindow
{
    private ToWindow() { }

    public sealed record Show(
        long Seq,
        string Repository,
        string Path,
        FileStatus Status,
        string LeftRevision,
        string RightRevision,
        bool CanOpen,
        string LeftText,
        string RightText,
        bool LeftAbsent,
        bool RightAbsent,
        IReadOnlyList<WindowHunk> Hunks,
        IReadOnlyList<WindowFile> Files,
        string? OldPath = null,
        string? LeftBranch = null,
        string? RightBranch = null,
        string? CannotOpenReason = null) : ToWindow
    {
        /// <summary>The file's status. Declared here because the name would otherwise mean the <see cref="ToWindow.Status"/> message.</summary>
        public new FileStatus Status { get; init; } = Status;
    }

    public sealed record Placeholder(long Seq, string Text) : ToWindow;

    public sealed record Status(long Seq, string Text) : ToWindow;

    /// <summary>
    /// The colours of the code of the <see cref="Show"/> numbered <paramref name="Seq"/>, sent after it once they are
    /// worked out. Until it comes the window colours the code itself.
    /// </summary>
    public sealed record ShowColours(
        long Seq,
        IReadOnlyList<string> Inks,
        IReadOnlyList<IReadOnlyList<int>> Left,
        IReadOnlyList<IReadOnlyList<int>> Right) : ToWindow
    {
        public CodeColours Code => new(Inks, Left, Right);
    }

    /// <summary>The user's choices for the window, sent after it starts and whenever one changes; no <c>seq</c>, as it is not about the diff on show.</summary>
    /// <param name="FontSize">The size of the text.</param>
    /// <param name="FontFamily">An installed font for the text; null or empty for the window's own.</param>
    /// <param name="Colours">The theme's colours as #rrggbb by name; null for the window's own dark ones.</param>
    /// <param name="StaticScrollBars">Whether the code's scroll bars stay on show; they do when it is not said.</param>
    /// <param name="UiSize">The size of everything that is not code; null or 0 (a GitCthulhu of before it) for the window's own.</param>
    /// <param name="Wrap">Whether long lines of code wrap; null (a GitCthulhu of before it) leaves the choice to the window.</param>
    /// <param name="UiFont">An installed font for everything that is not code; null or empty for the window's own.</param>
    /// <param name="WordLine">The line under changed text; null (not said) for the one of before it could be chosen.</param>
    public sealed record Settings(
        int FontSize,
        string? FontFamily = null,
        IReadOnlyDictionary<string, string>? Colours = null,
        bool StaticScrollBars = true,
        int? UiSize = null,
        bool? Wrap = null,
        string? UiFont = null,
        WordLine? WordLine = null) : ToWindow;

    public sealed record Close : ToWindow;
}

/// <summary>
/// The JSON-lines protocol between GitCthulhu and the diff window: one object per line, <c>"type"</c> first,
/// snake_case names. The Rust side (<c>core_domain/src/diff_window.rs</c>) is the reference.
/// </summary>
public static class Protocol
{
    public const int Version = 4;

    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        RespectNullableAnnotations = true,
        RespectRequiredConstructorParameters = true,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.SnakeCaseLower) },
    };

    /// <summary>
    /// Reads one line from GitCthulhu. Returns null for an unknown or missing <c>type</c> and for a root that is not an object.
    /// Throws <see cref="FormatException"/> for malformed JSON, for a known type with a missing or null required field
    /// (including null elements in <c>hunks</c>, <c>actions</c> and <c>files</c>), and for an unknown action or status string.
    /// </summary>
    public static ToWindow? Parse(string line)
    {
        ArgumentNullException.ThrowIfNull(line);
        try
        {
            using var document = JsonDocument.Parse(line);
            if (document.RootElement.ValueKind != JsonValueKind.Object
                || !document.RootElement.TryGetProperty("type", out var type)
                || type.ValueKind != JsonValueKind.String)
            {
                return null;
            }

            var root = document.RootElement;
            return type.GetString() switch
            {
                "show" => CheckedShow(root.Deserialize<ToWindow.Show>(Options)),
                "placeholder" => root.Deserialize<ToWindow.Placeholder>(Options),
                "status" => root.Deserialize<ToWindow.Status>(Options),
                "colours" => CheckedColours(root.Deserialize<ToWindow.ShowColours>(Options)),
                "settings" => root.Deserialize<ToWindow.Settings>(Options),
                "close" => new ToWindow.Close(),
                _ => null,
            };
        }
        catch (JsonException error)
        {
            throw new FormatException($"Not a protocol line: {error.Message}", error);
        }
    }

    // The serialiser does not look inside collections for null elements, so check them here.
    private static ToWindow.Show CheckedShow(ToWindow.Show? show)
    {
        if (show is null || show.Hunks.Any(hunk => hunk is null) || show.Files.Any(file => file is null))
        {
            throw new FormatException("Not a protocol line: a show has a null where a value is required.");
        }

        return show;
    }

    private static ToWindow.ShowColours CheckedColours(ToWindow.ShowColours? colours)
    {
        if (colours is null || !colours.Code.IsWhole())
        {
            throw new FormatException("Not a protocol line: colours have a null where a value is required.");
        }

        return colours;
    }

    public static string Hello() => JsonSerializer.Serialize(new HelloLine("hello", Version), Options);

    /// <summary>Asks for the action on a hunk, or only on <paramref name="lines"/> of it.</summary>
    public static string Request(long seq, int hunk, HunkAction action, LineChoice? lines = null) =>
        JsonSerializer.Serialize(new RequestLine("request", seq, hunk, action, lines), Options);

    public static string PickFile(long seq, string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        return JsonSerializer.Serialize(new PickFileLine("pick_file", seq, path), Options);
    }

    /// <summary>Asks for the working copy of the file on show in the user's editor; <paramref name="line"/> is 1-based.</summary>
    public static string OpenFile(long seq, string path, int line)
    {
        ArgumentNullException.ThrowIfNull(path);
        return JsonSerializer.Serialize(new OpenFileLine("open_file", seq, path, line), Options);
    }

    public static string Closed() => JsonSerializer.Serialize(new ClosedLine("closed"), Options);

    /// <summary>The user flipped Wrap in the window, which already wraps (or not) as <paramref name="wrap"/> says.</summary>
    public static string SetWrap(bool wrap) => JsonSerializer.Serialize(new SetWrapLine("set_wrap", wrap), Options);

    /// <summary>
    /// The aligned blocks of a diff: per hunk, its line range on the left (<c>Side</c>) and on the right (<c>Result</c>),
    /// 0-based and half-open. A count of 0 puts the hunk after line <c>start</c>, so the range is empty there.
    /// </summary>
    public static IReadOnlyList<(LineRange Side, LineRange Result)> Blocks(IReadOnlyList<WindowHunk> hunks)
    {
        ArgumentNullException.ThrowIfNull(hunks);
        return [.. hunks.Select(hunk => (Range(hunk.OldStart, hunk.OldLines), Range(hunk.NewStart, hunk.NewLines)))];
    }

    private static LineRange Range(int start, int count) =>
        count == 0 ? new LineRange(start, start) : new LineRange(start - 1, start - 1 + count);

    private sealed record HelloLine(string Type, int Protocol);

    private sealed record RequestLine(
        string Type,
        long Seq,
        int Hunk,
        HunkAction Action,
        [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] LineChoice? Lines);

    private sealed record PickFileLine(string Type, long Seq, string Path);

    private sealed record OpenFileLine(string Type, long Seq, string Path, int Line);

    private sealed record ClosedLine(string Type);

    private sealed record SetWrapLine(string Type, bool Wrap);
}
