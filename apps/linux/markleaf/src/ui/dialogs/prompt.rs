// 单行文本输入对话框(AdwAlertDialog + AdwEntryRow)。
use adw::prelude::*;

use super::alert::{boxed_list, present, ConfirmDialog, SelectionGuard, CONFIRM};

/// 输入框下方的一行灰色提示(不参与翻译的示例,如一个网址)。
fn hint_label(text: &str) -> gtk::Label {
    let label = gtk::Label::builder().label(text).halign(gtk::Align::Start).margin_top(6).build();
    label.add_css_class("dim-label");
    label
}

/// 输入是否可以确认。
pub type Accept = Box<dyn Fn(&str) -> bool>;

/// 单行输入对话框的配置。
pub struct Prompt<'a> {
    pub heading: &'a str,
    /// 对话框里的一句说明(可空)。
    pub body: Option<&'a str>,
    pub initial: &'a str,
    /// 输入框的字段名(可空;显示在输入框里)。
    pub label: Option<&'a str>,
    /// 输入框下方的示例(可空;不翻译,原样显示)。
    pub hint: Option<&'a str>,
    /// 确认按钮的名字(可空;默认「确定」)。
    pub confirm_label: Option<&'a str>,
    pub lang: &'a str,
    /// 确认条件,拿到的是去掉首尾空白的文本;不设时要求非空。
    /// 清除类输入(如清空标题、清空公式编号)要传 `|_| true`。
    pub accept: Option<Accept>,
}

impl<'a> Prompt<'a> {
    pub fn new(heading: &'a str, initial: &'a str, lang: &'a str) -> Self {
        Self { heading, body: None, initial, label: None, hint: None, confirm_label: None, lang, accept: None }
    }

    pub fn body(mut self, body: &'a str) -> Self {
        self.body = Some(body);
        self
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    pub fn confirm_label(mut self, label: &'a str) -> Self {
        self.confirm_label = Some(label);
        self
    }

    pub fn accept(mut self, accept: impl Fn(&str) -> bool + 'static) -> Self {
        self.accept = Some(Box::new(accept));
        self
    }
}

/// 弹出单行输入框;确认时把文本(已去掉首尾空白)交给 `on_confirm`,取消或关闭不做任何事。
/// 「确定」只在输入满足确认条件时可用;回车等同确认,Esc 等同取消。
/// `Prompt::hint` 在输入框下方显示一行示例(AdwEntryRow 没有占位文字)。
pub fn prompt_text(
    parent: &impl IsA<gtk::Widget>,
    prompt: Prompt<'_>,
    guard: &SelectionGuard,
    on_confirm: impl FnOnce(String) + 'static,
) {
    let row = adw::EntryRow::builder().text(prompt.initial).build();
    if let Some(label) = prompt.label {
        row.set_title(label);
    }
    let list = boxed_list(&[&row]);
    // 有示例时,输入框与提示上下排放在一个盒子里;没有示例就直接用成组列表。
    let content: gtk::Widget = match prompt.hint {
        Some(hint) => {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.append(&list);
            column.append(&hint_label(hint));
            column.upcast()
        }
        None => list.upcast(),
    };

    let ConfirmDialog { dialog, confirm } = {
        let field = row.clone();
        let confirm = move || on_confirm(field.text().trim().to_string());
        match prompt.confirm_label {
            Some(label) => ConfirmDialog::with_confirm_label(prompt.heading, prompt.body, prompt.lang, label, &content, Some(&row), confirm),
            None => ConfirmDialog::new(prompt.heading, prompt.body, prompt.lang, &content, Some(&row), confirm),
        }
    };

    // 确认按钮随输入的合法性启用/禁用。
    let accepted: Accept = prompt.accept.unwrap_or_else(|| Box::new(|text: &str| !text.is_empty()));
    let update = move |dialog: &adw::AlertDialog, row: &adw::EntryRow| {
        dialog.set_response_enabled(CONFIRM, accepted(row.text().trim()));
    };
    update(&dialog, &row);
    row.connect_changed({
        let dialog = dialog.clone();
        move |row| update(&dialog, row)
    });
    // 回车 = 确认。
    {
        let confirm = confirm.clone();
        row.connect_activate(move |_| (confirm)());
    }
    present(&dialog, parent, guard);
}

/// 文件名没有浮动标签，使用单行输入框避免 EntryRow 在文字上方预留标题空间。
pub fn prompt_name(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    initial: &str,
    lang: &str,
    guard: &SelectionGuard,
    on_confirm: impl FnOnce(String) + 'static,
) {
    let entry = gtk::Entry::builder().text(initial).height_request(44).build();
    let field = entry.clone();
    let ConfirmDialog { dialog, confirm } = ConfirmDialog::new(
        title, None, lang, &entry, Some(&entry), move || on_confirm(field.text().trim().to_string()),
    );
    dialog.set_response_enabled(CONFIRM, !initial.trim().is_empty());
    let weak = dialog.downgrade();
    entry.connect_changed(move |field| {
        if let Some(dialog) = weak.upgrade() {
            dialog.set_response_enabled(CONFIRM, !field.text().trim().is_empty());
        }
    });
    entry.connect_activate(move |_| confirm());
    present(&dialog, parent, guard);
    entry.select_region(0, -1);
}
