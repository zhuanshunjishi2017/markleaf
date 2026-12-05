using System.Runtime.InteropServices;
using MarkLeaf.Native;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Controls;

namespace MarkLeaf.UI;

internal sealed partial class MainForm
{
    /// <summary>
    /// 深色模式下菜单栏由本应用自绘。系统菜单项高度按系统菜单字体随缩放线性放大,
    /// 若文字跟着项高走,100% 偏小、200% 偏大。这里改为项高与文字都按应用自己的
    /// 固定基准乘以缩放比例:项高取 9 磅文字加固定留白,文字取 9 磅,二者比例在
    /// 任何缩放下一致。
    /// </summary>
    private void ConfigureMenuBarTypography(int dpi, int itemHeight = 0)
    {
        _menuBarTextFont?.Dispose();
        _menuBarTextFont = SidebarGdi.UiFont(dpi);
        if (_menuDarkMode && IsHandleCreated && !IsDisposed)
        {
            NativeMethods.DrawMenuBar(Handle);
        }
    }

    /// <summary>菜单栏项高(像素): 9 磅文字 + 上下各 4 DIP 留白。</summary>
    private static int MenuBarItemHeight(int dpi)
        => (int)Math.Round(SidebarGdi.FontPixels(SidebarGdi.UiFontPoints, dpi))
           + SidebarGdi.ScaleForDpi(8, dpi);

    /// <summary>
    /// 「使用自绘菜单栏」样式下，点击顶级菜单弹出与标签页栏相同的自绘菜单，不再进入系统菜单循环。
    /// 返回 false 表示这条消息应当原样交给系统。
    /// </summary>
    private bool TryOpenSelfDrawnMenuBarMenu(ref Message m)
    {
        if (!MenuBarInteraction.IsPointerDownOnBar(m.Msg, m.WParam)) return false;

        var style = _settings.Appearance.MenuBarStyle;
        var point = MenuBarInteraction.ScreenPoint(m.LParam);
        // 没有菜单栏（全屏、标签页栏菜单）或当前样式使用系统菜单时，仍交给系统处理。
        if (!MenuBarInteraction.UsesSelfDrawnPopups(style)) return false;

        var items = GetMenuBarItemBounds();
        var index = MenuBarInteraction.IndexOfItem(items, point);
        // 没命中菜单项（点了菜单栏右侧空白）或这个菜单没有内容时，仍交给系统处理，避免点击落空。
        if (index < 0 || !_menuService.HasSelfDrawnTopLevelMenuContent(index))
        {
            _logger.Info($"Menu bar press at {point.X},{point.Y} falls back to the system menu: items={items.Count} index={index}.");
            return false;
        }

        var anchor = MenuBarInteraction.Anchor(items[index]);
        // 弹出窗口和重绘菜单栏都推迟到这条非客户区消息处理完之后，避免在菜单栏的绘制过程中重入。
        BeginInvoke(new Action(() =>
        {
            if (IsDisposed || Disposing || !IsHandleCreated) return;
            // 弹出菜单的深浅跟随当前主题：「使用自绘菜单栏」下菜单栏恒按深色重绘，
            // 但浅色主题下弹出的菜单应当是浅色的。
            _ = ShowSelfDrawnTopLevelMenuAsync(
                index, anchor, items, ColorThemeService.IsActiveThemeDark(), SetOpenMenuBarItem);
        }));
        return true;
    }

    /// <summary>菜单栏各顶级项的屏幕坐标，顺序与顶级菜单索引一致（文件、编辑、插入、格式、视图、帮助）。</summary>
    private IReadOnlyList<Rectangle> GetMenuBarItemBounds()
    {
        var menu = IsHandleCreated && !IsDisposed ? NativeMethods.GetMenu(Handle) : 0;
        var count = menu == 0 ? 0 : NativeMethods.GetMenuItemCount(menu);
        if (count <= 0) return Array.Empty<Rectangle>();

        var items = new Rectangle[count];
        for (var position = 1; position <= count; position++)
        {
            var info = new MenuBarDarkMode.MenuBarInfo { CbSize = Marshal.SizeOf<MenuBarDarkMode.MenuBarInfo>() };
            // 缺任何一项的坐标都会让后面的索引错位，整体放弃，改走系统菜单。
            if (!MenuBarDarkMode.GetMenuBarInfo(Handle, MenuBarDarkMode.ObjidMenuId, position, ref info))
            {
                return Array.Empty<Rectangle>();
            }

            items[position - 1] = Rectangle.FromLTRB(
                info.RcBar.Left, info.RcBar.Top, info.RcBar.Right, info.RcBar.Bottom);
        }

        return items;
    }

    /// <summary>自绘菜单弹出期间让对应的菜单栏项保持高亮；传 -1 表示没有打开的菜单。</summary>
    private void SetOpenMenuBarItem(int index)
    {
        if (_openMenuBarIndex == index) return;
        _openMenuBarIndex = index;
        if (IsHandleCreated && !IsDisposed)
        {
            NativeMethods.DrawMenuBar(Handle);
        }
    }

    /// <summary>
    /// 拦截菜单项测量,把项高固定为应用自己的基准。不拦截时系统按系统菜单字体
    /// 给出项高,它会随缩放线性放大,导致 100% 偏小、200% 偏大。
    /// </summary>
    private void MeasureDarkMenuItem(ref Message m)
    {
        try
        {
            var info = Marshal.PtrToStructure<MenuBarDarkMode.UahMeasureMenuItem>(m.LParam);
            var text = GetMenuItemText(info.Um.HMenu, info.Umi.IPosition);
            info.Mis.ItemWidth = Math.Max(info.Mis.ItemWidth, MeasureMenuBarItemWidth(text));
            info.Mis.ItemHeight = MenuBarItemHeight(DeviceDpi);
            Marshal.StructureToPtr(info, m.LParam, false);
            m.Result = 1;
        }
        catch (ArgumentException)
        {
            base.WndProc(ref m);
        }
    }

    /// <summary>
    /// 菜单项宽度(像素): 文字按绘制时的字体和对齐方式量出,左右各留固定空白。
    /// 这个消息里系统不一定会填好宽度(有的环境给 0),只改高度会把宽度 0 原样交还给系统,
    /// 菜单栏就只剩一片背景。取系统给的宽度与这里量出的较大者,不会比原来更窄。
    /// </summary>
    private int MeasureMenuBarItemWidth(string text)
    {
        if (string.IsNullOrEmpty(text)) return 0;
        var size = TextRenderer.MeasureText(
            text,
            _menuBarTextFont ?? SystemFonts.MenuFont!,
            Size.Empty,
            TextFormatFlags.SingleLine | TextFormatFlags.NoPadding);
        return size.Width + SidebarGdi.ScaleForDpi(MenuBarItemHorizontalPadding, DeviceDpi);
    }

    private const int MenuBarItemHorizontalPadding = 16;

    private void OverpaintMenuSeparator()
    {
        try
        {
            MenuBarDarkMode.GetWindowRect(Handle, out var rcWindow);
            MenuBarDarkMode.GetClientRect(Handle, out var rcClient);
            var clientTopLeft = new System.Drawing.Point(0, 0);
            MenuBarDarkMode.ClientToScreen(Handle, ref clientTopLeft);

            var clientTop = clientTopLeft.Y - rcWindow.Top;
            var stripLeft = clientTopLeft.X - rcWindow.Left;
            var stripWidth = rcClient.Right - rcClient.Left;

            var dc = MenuBarDarkMode.GetWindowDC(Handle);
            if (dc == 0) return;
            try
            {
                using var g = Graphics.FromHdc(dc);
                g.FillRectangle(_menuSeparatorBrush, stripLeft, clientTop - 1, stripWidth, 1);
            }
            finally
            {
                MenuBarDarkMode.ReleaseDC(Handle, dc);
            }
        }
        catch (ArgumentException) { }
    }

    private void DrawMenuBarBackground(ref Message m)
    {
        try
        {
            var um = Marshal.PtrToStructure<MenuBarDarkMode.UahMenu>(m.LParam);
            if (um.Hdc == 0) return;

            var mbi = new MenuBarDarkMode.MenuBarInfo { CbSize = Marshal.SizeOf<MenuBarDarkMode.MenuBarInfo>() };
            if (!MenuBarDarkMode.GetMenuBarInfo(Handle, MenuBarDarkMode.ObjidMenuId, 0, ref mbi))
                return;

            MenuBarDarkMode.GetWindowRect(Handle, out var rcWindow);
            var rc = mbi.RcBar;
            rc.Left -= rcWindow.Left;
            rc.Top -= rcWindow.Top;
            rc.Right -= rcWindow.Left;
            rc.Bottom -= rcWindow.Top;

            using var g = Graphics.FromHdc(um.Hdc);
            g.FillRectangle(_menuBgBrush, rc.Left, rc.Top, rc.Right - rc.Left, rc.Bottom - rc.Top);
            m.Result = 0;
        }
        catch (ArgumentException) { }
    }

    private void DrawDarkMenuItem(ref Message m)
    {
        try
        {
            var di = Marshal.PtrToStructure<MenuBarDarkMode.UahDrawMenuItem>(m.LParam);
            var rc = di.Dis.RcItem;
            var state = di.Dis.ItemState;

            var isSelected = (state & MenuBarDarkMode.OdsSelected) != 0;
            var isHot = (state & MenuBarDarkMode.OdsHotLight) != 0;
            var isDisabled = (state & (MenuBarDarkMode.OdsGrayed | MenuBarDarkMode.OdsDisabled)) != 0;
            // 自绘菜单弹出期间系统不会选中对应的菜单栏项，由这里保持高亮。
            var isOpen = di.Umi.IPosition == _openMenuBarIndex;

            using var g = Graphics.FromHdc(di.Um.Hdc);

            g.FillRectangle(
                isSelected || isHot || isOpen ? _menuHighlightBrush : _menuBgBrush,
                rc.Left, rc.Top, rc.Right - rc.Left, rc.Bottom - rc.Top);

            var itemText = GetMenuItemText(di.Um.HMenu, di.Umi.IPosition);
            if (string.IsNullOrEmpty(itemText))
            {
                m.Result = 0;
                return;
            }

            // 首次绘制时按实际项高确定字号;缩放变化后由 ConfigureMenuBarTypography 重建。
            if (_menuBarItemHeight != rc.Bottom - rc.Top)
            {
                _menuBarItemHeight = rc.Bottom - rc.Top;
                ConfigureMenuBarTypography(DeviceDpi, _menuBarItemHeight);
            }

            var color = isDisabled ? ((SolidBrush)_menuDisabledBrush).Color
                                   : ((SolidBrush)_menuTextBrush).Color;
            var textRect = new Rectangle(rc.Left, rc.Top, rc.Right - rc.Left, rc.Bottom - rc.Top);
            var prefixFlags = (state & MenuBarDarkMode.OdsNoAccel) != 0
                ? TextFormatFlags.HidePrefix
                : TextFormatFlags.Default;

            TextRenderer.DrawText(g, itemText, _menuBarTextFont ?? SystemFonts.MenuFont!, textRect, color,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter
                | TextFormatFlags.SingleLine | prefixFlags);
            m.Result = 0;
        }
        catch (ArgumentException) { }
    }

    private static string GetMenuItemText(nint hMenu, int position)
    {
        if (hMenu == 0) return "";

        var info = new MenuItemInfoW();
        info.cbSize = (uint)Marshal.SizeOf<MenuItemInfoW>();
        info.fMask = MiiString;
        info.dwTypeData = nint.Zero;
        info.cch = 0;

        if (!GetMenuItemInfoW(hMenu, (uint)position, true, ref info))
            return "";

        info.cch += 1;
        info.dwTypeData = Marshal.AllocHGlobal((int)(info.cch * 2));

        try
        {
            if (!GetMenuItemInfoW(hMenu, (uint)position, true, ref info))
                return "";

            return Marshal.PtrToStringUni(info.dwTypeData, (int)info.cch) ?? "";
        }
        finally
        {
            Marshal.FreeHGlobal(info.dwTypeData);
        }
    }

    private const uint MiiString = 0x00000040;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MenuItemInfoW
    {
        public uint cbSize;
        public uint fMask;
        public uint fType;
        public uint fState;
        public uint wID;
        public nint hSubMenu;
        public nint hbmpChecked;
        public nint hbmpUnchecked;
        public nint dwItemData;
        public nint dwTypeData;
        public uint cch;
        public nint hbmpItem;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool GetMenuItemInfoW(nint hMenu, uint uItem, bool fByPosition, ref MenuItemInfoW lpmii);
}
