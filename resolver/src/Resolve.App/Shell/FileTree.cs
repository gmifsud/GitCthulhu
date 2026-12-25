using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// One entry of the Outgoing window's file tree: a folder (<see cref="File"/> null) with what is in it, or a file.
/// <see cref="Path"/> is the whole path from the root, with <c>/</c> between its parts.
/// </summary>
internal sealed class FileTreeNode(string name, string path, WindowFile? file)
{
    public string Name { get; } = name;

    public string Path { get; } = path;

    public WindowFile? File { get; } = file;

    /// <summary>Folders first, then files, each by name.</summary>
    public List<FileTreeNode> Children { get; } = [];

    /// <summary>How many files are in the folder, at any depth; 1 for a file.</summary>
    public int FileCount => File is null ? Children.Sum(child => child.FileCount) : 1;
}

/// <summary>Files, each with a path of <c>/</c>-separated parts, as a tree of folders.</summary>
internal static class FileTree
{
    /// <summary>The top of the tree for <paramref name="files"/>: a file appears once, under the folders of its path.</summary>
    public static List<FileTreeNode> Build(IReadOnlyList<WindowFile> files)
    {
        ArgumentNullException.ThrowIfNull(files);
        var root = new FileTreeNode(string.Empty, string.Empty, null);
        var folders = new Dictionary<string, FileTreeNode>(StringComparer.Ordinal) { [string.Empty] = root };
        foreach (var file in files)
        {
            var parts = file.Path.Split('/');
            var parent = root;
            var path = string.Empty;
            for (var at = 0; at < parts.Length - 1; at++)
            {
                path = path.Length == 0 ? parts[at] : $"{path}/{parts[at]}";
                if (!folders.TryGetValue(path, out var folder))
                {
                    folder = new FileTreeNode(parts[at], path, null);
                    folders[path] = folder;
                    parent.Children.Add(folder);
                }
                parent = folder;
            }
            parent.Children.Add(new FileTreeNode(parts[^1], file.Path, file));
        }
        Sort(root);
        return root.Children;
    }

    /// <summary>Every file under <paramref name="nodes"/> in the order the tree shows them, whatever is folded.</summary>
    public static IEnumerable<FileTreeNode> Files(IEnumerable<FileTreeNode> nodes)
    {
        ArgumentNullException.ThrowIfNull(nodes);
        foreach (var node in nodes)
        {
            if (node.File is not null)
            {
                yield return node;
                continue;
            }
            foreach (var file in Files(node.Children))
            {
                yield return file;
            }
        }
    }

    private static void Sort(FileTreeNode folder)
    {
        folder.Children.Sort((a, b) =>
        {
            var kind = (a.File is null ? 0 : 1) - (b.File is null ? 0 : 1);
            if (kind != 0)
            {
                return kind;
            }
            var byName = string.Compare(a.Name, b.Name, StringComparison.OrdinalIgnoreCase);
            return byName != 0 ? byName : string.CompareOrdinal(a.Name, b.Name);
        });
        foreach (var child in folder.Children.Where(child => child.File is null))
        {
            Sort(child);
        }
    }
}
