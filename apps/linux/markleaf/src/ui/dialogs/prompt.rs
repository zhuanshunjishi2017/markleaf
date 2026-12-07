// 单行文本输入对话框(AdwAlertDialog + AdwEntryRow)。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

/// 响应 id(稳定 ASCII;按钮标签按界面语言翻译)。
pub const CANCEL: &str = "cancel";
pub const CONFIRM: &str = "confirm";

/// 输入校验:返回 None 表示可用,否则返回不可用的原因。
pub type Validate = Box<dyn Fn(&str) -> Option<String>>;

/// 单行输入对话框的配置。`validate` 返回 None 表示输入可用,否则返回禁用原因
/// (输入为空时一律不可确认)。
pub struct Prompt<'a> {
    pub heading: &'a str,
    /// 对话框里的一句说明(可空)。
    pub body: Option<&'a str>,
    pub initial: &'a str,
    /// 输入框上方/内部的字段名(可空)。
    pub label: Option<&'a str>,
    pub lang: &'a str,
    pub validate: Option<Validate>,
}

impl<'a> Prompt<'a> {
    pub fn new(heading: &'a str, initial: &'a str, lang: &'a str) -> Self {
        Self { heading, body: None, initial, label: None, lang, validate: None }
    }

    pub fn body(mut self, body: &'a str) -> Self {
        self.body = Some(body);
        self
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }
}

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 弹出单行输入框;确认时把文本(已去掉首尾空白)交给 `on_confirm`,取消或关闭不做任何事。
/// 回车等同确认,Esc 等同取消。
pub fn prompt_text(parent: &impl IsA<gtk::Widget>, prompt: Prompt<'_>, on_confirm: impl FnOnce(String) + 'static) {
    let row = adw::EntryRow::builder().text(prompt.initial).build();
    if let Some(label) = prompt.label {
        row.set_title(label);
    }
    // 弹出后焦点落在输入框上,可以直接改写。
    let builder = adw::AlertDialog::builder().heading(prompt.heading.to_string()).focus_widget(&row);
    let builder = match prompt.body {
        Some(body) => builder.body(body),
        None => builder,
    };
    let dialog = builder.build();
    dialog.add_response(CANCEL, &tr(prompt.lang, "取消"));
    dialog.add_response(CONFIRM, &tr(prompt.lang, "确定"));
    dialog.set_response_appearance(CONFIRM, adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some(CONFIRM));
    dialog.set_close_response(CANCEL);

    dialog.set_extra_child(Some(&row));

    // 确认按钮随输入的合法性启用/禁用。
    let validate = prompt.validate;
    let update = move |dialog: &adw::AlertDialog, row: &adw::EntryRow| {
        let text = row.text();
        let problem = if text.trim().is_empty() { Some(String::new()) } else { validate.as_ref().and_then(|check| check(text.trim())) };
        dialog.set_response_enabled(CONFIRM, problem.is_none());
    };
    update(&dialog, &row);
    row.connect_changed({
        let dialog = dialog.clone();
        move |row| update(&dialog, row)
    });
    // 确认逻辑只有一份:响应按钮与回车都走它,且只执行一次。
    let on_confirm = RefCell::new(Some(on_confirm));
    let confirm = {
        let row = row.clone();
        let dialog = dialog.clone();
        Rc::new(move || {
            // 只执行一次;确认按钮禁用时回车不做任何事。
            let Some(on_confirm) = on_confirm.borrow_mut().take() else { return };
            if dialog.is_response_enabled(CONFIRM) {
                on_confirm(row.text().trim().to_string());
                dialog.close();
            }
        })
    };

    // 回车 = 确认。AlertDialog 没有程序化触发响应的方法,所以直接走确认逻辑。
    {
        let confirm = confirm.clone();
        row.connect_activate(move |_| (confirm)());
    }
    dialog.connect_response(None, move |_, response| {
        if response == CONFIRM {
            (confirm)();
        }
    });
    dialog.present(Some(parent));
}
