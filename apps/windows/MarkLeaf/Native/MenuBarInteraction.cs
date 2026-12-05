namespace MarkLeaf.Native;

/// <summary>
/// 点击原生菜单栏的顶级菜单时不再进入系统菜单循环，而是弹出与标签页栏菜单相同的自绘菜单。
/// 这里只放不依赖窗口的判定，便于契约测试；取坐标、重绘等窗口相关的部分留在 MainForm。
/// </summary>
internal static class MenuBarInteraction
{
    public const int WmNcLButtonDown = 0x00A1;
    public const int WmNcLButtonDoubleClick = 0x00A3;

    private const int HtMenu = 5;

    /// <summary>
    /// 点击顶级菜单时是否弹出自绘菜单。「使用自绘菜单栏」在深色和浅色主题下都用自绘菜单，
    /// 与当前主题无关；「使用系统菜单栏」保持系统菜单；「在标签页栏显示菜单」不显示菜单栏，
    /// 由标签页栏自己弹出。
    /// </summary>
    internal static bool UsesSelfDrawnPopups(Services.Settings.MenuBarStyle style) =>
        style == Services.Settings.MenuBarStyle.Always;

    /// <summary>鼠标在菜单栏上按下：非客户区左键按下，且命中测试结果是菜单栏。</summary>
    internal static bool IsPointerDownOnBar(int message, nint hitTest) =>
        message is WmNcLButtonDown or WmNcLButtonDoubleClick && hitTest == HtMenu;

    /// <summary>非客户区鼠标消息的 lParam 是屏幕坐标，横纵各占 16 位且有符号（多显示器时可能为负）。</summary>
    internal static Point ScreenPoint(nint lParam) => new(
        unchecked((short)(long)lParam),
        unchecked((short)((long)lParam >> 16)));

    /// <summary>按下位置落在哪个顶级菜单上；不在任何菜单项上时返回 -1。</summary>
    internal static int IndexOfItem(IReadOnlyList<Rectangle> items, Point point)
    {
        for (var index = 0; index < items.Count; index++)
        {
            if (items[index].Contains(point)) return index;
        }

        return -1;
    }

    /// <summary>自绘菜单的锚点：菜单项左下角，与标签页栏菜单一致。</summary>
    internal static Point Anchor(Rectangle item) => new(item.Left, item.Bottom);
}
