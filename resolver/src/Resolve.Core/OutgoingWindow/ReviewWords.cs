namespace Resolve.Core.OutgoingWindow;

/// <summary>
/// What the window says about the list on show, in words: its title, its count, what stands in for an empty list
/// and the note of a branch that has diverged. One place for both directions, with no window needed to test it.
/// </summary>
public static class ReviewWords
{
    public const string Outgoing = "Outgoing";
    public const string Incoming = "Incoming";

    /// <summary>"Outgoing" or "Incoming"; "Outgoing" before any list has come.</summary>
    public static string Name(ToOutgoing.Outgoing? list) => list is { IsIncoming: true } ? Incoming : Outgoing;

    /// <summary>"Outgoing · Backend · main  →  origin/main", or "Incoming · Backend · main  ←  origin/main".</summary>
    public static string Title(ToOutgoing.Outgoing list, string branch)
    {
        ArgumentNullException.ThrowIfNull(list);
        var start = $"{Name(list)} · {list.Repository} · {branch}";
        if (!list.IsIncoming)
        {
            return list.Basis.Kind == OutgoingBasis.Upstream ? $"{start}  →  {list.Basis.Name}" : $"{start} · on no remote";
        }
        if (list.Basis.Kind == OutgoingBasis.Upstream)
        {
            return $"{start}  ←  {list.Basis.Name}";
        }
        return list.GoneUpstream is { } gone ? $"{start} · {gone} is gone" : $"{start} · follows no remote branch";
    }

    /// <summary>"3 commits", with "list cut at 3" when it was; an incoming list adds how long ago it was fetched.</summary>
    public static string Count(ToOutgoing.Outgoing list, DateTimeOffset now)
    {
        ArgumentNullException.ThrowIfNull(list);
        var count = list.Commits.Count;
        var commits = count == 1 ? "1 commit" : $"{count} commits";
        var text = list.Cut ? $"{commits} · list cut at {count}" : commits;
        if (!list.IsIncoming || list.Basis.Kind != OutgoingBasis.Upstream)
        {
            return text;
        }
        return list.FetchedAt is { } at ? $"{text} · fetched {Ago(at, now, false)}" : $"{text} · last fetch not known";
    }

    /// <summary>In place of the panes when the list is empty: what there is none of, and why.</summary>
    public static string Nothing(ToOutgoing.Outgoing list, string branch, DateTimeOffset now)
    {
        ArgumentNullException.ThrowIfNull(list);
        if (!list.IsIncoming)
        {
            return list.Basis.Kind == OutgoingBasis.Upstream
                ? $"Nothing outgoing: {branch} is level with {list.Basis.Name}"
                : $"Nothing outgoing: {branch} has no commits that are on no remote";
        }
        if (list.Basis.Kind == OutgoingBasis.Upstream)
        {
            var when = list.FetchedAt is { } at ? $" ({Ago(at, now, true)})" : string.Empty;
            return $"Nothing incoming: {branch} has everything {list.Basis.Name} had at the last fetch{when}";
        }
        return list.GoneUpstream is { } gone
            ? $"Nothing incoming: {branch} follows {gone}, which is no longer on the remote"
            : $"Nothing incoming: {branch} follows no remote branch, so nothing can come in";
    }

    /// <summary>For an incoming list of a branch with commits of its own: a pull will not just move it forward. Null otherwise.</summary>
    public static string? Diverged(ToOutgoing.Outgoing list, string branch)
    {
        ArgumentNullException.ThrowIfNull(list);
        if (!list.IsIncoming || list.Ahead <= 0 || list.Basis.Kind != OutgoingBasis.Upstream || list.Commits.Count == 0)
        {
            return null;
        }
        var own = list.Ahead == 1 ? "1 commit" : $"{list.Ahead} commits";
        return $"{branch} also has {own} that {list.Basis.Name} lacks: a pull will merge or rebase";
    }

    /// <summary>What Refresh does, said in its tip: an incoming list is read again, and nothing is fetched.</summary>
    public static string RefreshTip(ToOutgoing.Outgoing? list) => list is { IsIncoming: true }
        ? "Read the incoming commits again (this does not fetch)"
        : "Read the outgoing commits again";

    /// <summary>"12 min ago", or "12 minutes ago" in a sentence; a time ahead of the clock is "just now".</summary>
    public static string Ago(long at, DateTimeOffset now, bool sentence)
    {
        var seconds = Math.Max(0, now.ToUnixTimeSeconds() - at);
        if (seconds < 60)
        {
            return "just now";
        }
        var (count, unit, shortUnit) = seconds switch
        {
            < 3600 => (seconds / 60, "minute", "min"),
            < 86400 => (seconds / 3600, "hour", "h"),
            _ => (seconds / 86400, "day", "day"),
        };
        if (sentence || shortUnit == "day")
        {
            return count == 1 ? $"1 {unit} ago" : $"{count} {unit}s ago";
        }
        return $"{count} {shortUnit} ago";
    }
}
