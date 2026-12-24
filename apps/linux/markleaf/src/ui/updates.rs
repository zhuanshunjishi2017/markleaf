use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::updates::{self, UpdatePackage, Availability, CheckError, DownloadError, Release};
use crate::ui::window::AppWindow;

struct Request {
    owner: Weak<AppWindow>,
    manual: bool,
}

thread_local! {
    static CHECKING: RefCell<Option<Request>> = const { RefCell::new(None) };
    static DOWNLOADING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn check_on_launch(owner: &Rc<AppWindow>) {
    if !owner.settings().borrow().auto_check_for_updates || updates::is_flatpak() {
        return;
    }
    let owner = Rc::downgrade(owner);
    glib::timeout_add_local_once(Duration::from_secs(2), move || {
        if let Some(owner) = owner.upgrade() {
            check(&owner, false);
        }
    });
}

pub(super) fn check(owner: &Rc<AppWindow>, manual: bool) {
    if updates::is_flatpak() {
        if manual {
            open_release_page(owner, updates::RELEASES);
        }
        return;
    }
    if !manual && !owner.settings().borrow().auto_check_for_updates {
        return;
    }
    if manual {
        owner.set_status(&owner.tr_text("正在检查更新…"));
    }
    let request = Request {
        owner: Rc::downgrade(owner),
        manual,
    };
    let start = CHECKING.with(|pending| {
        let mut pending = pending.borrow_mut();
        let idle = pending.is_none();
        if idle || manual {
            *pending = Some(request);
        }
        idle
    });
    if !start {
        return;
    }
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(updates::fetch_latest)
            .await
            .unwrap_or(Err(CheckError::InvalidRelease));
        let Some(request) = CHECKING.with(|pending| pending.borrow_mut().take()) else {
            return;
        };
        let Some(owner) = request
            .owner
            .upgrade()
            .filter(|owner| owner.gtk_window().is_visible())
        else {
            return;
        };
        if request.manual && owner.status_text() == owner.tr_text("正在检查更新…") {
            owner.set_status("");
        }
        show_result(&owner, request.manual, result);
    });
}

fn show_result(owner: &Rc<AppWindow>, manual: bool, result: Result<Release, CheckError>) {
    match result {
        Ok(release) => match release
            .availability(updates::CURRENT_VERSION, updates::current_build())
        {
            Availability::Update => {
                let settings = owner.settings();
                let settings = settings.borrow();
                if manual
                    || (settings.auto_check_for_updates
                        && !release.is_skipped(settings.skipped_update_version.as_deref()))
                {
                    drop(settings);
                    present_release(owner, release);
                }
            }
            Availability::Current if manual => {
                show_message(
                    owner,
                    &owner.tr_text("当前已是最新版本"),
                    &current_version(owner),
                );
            }
            Availability::MissingBuild if manual => {
                show_message(
                    owner,
                    &owner.tr_text("无法确认更新"),
                    &owner.tr_text("当前构建或 GitHub Release 缺少构建号，无法确认同版本更新。"),
                );
            }
            _ => {}
        },
        Err(CheckError::Network(error)) => {
            log::warn!("[updates] {error}");
            if manual {
                show_check_failure(
                    owner,
                    &owner.tr_text("无法连接 GitHub，请检查网络连接后重试。"),
                );
            }
        }
        Err(CheckError::RateLimited) if manual => {
            show_check_failure(
                owner,
                &owner.tr_text("GitHub 暂时限制了更新请求，请稍后重试。"),
            );
        }
        Err(CheckError::InvalidRelease) if manual => {
            show_message(
                owner,
                &owner.tr_text("无法读取更新信息"),
                &owner.tr_text("GitHub 返回的更新信息格式异常。"),
            );
        }
        Err(CheckError::InvalidRelease | CheckError::RateLimited) => {}
    }
}

pub(super) fn current_version(owner: &AppWindow) -> String {
    match updates::current_build() {
        Some(build) => owner.tr_fmt(
            "当前版本 %@（构建 %@）",
            &[&updates::CURRENT_VERSION, &build],
        ),
        None => owner.tr_fmt("当前版本 %@", &[&updates::CURRENT_VERSION]),
    }
}

fn dialog(owner: &AppWindow, heading: &str, body: &str) -> adw::MessageDialog {
    adw::MessageDialog::builder()
        .heading(heading)
        .body(body)
        .transient_for(&owner.settings_dialog_parent())
        .modal(true)
        .build()
}

fn show_message(owner: &AppWindow, heading: &str, body: &str) {
    let dialog = dialog(owner, heading, body);
    dialog.add_response("close", &owner.tr_text("关闭"));
    dialog.set_close_response("close");
    dialog.present();
}

fn show_check_failure(owner: &Rc<AppWindow>, body: &str) {
    let prompt = dialog(owner, &owner.tr_text("无法检查更新"), body);
    prompt.add_response("releases", &owner.tr_text("前往 GitHub Releases"));
    prompt.add_response("close", &owner.tr_text("关闭"));
    prompt.set_close_response("close");
    let owner = Rc::downgrade(owner);
    prompt.connect_response(Some("releases"), move |_, _| {
        if let Some(owner) = owner.upgrade() {
            open_release_page(&owner, updates::RELEASES);
        }
    });
    prompt.present();
}

fn present_release(owner: &Rc<AppWindow>, release: Release) {
    let heading = owner.tr_fmt("发现新版本 %@", &[&release.tag()]);
    let mut body = current_version(owner);
    let notes = release.preview();
    if !notes.is_empty() {
        body.push_str("\n\n");
        body.push_str(&notes);
    }
    let dialog = dialog(owner, &heading, &body);
    let package = updates::installed_format().and_then(|format| release.package(std::env::consts::ARCH, format));
    let can_download = package.is_some() && !DOWNLOADING.with(Cell::get);
    if can_download {
        dialog.add_response("download", &owner.tr_text("下载更新"));
        dialog.set_response_appearance("download", adw::ResponseAppearance::Suggested);
    }
    dialog.add_response("releases", &owner.tr_text("前往 GitHub Releases"));
    if !can_download {
        dialog.set_response_appearance("releases", adw::ResponseAppearance::Suggested);
    }
    dialog.add_response("skip", &owner.tr_text("跳过此版本"));
    dialog.add_response("later", &owner.tr_text("稍后"));
    dialog.set_close_response("later");
    let package = RefCell::new(package);
    let owner = Rc::downgrade(owner);
    dialog.connect_response(None, move |_, response| {
        let Some(owner) = owner.upgrade() else { return };
        match response {
            "download" => {
                if let Some(package) = package.borrow_mut().take() {
                    download(&owner, package);
                }
            }
            "releases" => open_release_page(&owner, &release.page_url()),
            "skip" => {
                let settings = owner.settings();
                settings.borrow_mut().skipped_update_version = Some(release.tag().into());
                crate::app::persist_settings(&settings.borrow());
                owner.set_status(&owner.tr_fmt("已跳过版本 %@", &[&release.tag()]));
            }
            _ => {}
        }
    });
    dialog.present();
}

fn open_release_page(owner: &AppWindow, url: &str) {
    if let Err(error) = gio::AppInfo::launch_default_for_uri(url, None::<&gio::AppLaunchContext>) {
        log::warn!("[updates] could not open {url}: {error}");
        show_message(owner, &owner.tr_text("无法打开链接"), url);
    }
}

fn download(owner: &Rc<AppWindow>, package: UpdatePackage) {
    if DOWNLOADING.with(|busy| busy.replace(true)) {
        return;
    }
    let status = owner.tr_text("正在下载更新");
    owner.set_status(&status);
    let owner = Rc::downgrade(owner);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || package.download())
            .await
            .unwrap_or(Err(DownloadError::Verification));
        DOWNLOADING.with(|busy| busy.set(false));
        let Some(owner) = owner
            .upgrade()
            .filter(|owner| owner.gtk_window().is_visible())
        else {
            return;
        };
        if owner.status_text() == status {
            owner.set_status("");
        }
        match result {
            Ok(path) => present_download(&owner, path),
            Err(error) => {
                log::warn!("[updates] {error}");
                let body = match error {
                    DownloadError::Verification => owner.tr_text("更新文件校验失败。"),
                    DownloadError::Network(_) => {
                        owner.tr_text("无法连接 GitHub，请检查网络连接后重试。")
                    }
                    DownloadError::Io(error) => owner.tr_fmt("写入失败：%@", &[&error]),
                };
                show_message(&owner, &owner.tr_text("无法下载更新"), &body);
            }
        }
    });
}

fn present_download(owner: &Rc<AppWindow>, path: PathBuf) {
    let prompt = dialog(owner, &owner.tr_text("更新已下载"), &path.to_string_lossy());
    prompt.add_response("folder", &owner.tr_text("打开下载目录"));
    if path.extension().is_some_and(|ext| ext == "AppImage") {
        prompt.add_response("open", &owner.tr_text("退出并打开 AppImage"));
        prompt.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    } else {
        prompt.set_response_appearance("folder", adw::ResponseAppearance::Suggested);
    }
    prompt.add_response("close", &owner.tr_text("关闭"));
    prompt.set_close_response("close");
    let owner = Rc::downgrade(owner);
    prompt.connect_response(None, move |_, response| {
        let Some(owner) = owner.upgrade() else { return };
        match response {
            "open" => crate::app::open_update_after_quit(&owner, path.clone()),
            "folder" => {
                let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
                launcher.open_containing_folder(
                    Some(owner.gtk_window()),
                    None::<&gio::Cancellable>,
                    |result| {
                        if let Err(error) = result {
                            log::warn!("[updates] could not reveal download: {error}");
                        }
                    },
                );
            }
            _ => {}
        }
    });
    prompt.present();
}
