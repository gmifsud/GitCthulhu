using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Styling;
using Resolve.App.Editor;
using Resolve.Core.DiffWindow;
using Resolve.Core.OutgoingWindow;

namespace Resolve.App.Shell;

/// <summary>
/// The files of the selected commits as one tree of folders: a status letter before each file, a count after a folded
/// folder. Picking a file asks GitCthulhu for its comparison. A folder folded stays folded when the tree is rebuilt.
/// </summary>
public sealed partial class OutgoingWindow
{
    /// <summary>The top of the tree on show.</summary>
    private List<FileTreeNode> _tree = [];
    /// <summary>The tree's item for each file, by path.</summary>
    private readonly Dictionary<string, TreeViewItem> _fileItems = new(StringComparer.Ordinal);
    /// <summary>The folders the user folded, by path: all others are open.</summary>
    private readonly HashSet<string> _folded = new(StringComparer.Ordinal);
    /// <summary>The file asked for last; an answer about another is late.</summary>
    private string? _pickedPath;

    /// <summary>The files of the selected commits; an item's <c>Tag</c> is its <see cref="FileTreeNode"/>.</summary>
    internal TreeView FileTree { get; }

    /// <summary>The path of the file asked for last, or null.</summary>
    internal string? PickedPath => _pickedPath;

    /// <summary>Every file of the tree in the order it shows them, whatever is folded.</summary>
    internal IReadOnlyList<string> FileOrder => [.. Shell.FileTree.Files(_tree).Select(node => node.Path)];

    private TreeView CreateFileTree()
    {
        var tree = new TreeView
        {
            SelectionMode = SelectionMode.Single,
            [!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.FileList)),
        };
        tree.Resources["TreeViewItemMinHeight"] = 24.0;
        // Over the theme's accent, in every state of a selected item, as the commit list's rows.
        tree.Styles.Add(new Style(x => x.OfType<TreeViewItem>().Class(":selected").Template().OfType<Border>().Name("PART_LayoutRoot"))
        {
            Setters = { new Setter(Border.BackgroundProperty, DiffPalette.Shown(nameof(DiffPalette.Selection))) },
        });
        tree.SelectionChanged += OnFilePicked;
        return tree;
    }

    /// <summary>
    /// The files of the current selection arrived. The tree is rebuilt; the picked file stays picked if it is still
    /// there, else the first is; then its comparison is asked for, as the selection it is made of is new.
    /// </summary>
    private void OnFiles(IReadOnlyList<WindowFile> files)
    {
        ShowFiles(files);
        var order = FileOrder;
        var path = _pickedPath is { } picked && _fileItems.ContainsKey(picked) ? picked : order.Count > 0 ? order[0] : null;
        if (path is null)
        {
            _pickedPath = null;
            _show = null;
            SetMarked([]);
            ShowPlaceholder(CommitList.SelectedItems is { Count: > 0 } ? "The selected commits change no files" : "Select a commit to see its files");
            UpdateToolbar();
            return;
        }
        Pick(path);
    }

    /// <summary>Rebuilds the tree for <paramref name="files"/>, with nothing selected.</summary>
    private void ShowFiles(IReadOnlyList<WindowFile> files)
    {
        _selecting = true;
        try
        {
            _tree = Shell.FileTree.Build(files);
            _fileItems.Clear();
            FileTree.Items.Clear();
            foreach (var node in _tree)
            {
                FileTree.Items.Add(ItemFor(node));
            }
        }
        finally
        {
            _selecting = false;
        }
    }

    private TreeViewItem ItemFor(FileTreeNode node)
    {
        var item = new TreeViewItem { Tag = node };
        if (node.File is { } file)
        {
            item.Header = new TreeFileRow(file, node.Name);
            _fileItems[node.Path] = item;
            return item;
        }
        var row = new TreeFolderRow(node);
        item.Header = row;
        item.IsExpanded = !_folded.Contains(node.Path);
        row.ShowCount(!item.IsExpanded);
        foreach (var child in node.Children)
        {
            item.Items.Add(ItemFor(child));
        }
        item.PropertyChanged += (_, e) =>
        {
            if (e.Property != TreeViewItem.IsExpandedProperty)
            {
                return;
            }
            if (item.IsExpanded)
            {
                _folded.Remove(node.Path);
            }
            else
            {
                _folded.Add(node.Path);
            }
            row.ShowCount(!item.IsExpanded);
        };
        return item;
    }

    /// <summary>Selects the file at <paramref name="path"/> in the tree, opening the folders over it, and asks for its comparison.</summary>
    private void Pick(string path)
    {
        if (!_fileItems.TryGetValue(path, out var item) || _outgoing is not { } outgoing)
        {
            return;
        }
        _selecting = true;
        try
        {
            for (var parent = item.Parent as TreeViewItem; parent is not null; parent = parent.Parent as TreeViewItem)
            {
                parent.IsExpanded = true;
            }
            FileTree.SelectedItem = item;
        }
        finally
        {
            _selecting = false;
        }
        _pickedPath = path;
        _link.Send(OutgoingProtocol.PickFile(outgoing.List, _selection, path));
        UpdateToolbar();
    }

    /// <summary>The user picked something in the tree: a file is asked for; a folder is not a pick.</summary>
    private void OnFilePicked(object? sender, SelectionChangedEventArgs e)
    {
        if (_selecting || _closed || (FileTree.SelectedItem as TreeViewItem)?.Tag is not FileTreeNode { File: not null } node || node.Path == _pickedPath)
        {
            return;
        }
        ActedAgain();
        Pick(node.Path);
    }

    /// <summary>To the next (or previous) file in the tree's order, wrapping, through folded folders: they open.</summary>
    private void StepFile(bool forward)
    {
        var order = FileOrder;
        if (order.Count < 2 || !_panes.IsVisible)
        {
            return;
        }
        var index = _pickedPath is null ? -1 : order.ToList().IndexOf(_pickedPath);
        var next = index < 0
            ? (forward ? 0 : order.Count - 1)
            : ((forward ? index + 1 : index - 1) + order.Count) % order.Count;
        ActedAgain();
        Pick(order[next]);
    }

    /// <summary>A file in the tree: its status letter in the status's ink, then its name; the tool tip gives the whole path.</summary>
    internal sealed class TreeFileRow : StackPanel
    {
        public TreeFileRow(WindowFile file, string name)
        {
            Orientation = Orientation.Horizontal;
            StatusText = new TextBlock
            {
                Text = FileListRow.Letter(file.Status),
                [!TextBlock.ForegroundProperty] = DiffPalette.Shown(FileListRow.Ink(file.Status)),
                FontWeight = FontWeight.Bold,
                MinWidth = 14,
                Margin = new Thickness(0, 0, 4, 0),
                VerticalAlignment = VerticalAlignment.Center,
            };
            NameText = new TextBlock
            {
                Text = name,
                [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
                VerticalAlignment = VerticalAlignment.Center,
            };
            Children.Add(StatusText);
            Children.Add(NameText);
            ToolTip.SetTip(this, file.OldPath is { } old ? $"{file.Path}\nrenamed from {old}" : file.Path);
        }

        internal TextBlock StatusText { get; }

        internal TextBlock NameText { get; }
    }

    /// <summary>A folder in the tree: its name, and while it is folded how many files it holds.</summary>
    internal sealed class TreeFolderRow : StackPanel
    {
        public TreeFolderRow(FileTreeNode folder)
        {
            Orientation = Orientation.Horizontal;
            NameText = new TextBlock
            {
                Text = folder.Name,
                [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)),
                VerticalAlignment = VerticalAlignment.Center,
            };
            CountText = new TextBlock
            {
                Text = $"({folder.FileCount})",
                [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.DimText)),
                Margin = new Thickness(8, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center,
            };
            Children.Add(NameText);
            Children.Add(CountText);
        }

        internal TextBlock NameText { get; }

        internal TextBlock CountText { get; }

        internal void ShowCount(bool folded) => CountText.IsVisible = folded;
    }
}
