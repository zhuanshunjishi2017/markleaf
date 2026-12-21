using System.Reflection;
using System.Text.Json;
using System.Text.RegularExpressions;
using MarkLeaf.Services;
using MarkLeaf.Services.OptionalFonts;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Dialogs;

namespace MarkLeaf.Tests;

/// <summary>「管理可选字体」窗口的内容：每个字体包一行，按钮跟着选中的行和它的状态走。</summary>
[TestClass]
public sealed class OptionalFontsDialogTests
{
    private OptionalFontTestSupport.FakeFontSystem _system = null!;

    [TestInitialize]
    public void SetUp()
    {
        LocTestHelper.EnsureInitialized();
        var styles = Path.Combine(AppContext.BaseDirectory, "Resources", "Styles");
        StyleService.Initialize(styles);
        ColorThemeService.Initialize(styles);
        _system = new OptionalFontTestSupport.FakeFontSystem();
    }

    [TestCleanup]
    public void TearDown() => _system.DeleteAll();

    private OptionalFontsDialog OpenDialog(string? currentStyleId) => new(
        new OptionalFontInstaller(_system, Path.Combine(_system.Root, "optional-fonts.json")),
        currentStyleId);

    private static T Field<T>(object instance, string name) =>
        (T)instance.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(instance)!;

    [STATestMethod]
    public void ListsOneRowPerPackWithItsStatus()
    {
        // Computer Modern 的字体都已经在系统里（别的途径装的）
        var modern = OptionalFontCatalog.Packs.Single(pack => pack.Id == "computer-modern");
        foreach (var file in modern.Files)
        {
            _system.External.Add(file.FileName);
        }
        using var dialog = OpenDialog(currentStyleId: "latex");
        var grid = Field<DataGridView>(dialog, "_grid");

        Assert.HasCount(OptionalFontCatalog.Packs.Count, grid.Rows);
        Assert.AreEqual(StyleService.TryGetStyle("latex")?.DisplayName, grid.Rows[0].Cells[0].Value);
        Assert.AreEqual("Computer Modern", grid.Rows[0].Cells[1].Value);
        Assert.AreEqual(Loc.Get("dialog.optionalFontsStatusExternal"), grid.Rows[0].Cells[2].Value);
        Assert.AreEqual("霞鹜文楷", grid.Rows[1].Cells[1].Value);
        Assert.AreEqual(Loc.Get("dialog.optionalFontsStatusMissing"), grid.Rows[1].Cells[2].Value);
        Assert.AreEqual("汇文/朝华字体", grid.Rows[2].Cells[1].Value);
        foreach (DataGridViewRow row in grid.Rows)
        {
            foreach (DataGridViewCell cell in row.Cells)
            {
                Assert.AreEqual(cell.Value?.ToString(), cell.ToolTipText);
            }
        }
        // 当前样式（LaTeX）的字体齐了：没有提示
        Assert.AreEqual("", Field<Label>(dialog, "_notice").Text);
    }

    /// <summary>
    /// 窗口用到的每一句话在每种语言里都要有译文：缺了的话界面上会直接显示键名
    /// （比如标题变成 &lt;dialog.optionalFontsTitle&gt;），而现有测试只比较各语言之间的键是否一致。
    /// </summary>
    [TestMethod]
    public void EveryStringTheWindowUsesHasATranslationInEveryLanguage()
    {
        // 测试输出在 apps\windows\tests\MarkLeaf.Tests\bin\… 下，往上找到应用目录 apps\windows\MarkLeaf
        var directory = new DirectoryInfo(AppContext.BaseDirectory);
        while (directory is not null && !File.Exists(Path.Combine(directory.FullName, "MarkLeaf", "MarkLeaf.csproj")))
        {
            directory = directory.Parent;
        }
        if (directory is null)
        {
            Assert.Inconclusive("The application's source files are not next to the test output.");
        }
        var sourceRoot = Path.Combine(directory!.FullName, "MarkLeaf");
        var source = File.ReadAllText(Path.Combine(sourceRoot, "UI", "Dialogs", "OptionalFontsDialog.cs"));
        var keys = Regex.Matches(source, "\"(dialog\\.optionalFonts[A-Za-z0-9]*)\"")
            .Select(match => match.Groups[1].Value)
            .Distinct(StringComparer.Ordinal)
            .ToArray();
        Assert.IsGreaterThan(0, keys.Length, "no strings found in the window's source");

        var locales = Path.Combine(Path.GetDirectoryName(typeof(Program).Assembly.Location)!, "Resources", "Locales");
        var files = Directory.GetFiles(locales, "*.json");
        Assert.IsGreaterThanOrEqualTo(4, files.Length, "the four language tables are missing from the test output");
        foreach (var file in files)
        {
            using var document = JsonDocument.Parse(File.ReadAllBytes(file));
            var table = document.RootElement;
            foreach (var key in keys)
            {
                Assert.IsTrue(table.TryGetProperty(key, out var text), $"{Path.GetFileName(file)} has no {key}");
                Assert.IsNotNull(text.GetString(), $"{Path.GetFileName(file)}: {key} has no text");
            }
        }
    }

    [STATestMethod]
    public void TheNoticeNamesThePacksTheCurrentStyleIsMissing()
    {
        using var dialog = OpenDialog(currentStyleId: "notebook");

        Assert.AreEqual(
            Loc.Format("dialog.optionalFontsCurrentStyleMissing", StyleService.TryGetStyle("notebook")!.DisplayName, "霞鹜文楷"),
            Field<Label>(dialog, "_notice").Text);
    }

    [STATestMethod]
    public void ButtonsFollowTheSelectedRowAndItsStatus()
    {
        var modern = OptionalFontCatalog.Packs.Single(pack => pack.Id == "computer-modern");
        foreach (var file in modern.Files)
        {
            _system.External.Add(file.FileName);
        }
        using var dialog = OpenDialog(currentStyleId: null);
        var grid = Field<DataGridView>(dialog, "_grid");
        var install = Field<Button>(dialog, "_installSelectedButton");
        var installAll = Field<Button>(dialog, "_installAllButton");
        var uninstall = Field<Button>(dialog, "_uninstallButton");
        var license = Field<Button>(dialog, "_licenseButton");

        // 刚打开时没有选中任何一行：对所选行起作用的按钮都不可用
        Assert.IsFalse(install.Enabled);
        Assert.IsFalse(uninstall.Enabled);
        Assert.IsFalse(license.Enabled);
        Assert.IsTrue(installAll.Enabled, "two packs are still missing");

        // 未安装的包：可以安装、可以看许可证，没什么可卸载的
        grid.ClearSelection();
        grid.CurrentCell = null;
        grid.Rows[1].Selected = true;
        grid.CurrentCell = grid.Rows[1].Cells[0];
        Assert.IsTrue(install.Enabled);
        Assert.IsFalse(uninstall.Enabled);
        Assert.IsTrue(license.Enabled);

        // 别的途径装好的包：不需要安装，MarkLeaf 也没有什么可卸载的
        grid.ClearSelection();
        grid.CurrentCell = null;
        grid.Rows[0].Selected = true;
        grid.CurrentCell = grid.Rows[0].Cells[0];
        Assert.IsFalse(install.Enabled);
        Assert.IsFalse(uninstall.Enabled);
        Assert.IsTrue(license.Enabled);
    }
}
