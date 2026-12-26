using System.ComponentModel;
using System.Text;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Resolve.App.Shell;
using Resolve.Core.Cli;
using Resolve.Core.DiffWindow;
using Resolve.Core.Git;
using Resolve.Core.OutgoingWindow;
using Resolve.Core.Persistence;
using Resolve.Core.Session;

namespace Resolve.App;

internal static class Program
{
    /// <summary>Which window GitCthulhu feeds over stdin, if any.</summary>
    internal enum WindowMode
    {
        None,
        Diff,
        Outgoing,
    }

    /// <summary>Exactly one is set: an exit code to return now, a session to show in the merge window, or a <c>Mode</c> for a window GitCthulhu feeds.</summary>
    internal sealed record Prepared(int? ExitCode, MergeToolSession? Session, WindowMode Mode = WindowMode.None, MergeLook? Look = null)
    {
        /// <summary>The diff window was asked for.</summary>
        public bool DiffWindow => Mode == WindowMode.Diff;
    }

    /// <summary>The window result as a process exit code; closing without a result leaves the file unresolved.</summary>
    internal static int ExitCodeOf(ExitCode? windowResult) => (int)(windowResult ?? ExitCode.Unresolved);

    /// <summary>
    /// Everything before the window: parse, check git, open the session. Separate from <see cref="Main"/> because
    /// the Avalonia lifetime must start on the main thread, which these awaits do not resume on.
    /// </summary>
    internal static Task<Prepared> PrepareAsync(string[] args, TextWriter stdout, TextWriter stderr) =>
        PrepareAsync(args, stdout, stderr, new GitRunner());

    internal static async Task<Prepared> PrepareAsync(string[] args, TextWriter stdout, TextWriter stderr, IGitRunner runner)
    {
        ArgumentNullException.ThrowIfNull(args);
        ArgumentNullException.ThrowIfNull(stdout);
        ArgumentNullException.ThrowIfNull(stderr);
        ArgumentNullException.ThrowIfNull(runner);

        switch (CommandLine.Parse(args))
        {
            case ParseOutcome.Invalid invalid:
                await stderr.WriteLineAsync(invalid.Message);
                await stderr.WriteLineAsync(CommandLine.Usage);
                return new Prepared((int)ExitCode.Usage, null);
            case ParseOutcome.Help help:
                await stdout.WriteLineAsync(help.Text);
                return new Prepared(0, null);
            case ParseOutcome.Version version:
                await stdout.WriteLineAsync(version.Text);
                return new Prepared(0, null);
            case ParseOutcome.DiffWindow:
                return new Prepared(null, null, WindowMode.Diff);
            case ParseOutcome.OutgoingWindow:
                return new Prepared(null, null, WindowMode.Outgoing);
            case ParseOutcome.Parsed parsed:
                return await OpenAsync(parsed.Arguments, stderr, runner) with { Look = parsed.Arguments.Look };
            default:
                throw new InvalidOperationException("Unhandled parse outcome.");
        }
    }

    /// <summary>Shows the window and returns its exit code. If the window fails, nothing more is written and the file stays unresolved (1).</summary>
    internal static int RunWindow(MergeToolSession session, Func<MergeToolSession, ExitCode?> show, TextWriter stderr)
    {
        ArgumentNullException.ThrowIfNull(session);
        ArgumentNullException.ThrowIfNull(show);
        ArgumentNullException.ThrowIfNull(stderr);
        try
        {
            return ExitCodeOf(show(session));
        }
#pragma warning disable CA1031 // Any failure of the UI stack must map to the unresolved exit code.
        catch (Exception error)
#pragma warning restore CA1031
        {
            stderr.WriteLine($"The window failed: {error.Message}");
            session.Cancel();
            return (int)ExitCode.Unresolved;
        }
    }

    [STAThread]
    public static int Main(string[] args)
    {
        try
        {
            var prepared = PrepareAsync(args, Console.Out, Console.Error).GetAwaiter().GetResult();
            if (prepared.Mode != WindowMode.None)
            {
                return RunFedWindow(args, prepared.Mode);
            }
            return prepared.ExitCode ?? RunWindow(prepared.Session!, session => Show(args, session, prepared.Look), Console.Error);
        }
#pragma warning disable CA1031 // Last net: git must see a defined exit code, never an unhandled-exception code.
        catch (Exception error)
#pragma warning restore CA1031
        {
            Console.Error.WriteLine($"cthulhu-resolve: {error.Message}");
            return (int)ExitCode.Unresolved;
        }
    }

    public static AppBuilder BuildAvaloniaApp() => AppBuilder.Configure<App>().UsePlatformDetect();

    private static ExitCode? Show(string[] args, MergeToolSession session, MergeLook? look)
    {
        var lifetime = new ClassicDesktopStyleApplicationLifetime
        {
            Args = args,
            ShutdownMode = ShutdownMode.OnMainWindowClose,
        };
        BuildAvaloniaApp().SetupWithLifetime(lifetime);

        MergeToolWindow? window = null;
        window = new MergeToolWindow(session, message => ConfirmDialog.ShowAsync(window!, message), look: look);
        lifetime.MainWindow = window;
        lifetime.Start(args);
        return window.Result;
    }

    /// <summary>
    /// <c>diff-window</c> and <c>outgoing-window</c>: says hello on stdout, then runs the window until GitCthulhu or the
    /// user closes it (exit 0). stdout carries protocol lines only, so the console's own writer is pointed at stderr for
    /// anything else that writes there; both pipes are UTF-8 whatever the console's code page.
    /// </summary>
    private static int RunFedWindow(string[] args, WindowMode mode)
    {
        var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        using var output = new StreamWriter(Console.OpenStandardOutput(), utf8) { AutoFlush = false };
#pragma warning disable CA2000 // Never disposed: the reading thread may still be blocked in it when the window closes, and the process ends next.
        var input = new StreamReader(Console.OpenStandardInput(), utf8, detectEncodingFromByteOrderMarks: false);
#pragma warning restore CA2000
        Console.SetOut(Console.Error);
        // The first line, before anything else can write: GitCthulhu checks the protocol version.
        output.Write(mode == WindowMode.Outgoing ? OutgoingProtocol.Hello() : Protocol.Hello());
        output.Write('\n');
        output.Flush();

        var lifetime = new ClassicDesktopStyleApplicationLifetime
        {
            Args = args,
            ShutdownMode = ShutdownMode.OnMainWindowClose,
        };
        BuildAvaloniaApp().SetupWithLifetime(lifetime);

        if (mode == WindowMode.Outgoing)
        {
            lifetime.MainWindow = new OutgoingWindow(input, output, Console.Error, statePath: OutgoingWindowState.DefaultPath);
        }
        else
        {
            DiffWindow? window = null;
            window = new DiffWindow(input, output, message => ConfirmDialog.ShowAsync(window!, message), Console.Error, statePath: DiffWindowState.DefaultPath);
            lifetime.MainWindow = window;
        }
        lifetime.Start(args);
        return 0;
    }

    private static async Task<Prepared> OpenAsync(MergeToolArguments arguments, TextWriter stderr, IGitRunner runner)
    {
        GitVersion git;
        try
        {
            git = await GitVersion.ProbeAsync(runner, CancellationToken.None);
        }
        catch (Exception error) when (error is Win32Exception or GitCommandException or FormatException or IOException)
        {
            await stderr.WriteLineAsync($"Could not run git: {error.Message}");
            return new Prepared((int)ExitCode.Usage, null);
        }

        if (git < GitVersion.Minimum)
        {
            await stderr.WriteLineAsync($"git {GitVersion.Minimum.Major}.{GitVersion.Minimum.Minor} or later is required (found {git}).");
            return new Prepared((int)ExitCode.Usage, null);
        }

        var directory = Path.GetDirectoryName(Path.GetFullPath(arguments.Merged));
        if (directory is not null && Directory.Exists(directory))
        {
            AtomicFileWriter.CleanOrphans(directory, TimeSpan.FromHours(1));
        }

        var outcome = await MergeToolSession.OpenAsync(runner, arguments, SessionOptions.Default, CancellationToken.None);
        switch (outcome)
        {
            case OpenOutcome.Opened opened:
                return new Prepared(null, opened.Session);
            case OpenOutcome.Failed failed:
                await stderr.WriteLineAsync(failed.Message);
                return new Prepared((int)failed.Code, null);
            default:
                throw new InvalidOperationException("Unhandled open outcome.");
        }
    }
}
