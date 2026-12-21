use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::fonts::{self, Status};
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, find_active_editor, find_button, js, open_message_dialog, step,
};
use super::Session;

const FONT_STATE: &str = r#"(() => {
  const faces = [...document.fonts].filter(face => face.family.replace(/["']/g, '') === "CMU Serif");
  if (!faces.length) return "missing";
  const normal = faces.find(face => face.weight === "normal" && face.style === "normal");
  if (!normal) return "missing normal face";
  if (normal.status === "unloaded") normal.load().catch(() => {});
  return normal.status;
})()"#;

fn prepare_fonts() -> Result<(), String> {
    let root = fonts::root();
    if let Some(directory) = std::env::var_os("MARKLEAF_PROBE_FONT_ARCHIVES") {
        for pack in fonts::PACKS.iter().filter(|pack| pack.installable()) {
            let asset = Path::new(&directory).join(pack.asset_name);
            if !asset.is_file() && pack.id != fonts::PACKS[0].id {
                continue;
            }
            let bytes = fs::read(asset).map_err(|error| error.to_string())?;
            fonts::install_bytes(&root, pack, &bytes)
                .map_err(|error| format!("{}: {error}", pack.id))?;
            println!("[probe] 已验证发布归档 {}", pack.asset_name);
        }
    } else {
        // Offline CI exercises delivery and removal using a valid system font.
        // The actual installer's verification is covered by the shared unit vectors.
        let font = fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf")
            .map_err(|error| error.to_string())?;
        let pack = &fonts::PACKS[0];
        let folder = root.join(pack.id);
        fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        for file in pack.files {
            fs::write(folder.join(file.name), &font).map_err(|error| error.to_string())?;
        }
        fs::write(folder.join("LICENSE.txt"), b"Probe fixture")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn wait_font(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    expected: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static,
) {
    let webview = find_active_editor(window.gtk_window()).map(Rc::new);
    if let Some(webview) = webview {
        js(session, webview, FONT_STATE, move |session, status| {
            if status == expected {
                next(session, window);
            } else if attempts == 0 || status == "error" {
                session.fail(format!("WebKit 字体状态 {status}，预期 {expected}"));
            } else {
                step(session, 150, move |session| {
                    wait_font(session, window, expected, attempts - 1, next)
                });
            }
        });
    } else if attempts == 0 {
        session.fail("没有活动编辑器");
    } else {
        step(session, 150, move |session| {
            wait_font(session, window, expected, attempts - 1, next)
        });
    }
}

fn remove_font(session: &Rc<Session>, window: Rc<AppWindow>) {
    activate_command(&window, "installOptionalFonts");
    step(session, 250, move |session| {
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|widget| widget.downcast::<adw::Window>().ok())
            .find(|window| {
                window.is_visible() && window.title().as_deref() == Some("管理可选字体")
            });
        let Some(dialog) = dialog else {
            session.fail("帮助命令没有打开字体管理窗口");
            return;
        };
        let Some(remove) = find_button(&dialog, "卸载") else {
            session.fail("字体管理窗口没有已安装字体的卸载按钮");
            return;
        };
        remove.emit_clicked();
        step(session, 200, move |session| {
            let Some(confirm) = open_message_dialog("卸载所选字体？") else {
                session.fail("没有打开卸载确认");
                return;
            };
            confirm.response("confirm");
            wait_font(session, window, "missing", 50, move |session, _| {
                if fonts::status(&fonts::PACKS[0]) != Status::Missing {
                    session.fail("卸载后字体包仍存在");
                    return;
                }
                dialog.close();
                session.finish(Ok(()));
            });
        });
    });
}

pub fn run(session: &Rc<Session>) {
    if let Err(error) = prepare_fonts() {
        // Session::finish must run after the probe main loop starts.
        step(session, 0, move |session| session.fail(error));
        return;
    }
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.optional-fonts")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>)
        .expect("register probe");
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        markdown_style: "latex".into(),
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let context = build_context(&markleaf::app::editor_resources_root());
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    windows.borrow_mut().push(window.clone());
    activate_command(&window, "new");
    window.present();
    step(session, 700, move |session| {
        wait_font(session, window, "loaded", 70, remove_font)
    });
}
