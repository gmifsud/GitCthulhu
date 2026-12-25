using Avalonia;
using Avalonia.Controls;

namespace Resolve.App.Shell;

/// <summary>Remembered state: the window's size and place applied at start, and all of it kept when a split or a view choice changes.</summary>
public sealed partial class OutgoingWindow
{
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
    /// it had as a normal window. While the panes hide (nothing outgoing) their sizes are the ones last kept.
    /// </summary>
    private void SaveState()
    {
        if (_statePath is null)
        {
            return;
        }
        var state = _state with { Split = _code.Split };
        if (_panes.IsVisible && _panes.ColumnDefinitions[0].ActualWidth > 0)
        {
            state = state with
            {
                LeftWidth = Math.Max(_panes.ColumnDefinitions[0].ActualWidth, OutgoingWindowState.MinLeftWidth),
                CommitsHeight = Math.Max(_left.RowDefinitions[0].ActualHeight, OutgoingWindowState.MinCommitsHeight),
            };
        }
        _state = WindowState switch
        {
            WindowState.Normal => state with { Width = ClientSize.Width, Height = ClientSize.Height, X = Position.X, Y = Position.Y, Maximised = false },
            WindowState.Maximized or WindowState.FullScreen => state with { Maximised = true },
            _ => state,
        };
        _state.Save(_statePath);
    }
}
