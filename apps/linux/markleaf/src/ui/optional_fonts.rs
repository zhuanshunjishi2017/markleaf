use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::fonts::{self, InstallError, Pack, Status};
use crate::ui::window::AppWindow;

pub(super) fn show(
    owner: &Rc<AppWindow>,
    parent: &impl IsA<gtk::Window>,
    on_change: impl Fn() + 'static,
) {
    let window = adw::Window::builder()
        .title(owner.tr_text("管理可选字体"))
        .transient_for(parent)
        .modal(true)
        .default_width(580)
        .default_height(350)
        .build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&body)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroller));
    window.set_content(Some(&toolbar));
    populate(owner, &window, &body, &Rc::new(on_change));
    window.present();
}

fn populate(
    owner: &Rc<AppWindow>,
    window: &adw::Window,
    body: &gtk::Box,
    on_change: &Rc<impl Fn() + 'static>,
) {
    while let Some(child) = body.first_child() {
        body.remove(&child);
    }
    let group = adw::PreferencesGroup::builder()
        .title(owner.tr_text("字体包"))
        .build();
    for pack in fonts::PACKS {
        let state = fonts::status(pack);
        let status = match state {
            Status::Installed => owner.tr_text("已安装"),
            Status::Partial => owner.tr_text("安装不完整，可重新安装"),
            Status::Missing if !pack.installable() => owner.tr_text("该字体包暂不可自动安装。"),
            Status::Missing => owner.tr_text("未安装"),
        };
        let row = adw::ActionRow::builder()
            .title(pack.display_name)
            .subtitle(status)
            .build();
        if let Some(license) = &pack.license {
            let link = gtk::LinkButton::with_label(license.url, &owner.tr_text(license.name));
            link.set_tooltip_text(Some(&owner.tr_text("查看许可证")));
            link.set_valign(gtk::Align::Center);
            row.add_suffix(&link);
        }

        let action =
            if state == Status::Installed || (state == Status::Partial && !pack.installable()) {
                Some(true)
            } else if pack.installable() {
                Some(false)
            } else {
                None
            };
        if let Some(remove) = action {
            let label = if remove {
                owner.tr_text("卸载")
            } else {
                owner.tr_text("安装字体")
            };
            let button = gtk::Button::with_label(&label);
            button.set_valign(gtk::Align::Center);
            let owner = owner.clone();
            let window = window.downgrade();
            let body = body.downgrade();
            let on_change = on_change.clone();
            button.connect_clicked(move |_| {
                let (Some(window), Some(body)) = (window.upgrade(), body.upgrade()) else {
                    return;
                };
                confirm(&owner, &window, &body, pack, remove, on_change.clone());
            });
            row.add_suffix(&button);
        }
        group.add(&row);
    }
    body.append(&group);
}

fn confirm(
    owner: &Rc<AppWindow>,
    window: &adw::Window,
    body: &gtk::Box,
    pack: &'static Pack,
    remove: bool,
    on_change: Rc<impl Fn() + 'static>,
) {
    let (heading, detail) = if remove {
        (
            owner.tr_text("卸载所选字体？"),
            owner.tr_fmt(
                "将移除 MarkLeaf 管理的“%@”字体文件。",
                &[&pack.display_name],
            ),
        )
    } else {
        (
            owner.tr_text("安装字体"),
            owner.tr_fmt(
                "“%@”将安装到 MarkLeaf，仅供本应用使用。继续即表示你同意相应字体许可证。",
                &[&pack.display_name],
            ),
        )
    };
    let dialog = adw::MessageDialog::builder()
        .heading(heading.clone())
        .body(detail)
        .transient_for(window)
        .modal(true)
        .build();
    dialog.add_response("cancel", &owner.tr_text("取消"));
    dialog.add_response(
        "confirm",
        &if remove {
            owner.tr_text("卸载")
        } else {
            heading
        },
    );
    dialog.set_close_response("cancel");
    dialog.set_default_response(Some("cancel"));
    dialog.set_response_appearance(
        "confirm",
        if remove {
            adw::ResponseAppearance::Destructive
        } else {
            adw::ResponseAppearance::Suggested
        },
    );
    let owner = owner.clone();
    let window = window.downgrade();
    let body = body.downgrade();
    dialog.connect_response(Some("confirm"), move |_, _| {
        let (Some(window), Some(body)) = (window.upgrade(), body.upgrade()) else {
            return;
        };
        run(&owner, &window, &body, pack, remove, on_change.clone());
    });
    dialog.present();
}

fn run(
    owner: &Rc<AppWindow>,
    window: &adw::Window,
    body: &gtk::Box,
    pack: &'static Pack,
    remove: bool,
    on_change: Rc<impl Fn() + 'static>,
) {
    body.set_sensitive(false);
    let progress = gtk::ProgressBar::new();
    progress.set_show_text(true);
    let status = if remove {
        owner.tr_text("正在卸载字体…")
    } else {
        owner.tr_fmt("正在下载 %@（%d/%d）…", &[&pack.display_name, &1, &1])
    };
    progress.set_text(Some(&status));
    progress.pulse();
    body.append(&progress);
    let pulse = glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
        progress.pulse();
        glib::ControlFlow::Continue
    });
    let owner = owner.clone();
    let window = window.downgrade();
    let body = body.downgrade();
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            if remove {
                fonts::uninstall(pack)
            } else {
                fonts::install(pack)
            }
        })
        .await;
        pulse.remove();
        let error = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => {
                log::warn!("[fonts] {}: {error}", pack.id);
                Some(match error {
                    InstallError::Busy => owner.tr_text("字体操作正在进行，请稍后重试。"),
                    InstallError::Unavailable => owner.tr_text("该字体包暂不可自动安装。"),
                    InstallError::Checksum => owner.tr_text("下载文件校验失败，未安装任何字体。"),
                    InstallError::Archive => owner.tr_text("字体包校验失败，未安装任何字体。"),
                    InstallError::Network(_) => owner.tr_text("字体包下载失败，请稍后重试。"),
                    InstallError::Io(error) => owner.tr_fmt("写入失败：%@", &[&error]),
                })
            }
            Err(_) => Some(owner.tr_text("字体操作失败。")),
        };
        if error.is_none() {
            owner.refresh_optional_fonts();
            on_change();
        }
        if let (Some(window), Some(body)) = (window.upgrade(), body.upgrade()) {
            body.set_sensitive(true);
            populate(&owner, &window, &body, &on_change);
            if let Some(error) = error {
                let dialog = adw::MessageDialog::builder()
                    .heading(owner.tr_text("字体操作失败。"))
                    .body(error)
                    .modal(true)
                    .transient_for(&window)
                    .build();
                dialog.add_response("close", &owner.tr_text("关闭"));
                dialog.set_close_response("close");
                dialog.present();
            }
        }
    });
}
