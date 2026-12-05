using MarkLeaf.Commands;
using MarkLeaf.Editor;
using MarkLeaf.Native;
using MarkLeaf.Services;
using MarkLeaf.Services.Settings;

namespace MarkLeaf.Tests;

[TestClass]
public sealed class MenuBarInteractionTests
{
    [TestMethod]
    [DataRow(MenuBarStyle.Always, true)]
    [DataRow(MenuBarStyle.System, false)]
    [DataRow(MenuBarStyle.TabBar, false)]
    public void OnlyTheOwnerDrawnMenuBarStyleUsesSelfDrawnPopups(MenuBarStyle style, bool expected)
    {
        // 「使用自绘菜单栏」在深色和浅色主题下都用自绘菜单，与当前主题无关。
        // 「使用系统菜单栏」保持系统菜单；「在标签页栏显示菜单」不显示菜单栏，不经过这里。
        Assert.AreEqual(expected, MenuBarInteraction.UsesSelfDrawnPopups(style));
    }

    [TestMethod]
    public void MenuBarStyleValuesStayStableForSavedSettings()
    {
        // 这些数值会写进 settings.json，改动会让已保存的菜单样式错位。经由名称反射读取，
        // 这样有人改动枚举定义时这里才会失败。
        int Value(string name) => Convert.ToInt32(typeof(MenuBarStyle).GetField(name)!.GetRawConstantValue());

        Assert.AreEqual(1, Value(nameof(MenuBarStyle.Always)));
        Assert.AreEqual(2, Value(nameof(MenuBarStyle.System)));
        Assert.AreEqual(3, Value(nameof(MenuBarStyle.TabBar)));
        // 0 是已移除的「仅在深色主题下自绘菜单栏」，不能再分配给别的样式。
        Assert.IsFalse(Enum.IsDefined(typeof(MenuBarStyle), 0));
    }

    [TestMethod]
    public void OnlyLeftPressesOnTheMenuBarOpenTheSelfDrawnMenu()
    {
        const int htMenu = 5;
        const int htCaption = 2;
        const int wmNcRButtonDown = 0x00A4;
        const int wmNcMouseMove = 0x00A0;

        Assert.IsTrue(MenuBarInteraction.IsPointerDownOnBar(MenuBarInteraction.WmNcLButtonDown, htMenu));
        Assert.IsTrue(MenuBarInteraction.IsPointerDownOnBar(MenuBarInteraction.WmNcLButtonDoubleClick, htMenu));
        Assert.IsFalse(MenuBarInteraction.IsPointerDownOnBar(MenuBarInteraction.WmNcLButtonDown, htCaption),
            "标题栏上的按下不属于菜单栏");
        Assert.IsFalse(MenuBarInteraction.IsPointerDownOnBar(wmNcRButtonDown, htMenu), "右键保持系统行为");
        Assert.IsFalse(MenuBarInteraction.IsPointerDownOnBar(wmNcMouseMove, htMenu), "移动消息不是按下");
    }

    [TestMethod]
    public void PointerCoordinatesUnpackAsSignedScreenPairs()
    {
        var positive = MenuBarInteraction.ScreenPoint((nint)((170 << 16) | 238));
        var negative = MenuBarInteraction.ScreenPoint(unchecked((nint)(long)(int)0xFFECFCF0));

        Assert.AreEqual(new Point(238, 170), positive);
        Assert.AreEqual(new Point(-784, -20), negative);
    }

    [TestMethod]
    public void PressLandsOnTheItemUnderItAndMissesGaps()
    {
        var items = new[]
        {
            new Rectangle(211, 161, 54, 19),
            new Rectangle(265, 161, 54, 19),
            new Rectangle(319, 161, 51, 19),
        };

        Assert.AreEqual(0, MenuBarInteraction.IndexOfItem(items, new Point(238, 170)));
        Assert.AreEqual(1, MenuBarInteraction.IndexOfItem(items, new Point(265, 161)), "左上边界属于该项");
        Assert.AreEqual(2, MenuBarInteraction.IndexOfItem(items, new Point(319, 179)));
        Assert.AreEqual(-1, MenuBarInteraction.IndexOfItem(items, new Point(211, 180)), "下边界不属于该项");
        Assert.AreEqual(-1, MenuBarInteraction.IndexOfItem(items, new Point(400, 170)), "菜单栏右侧空白");
        Assert.AreEqual(-1, MenuBarInteraction.IndexOfItem([], new Point(238, 170)), "没有菜单栏");
    }

    [TestMethod]
    public void PopupAnchorsToTheBottomLeftOfThePressedItem()
    {
        Assert.AreEqual(new Point(211, 180), MenuBarInteraction.Anchor(new Rectangle(211, 161, 54, 19)));
    }

    [TestMethod]
    [DataRow(0, true)]
    [DataRow(5, true)]
    [DataRow(6, false)]
    public void MenuBarProbeReportsWhetherATopLevelMenuHasContent(int menuIndex, bool expected)
    {
        Loc.Initialize(LocalesDirectory, "zh-CN");
        var shortcuts = new ShortcutManager(new ShortcutSettings());
        using var service = new NativeMenuService(new CommandRouter(shortcuts, _ => new CommandState(true), _ => { }),
            shortcuts, () => [], () => [], () => "serif", () => 100, () => "light", () => false,
            () => true, () => false, () => "zh-CN", () => Array.Empty<NativeMenuService.DocumentTabMenuEntry>(), () => -1);

        // 文件到帮助都有内容可显示；越界的索引没有菜单，调用方应改走系统菜单。
        Assert.AreEqual(expected, service.HasSelfDrawnTopLevelMenuContent(menuIndex));
    }

    private static string LocalesDirectory => Path.Combine(
        Path.GetDirectoryName(typeof(Program).Assembly.Location)!, "Resources", "Locales");

    [TestMethod]
    public void MainWindowRoutesMenuBarPressesIntoTheSharedSelfDrawnMenuFlow()
    {
        var directory = new DirectoryInfo(AppContext.BaseDirectory);
        var expectedSource = Path.Combine("apps", "windows", "MarkLeaf", "UI", "MainForm.Menu.cs");
        while (directory is not null && !File.Exists(Path.Combine(directory.FullName, expectedSource)))
        {
            directory = directory.Parent;
        }

        Assert.IsNotNull(directory, "repository root not found");
        var uiDirectory = Path.Combine(directory.FullName, "apps", "windows", "MarkLeaf", "UI");
        var windowSource = File.ReadAllText(Path.Combine(uiDirectory, "MainForm.cs"));
        var menuSource = File.ReadAllText(Path.Combine(uiDirectory, "MainForm.Menu.cs"));
        var commandsSource = File.ReadAllText(Path.Combine(uiDirectory, "MainForm.Commands.cs"));

        Assert.Contains("if (TryOpenSelfDrawnMenuBarMenu(ref message))", windowSource, StringComparison.Ordinal);
        Assert.Contains("info.Mis.ItemWidth = Math.Max(info.Mis.ItemWidth, MeasureMenuBarItemWidth(text));", menuSource, StringComparison.Ordinal);
        Assert.Contains("ShowSelfDrawnTopLevelMenuAsync(", menuSource, StringComparison.Ordinal);
        Assert.Contains("if (!MenuBarInteraction.UsesSelfDrawnPopups(style)) return false;", menuSource, StringComparison.Ordinal);
        Assert.Contains("_menuService.HasSelfDrawnTopLevelMenuContent(index))", menuSource, StringComparison.Ordinal);
        Assert.Contains("_ = ShowSelfDrawnTopLevelMenuAsync(", menuSource, StringComparison.Ordinal);
        Assert.Contains(
            "index, anchor, items, ColorThemeService.IsActiveThemeDark(), SetOpenMenuBarItem);",
            menuSource, StringComparison.Ordinal);
        Assert.Contains("if (IsDisposed || Disposing || !IsHandleCreated) return;", menuSource, StringComparison.Ordinal);
        Assert.Contains("var isOpen = di.Umi.IPosition == _openMenuBarIndex;", menuSource, StringComparison.Ordinal);
        Assert.Contains(
            "isSelected || isHot || isOpen ? _menuHighlightBrush : _menuBgBrush",
            menuSource, StringComparison.Ordinal);
        Assert.Contains("if (run == _selfDrawnMenuRun) setOpenIndex(-1);", commandsSource, StringComparison.Ordinal);
    }
}
