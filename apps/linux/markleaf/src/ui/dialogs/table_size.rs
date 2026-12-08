// 插入表格的尺寸选择(对齐 macOS TableSizePickerView):10×10 的网格随鼠标悬停高亮,
// 点一下即选定;下面的两个数字框可以填到 100×100。
use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;

use crate::l10n::trf;

use super::alert::{boxed_list, present, tr, ConfirmDialog, SelectionGuard};

/// 网格的可见范围(对齐 macOS TableSizePickerModel.visibleLimit)。
pub const VISIBLE_LIMIT: u32 = 10;
/// 初始尺寸(对齐 macOS defaultSize)。
pub const DEFAULT_SIZE: (u32, u32) = (3, 3);

const CELL: f64 = 22.0;
const GAP: f64 = 4.0;
const PADDING: f64 = 6.0;

/// 网格控件的边长。
pub fn grid_extent() -> f64 {
    2.0 * PADDING + VISIBLE_LIMIT as f64 * CELL + (VISIBLE_LIMIT - 1) as f64 * GAP
}

/// 格子 `(row, column)`(都从 1 起)的左上角。
fn cell_origin(row: u32, column: u32) -> (f64, f64) {
    (PADDING + (column - 1) as f64 * (CELL + GAP), PADDING + (row - 1) as f64 * (CELL + GAP))
}

/// 坐标落在哪个格子上,返回 `(行, 列)`(都从 1 起);落在缝隙或网格之外返回 None。
pub fn cell_at(x: f64, y: f64) -> Option<(u32, u32)> {
    let index = |at: f64| -> Option<u32> {
        if at < PADDING {
            return None;
        }
        let inner = at - PADDING;
        (inner % (CELL + GAP) < CELL && inner < VISIBLE_LIMIT as f64 * (CELL + GAP))
            .then(|| (inner / (CELL + GAP)) as u32 + 1)
    };
    Some((index(y)?, index(x)?))
}

/// 弹出表格尺寸选择;确认时把行列数交给 `on_confirm`,取消或关闭不做任何事。
/// 悬停网格会把数字框改成悬停到的尺寸,点一下等同「确定」。
pub fn prompt_table_size(
    parent: &impl IsA<gtk::Widget>,
    lang: &str,
    guard: &SelectionGuard,
    on_confirm: impl FnOnce(u32, u32) + 'static,
) {
    let rows = adw::SpinRow::with_range(1.0, 100.0, 1.0);
    rows.set_title(&tr(lang, "行数"));
    rows.set_numeric(true);
    rows.set_value(DEFAULT_SIZE.0 as f64);
    let columns = adw::SpinRow::with_range(1.0, 100.0, 1.0);
    columns.set_title(&tr(lang, "列数"));
    columns.set_numeric(true);
    columns.set_value(DEFAULT_SIZE.1 as f64);

    let grid = gtk::DrawingArea::new();
    grid.set_content_width(grid_extent() as i32);
    grid.set_content_height(grid_extent() as i32);
    grid.set_halign(gtk::Align::Center);
    // 悬停到的格子;离开网格后为 None。
    let hover: Rc<Cell<Option<(u32, u32)>>> = Rc::new(Cell::new(None));

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&grid);
    content.append(&boxed_list(&[&rows, &columns]));

    // 确认时读两个数字框的值:闭包各拿一份克隆,对话框参数里借用的是外面那两个。
    let on_confirm = {
        let rows = rows.clone();
        let columns = columns.clone();
        move || on_confirm(rows.value() as u32, columns.value() as u32)
    };
    let ConfirmDialog { dialog, confirm } = ConfirmDialog::new(
        &tr(lang, "插入表格"),
        Some(&tr(lang, "选择表格大小")),
        lang,
        &content,
        Some(&rows),
        on_confirm,
    );

    // 数字框一变,标题就报出当前尺寸(悬停网格走的也是这条路)。
    let report = {
        let dialog = dialog.clone();
        let lang = lang.to_string();
        let rows = rows.clone();
        let columns = columns.clone();
        Rc::new(move || dialog.set_heading(Some(&trf(&lang, "%@×%@ 表格", &[&(rows.value() as u32), &(columns.value() as u32)]))))
    };
    rows.connect_value_notify({
        let report = report.clone();
        move |_| (report)()
    });
    columns.connect_value_notify({
        let report = report.clone();
        move |_| (report)()
    });

    {
        let hover = hover.clone();
        // 取色只用控件自己的前景色(随明暗主题与强调色走);强调色的直接读法要 libadwaita 1.9,超出基线。
        grid.set_draw_func(move |grid, cr, _width, _height| {
            let ink = grid.color();
            let outline = ink.with_alpha(0.25);
            let chosen_ink = ink.with_alpha(0.7);
            for row in 1..=VISIBLE_LIMIT {
                for column in 1..=VISIBLE_LIMIT {
                    let (x, y) = cell_origin(row, column);
                    let chosen = hover.get().is_some_and(|(hover_row, hover_column)| row <= hover_row && column <= hover_column);
                    let line = if chosen { chosen_ink } else { outline };
                    cr.rectangle(x, y, CELL, CELL);
                    if chosen {
                        cr.set_source_rgba(ink.red() as f64, ink.green() as f64, ink.blue() as f64, 0.16);
                        let _ = cr.fill();
                        cr.rectangle(x, y, CELL, CELL);
                    }
                    cr.set_source_rgba(line.red() as f64, line.green() as f64, line.blue() as f64, line.alpha() as f64);
                    cr.set_line_width(if chosen { 1.5 } else { 1.0 });
                    let _ = cr.stroke();
                }
            }
        });
    }

    let motion = gtk::EventControllerMotion::new();
    {
        let hover = hover.clone();
        let dialog = dialog.clone();
        let rows = rows.clone();
        let columns = columns.clone();
        let lang = lang.to_string();
        let grid = grid.clone();
        motion.connect_motion(move |_, x, y| {
            let next = cell_at(x, y);
            if next == hover.replace(next) {
                return;
            }
            grid.queue_draw();
            match next {
                Some((row, column)) => {
                    rows.set_value(row as f64);
                    columns.set_value(column as f64);
                }
                // 离开网格:标题回到「插入表格」,数字框保留刚才的尺寸。
                None => dialog.set_heading(Some(&tr(&lang, "插入表格"))),
            }
        });
    }
    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, x, y| {
        // 点在网格的格子上等同「确定」;缝隙里不算。
        if cell_at(x, y).is_some() {
            (confirm)();
        }
    });
    grid.add_controller(motion);
    grid.add_controller(click);
    present(&dialog, parent, guard);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 某个格子正中心的坐标。
    fn center(row: u32, column: u32) -> (f64, f64) {
        let (x, y) = cell_origin(row, column);
        (x + CELL / 2.0, y + CELL / 2.0)
    }

    #[test]
    fn cells_are_hit_by_their_centers() {
        assert_eq!(cell_at(center(1, 1).0, center(1, 1).1), Some((1, 1)));
        assert_eq!(cell_at(center(10, 10).0, center(10, 10).1), Some((10, 10)));
        // 行沿纵轴、列沿横轴。
        let (x, _) = center(1, 4);
        let (_, y) = center(2, 1);
        assert_eq!(cell_at(x, y), Some((2, 4)));
    }

    #[test]
    fn gaps_and_margins_are_not_cells() {
        // 右侧留白与网格外。
        assert_eq!(cell_at(grid_extent() - 1.0, center(1, 1).1), None);
        assert_eq!(cell_at(-1.0, center(1, 1).1), None);
        assert_eq!(cell_at(center(1, 1).0, -1.0), None);
        // 两个格子之间的缝。
        let (x, y) = center(1, 1);
        assert_eq!(cell_at(x + CELL / 2.0 + GAP / 2.0, y), None);
        assert_eq!(cell_at(x, y + CELL / 2.0 + GAP / 2.0), None);
        // 第 10 个格子之外(等价于网格的下/右留白)。
        let (last_x, last_y) = center(10, 10);
        assert_eq!(cell_at(last_x + CELL / 2.0 + GAP / 2.0, last_y), None);
        assert_eq!(cell_at(last_x, last_y + CELL / 2.0 + GAP / 2.0), None);
    }

    #[test]
    fn the_grid_covers_exactly_ten_cells() {
        // 边长 = 两侧留白 + 10 个格子 + 9 条缝。
        assert_eq!(grid_extent(), 2.0 * PADDING + 10.0 * CELL + 9.0 * GAP);
        // 最右下格子的远端边缘贴着留白的起点。
        let (x, y) = cell_origin(10, 10);
        assert_eq!(x + CELL, grid_extent() - PADDING);
        assert_eq!(y + CELL, grid_extent() - PADDING);
    }
}
