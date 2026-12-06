using System.Reflection;
using System.Runtime.InteropServices;
using MarkLeaf.Commands;
using MarkLeaf.Native;
using MarkLeaf.Services.Settings;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Dialogs;

namespace MarkLeaf.Tests;

[TestClass]
public sealed class UtilityDialogThemeTests
{
    [STATestMethod]
    [TestCategory("InteractiveDesktop")]
    [DataRow("fonts", true)]
    [DataRow("fonts", false)]
    [DataRow("formatter", true)]
    [DataRow("formatter", false)]
    [DataRow("shortcuts", true)]
    [DataRow("shortcuts", false)]
    public void VisibleUtilityDialogsUseReadableHeadersAndInputFrames(string kind, bool dark)
    {
        if (!Environment.UserInteractive) Assert.Inconclusive("Requires the interactive Windows desktop.");
        using var dpi = new DpiScope();
        Application.EnableVisualStyles();
        InitializeStyles();
        var original = ColorThemeService.ActiveThemeId;
        try
        {
            ColorThemeService.SetActiveTheme(dark ? "dark" : "default-light");
            DarkModeService.Initialize();
            DarkModeService.Apply(dark);
            using Form dialog = kind switch
            {
                "fonts" => new OptionalFontsDialog(),
                "shortcuts" => new ShortcutDialog(new ShortcutManager(new ShortcutSettings())),
                _ => new CodeFormatterSettingsDialog(new CodeFormatterSettings(), () => {}),
            };
            dialog.TopMost = true;
            dialog.StartPosition = FormStartPosition.CenterScreen;
            dialog.Show();
            SetForegroundWindow(dialog.Handle);
            dialog.Refresh();
            Application.DoEvents();
            DwmFlush();
            if (kind == "fonts")
            {
                var grid = Field<DataGridView>(dialog, "_grid");
                var header = grid.GetCellDisplayRectangle(1, -1, false);
                using var image = Capture(grid);
                Assert.AreEqual(dark, image.GetPixel(header.Right - 10, header.Top + header.Height / 2).GetBrightness() < .5f,
                    "The actual header must use the dialog theme");
                Assert.IsGreaterThan(grid.Columns["installed"]!.Width * 1.5, (double)grid.Columns["font"]!.Width,
                    "Font names need more space than the short installed state");
                Assert.AreEqual(grid.Rows[0].Cells[1].Value?.ToString(), grid.Rows[0].Cells[1].ToolTipText);
            }
            else
            {
                // The shortcuts and the formatter lists are painted by the same style. PrintWindow asks
                // the control for its own content; CopyFromScreen reads whatever is on the screen,
                // which is unreliable while the desktop is in use.
                var grid = Field<DataGridView>(dialog, kind == "shortcuts" ? "_grid" : "_toolList");
                grid.ClearSelection();
                grid.CurrentCell = null;
                using var image = Print(grid);
                var header = grid.GetCellDisplayRectangle(1, -1, false);
                var firstRow = grid.GetCellDisplayRectangle(1, 0, false);
                var trace = $"{kind}: grid {grid.Width}x{grid.Height}, header ({header.X},{header.Y},{header.Width}x{header.Height}), "
                    + $"row ({firstRow.X},{firstRow.Y},{firstRow.Width}x{firstRow.Height}), image {image.Width}x{image.Height}";
                if (Environment.GetEnvironmentVariable("MARKLEAF_EXPORT_QA_OUTPUT") is { } traceOutput)
                {
                    Directory.CreateDirectory(traceOutput);
                    image.Save(Path.Combine(traceOutput, $"{kind}-grid-{dark}.png"));
                }
                // Text starts right at the column edge, so no single pixel is safely background:
                // take the most common colour across the band instead.
                Assert.AreEqual(DialogColors.Secondary.ToArgb(), DominantColour(image, header), trace + " — the header must use the window colour");
                Assert.AreEqual(DialogColors.Primary.ToArgb(), DominantColour(image, firstRow), trace + " — rows must use the list colour");
                var secondRow = grid.GetCellDisplayRectangle(1, 1, false);
                AssertTableLinesFollowTheTheme(image, header, firstRow, secondRow, trace);
                // Only the formatter has a path field; it must not keep a white frame in the dark theme.
                if (dark && kind == "formatter")
                {
                    using var path = Capture(Field<TextBox>(dialog, "_pathTextBox"));
                    var bright = 0;
                    for (var x = 4; x < path.Width - 4; x++)
                    {
                        if (path.GetPixel(x, 0).GetBrightness() > .8f) bright++;
                        if (path.GetPixel(x, path.Height - 1).GetBrightness() > .8f) bright++;
                    }
                    Assert.IsLessThan(path.Width / 4, bright, "The path field must not have a white frame");
                }
            }
            if (Environment.GetEnvironmentVariable("MARKLEAF_EXPORT_QA_OUTPUT") is { } output)
            {
                // Printed, not read off the screen: the export must contain only this application's window.
                Directory.CreateDirectory(output);
                using var image = Print(dialog);
                image.Save(Path.Combine(output, $"{kind}-{dark}.png"));
            }
        }
        finally
        {
            ColorThemeService.SetActiveTheme(original);
            DarkModeService.Apply(ColorThemeService.IsActiveThemeDark());
        }
    }

    private static int DominantColour(Bitmap image, Rectangle band)
    {
        var counts = new Dictionary<int, int>();
        for (var y = band.Top; y < band.Bottom; y++)
        {
            for (var x = band.Left; x < band.Right; x++)
            {
                var argb = image.GetPixel(x, y).ToArgb();
                counts[argb] = counts.GetValueOrDefault(argb) + 1;
            }
        }
        return counts.MaxBy(pair => pair.Value).Key;
    }

    private static Bitmap Print(Control control)
    {
        var image = new Bitmap(control.Width, control.Height);
        using var graphics = Graphics.FromImage(image);
        var dc = graphics.GetHdc();
        try { PrintWindow(control.Handle, dc, 2); }
        finally { graphics.ReleaseHdc(dc); }
        return image;
    }

    private static Bitmap Capture(Control control)
    {
        GetWindowRect(control.Handle, out var rect);
        var image = new Bitmap(rect.Right - rect.Left, rect.Bottom - rect.Top);
        using var graphics = Graphics.FromImage(image);
        graphics.CopyFromScreen(new Point(rect.Left, rect.Top), Point.Empty, image.Size);
        return image;
    }

    [STATestMethod]
    [DataRow("dark", true)]
    [DataRow("default-light", false)]
    public void FontListIsThemedBeforeDisplayIncludingHeadersAndSelection(string theme, bool dark)
    {
        InitializeStyles();
        var original = ColorThemeService.ActiveThemeId;
        try
        {
            ColorThemeService.SetActiveTheme(theme);
            using var dialog = new OptionalFontsDialog();
            Assert.IsFalse(dialog.IsHandleCreated);
            var grid = Field<DataGridView>(dialog, "_grid");
            Assert.AreEqual(dark, dialog.BackColor.GetBrightness() < .5f);
            Assert.AreEqual(dark, grid.BackgroundColor.GetBrightness() < .5f);
            Assert.IsFalse(grid.EnableHeadersVisualStyles, "Native light header styling must not override the explicit dialog palette");
            Assert.AreEqual(dark, grid.ColumnHeadersDefaultCellStyle.BackColor.GetBrightness() < .5f);
            Assert.IsGreaterThan(.4f, Math.Abs(grid.ColumnHeadersDefaultCellStyle.ForeColor.GetBrightness()
                - grid.ColumnHeadersDefaultCellStyle.BackColor.GetBrightness()));
            var rowStyle = grid.Rows[0].InheritedStyle;
            Assert.IsGreaterThan(.4f, Math.Abs(rowStyle.SelectionForeColor.GetBrightness()
                - rowStyle.SelectionBackColor.GetBrightness()), "Selected font names must remain readable");
            Assert.IsTrue(grid.ReadOnly);
            Assert.IsGreaterThan(0, grid.Rows.Count);
        }
        finally { ColorThemeService.SetActiveTheme(original); }
    }

    [STATestMethod]
    [DataRow("dark", true)]
    [DataRow("default-light", false)]
    public void FormatterListAndPathAreThemedBeforeDisplay(string theme, bool dark)
    {
        InitializeStyles();
        var original = ColorThemeService.ActiveThemeId;
        try
        {
            ColorThemeService.SetActiveTheme(theme);
            using var dialog = new CodeFormatterSettingsDialog(new CodeFormatterSettings(), () => {});
            Assert.IsFalse(dialog.IsHandleCreated);
            var grid = Field<DataGridView>(dialog, "_toolList");
            Assert.AreEqual(dark, grid.DefaultCellStyle!.BackColor.GetBrightness() < .5f, "Unthemed initial control: DataGridView");
            Assert.IsGreaterThan(.4f, Math.Abs(grid.DefaultCellStyle.ForeColor.GetBrightness() - grid.DefaultCellStyle.BackColor.GetBrightness()));
            Assert.IsFalse(grid.EnableHeadersVisualStyles, "Native light header styling must not override the dialog palette");
            Assert.AreEqual(dark, grid.ColumnHeadersDefaultCellStyle.BackColor.GetBrightness() < .5f);
            var pathBox = Field<TextBox>(dialog, "_pathTextBox");
            Assert.AreEqual(dark, pathBox.BackColor.GetBrightness() < .5f, "Unthemed initial control: TextBox");
            Assert.IsGreaterThan(.4f, Math.Abs(pathBox.ForeColor.GetBrightness() - pathBox.BackColor.GetBrightness()));
            var link = Field<LinkLabel>(dialog, "_websiteLink");
            foreach (var color in new[] { link.LinkColor, link.ActiveLinkColor, link.VisitedLinkColor, link.DisabledLinkColor })
                Assert.IsGreaterThan(4.5, Contrast(color, link.BackColor), "Website link must remain readable in every interaction state");
        }
        finally { ColorThemeService.SetActiveTheme(original); }
    }

    [STATestMethod]
    [DataRow("dark", true)]
    [DataRow("default-light", false)]
    public void ShortcutAndFormatterListsShareOneTableStyle(string theme, bool dark)
    {
        InitializeStyles();
        var original = ColorThemeService.ActiveThemeId;
        try
        {
            ColorThemeService.SetActiveTheme(theme);
            using var shortcuts = new ShortcutDialog(new ShortcutManager(new ShortcutSettings()));
            using var formatter = new CodeFormatterSettingsDialog(new CodeFormatterSettings(), () => {});
            Assert.IsFalse(shortcuts.IsHandleCreated);
            Assert.IsFalse(formatter.IsHandleCreated);
            var shortcutGrid = Field<DataGridView>(shortcuts, "_grid");
            var formatterGrid = Field<DataGridView>(formatter, "_toolList");
            Assert.AreEqual(formatter.BackColor, shortcuts.BackColor, "Both windows must use the same background");
            // Every colour the two tables paint with must agree: header, rows, selection, lines.
            foreach (var (name, left, right) in new (string, DataGridViewCellStyle, DataGridViewCellStyle)[]
            {
                ("header", formatterGrid.ColumnHeadersDefaultCellStyle, shortcutGrid.ColumnHeadersDefaultCellStyle),
                ("row", formatterGrid.DefaultCellStyle!, shortcutGrid.DefaultCellStyle!),
            })
            {
                Assert.AreEqual(left.BackColor, right.BackColor, $"{name} background");
                Assert.AreEqual(left.ForeColor, right.ForeColor, $"{name} text");
                Assert.AreEqual(left.SelectionBackColor, right.SelectionBackColor, $"{name} selection");
                Assert.AreEqual(left.SelectionForeColor, right.SelectionForeColor, $"{name} selected text");
                Assert.AreEqual(left.Font?.Style, right.Font?.Style, $"{name} font weight");
            }
            Assert.AreEqual(formatterGrid.GridColor, shortcutGrid.GridColor, "Grid line colour");
            Assert.AreEqual(formatterGrid.CellBorderStyle, shortcutGrid.CellBorderStyle, "Cell border style");
            Assert.IsFalse(shortcutGrid.EnableHeadersVisualStyles, "Native light header styling must not override the dialog palette");
            // The style the user asked to keep: a bold header, and a full border round every cell so
            // that the header and the rows are boxed the same way (the grid's own default).
            Assert.AreEqual(FontStyle.Bold, shortcutGrid.ColumnHeadersDefaultCellStyle.Font?.Style, "The shortcut header must be bold");
            Assert.AreEqual(DataGridViewCellBorderStyle.Single, shortcutGrid.CellBorderStyle, "Every cell must have a full single-line border");
            Assert.AreEqual(DataGridViewHeaderBorderStyle.Single, shortcutGrid.ColumnHeadersBorderStyle, "The header cells must be boxed like the rows");
            // Both follow the theme, and the selected row stays readable.
            Assert.AreEqual(dark, shortcutGrid.ColumnHeadersDefaultCellStyle.BackColor.GetBrightness() < .5f);
            Assert.AreEqual(dark, shortcutGrid.DefaultCellStyle!.BackColor.GetBrightness() < .5f);
            var rowStyle = shortcutGrid.Rows[0].InheritedStyle;
            Assert.IsGreaterThan(.4f, Math.Abs(rowStyle.SelectionForeColor.GetBrightness() - rowStyle.SelectionBackColor.GetBrightness()),
                "Selected rows must remain readable");
            Assert.AreEqual(dark, formatterGrid.DefaultCellStyle!.BackColor.GetBrightness() < .5f);
            Assert.IsGreaterThan(0, shortcutGrid.Rows.Count);
            Assert.IsGreaterThan(0, formatterGrid.Rows.Count);
        }
        finally { ColorThemeService.SetActiveTheme(original); }
    }

    /// <summary>
    /// Every cell carries a full border: a horizontal line in the theme's line colour runs between
    /// the header and the first row across the whole table, and a vertical one runs down a column
    /// edge through a data row. Checking the horizontal line alone once let a table through whose
    /// header was boxed in but whose rows had no vertical lines at all.
    /// </summary>
    private static void AssertTableLinesFollowTheTheme(Bitmap image, Rectangle header, Rectangle firstRow, Rectangle secondRow, string trace)
    {
        var expected = ColorThemeService.GetActiveColors().GetValueOrDefault("bg-selected", SystemColors.ControlDark).ToArgb();
        var width = secondRow.Right - secondRow.Left;
        // The grid's client coordinates are already image coordinates here.
        var horizontal = 0;
        for (var x = secondRow.Left; x < secondRow.Right; x++)
        {
            for (var y = header.Bottom - 2; y <= header.Bottom + 1 && y < image.Height; y++)
            {
                if (image.GetPixel(x, y).ToArgb() == expected) { horizontal++; break; }
            }
        }
        Assert.IsGreaterThan(width / 2, horizontal, trace + " — a horizontal line in the theme's line colour must run between header and rows");

        // The left edge of the second column, looked at across a row where nothing is selected.
        var left = secondRow.Left;
        var height = secondRow.Bottom - secondRow.Top;
        var vertical = 0;
        for (var y = secondRow.Top; y < secondRow.Bottom; y++)
        {
            for (var x = left - 1; x <= left + 1; x++)
            {
                if (image.GetPixel(x, y).ToArgb() == expected) { vertical++; break; }
            }
        }
        Assert.IsGreaterThan(height / 2, vertical, trace + " — a vertical line in the theme's line colour must run down a column edge through the rows");
    }

    private static void InitializeStyles()
    {
        LocTestHelper.EnsureInitialized();
        var styles = Path.Combine(AppContext.BaseDirectory, "Resources", "Styles");
        StyleService.Initialize(styles);
        ColorThemeService.Initialize(styles);
    }

    private static T Field<T>(object instance, string name) =>
        (T)instance.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(instance)!;

    private static double Contrast(Color left, Color right)
    {
        static double Channel(byte value)
        {
            var x = value / 255.0;
            return x <= .04045 ? x / 12.92 : Math.Pow((x + .055) / 1.055, 2.4);
        }
        static double Luminance(Color color) => .2126 * Channel(color.R) + .7152 * Channel(color.G) + .0722 * Channel(color.B);
        var l = Luminance(left);
        var r = Luminance(right);
        return (Math.Max(l, r) + .05) / (Math.Min(l, r) + .05);
    }

    private sealed class DpiScope : IDisposable
    {
        private readonly nint _previous = SetThreadDpiAwarenessContext(-4);
        public void Dispose() => SetThreadDpiAwarenessContext(_previous);
    }
    [StructLayout(LayoutKind.Sequential)] private struct WindowRect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(nint window, out WindowRect rect);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(nint window);
    [DllImport("user32.dll")] private static extern nint SetThreadDpiAwarenessContext(nint context);
    [DllImport("user32.dll")] private static extern nint SendMessage(nint window, uint message, nint wparam, nint lparam);
    [DllImport("user32.dll")] private static extern bool PrintWindow(nint window, nint dc, uint flags);
    [DllImport("dwmapi.dll")] private static extern int DwmFlush();
}
