// 探针共用的小工具:在控件树里找东西、稍后执行一步。
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;

use super::Session;

/// 稍后执行一步,并把会话交给它;场景已经结束就不再执行。
pub fn step(session: &Rc<Session>, ms: u64, run: impl FnOnce(&Rc<Session>) + 'static) {
    let session = session.clone();
    gtk::glib::timeout_add_local_once(Duration::from_millis(ms), move || {
        if !session.is_finished() {
            run(&session);
        }
    });
}

/// 控件树的先序遍历,取第一个满足 `matches` 的控件。
fn find_widget(root: &gtk::Widget, matches: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if matches(root) {
        return Some(root.clone());
    }
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Some(found) = find_widget(&widget, matches) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

/// `root` 的控件树里挂着的浮层。浮层是父控件的子控件:菜单弹出后会出现在这里,
/// 关闭并摘掉后消失。
pub fn popovers_under(root: &impl IsA<gtk::Widget>) -> Vec<gtk::Popover> {
    let root = root.upcast_ref::<gtk::Widget>();
    let mut found = Vec::new();
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Ok(popover) = widget.clone().downcast::<gtk::Popover>() {
            found.push(popover);
        }
        child = widget.next_sibling();
    }
    found
}

fn button_labeled(widget: &gtk::Widget, label: &str) -> bool {
    widget.clone().downcast::<gtk::Button>().ok().is_some_and(|button| button.label().as_deref() == Some(label))
}

fn menu_button_labeled(widget: &gtk::Widget, label: &str) -> bool {
    widget.clone().downcast::<gtk::MenuButton>().ok().is_some_and(|button| button.label().as_deref() == Some(label))
}

/// 按 label 找普通按钮(递归;子菜单浮层里的也算)。
pub fn find_button(root: &impl IsA<gtk::Widget>, label: &str) -> Option<gtk::Button> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| button_labeled(widget, label))
        .and_then(|widget| widget.downcast::<gtk::Button>().ok())
}

/// 按 label 找带弹出菜单的按钮。
pub fn find_menu_button(root: &impl IsA<gtk::Widget>, label: &str) -> Option<gtk::MenuButton> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| menu_button_labeled(widget, label))
        .and_then(|widget| widget.downcast::<gtk::MenuButton>().ok())
}

/// 窗口当前拿着键盘焦点的控件。
pub fn focused(root: &adw::ApplicationWindow) -> Option<gtk::Widget> {
    RootExt::focus(root)
}

/// 窗口里的编辑器 WebView(递归找第一个)。
pub fn find_editor(root: &adw::ApplicationWindow) -> Option<webkit::WebView> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| widget.type_() == webkit::WebView::static_type())
        .and_then(|widget| widget.downcast::<webkit::WebView>().ok())
}
