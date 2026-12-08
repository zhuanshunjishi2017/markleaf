// 插入脚注的对话框:标识 + 多行正文(对齐 macOS presentFootnoteInputDialog)。
use std::rc::Rc;

use adw::prelude::*;

use crate::bridge::command_payload::normalize_footnote_label;

use super::alert::{boxed_list, present, tr, ConfirmDialog, SelectionGuard, CONFIRM};

/// 用户填好的脚注:标识已规范化,正文已去掉首尾空白。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footnote {
    pub label: String,
    pub note: String,
}

/// 「确定」可用的条件:标识合法(非空,不含方括号与换行)且正文非空。
pub fn footnote_is_submittable(label: &str, note: &str) -> bool {
    normalize_footnote_label(label).is_ok() && !note.trim().is_empty()
}

/// 规范化用户输入;不满足确认条件时返回 None。
pub fn normalize_footnote(label: &str, note: &str) -> Option<Footnote> {
    if !footnote_is_submittable(label, note) {
        return None;
    }
    Some(Footnote { label: normalize_footnote_label(label).expect("上面已校验"), note: note.trim().to_string() })
}

fn note_text(view: &gtk::TextView) -> String {
    let buffer = view.buffer();
    buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_string()
}

/// 弹出插入脚注的对话框;确认时把规范化后的脚注交给 `on_confirm`,取消或关闭不做任何事。
/// 「确定」只在标识合法且正文非空时可用。标识框里回车不确认,而是把焦点交给正文。
pub fn prompt_footnote(
    parent: &impl IsA<gtk::Widget>,
    lang: &str,
    guard: &SelectionGuard,
    on_confirm: impl FnOnce(Footnote) + 'static,
) {
    let label_row = adw::EntryRow::builder().title(tr(lang, "脚注编号")).build();
    let note = gtk::TextView::new();
    note.set_wrap_mode(gtk::WrapMode::WordChar);
    note.set_top_margin(6);
    note.set_bottom_margin(6);
    note.set_left_margin(6);
    note.set_right_margin(6);
    let scrolled = gtk::ScrolledWindow::builder().hexpand(true).height_request(96).build();
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scrolled.set_child(Some(&note));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.append(&boxed_list(&[&label_row]));
    content.append(&gtk::Label::builder().label(tr(lang, "脚注文本")).halign(gtk::Align::Start).build());
    content.append(&scrolled);

    // 确认时读两个输入框的最终值:闭包各拿一份克隆,对话框参数里借用的是外面那两个。
    let on_confirm = {
        let label_row = label_row.clone();
        let note = note.clone();
        move || {
            // 按钮只在输入合法时可点;规范化失败说明状态没同步,按无效处理。
            if let Some(footnote) = normalize_footnote(&label_row.text(), &note_text(&note)) {
                on_confirm(footnote);
            }
        }
    };
    let ConfirmDialog { dialog, .. } = ConfirmDialog::new(
        &tr(lang, "插入脚注"),
        Some(&tr(lang, "输入脚注编号和脚注文本：")),
        lang,
        &content,
        Some(&label_row),
        on_confirm,
    );

    // 「确定」随输入的合法性启用/禁用。
    let update: Rc<dyn Fn(&adw::AlertDialog)> = {
        let label_row = label_row.clone();
        let note = note.clone();
        Rc::new(move |dialog: &adw::AlertDialog| {
            dialog.set_response_enabled(CONFIRM, footnote_is_submittable(&label_row.text(), &note_text(&note)));
        })
    };
    update(&dialog);
    label_row.connect_changed({
        let update = update.clone();
        let dialog = dialog.clone();
        move |_| update(&dialog)
    });
    note.buffer().connect_changed({
        let update = update.clone();
        let dialog = dialog.clone();
        move |_| update(&dialog)
    });
    {
        let note = note.clone();
        label_row.connect_activate(move |_| {
            note.grab_focus();
        });
    }
    present(&dialog, parent, guard);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnotes_need_a_valid_label_and_a_note() {
        assert_eq!(
            normalize_footnote("  1 ", "  注释正文  "),
            Some(Footnote { label: "1".to_string(), note: "注释正文".to_string() })
        );
        // 标识含方括号:即使正文有内容也不可提交。
        assert!(!footnote_is_submittable("a]b", "注释"));
        // 正文为空:标识合法也不可提交。
        assert!(!footnote_is_submittable("1", "   \n  "));
        assert_eq!(normalize_footnote("1", ""), None);
        // 正文中间的换行保留。
        assert_eq!(normalize_footnote("注", "第一行\n第二行").map(|footnote| footnote.note), Some("第一行\n第二行".to_string()));
    }
}
