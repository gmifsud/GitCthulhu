using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Threading;
using Resolve.App.Editor;

namespace Resolve.App.Diff;

/// <summary>
/// The diff window's find bar: a text box, "Match case", "n of m" (or "No matches"), previous, next and close. It holds
/// the needle and says when to search: <see cref="SearchDelay"/> after typing stops, at once for the case box or
/// <see cref="SearchNow"/>, or <see cref="RunPendingSearch"/>; typing back to the needle last searched for
/// needs none. What a search finds and where it goes is the window's.
/// </summary>
public sealed class FindBar : Border
{
    /// <summary>How long typing must pause before a search: a search runs once per change, not per key repeat.</summary>
    public static readonly TimeSpan SearchDelay = TimeSpan.FromMilliseconds(150);

    internal const string NoMatches = "No matches";

    private readonly TimeProvider _clock;
    /// <summary>Counts the delay down after typing; null when no search waits.</summary>
    private ITimer? _searchTimer;
    private long _searchNumber;
    /// <summary>The needle the last search was for: typing that comes back to it needs no search.</summary>
    private string? _searchedNeedle;

    /// <param name="clock">What times the delay after typing.</param>
    public FindBar(TimeProvider clock)
    {
        ArgumentNullException.ThrowIfNull(clock);
        _clock = clock;
        this[!BackgroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Gutter));
        Padding = new Thickness(8, 4);
        IsVisible = false;

        Box = new TextBox { Width = 260, VerticalAlignment = VerticalAlignment.Center, PlaceholderText = "Find" };
        Box.TextChanged += (_, _) => ScheduleSearch();
        MatchCaseBox = new CheckBox { Content = "Match case", VerticalAlignment = VerticalAlignment.Center };
        MatchCaseBox.IsCheckedChanged += (_, _) => SearchNow();
        CountText = new TextBlock { [!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text)), VerticalAlignment = VerticalAlignment.Center, MinWidth = 80 };
        PreviousButton = BarButton("↑", "Previous match (Shift+F3, Shift+Enter)", () => StepRequested?.Invoke(false));
        NextButton = BarButton("↓", "Next match (F3, Enter)", () => StepRequested?.Invoke(true));
        CloseButton = BarButton("✕", "Close (Esc)", () => CloseRequested?.Invoke());
        Child = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 6,
            Children = { Box, MatchCaseBox, CountText, PreviousButton, NextButton, CloseButton },
        };
    }

    /// <summary>The needle, the case box or <see cref="RunPendingSearch"/> asks for a search of <see cref="Needle"/>.</summary>
    public event Action? SearchRequested;

    /// <summary>The previous (false) or next (true) button was pressed.</summary>
    public event Action<bool>? StepRequested;

    /// <summary>The close button was pressed.</summary>
    public event Action? CloseRequested;

    internal TextBox Box { get; }

    internal CheckBox MatchCaseBox { get; }

    /// <summary>"3 of 12", "No matches", or empty for an empty needle.</summary>
    internal TextBlock CountText { get; }

    internal Button PreviousButton { get; }

    internal Button NextButton { get; }

    internal Button CloseButton { get; }

    /// <summary>The literal text to find.</summary>
    public string Needle => Box.Text ?? string.Empty;

    public bool MatchCase => MatchCaseBox.IsChecked == true;

    /// <summary>Whether a search waits for typing to pause.</summary>
    internal bool SearchPending => _searchTimer is not null;

    /// <summary>Shows which match of how many is current: "3 of 12"; "No matches" for none of a needle, nothing for no needle.</summary>
    public void SetCount(int current, int count) =>
        CountText.Text = Needle.Length == 0 ? string.Empty : count == 0 ? NoMatches : $"{current + 1} of {count}";

    /// <summary>Focuses the text box with its text selected, so typing replaces it.</summary>
    public void FocusBox()
    {
        Box.Focus();
        Box.SelectAll();
    }

    /// <summary>Runs a search waiting for typing to pause, at once; whether one was waiting.</summary>
    public bool RunPendingSearch()
    {
        if (!SearchPending)
        {
            return false;
        }

        SearchNow();
        return true;
    }

    /// <summary>No search waits any longer: the bar closed, or the window did.</summary>
    public void CancelPendingSearch()
    {
        _searchNumber++;
        _searchTimer?.Dispose();
        _searchTimer = null;
    }

    /// <summary>Asks for a search of the needle at once; one waiting for typing to pause is not needed then.</summary>
    public void SearchNow()
    {
        CancelPendingSearch();
        _searchedNeedle = Needle;
        SearchRequested?.Invoke();
    }

    private void ScheduleSearch()
    {
        CancelPendingSearch();
        if (Needle == _searchedNeedle)
        {
            return;
        }

        var number = _searchNumber;
        // The timer fires off the UI thread, so the dispatcher is taken here (see DiffWindowLink.Start); a search
        // started or cancelled meanwhile has another number.
        var dispatcher = Dispatcher.UIThread;
        _searchTimer = _clock.CreateTimer(
            _ => dispatcher.Post(() =>
            {
                if (number == _searchNumber)
                {
                    SearchNow();
                }
            }),
            null,
            SearchDelay,
            Timeout.InfiniteTimeSpan);
    }

    /// <summary>A bar button does its act, then gives the text box the focus back so typing and Enter keep working.</summary>
    private Button BarButton(string glyph, string tip, Action act)
    {
        var button = new Button { Content = glyph, Padding = new Thickness(8, 2), MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTip.SetTip(button, tip);
        button.Click += (_, _) =>
        {
            act();
            if (IsVisible)
            {
                Box.Focus();
            }
        };
        return button;
    }
}
