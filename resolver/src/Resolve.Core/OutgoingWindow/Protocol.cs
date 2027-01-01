using System.Text.Json;
using System.Text.Json.Serialization;
using Resolve.Core.DiffWindow;

namespace Resolve.Core.OutgoingWindow;

/// <summary>
/// Which commits count as outgoing: those the branch's upstream lacks (<see cref="Upstream"/>, with the upstream's
/// short <paramref name="Name"/>), or those on no remote branch at all (<see cref="NoRemote"/>, no name).
/// </summary>
public sealed record OutgoingBasis(string Kind, string? Name = null)
{
    public const string Upstream = "upstream";
    public const string NoRemote = "no_remote";
}

/// <summary>Which way the commits of a list would move: out with a push, or in with a pull.</summary>
public static class ReviewDirection
{
    public const string Outgoing = "outgoing";
    public const string Incoming = "incoming";
}

/// <summary>How the graph's lines cross one commit's row, in lanes counted from 0 at the left.</summary>
/// <param name="Node">The lane the commit's dot is on.</param>
/// <param name="Up">Lanes whose line comes from the row above and ends at the dot.</param>
/// <param name="Down">Lanes a line leaves the dot on, towards the row below.</param>
/// <param name="Through">Lanes whose line passes the row without touching the dot.</param>
public sealed record OutgoingLanes(int Node, IReadOnlyList<int> Up, IReadOnlyList<int> Down, IReadOnlyList<int> Through);

/// <summary>One row of the commit list; <paramref name="Time"/> is the author's date in seconds since the epoch.</summary>
public sealed record OutgoingRow(string Id, string Summary, string Author, long Time, bool Merge, OutgoingLanes Lanes);

/// <summary>
/// GitCthulhu to the Outgoing window. <c>List</c> numbers the list a message belongs to; <c>Selection</c> and
/// <c>Path</c> repeat what the window asked with, so it can drop a late answer.
/// </summary>
public abstract record ToOutgoing
{
    private ToOutgoing() { }

    /// <summary>
    /// A new list of commits, newest first. <paramref name="Lanes"/> is the widest row's count of lanes. An incoming
    /// list (<paramref name="Direction"/>) holds what a pull would bring: its basis names the upstream the commits are
    /// on, or is <see cref="OutgoingBasis.NoRemote"/> when the branch follows none or follows
    /// <paramref name="GoneUpstream"/>, which is no longer there. <paramref name="Ahead"/> counts the branch's own
    /// commits that the upstream lacks, and <paramref name="FetchedAt"/> is the last fetch in seconds since the epoch.
    /// </summary>
    public sealed record Outgoing(
        long List,
        string Repository,
        OutgoingBasis Basis,
        bool Cut,
        int Lanes,
        IReadOnlyList<OutgoingRow> Commits,
        string? Branch = null,
        string Direction = ReviewDirection.Outgoing,
        string? GoneUpstream = null,
        long Ahead = 0,
        long? FetchedAt = null) : ToOutgoing
    {
        public bool IsIncoming => Direction == ReviewDirection.Incoming;
    }

    /// <summary>The files of a selection, each once, sorted by path.</summary>
    public sealed record Files(
        long List,
        long Selection,
        [property: JsonPropertyName("files")] IReadOnlyList<WindowFile> Entries) : ToOutgoing;

    /// <summary>
    /// One file's comparison, as the diff window's <c>show</c>; every hunk's actions are empty. <paramref name="Note"/>
    /// is said above the code while the file is on show, and <paramref name="Marked"/> are the commits it is about.
    /// </summary>
    public sealed record Show(
        long List,
        long Selection,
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
        string? OldPath = null,
        string? CannotOpenReason = null,
        string? Note = null,
        IReadOnlyList<string>? Marked = null) : ToOutgoing
    {
        /// <summary>The file's status. Declared here because the name would otherwise mean the <see cref="ToOutgoing.Status"/> message.</summary>
        public new FileStatus Status { get; init; } = Status;
    }

    /// <summary>In place of the code: a binary file, one too large, a read that failed.</summary>
    public sealed record Placeholder(long List, long Selection, string Path, string Text) : ToOutgoing;

    /// <summary>
    /// The colours of the code of the <see cref="Show"/> for this list, selection and file, sent after it once they are
    /// worked out. Until it comes the window colours the code itself.
    /// </summary>
    public sealed record ShowColours(
        long List,
        long Selection,
        string Path,
        IReadOnlyList<string> Inks,
        IReadOnlyList<IReadOnlyList<int>> Left,
        IReadOnlyList<IReadOnlyList<int>> Right) : ToOutgoing
    {
        public CodeColours Code => new(Inks, Left, Right);
    }

    /// <summary>A line for the status bar.</summary>
    public sealed record Status(string Text) : ToOutgoing;

    /// <summary>As the diff window's settings.</summary>
    public sealed record Settings(
        int FontSize,
        string? FontFamily = null,
        IReadOnlyDictionary<string, string>? Colours = null,
        bool StaticScrollBars = true,
        int? UiSize = null,
        bool? Wrap = null,
        string? UiFont = null,
        WordLine? WordLine = null) : ToOutgoing;

    public sealed record Close : ToOutgoing;
}

/// <summary>
/// The JSON-lines protocol between GitCthulhu and the Outgoing window: one object per line, <c>"type"</c> first,
/// snake_case names. The Rust side (<c>core_domain/src/outgoing.rs</c>) is the reference.
/// </summary>
public static class OutgoingProtocol
{
    public const int Version = 2;

    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        RespectNullableAnnotations = true,
        RespectRequiredConstructorParameters = true,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.SnakeCaseLower) },
    };

    /// <summary>
    /// Reads one line from GitCthulhu. Returns null for an unknown or missing <c>type</c> and for a root that is not an
    /// object. Throws <see cref="FormatException"/> for malformed JSON, for a known type with a missing or null required
    /// field (null elements of its lists included), and for an unknown status, action, basis or direction.
    /// </summary>
    public static ToOutgoing? Parse(string line)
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
                "outgoing" => Checked(root.Deserialize<ToOutgoing.Outgoing>(Options)),
                "files" => Checked(root.Deserialize<ToOutgoing.Files>(Options)),
                "show" => Checked(root.Deserialize<ToOutgoing.Show>(Options)),
                "placeholder" => root.Deserialize<ToOutgoing.Placeholder>(Options),
                "colours" => CheckedColours(root.Deserialize<ToOutgoing.ShowColours>(Options)),
                "status" => root.Deserialize<ToOutgoing.Status>(Options),
                "settings" => root.Deserialize<ToOutgoing.Settings>(Options),
                "close" => new ToOutgoing.Close(),
                _ => null,
            };
        }
        catch (JsonException error)
        {
            throw new FormatException($"Not a protocol line: {error.Message}", error);
        }
    }

    // The serialiser does not look inside collections for null elements, nor know which bases there are.
    private static ToOutgoing.Outgoing Checked(ToOutgoing.Outgoing? list)
    {
        if (list is null || list.Commits.Any(commit => commit is null || commit.Lanes is null))
        {
            throw Null("an outgoing");
        }
        var known = list.Basis switch
        {
            { Kind: OutgoingBasis.Upstream, Name: not null } => true,
            { Kind: OutgoingBasis.NoRemote } => true,
            _ => false,
        };
        if (list.Direction is not (ReviewDirection.Outgoing or ReviewDirection.Incoming))
        {
            throw new FormatException("Not a protocol line: an outgoing has an unknown direction.");
        }
        return known ? list : throw new FormatException("Not a protocol line: an outgoing has an unknown basis.");
    }

    private static ToOutgoing.Files Checked(ToOutgoing.Files? files) =>
        files is null || files.Entries.Any(file => file is null) ? throw Null("a files") : files;

    private static ToOutgoing.Show Checked(ToOutgoing.Show? show) =>
        show is null || show.Hunks.Any(hunk => hunk is null) || (show.Marked?.Any(id => id is null) ?? false) ? throw Null("a show") : show;

    private static ToOutgoing.ShowColours CheckedColours(ToOutgoing.ShowColours? colours) =>
        colours is null || !colours.Code.IsWhole() ? throw Null("colours") : colours;

    private static FormatException Null(string what) => new($"Not a protocol line: {what} has a null where a value is required.");

    public static string Hello() => JsonSerializer.Serialize(new HelloLine("hello", Version), Options);

    /// <summary>The selection changed; <paramref name="selection"/> is the window's own count, one higher each time.</summary>
    public static string SelectCommits(long list, long selection, IReadOnlyList<string> ids)
    {
        ArgumentNullException.ThrowIfNull(ids);
        return JsonSerializer.Serialize(new SelectCommitsLine("select_commits", list, selection, ids), Options);
    }

    /// <summary>The user picked a file of the selection's tree.</summary>
    public static string PickFile(long list, long selection, string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        return JsonSerializer.Serialize(new PickFileLine("pick_file", list, selection, path), Options);
    }

    /// <summary>Asks for the working copy of <paramref name="path"/> in the user's editor; <paramref name="line"/> is 1-based.</summary>
    public static string OpenFile(string path, int line)
    {
        ArgumentNullException.ThrowIfNull(path);
        return JsonSerializer.Serialize(new OpenFileLine("open_file", path, line), Options);
    }

    /// <summary>Asks for the list to be read again.</summary>
    public static string Refresh() => JsonSerializer.Serialize(new BareLine("refresh"), Options);

    /// <summary>The user flipped Wrap in the window, which already wraps (or not) as <paramref name="wrap"/> says.</summary>
    public static string SetWrap(bool wrap) => JsonSerializer.Serialize(new SetWrapLine("set_wrap", wrap), Options);

    public static string Closed() => JsonSerializer.Serialize(new BareLine("closed"), Options);

    private sealed record HelloLine(string Type, int Protocol);

    private sealed record SelectCommitsLine(string Type, long List, long Selection, IReadOnlyList<string> Ids);

    private sealed record PickFileLine(string Type, long List, long Selection, string Path);

    private sealed record OpenFileLine(string Type, string Path, int Line);

    private sealed record SetWrapLine(string Type, bool Wrap);

    private sealed record BareLine(string Type);
}
