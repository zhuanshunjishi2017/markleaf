// 可视化设置:行高、字号、最大宽度、CJK 自动间距、自适应对齐、表格列宽。
// 与 macOS 的 VisualSettingsWindowController 同一组选项;点「完成」才生效。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use super::form::{commit, tr, tr_group, tr_spin, tr_switch};
use super::subwindow::tr_dialog;
use crate::ui::window::AppWindow;

/// 小数步进的 SpinRow:行高这类不能按整数调。
fn tr_decimal_spin(lang: &str, title: &str, value: f64, lower: f64, upper: f64) -> (adw::SpinRow, Rc<RefCell<f64>>) {
    let adjustment = gtk::Adjustment::new(value, lower, upper, 0.05, 0.1, 0.0);
    let row = adw::SpinRow::builder()
        .title(tr(lang, title))
        .adjustment(&adjustment)
        .digits(2)
        .build();
    let cell = Rc::new(RefCell::new(value));
    let cell_for_change = cell.clone();
    adjustment.connect_value_changed(move |adjustment| {
        *cell_for_change.borrow_mut() = adjustment.value();
    });
    (row, cell)
}

pub fn show(owner: Rc<AppWindow>) {
    let lang = owner.language();
    let settings = owner.settings().borrow().clone();

    let visual = tr_group(&lang, "文档外观");
    let (line_height_row, line_height) = tr_decimal_spin(&lang, "行高", settings.visual_line_height, 1.0, 3.0);
    visual.add(&line_height_row);
    let font_size = Rc::new(RefCell::new(settings.visual_font_size));
    let cell = font_size.clone();
    visual.add(&tr_spin(&lang, "字号", f64::from(settings.visual_font_size), 12.0, 24.0, move |value| {
        *cell.borrow_mut() = value;
    }));
    let max_width = Rc::new(RefCell::new(settings.visual_max_content_width));
    let cell = max_width.clone();
    visual.add(&tr_spin(&lang, "正文最大宽度", f64::from(settings.visual_max_content_width), 600.0, 1200.0, move |value| {
        *cell.borrow_mut() = value;
    }));

    let spacing = Rc::new(std::cell::Cell::new(settings.visual_cjk_auto_spacing));
    let cell = spacing.clone();
    visual.add(&tr_switch(&lang, "CJK 自动间距", settings.visual_cjk_auto_spacing, move |on| cell.set(on)));
    let justification = Rc::new(std::cell::Cell::new(settings.visual_adaptive_justification));
    let cell = justification.clone();
    visual.add(&tr_switch(&lang, "自适应对齐", settings.visual_adaptive_justification, move |on| cell.set(on)));
    let table = Rc::new(std::cell::Cell::new(settings.allow_table_column_resize));
    let cell = table.clone();
    visual.add(&tr_switch(&lang, "允许拖动表格列宽", settings.allow_table_column_resize, move |on| cell.set(on)));

    tr_dialog(&owner, "可视化设置…", move |content| content.append(&visual), move |owner| {
        let line_height = *line_height.borrow();
        let font_size = *font_size.borrow();
        let max_width = *max_width.borrow();
        {
            let handle = owner.settings();
            let mut settings = handle.borrow_mut();
            settings.visual_line_height = line_height;
            settings.visual_font_size = font_size;
            settings.visual_max_content_width = max_width;
            settings.visual_cjk_auto_spacing = spacing.get();
            settings.visual_adaptive_justification = justification.get();
            settings.allow_table_column_resize = table.get();
        }
        commit(owner);
    })
    .present();
}
