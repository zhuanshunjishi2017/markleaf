// 偏好设置里的三个子窗口共用的骨架:标题栏 + 取消 / 完成,内容是一组 PreferencesGroup。
// 子窗口只在自己的「完成」里写回设置;取消不改任何东西。
use std::rc::Rc;

use adw::prelude::*;

use super::form::tr;
use crate::ui::window::AppWindow;

/// 建一个模态子窗口。`fill` 往内容盒里加分组;`on_accept` 在点「完成」时执行。
pub(super) fn tr_dialog(
    owner: &Rc<AppWindow>,
    title_key: &str,
    fill: impl FnOnce(&gtk::Box),
    on_accept: impl Fn(&Rc<AppWindow>) + 'static,
) -> adw::Window {
    let lang = owner.language();
    let window = adw::Window::builder()
        .title(tr(&lang, title_key))
        .transient_for(owner.gtk_window())
        .modal(true)
        .default_width(520)
        .default_height(520)
        .build();
    let header = gtk::HeaderBar::new();
    let cancel = gtk::Button::with_label(&tr(&lang, "取消"));
    let accept = gtk::Button::with_label(&tr(&lang, "完成"));
    accept.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&accept);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(12);
    content.set_margin_end(12);
    fill(&content);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));
    // GTK 显示窗口时会自动聚焦首个控件。仅在首次显示时清除，不影响后续 Tab 导航。
    let first_show = std::cell::Cell::new(true);
    window.connect_show(move |window| {
        if first_show.replace(false) {
            gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
        }
    });

    let close = window.clone();
    cancel.connect_clicked(move |_| close.close());
    let owner_for_accept = owner.clone();
    let close = window.clone();
    accept.connect_clicked(move |_| {
        on_accept(&owner_for_accept);
        close.close();
    });
    window
}
