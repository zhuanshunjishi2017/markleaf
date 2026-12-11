// 字体设置:源码字号、西文字体、中文字体与 CJK 语言。
// 字体用 GTK 的字体选择器;拿不到选择器时仍可手填字体名。点「完成」才生效。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use super::form::{commit, tr, tr_combo, tr_entry, tr_group, tr_spin};
use super::subwindow::tr_dialog;
use crate::ui::window::AppWindow;

/// CJK 语言标签(设置里存的值)与界面上显示的名字。
const CJK_TAGS: [&str; 4] = ["zh-Hans", "zh-Hant", "ja", "ko"];

fn cjk_language_label(tag: &str) -> &'static str {
    match tag {
        "zh-Hans" => "简体中文",
        "zh-Hant" => "繁體中文",
        "ja" => "日本語",
        _ => "韩语",
    }
}

fn cjk_language_index(tag: &str) -> u32 {
    CJK_TAGS.iter().position(|value| *value == tag).unwrap_or(0) as u32
}

/// 字体行:输入框 + 「选择字体…」。返回行与当前字体名。
fn tr_font_row(lang: &str, owner: &Rc<AppWindow>, title: &str, initial: &str) -> (gtk::Box, adw::EntryRow, Rc<RefCell<String>>) {
    let name = Rc::new(RefCell::new(initial.to_string()));
    let cell = name.clone();
    let row = tr_entry(lang, title, initial, move |value| *cell.borrow_mut() = value);
    let choose = gtk::Button::builder().label(tr(lang, "选择字体…")).has_frame(false).build();
    let owner_for_choose = owner.clone();
    let row_for_choose = row.clone();
    let cell = name.clone();
    choose.connect_clicked(move |_| {
        let dialog = gtk::FontDialog::new();
        dialog.set_title(&tr(&owner_for_choose.language(), "字体设置…"));
        let initial = (!cell.borrow().is_empty())
            .then(|| gtk::pango::FontDescription::from_string(&cell.borrow()));
        let owner = owner_for_choose.clone();
        let row = row_for_choose.clone();
        let cell = cell.clone();
        dialog.choose_font(Some(owner.gtk_window()), initial.as_ref(), None::<&gtk::gio::Cancellable>, move |result| {
            if let Ok(description) = result {
                let family = description.family().map(|family| family.to_string()).unwrap_or_default();
                *cell.borrow_mut() = family.clone();
                row.set_text(&family);
            }
        });
    });
    row.add_suffix(&choose);
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    container.append(&row);
    (container, row, name)
}

pub fn show(owner: Rc<AppWindow>) {
    let lang = owner.language();
    let settings = owner.settings().borrow().clone();

    let source = tr_group(&lang, "源码模式");
    let size = Rc::new(RefCell::new(settings.source_font_size));
    let cell = size.clone();
    source.add(&tr_spin(&lang, "源码字号", f64::from(settings.source_font_size), 12.0, 24.0, move |value| {
        *cell.borrow_mut() = value;
    }));
    let (western_box, _western_row, western) = tr_font_row(&lang, &owner, "西文字体", &settings.source_font_family);
    source.add(&western_box);
    let (cjk_box, _cjk_row, cjk) = tr_font_row(&lang, &owner, "中文字体", &settings.source_cjk_font_family);
    source.add(&cjk_box);
    let cjk_tag = Rc::new(RefCell::new(settings.cjk_language_tag.clone()));
    let cell = cjk_tag.clone();
    let labels = CJK_TAGS.iter().map(|tag| tr(&lang, cjk_language_label(tag))).collect::<Vec<_>>();
    source.add(&tr_combo(&lang, "CJK 语言", &labels, cjk_language_index(&settings.cjk_language_tag), move |index| {
        *cell.borrow_mut() = CJK_TAGS.get(index as usize).map(|tag| (*tag).to_string()).unwrap_or_else(|| "zh-Hans".into());
    }));

    tr_dialog(&owner, "字体设置…", move |content| content.append(&source), move |owner| {
        let size = *size.borrow();
        let western = western.borrow().clone();
        let cjk = cjk.borrow().clone();
        let tag = cjk_tag.borrow().clone();
        {
            let handle = owner.settings();
            let mut settings = handle.borrow_mut();
            settings.source_font_size = size;
            settings.source_font_family = western;
            settings.source_cjk_font_family = cjk;
            settings.cjk_language_tag = tag;
        }
        commit(owner);
    })
    .present();
}
