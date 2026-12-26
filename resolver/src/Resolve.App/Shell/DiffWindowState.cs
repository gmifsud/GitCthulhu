using System.Text.Json;
using System.Text.Json.Serialization;
using Avalonia;
using Resolve.App.Diff;
using Resolve.Core.Diff;
using Resolve.Core.Persistence;

namespace Resolve.App.Shell;

/// <summary>
/// What the diff window remembers between runs: its size and place, the file list's width, the split, and the view's
/// choices (mode, collapse, wrap). A JSON file of snake_case names;
/// <see cref="Load"/> never fails, and takes each field on its own.
/// </summary>
public sealed record DiffWindowState(
    double Width = 1200,
    double Height = 800,
    int? X = null,
    int? Y = null,
    bool Maximised = false,
    double FileListWidth = 260,
    double Split = 0.5,
    DiffMode Mode = DiffMode.SideBySide,
    bool CollapseUnchanged = true,
    bool Wrap = false,
    bool WrapShared = false)
{
    // WrapShared: GitCthulhu has said its wrap setting to this window before, so Wrap is that setting as it was last
    // said, not a choice of this window's own (see SharedWrap).

    /// <summary>The smallest window size worth restoring; anything smaller was not a real size.</summary>
    public const double MinWidth = 470, MinHeight = 300;

    /// <summary>The file list's minimum width, which its column keeps too.</summary>
    public const double MinFileListWidth = 120;

    private const string AppFolder = "CthulhuResolve";
    private const string FileName = "diff-window.json";

    private static readonly JsonNamingPolicy Names = JsonNamingPolicy.SnakeCaseLower;

    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = Names,
        WriteIndented = true,
        Converters = { new JsonStringEnumConverter(Names) },
    };

    /// <summary><c>{LocalApplicationData}/CthulhuResolve/diff-window.json</c>; the temp folder stands in when there is none.</summary>
    public static string DefaultPath
    {
        get
        {
            var data = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            var root = string.IsNullOrEmpty(data) || !Path.IsPathFullyQualified(data) ? Path.GetTempPath() : data;
            return Path.Join(root, AppFolder, FileName);
        }
    }

    /// <summary>
    /// The state at <paramref name="path"/>: defaults for a missing or unreadable file or one that is not a JSON object;
    /// otherwise each field read on its own, a missing, wrong-typed or out-of-range one taking its default. Never throws.
    /// </summary>
    public static DiffWindowState Load(string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        var defaults = new DiffWindowState();
        try
        {
            using var document = JsonDocument.Parse(File.ReadAllBytes(path));
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return defaults;
            }

            return new DiffWindowState(
                Number(root, nameof(Width), MinWidth, double.MaxValue) ?? defaults.Width,
                Number(root, nameof(Height), MinHeight, double.MaxValue) ?? defaults.Height,
                Whole(root, nameof(X)),
                Whole(root, nameof(Y)),
                Flag(root, nameof(Maximised)) ?? defaults.Maximised,
                Number(root, nameof(FileListWidth), MinFileListWidth, double.MaxValue) ?? defaults.FileListWidth,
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
    public DiffWindowState OnScreen(IEnumerable<PixelRect> workingAreas)
    {
        if (X is not int x || Y is not int y)
        {
            return this;
        }
        var place = new PixelRect(x, y, (int)Math.Ceiling(Width), (int)Math.Ceiling(Height));
        return PlaceIsOnScreen(place, workingAreas) ? this : this with { X = null, Y = null };
    }

    /// <summary>Whether a window at <paramref name="place"/> would show on any of <paramref name="workingAreas"/>.</summary>
    public static bool PlaceIsOnScreen(PixelRect place, IEnumerable<PixelRect> workingAreas)
    {
        ArgumentNullException.ThrowIfNull(workingAreas);
        return workingAreas.Any(area => area.Intersects(place));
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
