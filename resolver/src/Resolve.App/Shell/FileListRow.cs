using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// One file in the diff window's list: its status letter, its name, then its folder dimmed and cut from the front so
/// the end of the path stays; the tool tip gives the whole path, and where a renamed file was.
/// </summary>
internal sealed class FileListRow : DockPanel
{
    private const double FolderOpacity = 0.6;

    public FileListRow(WindowFile file)
    {
        ArgumentNullException.ThrowIfNull(file);
        var (name, folder) = Split(file.Path);
        StatusText = new TextBlock
        {
            Text = Letter(file.Status),
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(Ink(file.Status)),
            FontWeight = FontWeight.Bold,
            // At least a letter of the default size: a larger one takes what it needs.
            MinWidth = 14,
            // A bold "M" fills the letter's width: without a gap it runs into the name.
            Margin = new Thickness(0, 0, 4, 0),
            VerticalAlignment = VerticalAlignment.Center,
        };
        NameText = new TextBlock
        {
            Text = name,
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        FolderText = new TextBlock
        {
            Text = folder,
            [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
            Opacity = FolderOpacity,
            Margin = new Thickness(6, 0, 0, 0),
            // Leading, not Prefix: Prefix keeps the start and cuts the end, the part next to the name.
            TextTrimming = TextTrimming.LeadingCharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        SetDock(StatusText, Dock.Left);
        SetDock(NameText, Dock.Left);
        Children.Add(StatusText);
        Children.Add(NameText);
        Children.Add(FolderText);
        ToolTip.SetTip(this, file.OldPath is { } old ? $"{file.Path}\nrenamed from {old}" : file.Path);
    }

    internal TextBlock StatusText { get; }

    internal TextBlock NameText { get; }

    internal TextBlock FolderText { get; }

    /// <summary>The last segment of <paramref name="path"/> and the folder before it, at either separator: "a/b/C.cs" gives ("C.cs", "a/b").</summary>
    internal static (string Name, string Folder) Split(string path)
    {
        ArgumentNullException.ThrowIfNull(path);
        var cut = path.LastIndexOfAny(['/', '\\']);
        return cut < 0 ? (path, string.Empty) : (path[(cut + 1)..], path[..cut]);
    }

    /// <summary>The status as one letter, for where there is room for no more.</summary>
    internal static string Letter(FileStatus status) => status switch
    {
        FileStatus.Added => "A",
        FileStatus.Modified => "M",
        FileStatus.Deleted => "D",
        FileStatus.Renamed => "R",
        FileStatus.Untracked => "U",
        FileStatus.Conflicted => "!",
        _ => "?",
    };

    /// <summary>The status in a word, for where there is room for one.</summary>
    internal static string Word(FileStatus status) => status switch
    {
        FileStatus.Added => "Added",
        FileStatus.Modified => "Modified",
        FileStatus.Deleted => "Deleted",
        FileStatus.Renamed => "Renamed",
        FileStatus.Untracked => "Untracked",
        FileStatus.Conflicted => "Conflicted",
        _ => "Unknown",
    };

    /// <summary>The change marks' inks: new files green, changed ones blue, deleted ones grey; a conflict in the text colour.</summary>
    internal static string Ink(FileStatus status) => status switch
    {
        FileStatus.Added or FileStatus.Untracked => nameof(DiffPalette.AddedMark),
        FileStatus.Modified or FileStatus.Renamed => nameof(DiffPalette.ChangedMark),
        FileStatus.Deleted => nameof(DiffPalette.RemovedMark),
        _ => nameof(DiffPalette.Text),
    };
}
