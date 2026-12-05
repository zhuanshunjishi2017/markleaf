using System.Runtime.InteropServices;
using MarkLeaf.Native;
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

            using var g = Graphics.FromHdc(di.Um.Hdc);

            g.FillRectangle(
                isSelected || isHot ? _menuHighlightBrush : _menuBgBrush,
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
