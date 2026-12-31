using System.Text.Json;
using System.Text.Json.Serialization;
using Avalonia;
using Resolve.App.Diff;
using Resolve.Core.Diff;
using Resolve.Core.Persistence;

namespace Resolve.App.Shell;

/// <summary>
/// What the Outgoing window remembers between runs: its size and place, its three splits (the left column's width, the
/// commit list's height, the code's split) and the view's choices (mode, collapse, wrap). A JSON file of snake_case
/// names beside the diff window's; <see cref="Load"/> never fails, and takes each field on its own.
/// </summary>
public sealed record OutgoingWindowState(
    double Width = 1300,
    double Height = 800,
    int? X = null,
    int? Y = null,
    bool Maximised = false,
    double LeftWidth = 320,
    double CommitsHeight = 240,
    double Split = 0.5,
    DiffMode Mode = DiffMode.SideBySide,
    bool CollapseUnchanged = true,
    bool Wrap = false,
    bool WrapShared = false)
{
    // WrapShared: GitCthulhu has said its wrap setting to this window before, so Wrap is that setting as it was last
    // said, not a choice of this window's own (see SharedWrap).

    /// <summary>The smallest window size worth restoring; anything smaller was not a real size.</summary>
    public const double MinWidth = 500, MinHeight = 320;

    /// <summary>The left column's minimum width, and the least height of the commit list and of the tree under it.</summary>
    public const double MinLeftWidth = 160, MinCommitsHeight = 60;

    private const string FileName = "outgoing-window.json";

    private static readonly JsonNamingPolicy Names = JsonNamingPolicy.SnakeCaseLower;

    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = Names,
        WriteIndented = true,
        Converters = { new JsonStringEnumConverter(Names) },
    };

    private const string IncomingFileName = "incoming-window.json";

    /// <summary>Where the Incoming window keeps its state: <c>incoming-window.json</c> beside the Outgoing window's <paramref name="outgoingPath"/>.</summary>
    public static string IncomingPath(string outgoingPath) => Path.Join(Path.GetDirectoryName(outgoingPath), IncomingFileName);

    /// <summary><c>outgoing-window.json</c> in the folder of the diff window's state.</summary>
    public static string DefaultPath => Path.Join(Path.GetDirectoryName(DiffWindowState.DefaultPath), FileName);

    /// <summary>
    /// The state at <paramref name="path"/>: defaults for a missing or unreadable file or one that is not a JSON object;
    /// otherwise each field read on its own, a missing, wrong-typed or out-of-range one taking its default. Never throws.
    /// </summary>
    public static OutgoingWindowState Load(string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        var defaults = new OutgoingWindowState();
        try
        {
            using var document = JsonDocument.Parse(File.ReadAllBytes(path));
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return defaults;
            }

            return new OutgoingWindowState(
                Number(root, nameof(Width), MinWidth, double.MaxValue) ?? defaults.Width,
                Number(root, nameof(Height), MinHeight, double.MaxValue) ?? defaults.Height,
                Whole(root, nameof(X)),
                Whole(root, nameof(Y)),
                Flag(root, nameof(Maximised)) ?? defaults.Maximised,
                Number(root, nameof(LeftWidth), MinLeftWidth, double.MaxValue) ?? defaults.LeftWidth,
                Number(root, nameof(CommitsHeight), MinCommitsHeight, double.MaxValue) ?? defaults.CommitsHeight,
                Number(root, nameof(Split), DiffView.MinSplit, DiffView.MaxSplit) ?? defaults.Split,
                ModeOf(root) ?? defaults.Mode,
                Flag(root, nameof(CollapseUnchanged)) ?? defaults.CollapseUnchanged,
                Flag(root, nameof(Wrap)) ?? defaults.Wrap,
                Flag(root, nameof(WrapShared)) ?? defaults.WrapShared);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException or NotSupportedException or ArgumentException)
        {
            return defaults;
        }
    }

    /// <summary>Writes the state to <paramref name="path"/> atomically, making its folder; a failure leaves the old file and is ignored.</summary>
    public void Save(string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
            var bytes = JsonSerializer.SerializeToUtf8Bytes(this, Options);
            _ = new AtomicFileWriter().Save(path, bytes, FileFingerprint.Capture(path), backupDirectory: null);
        }
#pragma warning disable CA1031 // Remembering the window is a convenience: whatever fails, nothing to report.
        catch (Exception)
#pragma warning restore CA1031
        {
        }
    }

    /// <summary>This state, without its place when the saved rectangle meets none of <paramref name="workingAreas"/>.</summary>
    public OutgoingWindowState OnScreen(IEnumerable<PixelRect> workingAreas)
    {
        if (X is not int x || Y is not int y)
        {
            return this;
        }
        var place = new PixelRect(x, y, (int)Math.Ceiling(Width), (int)Math.Ceiling(Height));
        return DiffWindowState.PlaceIsOnScreen(place, workingAreas) ? this : this with { X = null, Y = null };
    }

    private static bool TryField(JsonElement root, string name, out JsonElement value) =>
        root.TryGetProperty(Names.ConvertName(name), out value);

    private static double? Number(JsonElement root, string name, double min, double max) =>
        TryField(root, name, out var value) && value.ValueKind == JsonValueKind.Number && value.TryGetDouble(out var number)
            && double.IsFinite(number) && number >= min && number <= max
            ? number
            : null;

    private static int? Whole(JsonElement root, string name) =>
        TryField(root, name, out var value) && value.ValueKind == JsonValueKind.Number && value.TryGetInt32(out var number) ? number : null;

    private static bool? Flag(JsonElement root, string name) =>
        TryField(root, name, out var value) && value.ValueKind is JsonValueKind.True or JsonValueKind.False ? value.GetBoolean() : null;

    private static DiffMode? ModeOf(JsonElement root)
    {
        if (!TryField(root, nameof(Mode), out var value) || value.ValueKind != JsonValueKind.String)
        {
            return null;
        }
        var text = value.GetString();
        return Enum.GetValues<DiffMode>().Cast<DiffMode?>().FirstOrDefault(mode => Names.ConvertName(mode.ToString()!) == text);
    }
}
