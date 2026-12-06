using MarkLeaf.Services.Styles;

namespace MarkLeaf.UI.Dialogs;

/// <summary>
/// 设置类窗口里表格的共同样式：粗体表头，每一格（表头和数据行）都有完整的单线边框，
/// 选中行取主题的选中色。「快捷键」和「代码格式化器」窗口都从这里取配色，保证两处表格
/// 看起来是同一种东西。不显式设置时 DataGridView 始终是系统的浅色样式，深色主题下会在
/// 窗口里嵌一块白表格。
/// </summary>
internal static class DialogTableStyle
{
    public static void Apply(DataGridView grid, IReadOnlyDictionary<string, Color> colors)
    {
        var window = DialogColors.Secondary;
        var row = DialogColors.Primary;
        var foreground = colors.GetValueOrDefault("text-primary", SystemColors.ControlText);
        var line = colors.GetValueOrDefault("bg-selected", SystemColors.ControlDark);
        var selection = colors.GetValueOrDefault("theme-light", SystemColors.Highlight);
        var selectedText = colors.GetValueOrDefault("text-selected", SystemColors.HighlightText);
        var header = new DataGridViewCellStyle
        {
            Font = new Font(grid.Font, FontStyle.Bold),
            BackColor = window,
            ForeColor = foreground,
            SelectionBackColor = window,
            SelectionForeColor = foreground,
        };
        var cell = new DataGridViewCellStyle
        {
            BackColor = row,
            ForeColor = foreground,
            SelectionBackColor = selection,
            SelectionForeColor = selectedText,
        };

        // 不关掉系统视觉样式，表头会一直是浅色，即使行已经是深色的。
        grid.EnableHeadersVisualStyles = false;
        grid.BackgroundColor = row;
        grid.BorderStyle = BorderStyle.None;
        // 表头和数据行用同一种边框：每一格上下左右都有单线，外圈也有一周。
        // 只给数据行画横线时，表头仍会带完整的框，整张表看起来只有表头一格是框起来的。
        grid.CellBorderStyle = DataGridViewCellBorderStyle.Single;
        grid.GridColor = line;
        grid.ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.Single;
        grid.ColumnHeadersDefaultCellStyle = header;
        grid.DefaultCellStyle = cell;
    }
}
