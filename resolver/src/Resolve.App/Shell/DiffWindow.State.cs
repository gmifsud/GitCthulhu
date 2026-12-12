using Avalonia;
using Avalonia.Controls;

namespace Resolve.App.Shell;

/// <summary>
/// Remembered state: the file list's width, the window's size and place applied at start, and the state kept whenever
/// one of them or a view choice changes.
/// </summary>
public sealed partial class DiffWindow
{
    /// <summary>The list and its splitter, at the list's kept width; hidden, the column takes nothing.</summary>
    private void ShowFileList(bool visible)
    {
        FileList.IsVisible = FileListSplitter.IsVisible = visible;
        var column = _body.ColumnDefinitions[0];
        column.MinWidth = visible ? DiffWindowState.MinFileListWidth : 0;
        column.Width = new GridLength(visible ? _fileListWidth : 0);
    }

    /// <summary>The splitter was let go: the list keeps the width it was given.</summary>
    private void OnFileListResized()
    {
        var column = _body.ColumnDefinitions[0];
        _fileListWidth = Math.Max(column.Width.IsAbsolute ? column.Width.Value : column.ActualWidth, DiffWindowState.MinFileListWidth);
        SaveState();
    }

    /// <summary>The saved size, and the saved place if it is still on a screen; maximised last, so the size is the one restored to.</summary>
    private void ApplyPlace()
    {
        var state = _state.OnScreen(Screens.All.Select(screen => screen.WorkingArea));
        Width = state.Width;
        Height = state.Height;
        if (state is { X: int x, Y: int y })
        {
            WindowStartupLocation = WindowStartupLocation.Manual;
            Position = new PixelPoint(x, y);
        }
        if (state.Maximised)
        {
            WindowState = WindowState.Maximized;
        }
    }

    /// <summary>
    /// Keeps the window's state, if it has a path. Maximised or minimised, the size and place kept are the last ones
    /// it had as a normal window.
    /// </summary>
    private void SaveState()
    {
        if (_statePath is null)
        {
            return;
        }
        var state = _state with { FileListWidth = _fileListWidth, Split = View?.Split ?? _state.Split };
        _state = WindowState switch
        {
            WindowState.Normal => state with { Width = ClientSize.Width, Height = ClientSize.Height, X = Position.X, Y = Position.Y, Maximised = false },
            WindowState.Maximized or WindowState.FullScreen => state with { Maximised = true },
            _ => state,
        };
        _state.Save(_statePath);
    }
}
