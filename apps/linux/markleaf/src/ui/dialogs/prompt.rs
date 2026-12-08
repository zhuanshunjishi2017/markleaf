// 单行文本输入对话框(AdwAlertDialog + AdwEntryRow)。
use adw::prelude::*;

use super::alert::{boxed_list, present, ConfirmDialog, SelectionGuard, CONFIRM};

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
    pub lang: &'a str,
    /// 确认条件,拿到的是去掉首尾空白的文本;不设时要求非空。
    /// 清除类输入(如清空标题、清空公式编号)要传 `|_| true`。
    pub accept: Option<Accept>,
}

impl<'a> Prompt<'a> {
    pub fn new(heading: &'a str, initial: &'a str, lang: &'a str) -> Self {
        Self { heading, body: None, initial, label: None, lang, accept: None }
    }

    pub fn body(mut self, body: &'a str) -> Self {
        self.body = Some(body);
        self
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    pub fn accept(mut self, accept: impl Fn(&str) -> bool + 'static) -> Self {
        self.accept = Some(Box::new(accept));
        self
    }
}

/// 弹出单行输入框;确认时把文本(已去掉首尾空白)交给 `on_confirm`,取消或关闭不做任何事。
/// 「确定」只在输入满足确认条件时可用;回车等同确认,Esc 等同取消。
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

    let ConfirmDialog { dialog, confirm } = {
        let field = row.clone();
        ConfirmDialog::new(prompt.heading, prompt.body, prompt.lang, &boxed_list(&[&row]), Some(&row), move || {
            on_confirm(field.text().trim().to_string())
        })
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
