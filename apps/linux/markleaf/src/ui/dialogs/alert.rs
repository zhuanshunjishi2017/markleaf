// 对话框底座:带取消/确定两个响应的 AlertDialog,以及只有一句提示的警告框。
// 都用 AdwDialog / AdwAlertDialog(libadwaita 1.5,Ubuntu 24.04 基线内可用)。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

/// 响应 id(稳定 ASCII;按钮标签按界面语言翻译)。
pub const CANCEL: &str = "cancel";
pub const CONFIRM: &str = "confirm";
pub const OK: &str = "ok";

pub(super) fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 建好但还没弹出的确认对话框,连同触发「确定」的入口。
///
/// 确认逻辑只有一份,且只执行一次;「确定」被禁用时什么都不做。调用方补好其余设置后经
/// [`present`] 弹出。
pub struct ConfirmDialog {
    pub(super) dialog: adw::AlertDialog,
    pub(super) confirm: Rc<dyn Fn()>,
}

impl ConfirmDialog {
    /// `heading` 是标题,`body` 是一句说明(可空),`extra_child` 是主体内容,
    /// 弹出时焦点落在 `focus` 上;「确定」按钮就叫「确定」。
    pub fn new(
        heading: &str,
        body: Option<&str>,
        lang: &str,
        extra_child: &impl IsA<gtk::Widget>,
        focus: Option<&impl IsA<gtk::Widget>>,
        on_confirm: impl FnOnce() + 'static,
    ) -> Self {
        Self::with_confirm_label(heading, body, lang, &tr(lang, "确定"), extra_child, focus, on_confirm)
    }

    /// 与 [`new`](Self::new) 相同,只是确认按钮换成 `confirm_label`(如「插入」)。
    pub fn with_confirm_label(
        heading: &str,
        body: Option<&str>,
        lang: &str,
        confirm_label: &str,
        extra_child: &impl IsA<gtk::Widget>,
        focus: Option<&impl IsA<gtk::Widget>>,
        on_confirm: impl FnOnce() + 'static,
    ) -> Self {
        let builder = adw::AlertDialog::builder().heading(heading);
        let builder = match body {
            Some(body) => builder.body(body),
            None => builder,
        };
        let dialog = match focus {
            Some(focus) => builder.focus_widget(focus).build(),
            None => builder.build(),
        };
        dialog.add_response(CANCEL, &tr(lang, "取消"));
        dialog.add_response(CONFIRM, confirm_label);
        dialog.set_response_appearance(CONFIRM, adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some(CONFIRM));
        dialog.set_close_response(CANCEL);
        dialog.set_extra_child(Some(extra_child));

        // 确认逻辑只有一份:回调只执行一次;「确定」被禁用时什么都不做。
        let on_confirm = RefCell::new(Some(on_confirm));
        let run: Rc<dyn Fn() -> bool> = {
            let dialog = dialog.clone();
            Rc::new(move || {
                if !dialog.is_response_enabled(CONFIRM) {
                    return false;
                }
                let Some(on_confirm) = on_confirm.borrow_mut().take() else {
                    return false;
                };
                on_confirm();
                true
            })
        };
        {
            let run = run.clone();
            // 点响应按钮:libadwaita 发完响应信号会自己关掉对话框,这里只执行确认逻辑
            // (再关一次会被它告警)。
            dialog.connect_response(None, move |_, response| {
                if response == CONFIRM {
                    let _ = run();
                }
            });
        }
        // 调用方自己的确认入口(输入框回车、点表格网格):没有响应信号跟着,确认成立后要自己关。
        let confirm = {
            let dialog = dialog.clone();
            let run = run.clone();
            Rc::new(move || {
                if run() {
                    dialog.close();
                }
            })
        };
        Self { dialog, confirm }
    }

    /// 触发「确定」;确认成立(「确定」可用且是第一次)时顺带关掉对话框。
    pub fn confirm(&self) {
        (self.confirm)()
    }
}

/// 选区看护的编号:每份看护一个,页面的布防/收防都带着它。
static GUARD_IDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 选区看护。对话框和菜单浮层会抢走编辑器的键盘焦点,而 WebKitGTK 失焦时会清掉页面选区、
/// 内核随即塌缩状态里的选区(macOS 不会);所以弹出前布防、关闭时收防,由页面脚本
/// (native-shim.js 的 __markleafLinux)记下并恢复选区。
///
/// 布防和收防按编号配对:从主菜单里打开对话框时,对话框接手看护,菜单关闭时的收防
/// 不会把它撤掉。`arm` / `release` 落在目标标签的页面上;没有编辑器时是空操作。
#[derive(Clone)]
pub struct SelectionGuard {
    pub arm: Rc<dyn Fn()>,
    pub release: Rc<dyn Fn()>,
    /// 把键盘焦点交还给编辑器。
    pub refocus: Rc<dyn Fn()>,
}

impl SelectionGuard {
    /// `run` 在目标标签的页面里执行一段脚本,`refocus` 把键盘焦点交给那个标签的编辑器。
    pub fn new(run: impl Fn(&str) + 'static, refocus: impl Fn() + 'static) -> Self {
        let id = GUARD_IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let run = Rc::new(run);
        let arm = {
            let run = run.clone();
            Rc::new(move || run(&format!("window.__markleafLinux && window.__markleafLinux.armSelection({id})")))
        };
        let release = Rc::new(move || run(&format!("window.__markleafLinux && window.__markleafLinux.releaseSelection({id})")));
        Self { arm, release, refocus: Rc::new(refocus) }
    }

    /// 会抢焦点的系统对话框(文件选择框)关闭时的收尾:收防,并在焦点停在标题栏按钮上时
    /// 把它交还编辑器。`parent` 取弹出它的那个窗口。
    pub fn close(&self, parent: &impl IsA<gtk::Widget>) {
        (self.release)();
        let window = parent.upcast_ref::<gtk::Widget>().downgrade();
        settle_after_close(window, self.refocus.clone());
    }
}

/// 浮层或对话框关闭之后:收防是即时的;交还焦点等界面安定下来再看(关闭动画、libadwaita
/// 把焦点还给原来的控件,都发生在关闭通知前后)。
fn settle_after_close(window: gtk::glib::WeakRef<gtk::Widget>, refocus: Rc<dyn Fn()>) {
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
        if let Some(window) = window.upgrade() {
            return_focus_to_editor(&window, &refocus);
        }
    });
}

/// 给会抢编辑器键盘焦点的浮层(主菜单)挂上选区看护:显示时布防,关闭时收防。
pub fn guard_popover(popover: &gtk::Popover, guard: &SelectionGuard) {
    let arm = guard.arm.clone();
    popover.connect_show(move |_| arm());
    let release = guard.release.clone();
    let refocus = guard.refocus.clone();
    let window = popover.upcast_ref::<gtk::Widget>().downgrade();
    popover.connect_closed(move |_| {
        release();
        settle_after_close(window.clone(), refocus.clone());
    });
}

/// 弹出一个会抢编辑器键盘焦点的对话框:先布防选区看护,关闭时(确认、取消、Esc 都一样)收防,
/// 并在焦点停在标题栏按钮上时把它交还编辑器(见 [`return_focus_to_editor`])。
pub(super) fn present(dialog: &adw::AlertDialog, parent: &impl IsA<gtk::Widget>, guard: &SelectionGuard) {
    (guard.arm)();
    let release = guard.release.clone();
    let refocus = guard.refocus.clone();
    let window = parent.upcast_ref::<gtk::Widget>().downgrade();
    dialog.connect_closed(move |_| {
        release();
        settle_after_close(window.clone(), refocus.clone());
    });
    dialog.present(Some(parent));
}

/// 主菜单收起、对话框关闭之后:键盘焦点若停在标题栏的按钮上,交还给编辑器。
/// 主菜单收起时焦点停在菜单按钮自己身上;从主菜单打开的对话框,关闭后 libadwaita 也把焦点
/// 还给它。不交还的话用户接着打字没有反应。焦点在别处(侧栏、另一个对话框)时不动。
fn return_focus_to_editor(widget: &gtk::Widget, refocus: &Rc<dyn Fn()>) {
    // present 传入主窗口本身，guard_popover 则传入菜单控件。
    let window = widget.clone().downcast::<adw::ApplicationWindow>().ok().or_else(|| {
        widget.ancestor(adw::ApplicationWindow::static_type())?.downcast().ok()
    });
    let Some(window) = window else { return };
    if window.visible_dialog().is_some() {
        return;
    }
    let Some(focused) = RootExt::focus(&window) else { return };
    // 对话框关闭后 GTK 也可能将焦点还给标题栏外的工具按钮。
    if focused.ancestor(gtk::HeaderBar::static_type()).is_some()
        || (widget.is::<adw::ApplicationWindow>() && focused.is::<gtk::Button>())
    {
        refocus();
    }
}

/// libadwaita 的成组列表外观:若干行并排在一个圆角底色框里。
pub fn boxed_list(rows: &[&impl IsA<gtk::Widget>]) -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    for row in rows {
        list.append(*row);
    }
    list
}

/// 只有一句提示的对话框(对齐 macOS presentError 与只带「好」的警告框)。
pub fn alert(parent: &impl IsA<gtk::Widget>, heading: &str, lang: &str) {
    let dialog = adw::AlertDialog::builder().heading(heading).build();
    dialog.add_response(OK, &tr(lang, "好"));
    dialog.set_close_response(OK);
    dialog.present(Some(parent));
}
