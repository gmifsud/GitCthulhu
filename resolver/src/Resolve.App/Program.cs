using System.ComponentModel;
using System.Text;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Resolve.App.Shell;
using Resolve.Core.Cli;
using Resolve.Core.DiffWindow;
using Resolve.Core.Git;
using Resolve.Core.Persistence;
using Resolve.Core.Session;

namespace Resolve.App;

internal static class Program
{
    /// <summary>Exactly one is set: an exit code to return now, a session to show in the merge window, or <c>DiffWindow</c> for the diff window.</summary>
    internal sealed record Prepared(int? ExitCode, MergeToolSession? Session, bool DiffWindow);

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
                return new Prepared((int)ExitCode.Usage, null, false);
            case ParseOutcome.Help help:
                await stdout.WriteLineAsync(help.Text);
                return new Prepared(0, null, false);
            case ParseOutcome.Version version:
                await stdout.WriteLineAsync(version.Text);
                return new Prepared(0, null, false);
            case ParseOutcome.DiffWindow:
                return new Prepared(null, null, true);
            case ParseOutcome.Parsed parsed:
                return await OpenAsync(parsed.Arguments, stderr, runner);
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
            if (prepared.DiffWindow)
            {
                return RunDiffWindow(args);
            }
            return prepared.ExitCode ?? RunWindow(prepared.Session!, session => Show(args, session), Console.Error);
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

    private static ExitCode? Show(string[] args, MergeToolSession session)
    {
        var lifetime = new ClassicDesktopStyleApplicationLifetime
        {
            Args = args,
            ShutdownMode = ShutdownMode.OnMainWindowClose,
        };
        BuildAvaloniaApp().SetupWithLifetime(lifetime);

        MergeToolWindow? window = null;
        window = new MergeToolWindow(session, message => ConfirmDialog.ShowAsync(window!, message));
        lifetime.MainWindow = window;
        lifetime.Start(args);
        return window.Result;
    }

    /// <summary>
    /// <c>diff-window</c>: says hello on stdout, then runs the window until GitCthulhu or the user closes it (exit 0).
    /// stdout carries protocol lines only, so the console's own writer is pointed at stderr for anything else that writes
    /// there; both pipes are UTF-8 whatever the console's code page.
    /// </summary>
    private static int RunDiffWindow(string[] args)
    {
        var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        using var output = new StreamWriter(Console.OpenStandardOutput(), utf8) { AutoFlush = false };
#pragma warning disable CA2000 // Never disposed: the reading thread may still be blocked in it when the window closes, and the process ends next.
        var input = new StreamReader(Console.OpenStandardInput(), utf8, detectEncodingFromByteOrderMarks: false);
#pragma warning restore CA2000
        Console.SetOut(Console.Error);
        // The first line, before anything else can write: GitCthulhu checks the protocol version.
        output.Write(Protocol.Hello());
        output.Write('\n');
        output.Flush();

        var lifetime = new ClassicDesktopStyleApplicationLifetime
        {
            Args = args,
            ShutdownMode = ShutdownMode.OnMainWindowClose,
        };
        BuildAvaloniaApp().SetupWithLifetime(lifetime);

        DiffWindow? window = null;
        window = new DiffWindow(input, output, message => ConfirmDialog.ShowAsync(window!, message), Console.Error, statePath: DiffWindowState.DefaultPath);
        lifetime.MainWindow = window;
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
            return new Prepared((int)ExitCode.Usage, null, false);
        }

        if (git < GitVersion.Minimum)
        {
            await stderr.WriteLineAsync($"git {GitVersion.Minimum.Major}.{GitVersion.Minimum.Minor} or later is required (found {git}).");
            return new Prepared((int)ExitCode.Usage, null, false);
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
                return new Prepared(null, opened.Session, false);
            case OpenOutcome.Failed failed:
                await stderr.WriteLineAsync(failed.Message);
                return new Prepared((int)failed.Code, null, false);
            default:
                throw new InvalidOperationException("Unhandled open outcome.");
        }
    }
}
