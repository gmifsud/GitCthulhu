using Avalonia.Threading;

namespace Resolve.App.Shell;

/// <summary>
/// The two pipes of a window GitCthulhu feeds. A background thread reads GitCthulhu's lines and posts each message to
/// the UI thread; writes go one whole line at a time under a lock. Only protocol lines ever reach the output: every
/// diagnostic goes to <c>diagnostics</c> (standard error in the real process), and a bad line never stops the reading.
/// </summary>
/// <typeparam name="TMessage">What GitCthulhu sends this window.</typeparam>
internal sealed class WindowLink<TMessage> where TMessage : class
{
    private readonly string _name;
    private readonly Func<string, TMessage?> _parse;
    private readonly TextReader _input;
    private readonly TextWriter _output;
    private readonly TextWriter _diagnostics;
    private readonly Lock _writing = new();
    private readonly Lock _diagnosing = new();
    private int _started;

    /// <param name="name">The window's mode, as diagnostics name it: <c>diff-window</c>.</param>
    /// <param name="parse">Reads one line: null for a type it does not know, <see cref="FormatException"/> for a bad line.</param>
    public WindowLink(string name, Func<string, TMessage?> parse, TextReader input, TextWriter output, TextWriter diagnostics)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(parse);
        _name = name;
        _parse = parse;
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
    public void Start(Action<TMessage> received, Action ended)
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
        new Thread(() => Read(dispatcher, received, ended)) { IsBackground = true, Name = $"{_name} input" }.Start();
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
                _diagnostics.WriteLine($"cthulhu-resolve {_name}: {message}");
                _diagnostics.Flush();
            }
            catch (Exception error) when (error is IOException or ObjectDisposedException)
            {
                // Nowhere left to say it.
            }
        }
    }

    private void Read(Dispatcher dispatcher, Action<TMessage> received, Action ended)
    {
        try
        {
            while (_input.ReadLine() is { } line)
            {
                if (string.IsNullOrWhiteSpace(line))
                {
                    continue;
                }
                TMessage? message;
                try
                {
                    message = _parse(line);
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
