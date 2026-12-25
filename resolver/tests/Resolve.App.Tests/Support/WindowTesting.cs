using System.Diagnostics;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Headless;
using Avalonia.Input;
using Avalonia.Threading;

namespace Resolve.App.Tests.Support;

/// <summary>What the tests of the windows GitCthulhu feeds share: waiting for the link, keys, drags.</summary>
internal static class WindowTesting
{
    /// <summary>Runs the UI thread's jobs until <paramref name="done"/> holds: the link posts from its own thread.</summary>
    public static void Pump(Func<bool> done)
    {
        var clock = Stopwatch.StartNew();
        while (!done())
        {
            Assert.True(clock.Elapsed < TimeSpan.FromSeconds(10), "Timed out waiting for the window.");
            Dispatcher.UIThread.RunJobs();
            Thread.Sleep(1);
        }
        Dispatcher.UIThread.RunJobs();
    }

    /// <summary>
    /// Presses and lets go of a key, then runs what it posted. The key goes to the element focused in this window
    /// (<paramref name="fallback"/> when none is), focused again first: a key goes to the focused element of any open window.
    /// </summary>
    public static void Press(Window window, Control fallback, PhysicalKey key, RawInputModifiers modifiers = RawInputModifiers.None)
    {
        var target = window.FocusManager?.GetFocusedElement() as Control is { } focused && TopLevel.GetTopLevel(focused) == window
            ? focused
            : fallback;
        target.Focus();
        var name = target == fallback ? "view" : target.GetType().Name;
        Assert.True(target.IsFocused, $"The {name} is not focused before the key press: focus was taken by another window's element.");
        window.KeyPressQwerty(key, modifiers);
        window.KeyReleaseQwerty(key, modifiers);
        Dispatcher.UIThread.RunJobs();
    }

    /// <summary>Presses at <paramref name="from"/>, moves by (<paramref name="dx"/>, <paramref name="dy"/>) and lets go there.</summary>
    public static void Drag(Window window, Point from, double dx, double dy = 0)
    {
        window.MouseDown(from, MouseButton.Left);
        window.MouseMove(from + new Point(dx / 2, dy / 2));
        window.MouseMove(from + new Point(dx, dy));
        window.MouseUp(from + new Point(dx, dy), MouseButton.Left);
        window.UpdateLayout();
        Dispatcher.UIThread.RunJobs();
    }
}

/// <summary>A state file's path in a temp folder of its own, removed on dispose: tests never touch the real one.</summary>
internal sealed class TempState(string fileName = "diff-window.json") : IDisposable
{
    private readonly string _directory = Directory.CreateTempSubdirectory("cthulhu-window-").FullName;

    public string Path => System.IO.Path.Join(_directory, fileName);

    public void Dispose() => Directory.Delete(_directory, recursive: true);
}

/// <summary>Hands out its lines, and any fed later, blocking as an open pipe would until disposed, when it ends.</summary>
internal sealed class OpenReader(IEnumerable<string> lines) : TextReader
{
    private readonly Queue<string> _lines = new(lines);
    private bool _ended;

    public void Feed(string line)
    {
        lock (_lines)
        {
            _lines.Enqueue(line);
            Monitor.PulseAll(_lines);
        }
    }

    public override string? ReadLine()
    {
        lock (_lines)
        {
            while (true)
            {
                if (_lines.TryDequeue(out var line))
                {
                    return line;
                }
                if (_ended)
                {
                    return null;
                }
                Monitor.Wait(_lines);
            }
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            lock (_lines)
            {
                _ended = true;
                Monitor.PulseAll(_lines);
            }
        }
        base.Dispose(disposing);
    }
}
