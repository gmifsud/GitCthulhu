using Avalonia;
using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Controls;
using Avalonia.Controls.Documents;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.TextFormatting;
using Resolve.App.Editor;
using Resolve.Core.Diff;
using Resolve.Core.DiffWindow;

namespace Resolve.App.Shell;

/// <summary>The headers over the diff: which code each side is, and why it cannot be edited.</summary>
public sealed partial class DiffWindow
{
    // The revisions GitCthulhu names by word; any other is a commit's short id, or HEAD.
    private const string WorkingTreeRevision = "Working tree";
    private const string IndexRevision = "Index";
    private const string NoRevision = "(none)";

    /// <summary>
    /// Two columns: each side's branch, revision and path over it. One column: one header, "branch · left → right  path",
    /// with both branches only when they differ, or the existing side alone for a file with one side; the right header
    /// hides. A renamed file names where it was on the left: its old path over the left side, or "old → path" in the
    /// one header. The file's status stands after the path, once: over the newer side, or in the one header.
    /// </summary>
    private void SetHeaders(ToWindow.Show show, DiffDocument document, RowLayout layout)
    {
        var left = HeaderSide.Of(show.LeftBranch, show.LeftRevision);
        var right = HeaderSide.Of(show.RightBranch, show.RightRevision);
        var oneColumn = layout == RowLayout.OneColumn;
        if (oneColumn)
        {
            HeaderSide[] sides = (document.LeftAbsent, document.RightAbsent) switch
            {
                (true, false) => [right],
                (false, true) => [left],
                _ => [left, right.Branch == left.Branch ? right with { Branch = null } : right],
            };
            LeftHeader.Set(sides, show.OldPath is { } oldPath ? $"{oldPath} → {show.Path}" : show.Path, show.Status);
        }
        else
        {
            LeftHeader.Set([left], show.OldPath ?? show.Path);
        }
        RightHeader.Set([right], show.Path, show.Status);
        Grid.SetColumnSpan(LeftHeader, oneColumn ? 2 : 1);
        RightHeader.IsVisible = !oneColumn;
    }

    /// <summary>One side as a header names it; the branch is null when none is shown.</summary>
    internal sealed record HeaderSide(string? Branch, string Revision)
    {
        /// <summary>A version that does not exist is on no branch, whatever came with it.</summary>
        internal static HeaderSide Of(string? branch, string revision) => new(revision == NoRevision ? null : branch, revision);
    }

    /// <summary>
    /// A lock, then each side's branch and revision, then the file's path dimmed. When they do not all fit, the path
    /// loses its folders from the front, then the branches are cut, then the file's name; the lock and the revisions
    /// are never cut. Its tool tip gives it whole, and a screen reader gets it as one text, whole.
    /// </summary>
    internal sealed class PaneHeader : Panel
    {
        private const double FontSize = 12;
        private const double LockSize = 12;
        private const double PartGap = 6;
        private const double StatusGap = 10;
        private const string Ellipsis = "…";
        private const string BranchSeparator = " · ";
        private const string SideSeparator = " → ";

        /// <summary>Each branch on show with the separator after it, which goes when the branch does.</summary>
        private readonly List<(TextBlock Branch, TextBlock Separator)> _branches = [];
        private TextBlock _path = new();

        public PaneHeader()
        {
            Margin = new Thickness(8, 4);
            // Transparent, not empty: the tool tip answers between the texts too.
            Background = Brushes.Transparent;
            // With less room than the lock and the revisions need, they end at the pane's edge, not over the other header.
            ClipToBounds = true;
            this[!TextElement.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.Text));
            TextElement.SetFontSize(this, FontSize);
            AutomationProperties.SetAccessibilityView(this, AccessibilityView.Content);
            AutomationProperties.SetControlTypeOverride(this, AutomationControlType.Text);
            Lock = new Border
            {
                // Transparent, not empty: the tool tip answers over the whole icon, not only where the shape is filled.
                Background = Brushes.Transparent,
                Margin = new Thickness(0, 0, PartGap, 0),
                VerticalAlignment = VerticalAlignment.Center,
                Child = Icons.Line(Icons.Lock, LockSize),
            };
            AutomationProperties.SetAccessibilityView(Lock, AccessibilityView.Raw);
        }

        /// <summary>The lock: every side is read-only; its tool tip says why.</summary>
        internal Border Lock { get; }

        /// <summary>The file's status after its path, on the header that names the newer side; null on the other.</summary>
        internal Border? Status { get; private set; }

        /// <summary>The header in full, whatever is cut: "main · Index  src/file.txt".</summary>
        internal string Text { get; private set; } = string.Empty;

        /// <summary>
        /// Names <paramref name="sides"/> (one, or the old then the new) and the file at <paramref name="path"/>, with
        /// its <paramref name="status"/> after it when this header is the one that says it.
        /// </summary>
        internal void Set(IReadOnlyList<HeaderSide> sides, string path, FileStatus? status = null)
        {
            _branches.Clear();
            Children.Clear();
            Children.Add(Lock);
            // Under one lock, the newer side speaks: it is the one that could be the file itself.
            var readOnly = LockTip(sides[^1].Revision);
            ToolTip.SetTip(Lock, readOnly);
            // A screen reader would take the header's own tool tip as its help, and read the name twice.
            AutomationProperties.SetHelpText(this, readOnly);
            for (var at = 0; at < sides.Count; at++)
            {
                if (at > 0)
                {
                    Add(SideSeparator);
                }
                if (sides[at].Branch is { } name)
                {
                    var branch = Add(name);
                    branch.TextTrimming = TextTrimming.CharacterEllipsis;
                    _branches.Add((branch, Add(BranchSeparator)));
                }
                Add(sides[at].Revision)[!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.AccentText));
            }
            var named = string.Concat(Children.OfType<TextBlock>().Select(part => part.Text));
            _path = Add(path);
            _path[!TextBlock.ForegroundProperty] = DiffPalette.Shown(nameof(DiffPalette.DimText));
            _path.Margin = new Thickness(PartGap, 0, 0, 0);
            _path.TextTrimming = TextTrimming.LeadingCharacterEllipsis;
            Text = $"{named}  {path}";
            Status = null;
            var whole = Text;
            if (status is { } known)
            {
                // The word in the ink of the file list's letter. Not one of the texts: it is never cut.
                var word = new TextBlock { Text = FileListRow.Word(known), VerticalAlignment = VerticalAlignment.Center };
                word[!TextBlock.ForegroundProperty] = DiffPalette.Shown(FileListRow.Ink(known));
                AutomationProperties.SetAccessibilityView(word, AccessibilityView.Raw);
                // Clipped: with no room it is given none, and must draw nothing.
                Status = new Border { Margin = new Thickness(StatusGap, 0, 0, 0), Child = word, ClipToBounds = true };
                Children.Add(Status);
                whole = $"{Text}, {word.Text.ToLowerInvariant()}";
            }
            AutomationProperties.SetName(this, whole);
            ToolTip.SetTip(this, whole);
        }

        protected override Size MeasureOverride(Size availableSize)
        {
            foreach (var part in Children)
            {
                part.Measure(Size.Infinity);
            }
            var excess = Children.Sum(part => part.DesiredSize.Width) - availableSize.Width;
            if (excess > 0 && Status is not null)
            {
                // The status goes before a letter of a name does: the file list says it too.
                excess -= Status.DesiredSize.Width;
                Status.Measure(default);
            }
            if (excess > 0)
            {
                Trim(excess);
            }
            return new Size(Children.Sum(part => part.DesiredSize.Width), Children.Select(part => part.DesiredSize.Height).DefaultIfEmpty().Max());
        }

        protected override Size ArrangeOverride(Size finalSize)
        {
            var x = 0.0;
            foreach (var part in Children)
            {
                part.Arrange(new Rect(x, 0, part.DesiredSize.Width, finalSize.Height));
                x += part.DesiredSize.Width;
            }
            return finalSize;
        }

        /// <summary>Measures the parts that can be cut again, <paramref name="excess"/> narrower in all.</summary>
        private void Trim(double excess)
        {
            var whole = _path.DesiredSize.Width;
            var name = Math.Min(whole, _path.Margin.Left + WidthOf(FileNameEnd(_path.Text!)));
            var width = Math.Max(name, whole - excess);
            excess -= whole - width;

            var branches = _branches.Sum(pair => pair.Branch.DesiredSize.Width);
            if (excess > 0 && branches > 0)
            {
                // Each gives in proportion to its width; one with no room for a letter and the ellipsis goes altogether.
                var share = Math.Max(0, 1 - (excess / branches));
                var least = WidthOf("m" + Ellipsis);
                foreach (var (branch, separator) in _branches)
                {
                    var before = branch.DesiredSize.Width;
                    var kept = before * share;
                    if (kept < least)
                    {
                        kept = 0;
                        excess -= separator.DesiredSize.Width;
                        separator.Measure(default);
                    }
                    branch.Measure(new Size(kept, double.PositiveInfinity));
                    excess -= before - branch.DesiredSize.Width;
                }
            }
            _path.Measure(new Size(Math.Max(0, width - Math.Max(0, excess)), double.PositiveInfinity));
        }

        /// <summary>The least of a path that names its file: the name, after an ellipsis and the separator when there is more before it.</summary>
        private static string FileNameEnd(string path)
        {
            var start = path.Length - FileListRow.Split(path).Name.Length;
            return start == 0 ? path : Ellipsis + path[(start - 1)..];
        }

        /// <summary>The room <paramref name="text"/> takes in a part, rounded up so that it is not cut for a fraction of a pixel.</summary>
        private double WidthOf(string text)
        {
            using var layout = new TextLayout(text, new Typeface(_path.FontFamily, _path.FontStyle, _path.FontWeight, _path.FontStretch), _path.FontSize, null);
            return Math.Ceiling(layout.WidthIncludingTrailingWhitespace) + 1;
        }

        private TextBlock Add(string text)
        {
            var part = new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center };
            // The header is read as one: its parts would be read again.
            AutomationProperties.SetAccessibilityView(part, AccessibilityView.Raw);
            Children.Add(part);
            return part;
        }

        private static string LockTip(string revision) => revision switch
        {
            WorkingTreeRevision => "Read-only: the diff window does not edit files",
            IndexRevision => "Read-only: the staged version",
            NoRevision => "Read-only: there is no version on this side",
            _ => "Read-only: a committed version",
        };
    }
}
