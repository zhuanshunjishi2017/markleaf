use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::form::{tr_action, tr_group};
use crate::data::logs;
use crate::ui::window::AppWindow;

pub(super) fn group(lang: &str, owner: &Rc<AppWindow>) -> adw::PreferencesGroup {
    let group = tr_group(lang, "日志管理");
    let window = Rc::downgrade(owner);
    group.add(&tr_action(lang, "打开日志目录…", move || {
        if let Some(owner) = window.upgrade() {
            open_directory(&owner);
        }
    }));
    let window = Rc::downgrade(owner);
    group.add(&tr_action(lang, "清除日志", move || {
        if let Some(owner) = window.upgrade() {
            confirm_clear(&owner);
        }
    }));
    group
}

fn open_directory(owner: &AppWindow) {
    let result = logs::prepare_directory()
        .map_err(|error| error.to_string())
        .and_then(|path| {
            let uri = gio::File::for_path(&path).uri();
            gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>)
                .map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        notice(owner, &owner.tr_text("无法打开日志目录"), &error);
    }
}

fn confirm_clear(owner: &Rc<AppWindow>) {
    let dialog = adw::MessageDialog::builder()
        .heading(owner.tr_text("确定要清除日志吗？"))
        .body(owner.tr_text("此操作会删除日志文件。"))
        .transient_for(&owner.settings_dialog_parent())
        .modal(true)
        .build();
    dialog.add_response("cancel", &owner.tr_text("取消"));
    dialog.add_response("clear", &owner.tr_text("清除"));
    dialog.set_close_response("cancel");
    dialog.set_default_response(Some("cancel"));
    dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
    let owner = Rc::downgrade(owner);
    dialog.connect_response(None, move |dialog, response| {
        dialog.close();
        if response != "clear" {
            return;
        }
        let owner = owner.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(logs::clear).await;
            let Some(owner) = owner
                .upgrade()
                .filter(|owner| owner.gtk_window().is_visible())
            else {
                return;
            };
            match result {
                Ok(Ok(())) => notice(&owner, &owner.tr_text("日志已清除"), ""),
                Ok(Err(error)) => {
                    notice(&owner, &owner.tr_text("清除日志失败"), &error.to_string())
                }
                Err(_) => notice(&owner, &owner.tr_text("清除日志失败"), ""),
            }
        });
    });
    dialog.present();
}

fn notice(owner: &AppWindow, heading: &str, body: &str) {
    let dialog = adw::MessageDialog::builder()
        .heading(heading)
        .body(body)
        .transient_for(&owner.settings_dialog_parent())
        .modal(true)
        .build();
    dialog.add_response("close", &owner.tr_text("关闭"));
    dialog.set_close_response("close");
    dialog.connect_response(None, |dialog, _| dialog.close());
    dialog.present();
}
