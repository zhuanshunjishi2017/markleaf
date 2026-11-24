using System.Diagnostics;
using System.Globalization;
using MarkLeaf.Services;

namespace MarkLeaf.UI;

internal sealed partial class MainForm
{
    private bool StartNewWindow(
        string? documentPath = null,
        string? documentStatePath = null,
        Point? location = null,
        Size? size = null)
    {
        try
        {
            var executable = Environment.ProcessPath
                ?? throw new InvalidOperationException(Loc.Get("dialog.cannotFindExecutable"));
            var startInfo = new ProcessStartInfo(executable)
            {
                UseShellExecute = false,
            };
            if (!string.IsNullOrWhiteSpace(documentPath))
            {
                startInfo.ArgumentList.Add("--open-document");
                startInfo.ArgumentList.Add(Path.GetFullPath(documentPath));
            }
            if (!string.IsNullOrWhiteSpace(documentStatePath))
            {
                startInfo.ArgumentList.Add("--open-document-state");
                startInfo.ArgumentList.Add(Path.GetFullPath(documentStatePath));
            }
            else
            {
                // Windows created explicitly from the app (blank or with one
                // requested document) must not restore the previous workspace
                // or document tabs, regardless of startup settings.
                startInfo.ArgumentList.Add("--isolated-file-window");
            }
            if (location is { } windowLocation)
            {
                startInfo.ArgumentList.Add("--window-left");
                startInfo.ArgumentList.Add(windowLocation.X.ToString(CultureInfo.InvariantCulture));
                startInfo.ArgumentList.Add("--window-top");
                startInfo.ArgumentList.Add(windowLocation.Y.ToString(CultureInfo.InvariantCulture));
            }
            if (size is { } windowSize)
            {
                startInfo.ArgumentList.Add("--window-width");
                startInfo.ArgumentList.Add(windowSize.Width.ToString(CultureInfo.InvariantCulture));
                startInfo.ArgumentList.Add("--window-height");
                startInfo.ArgumentList.Add(windowSize.Height.ToString(CultureInfo.InvariantCulture));
            }
            Process.Start(startInfo);
            SetStatus(documentPath is null ? Loc.Get("status.newWindowOpened") : Loc.Get("status.documentOpenedInNewWindow"));
            return true;
        }
        catch (Exception exception) when (exception is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            _logger.Error("Could not start a new MarkLeaf window.", exception);
            ShowMessage(this, Loc.Get("dialog.cannotOpenNewWindow") + "\r\n\r\n" + exception.Message, "MarkLeaf",
                MessageBoxButtons.OK, MessageBoxIcon.Error);
            return false;
        }
    }

    private static void SetSplitterDistanceSafely(
        SplitContainer split,
        int desiredPanelWidth,
        FixedPanel fixedPanel)
    {
        // 窗口宽度在缩放瞬间可能还是旧值,最小宽度之和可能超过可用宽度,
        // 此时 SplitterDistance 无合法解。直接赋值会抛 InvalidOperationException,
        // 因此先判断是否存在可行区间;无解时保持当前距离。
        var minimum = split.Panel1MinSize;
        var available = split.Width - split.Panel2MinSize - split.SplitterWidth;
        if (available < minimum)
        {
            return;
        }

        var maximum = Math.Max(minimum, available);
        var distance = fixedPanel == FixedPanel.Panel1
            ? desiredPanelWidth
            : split.Width - desiredPanelWidth - split.SplitterWidth;
        var clamped = Math.Clamp(distance, minimum, maximum);
        if (clamped == split.SplitterDistance)
        {
            return;
        }

        try
        {
            split.SplitterDistance = clamped;
        }
        catch (InvalidOperationException)
        {
            // 布局尚未稳定时框架仍可能拒绝该值,保持原值等待下一次布局。
        }
    }
}
