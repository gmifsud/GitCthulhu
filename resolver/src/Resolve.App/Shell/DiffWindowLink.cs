using Avalonia.Threading;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>
/// The diff window's two pipes. A background thread reads GitCthulhu's lines and posts each message to the UI thread;
/// writes go one whole line at a time under a lock. Only protocol lines ever reach the output: every diagnostic goes to
/// <c>diagnostics</c> (standard error in the real process), and a bad line never stops the reading.
/// </summary>
internal sealed class DiffWindowLink
{
    private readonly TextReader _input;
    private readonly TextWriter _output;
    private readonly TextWriter _diagnostics;
    private readonly Lock _writing = new();
    private readonly Lock _diagnosing = new();
    private int _started;

    public DiffWindowLink(TextReader input, TextWriter output, TextWriter diagnostics)
    {
        ArgumentNullException.ThrowIfNull(input);
        ArgumentNullException.ThrowIfNull(output);
        ArgumentNullException.ThrowIfNull(diagnostics);
        _input = input;
        _output = output;
        _diagnostics = diagnostics;
    }

    /// <summary>
    /// Starts reading (once). <paramref name="received"/> runs on the UI thread for each message, in order, and
    /// <paramref name="ended"/> runs there once after the last, when the input ends or fails.
    /// </summary>
    public void Start(Action<ToWindow> received, Action ended)
    {
        ArgumentNullException.ThrowIfNull(received);
        ArgumentNullException.ThrowIfNull(ended);
        if (Interlocked.Exchange(ref _started, 1) != 0)
        {
            return;
        }
        // Taken here, on the UI thread. Dispatcher.UIThread asked on the reader thread when there is no UI dispatcher
        // (between headless tests) makes the reader thread the UI thread, and the next test's platform fails to start.
        var dispatcher = Dispatcher.UIThread;
        // A background thread: a pipe that never closes must not keep the process alive after the window.
        new Thread(() => Read(dispatcher, received, ended)) { IsBackground = true, Name = "diff-window input" }.Start();
    }

    /// <summary>Writes one protocol line and flushes it. A closed pipe is reported as a diagnostic, never thrown.</summary>
    public void Send(string line)
    {
        ArgumentNullException.ThrowIfNull(line);
        lock (_writing)
        {
            try
            {
                // "\n" whatever the platform: the reader splits on it.
                _output.Write(line);
                _output.Write('\n');
                _output.Flush();
            }
            catch (Exception error) when (error is IOException or ObjectDisposedException)
            {
                Diagnose($"Could not write to GitCthulhu: {error.Message}");
            }
        }
    }

    /// <summary>One line on the diagnostics writer, which GitCthulhu logs.</summary>
    public void Diagnose(string message)
    {
        lock (_diagnosing)
        {
            try
            {
                _diagnostics.WriteLine($"cthulhu-resolve diff-window: {message}");
                _diagnostics.Flush();
            }
            catch (Exception error) when (error is IOException or ObjectDisposedException)
            {
                // Nowhere left to say it.
            }
        }
    }

    private void Read(Dispatcher dispatcher, Action<ToWindow> received, Action ended)
    {
        try
        {
            while (_input.ReadLine() is { } line)
            {
                if (string.IsNullOrWhiteSpace(line))
                {
                    continue;
                }
                ToWindow? message;
                try
                {
                    message = Protocol.Parse(line);
                }
                catch (FormatException error)
                {
                    Diagnose(error.Message);
                    continue;
                }
                if (message is null)
                {
                    Diagnose("Ignored a line of an unknown type.");
                    continue;
                }
                dispatcher.Post(() => received(message));
            }
        }
        catch (Exception error) when (error is IOException or ObjectDisposedException)
        {
            Diagnose($"Could not read from GitCthulhu: {error.Message}");
        }
        dispatcher.Post(ended);
    }
}
