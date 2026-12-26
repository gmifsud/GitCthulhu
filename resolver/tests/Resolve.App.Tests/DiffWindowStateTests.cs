using Avalonia;
using Resolve.App.Shell;
using Resolve.Core.Diff;

namespace Resolve.App.Tests;

public sealed class DiffWindowStateTests : IDisposable
{
    private readonly string _directory = Directory.CreateTempSubdirectory("cthulhu-diff-state-").FullName;

    private string StatePath => Path.Join(_directory, "nested", "diff-window.json");

    public void Dispose() => Directory.Delete(_directory, recursive: true);

    private static readonly PixelRect[] OneScreen = [new PixelRect(0, 0, 1920, 1040)];

    [Fact]
    public void StateRoundTrips()
    {
        var state = new DiffWindowState(1500, 900, -20, 30, Maximised: true, FileListWidth: 333, Split: 0.3, Mode: DiffMode.Unified, CollapseUnchanged: false, Wrap: true, WrapShared: true);

        state.Save(StatePath);   // the folder is made when missing

        Assert.Equal(state, DiffWindowState.Load(StatePath));
        Assert.Equal(new DiffWindowState(), DiffWindowState.Load(Path.Join(_directory, "missing.json")));
    }

    [Fact]
    public void SavingToAnImpossiblePathIsSilent()
    {
        // A null character is no path at all: the path APIs throw ArgumentException, not an IO error.
        new DiffWindowState().Save(Path.Join(_directory, "bad\0name.json"));

        Assert.Empty(Directory.EnumerateFileSystemEntries(_directory));
    }

    [Fact]
    public void ABadStateFileMeansDefaults()
    {
        var defaults = new DiffWindowState();
        DiffWindowState Loaded(string json)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(StatePath)!);
            File.WriteAllText(StatePath, json);
            return DiffWindowState.Load(StatePath);
        }

        Assert.Equal(defaults, Loaded("{"));
        Assert.Equal(defaults, Loaded("[1, 2]"));
        Assert.Equal(defaults, Loaded("{\"width\":-5}"));
        // Field by field: the good fields stay.
        Assert.Equal(defaults with { Height = 700, Wrap = true }, Loaded("{\"width\":-5,\"height\":700,\"wrap\":true,\"unknown\":[1]}"));
        Assert.Equal(defaults, Loaded("{\"width\":399,\"height\":299}"));
        Assert.Equal(defaults, Loaded("{\"split\":7}"));
        Assert.Equal(defaults, Loaded("{\"split\":0.1,\"file_list_width\":50}"));
        Assert.Equal(defaults, Loaded("{\"width\":\"wide\",\"x\":1.5,\"y\":\"top\",\"maximised\":1,\"mode\":\"sideways\",\"collapse_unchanged\":null}"));
        Assert.Equal(defaults, Loaded("{\"width\":1e400,\"file_list_width\":1e999}"));

        // A place off every screen is dropped; the size stays.
        var offScreen = Loaded("{\"x\":99999,\"y\":99999,\"width\":900}");
        Assert.Equal(99999, offScreen.X);
        var checkedPlace = offScreen.OnScreen(OneScreen);
        Assert.Null(checkedPlace.X);
        Assert.Null(checkedPlace.Y);
        Assert.Equal(900, checkedPlace.Width);
    }

    [Fact]
    public void APlaceIsUsedOnlyIfItMeetsAScreen()
    {
        Assert.True(DiffWindowState.PlaceIsOnScreen(new PixelRect(100, 100, 800, 600), OneScreen));
        // Partly off the screen still meets it.
        Assert.True(DiffWindowState.PlaceIsOnScreen(new PixelRect(-700, -500, 800, 600), OneScreen));
        Assert.False(DiffWindowState.PlaceIsOnScreen(new PixelRect(-800, 100, 800, 600), OneScreen));
        Assert.False(DiffWindowState.PlaceIsOnScreen(new PixelRect(100, 100, 800, 600), []));
        // The second of two screens.
        Assert.True(DiffWindowState.PlaceIsOnScreen(new PixelRect(2000, 100, 800, 600), [.. OneScreen, new PixelRect(1920, 0, 1920, 1040)]));

        var state = new DiffWindowState(X: 100, Y: 100);
        Assert.Same(state, state.OnScreen(OneScreen));
        var unplaced = new DiffWindowState();
        Assert.Same(unplaced, unplaced.OnScreen([]));
    }

    [Fact]
    public void TheDefaultPathIsInLocalApplicationData()
    {
        Assert.EndsWith(Path.Join("CthulhuResolve", "diff-window.json"), DiffWindowState.DefaultPath, StringComparison.Ordinal);
        Assert.True(Path.IsPathFullyQualified(DiffWindowState.DefaultPath));
    }
}
