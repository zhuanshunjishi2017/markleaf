// Markdown 行为:空行回车退出块、Shift+回车硬换行、字面符号转义、代码块拼写检查,
// 以及代码围栏、强调标记、列表标记三种写法。选项与 macOS 的 MarkdownBehaviorSettings 相同;
// 点「完成」才生效。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use super::form::{commit, tr, tr_combo, tr_group, tr_switch};
use super::subwindow::tr_dialog;
use crate::ui::window::AppWindow;

const CODE_FENCES: [&str; 2] = ["backtick", "tilde"];
const EMPHASIS_MARKERS: [&str; 2] = ["asterisk", "underscore"];
const BULLET_MARKERS: [&str; 3] = ["dash", "asterisk", "plus"];

fn code_fence_label(value: &str) -> &'static str {
    match value {
        "backtick" => "反引号",
        _ => "波浪号",
    }
}

fn emphasis_label(value: &str) -> &'static str {
    match value {
        "asterisk" => "星号",
        _ => "下划线",
    }
}

fn bullet_label(value: &str) -> &'static str {
    match value {
        "dash" => "短横线",
        "asterisk" => "星号",
        _ => "加号",
    }
}

fn index_of(values: &[&str], value: &str) -> u32 {
    values.iter().position(|candidate| *candidate == value).unwrap_or(0) as u32
}

fn labels(lang: &str, values: &[&str], label: fn(&str) -> &'static str) -> Vec<String> {
    values.iter().map(|value| tr(lang, label(value))).collect()
}

pub fn show(owner: Rc<AppWindow>) {
    let lang = owner.language();
    let settings = owner.settings().borrow().clone();

    let behavior = tr_group(&lang, "Markdown 行为");
    let exit_block = Rc::new(std::cell::Cell::new(settings.exit_block_on_empty_enter));
    let cell = exit_block.clone();
    behavior.add(&tr_switch(&lang, "空行回车退出块", settings.exit_block_on_empty_enter, move |on| cell.set(on)));
    let hard_break = Rc::new(std::cell::Cell::new(settings.use_shift_enter_hard_break));
    let cell = hard_break.clone();
    behavior.add(&tr_switch(&lang, "Shift+回车硬换行", settings.use_shift_enter_hard_break, move |on| cell.set(on)));
    let escape_literal = Rc::new(std::cell::Cell::new(settings.escape_literal_symbols));
    let cell = escape_literal.clone();
    behavior.add(&tr_switch(&lang, "转义字面符号", settings.escape_literal_symbols, move |on| cell.set(on)));
    let escape_markdown = Rc::new(std::cell::Cell::new(settings.escape_markdown_literal_symbols));
    let cell = escape_markdown.clone();
    behavior.add(&tr_switch(&lang, "转义 Markdown 字面符号", settings.escape_markdown_literal_symbols, move |on| cell.set(on)));
    let spellcheck = Rc::new(std::cell::Cell::new(settings.code_block_spellcheck));
    let cell = spellcheck.clone();
    behavior.add(&tr_switch(&lang, "代码块拼写检查", settings.code_block_spellcheck, move |on| cell.set(on)));

    let syntax = tr_group(&lang, "Markdown 语法");
    let fence = Rc::new(RefCell::new(settings.markdown_code_fence.clone()));
    let cell = fence.clone();
    syntax.add(&tr_combo(&lang, "代码围栏", &labels(&lang, &CODE_FENCES, code_fence_label), index_of(&CODE_FENCES, &settings.markdown_code_fence), move |index| {
        *cell.borrow_mut() = CODE_FENCES.get(index as usize).map(|value| (*value).to_string()).unwrap_or_else(|| "backtick".into());
    }));
    let emphasis = Rc::new(RefCell::new(settings.markdown_emphasis_marker.clone()));
    let cell = emphasis.clone();
    syntax.add(&tr_combo(&lang, "强调标记", &labels(&lang, &EMPHASIS_MARKERS, emphasis_label), index_of(&EMPHASIS_MARKERS, &settings.markdown_emphasis_marker), move |index| {
        *cell.borrow_mut() = EMPHASIS_MARKERS.get(index as usize).map(|value| (*value).to_string()).unwrap_or_else(|| "asterisk".into());
    }));
    let bullet = Rc::new(RefCell::new(settings.markdown_bullet_marker.clone()));
    let cell = bullet.clone();
    syntax.add(&tr_combo(&lang, "列表标记", &labels(&lang, &BULLET_MARKERS, bullet_label), index_of(&BULLET_MARKERS, &settings.markdown_bullet_marker), move |index| {
        *cell.borrow_mut() = BULLET_MARKERS.get(index as usize).map(|value| (*value).to_string()).unwrap_or_else(|| "dash".into());
    }));

    tr_dialog(
        &owner,
        "Markdown 行为…",
        move |content| {
            content.append(&behavior);
            content.append(&syntax);
        },
        move |owner| {
            let fence = fence.borrow().clone();
            let emphasis = emphasis.borrow().clone();
            let bullet = bullet.borrow().clone();
            {
                let handle = owner.settings();
                let mut settings = handle.borrow_mut();
                settings.exit_block_on_empty_enter = exit_block.get();
                settings.use_shift_enter_hard_break = hard_break.get();
                settings.escape_literal_symbols = escape_literal.get();
                settings.escape_markdown_literal_symbols = escape_markdown.get();
                settings.code_block_spellcheck = spellcheck.get();
                settings.markdown_code_fence = fence;
                settings.markdown_emphasis_marker = emphasis;
                settings.markdown_bullet_marker = bullet;
            }
            commit(owner);
        },
    )
    .present();
}
