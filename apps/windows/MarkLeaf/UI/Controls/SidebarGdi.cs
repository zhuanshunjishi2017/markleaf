using System.Drawing.Drawing2D;

namespace MarkLeaf.UI.Controls;

internal static class SidebarGdi
{
    public static GraphicsPath CreateRoundedRect(Rectangle bounds, int radius)
    {
        var d = radius * 2;
        var path = new GraphicsPath();
        path.AddArc(bounds.X, bounds.Y, d, d, 180, 90);
        path.AddArc(bounds.Right - d, bounds.Y, d, d, 270, 90);
        path.AddArc(bounds.Right - d, bounds.Bottom - d, d, d, 0, 90);
        path.AddArc(bounds.X, bounds.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }

    /// <summary>以抗锯齿填充圆角矩形，自动保存/恢复 SmoothingMode。</summary>
    public static void FillRoundedRect(Graphics g, Rectangle bounds, int radius, Brush brush)
    {
        using var path = CreateRoundedRect(bounds, radius);
        var old = g.SmoothingMode;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.FillPath(brush, path);
        g.SmoothingMode = old;
    }

    /// <summary>以抗锯齿描边圆角矩形，自动保存/恢复 SmoothingMode。</summary>
    public static void DrawRoundedRect(Graphics g, Rectangle bounds, int radius, Pen pen)
    {
        using var path = CreateRoundedRect(bounds, radius);
        var old = g.SmoothingMode;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.DrawPath(pen, path);
        g.SmoothingMode = old;
    }

    public static int ScaleForDpi(this Control control, int value)
        => (int)Math.Round(value * control.DeviceDpi / 96d);

    /// <summary>
    /// DataGridView 默认关闭双缓冲：滚动时可见行被直接增量重画，高 DPI 下
    /// （如 200%）每帧像素量翻四倍，表现为逐行刷出的卡顿。DoubleBuffered
    /// 是 protected 成员，统一经反射打开。
    /// </summary>
    public static void EnableDoubleBuffering(this DataGridView grid)
        => typeof(DataGridView)
            .GetProperty("DoubleBuffered", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)
            ?.SetValue(grid, true);

    /// <summary>
    /// 按显式 DPI 把磅值字号换算为像素。GDI+ 的磅值字体按创建时 DC 的 DPI 换算，
    /// 部分宿主上下文（例如经 dotnet 宿主启动、进程处于 PerMonitor V1）中该值
    /// 不随显示器缩放更新，因此自绘控件统一按传入 DPI 以像素为单位重建字体。
    /// </summary>
    public static float FontPixels(float points, int dpi) => points * dpi / 72f;

    /// <summary>
    /// 按显式 DPI 缩放布局值。DPI 变更处理中必须传入事件给定的目标 DPI：
    /// Control.DeviceDpi 在 PerMonitor V1 上下文中会冻结在进程启动时的值。
    /// </summary>
    public static int ScaleForDpi(int value, int dpi) => (int)Math.Round(value * dpi / 96d);

    /// <summary>把物理像素换算为设备无关像素(96 DPI 基准),用于跨缩放保存尺寸。</summary>
    public static int ToDip(int pixels, int dpi) => (int)Math.Round(pixels * 96d / Math.Max(96, dpi));

    /// <summary>
    /// 自绘控件与同窗口标准控件共用的字体基准。字体族取系统界面字体,磅值固定为
    /// 9 磅而不跟随系统菜单/界面字体的磅值: 部分机器的系统字体被调到 11 磅以上,
    /// 按它换算会让自绘的菜单栏与状态栏明显偏大。固定 9 磅使应用内各处比例一致,
    /// 且接近 Windows 默认观感。
    /// </summary>
    public static string UiFontFamily => SystemFonts.MessageBoxFont?.FontFamily.Name ?? "Segoe UI";

    public const float UiFontPoints = 9F;

    /// <summary>按显式 DPI 以统一字体基准重建字体,单位取像素。</summary>
    public static Font UiFont(int dpi, float pointScale = 1F, FontStyle style = FontStyle.Regular)
        => new(UiFontFamily, FontPixels(UiFontPoints * pointScale, dpi), style, GraphicsUnit.Pixel);

    /// <summary>
    /// 让表格布局中按绝对像素设定行高的行跟随控件当前高度。
    /// 缩放变化后控件按新 DPI 重建了高度,但行高是创建时的绝对像素,
    /// 不同步会让内容被旧行高裁切。
    /// </summary>
    public static void SyncAbsoluteRowHeights(TableLayoutPanel layout, params Control[] rows)
    {
        if (layout is null) return;
        for (var index = 0; index < rows.Length && index < layout.RowStyles.Count; index++)
        {
            var style = layout.RowStyles[index];
            if (style.SizeType == SizeType.Absolute && rows[index] is not null)
            {
                style.Height = rows[index].Height;
            }
        }
        layout.PerformLayout();
    }

    public static int ScaleGapForDpi(this Control control)
        => control.DeviceDpi switch
        {
            96 => 0,
            120 => 3,
            144 => 9,
            168 => 12,
            192 => 16,
            216 => 20,
            240 => 25,
            _ => control.ScaleForDpi(6),
        };
}
