// GtkApplication 装配:单实例、文件打开、会话恢复/保存、设置持久化。
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;

use crate::data::session::{read_manifest, InitialWindows, SessionArchive, StartupOperation, StartupPlan, WindowManifest};
use crate::data::settings::{load_settings, save_settings, AppSettings};
use crate::editor::webview::build_context;
use crate::ui::window::AppWindow;

pub const APP_ID: &str = "com.markleaf.MarkLeaf";

thread_local! {
    // Only the in-process update dialog sets this. The public quit action accepts no file path.
    static REQUESTED_UPDATE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub(crate) fn open_update_after_quit(window: &AppWindow, path: PathBuf) {
    if let Some(action) = window.gtk_window().application().and_then(|app| app.lookup_action("quit")) {
        REQUESTED_UPDATE.with(|pending| pending.replace(Some(path)));
        action.activate(None);
    }
}

/// XDG 目录:(配置目录, 状态目录);变量缺失回退 ~/.config 与 ~/.local/state。
pub fn storage_dirs() -> (PathBuf, PathBuf) {
    let config = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".config")
        })
        .join("markleaf");
    let state = std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/state")
        })
        .join("markleaf");
    (config, state)
}

pub fn settings_path() -> PathBuf {
    storage_dirs().0.join("settings.json")
}

pub fn session_path() -> PathBuf {
    storage_dirs().1.join("session/manifest.json")
}

/// 用户主题目录(XDG 数据目录):「添加主题」把 colors-*.css 复制到这里,
/// 装配样式时排在资源目录之后,同名文件覆盖内置主题。
pub fn user_themes_dir() -> PathBuf {
    std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/share")
        })
        .join("markleaf/themes")
}

pub fn run() -> glib::ExitCode {
    if std::env::args().any(|arg| arg == "--version") {
        println!("markleaf {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }

    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).try_init();

    ensure_desktop_integration();

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // 共享状态:设置 + WebContext(全部窗口共用一个 WebKit 进程池)+ 窗口表。
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    let context: Rc<RefCell<Option<webkit::WebContext>>> = Rc::new(RefCell::new(None));
    let windows: Rc<RefCell<Vec<Rc<AppWindow>>>> = Rc::new(RefCell::new(Vec::new()));
    // 会话存档:窗口关闭时各交一份记录,退出时写成清单(见 SessionArchive)。
    let archive = Rc::new(SessionArchive::new());
    let launch_settings = Rc::new(std::cell::Cell::new(None));
    // 「退出」正进行到哪一扇窗口(见 quit)。
    let quitting = Rc::new(Quitting::default());
    let launch_update = Rc::new(RefCell::new(None));

    {
        let settings = settings.clone();
        let context = context.clone();
        let app_for_startup = app.clone();
        let launch_settings = launch_settings.clone();
        app.connect_startup(move |_app| {
            gtk::Window::set_default_icon_name("markleaf");
            let path = settings_path();
            launch_settings.set(Some(path.is_file()));
            *settings.borrow_mut() = load_settings(&path);
            // 退出键在设置加载之后再绑:启动前 settings 还是空的,用户自定义的 quit 键会被漏掉。
            let quit_key = crate::app::shortcuts(&settings.borrow()).accel_for("quit").unwrap_or_else(|| "<Control>q".to_string());
            app_for_startup.set_accels_for_action("app.quit", &[quit_key.as_str()]);
            // 进程级界面语言:后台路径(写入失败原因、导出、默认文件名)没有 lang 可传,
            // 直接用 t() / tf() 取文案,所以在任何窗口建出来之前按设置设定一次。
            crate::l10n::set_language(&crate::l10n::resolve_language(&settings.borrow().display_language));
            let resources = editor_resources_root();
            *context.borrow_mut() = Some(build_context(&resources));
            // 样式目录(base.css / 排版样式 / 配色主题)全局装配一次;
            // 编辑器 ready 时的 applyStyles 与导出对话框都从这里取。
            crate::export::styles::init(&[styles_root(), user_themes_dir()]);
            let styles = crate::export::styles::global();
            log::info!(
                "[styles] 样式加载完成: {} 个排版样式, {} 个配色主题 ({})",
                styles.styles.len(),
                styles.color_themes.len(),
                styles_root().display()
            );
        });
    }

    {
        let settings = settings.clone();
        let context = context.clone();
        let windows_activate = windows.clone();
        let archive_activate = archive.clone();
        let launch_settings = launch_settings.clone();
        let startup_recovery_done = std::cell::Cell::new(false);
        app.connect_activate(move |app| {
            let Some(context) = context.borrow().clone() else {
                return;
            };
            // 启动:先试恢复完整会话,不成再按启动选项开一个新窗口(对齐 macOS,
            // 决定本身在 data::session,那里有测试)。
            let settings_snapshot = settings.borrow().clone();
            let manifest = read_manifest(&session_path());
            let open_windows = windows_activate.borrow().len();
            let Some(initial) = crate::data::session::on_activate(
                open_windows,
                &manifest,
                settings_snapshot.startup_action,
                &crate::data::session::LastOpened { folder: settings_snapshot.last_folder.clone(), file: settings_snapshot.last_file.clone() },
                |path| std::path::Path::new(path).is_dir(),
                |path| std::path::Path::new(path).is_file(),
            ) else {
                // 已有窗口(应用在运行中再次被启动、或点了 dock 上的图标):把最后那个窗口
                // 提到前面,不再恢复一遍会话。
                if let Some(window) = windows_activate.borrow().last().cloned() {
                    window.present();
                }
                return;
            };
            let restored_manifest = match &initial {
                InitialWindows::Restore(manifest) => Some(manifest.clone()),
                InitialWindows::Fresh(plan) => {
                    let window = new_window(app, &context, &settings, &windows_activate, &archive_activate);
                    perform_startup_plan(&window, plan);
                    None
                }
            };
            if let Some(manifest) = &restored_manifest {
                for window_session in &manifest.windows {
                    let window = new_window(app, &context, &settings, &windows_activate, &archive_activate);
                    // 几何要赶在窗口第一次排版之前;标签异步建,全部读回来再选活动标签。
                    window.restore_session(window_session);
                    window.present();
                    // 最大化要等窗口显示出来之后才生效。
                    window.restore_maximized_if_needed();
                }
            }
            let startup_window = windows_activate.borrow().last().cloned();
            if let (Some(settings_existed), Some(window)) = (launch_settings.take(), startup_window) {
                window.present_startup_changelog(settings_existed);
                crate::ui::updates::check_on_launch(&window);
            }
            // 启动恢复:有上次遗留的快照则弹恢复对话框(对齐 macOS:与是否有会话
            // 清单无关)。每个进程只提示一次,应用再次被激活时不重复弹出。
            if !startup_recovery_done.replace(true) {
                // 会话要恢复的脏文档有自己的快照,随标签回来;这里只提示其余的
                // (崩溃遗留的),否则同一份未保存内容会出现两次。
                let pending = crate::data::session::unrestored_recoveries(
                    pending_recoveries(),
                    restored_manifest.as_ref().unwrap_or(&WindowManifest::default()),
                );
                if !pending.is_empty() {
                    if let Some(window) = windows_activate.borrow().last().cloned() {
                        glib::idle_add_local_once(move || {
                            crate::ui::recovery_dialog::show(&window, pending);
                        });
                    }
                }
            }
        });
    }

    {
        let settings = settings.clone();
        let context = context.clone();
        let windows_open = windows.clone();
        let archive_open = archive.clone();
        let launch_settings = launch_settings.clone();
        app.connect_open(move |app, files, _hint| {
            let Some(context) = context.borrow().clone() else {
                return;
            };
            let paths: Vec<PathBuf> = files.iter().filter_map(|file| file.path()).collect();
            let existing = windows_open.borrow().last().cloned();
            match existing {
                Some(window) => {
                    for path in paths {
                        window.open_document_in_tab(&path);
                    }
                    window.present();
                }
                None => {
                    let window = AppWindow::new(app, &context, settings.clone(), windows_open.clone());
                    window.set_session_archive(archive_open.clone());
                    for path in paths {
                        window.open_document_in_tab(&path);
                    }
                    window.present();
                    windows_open.borrow_mut().push(window.clone());
                    if let Some(settings_existed) = launch_settings.take() {
                        window.present_startup_changelog(settings_existed);
                        crate::ui::updates::check_on_launch(&window);
                    }
                }
            }
        });
    }

    // 「退出 MarkLeaf」:应用级的动作,菜单条目与快捷键都指向它(见 quit)。
    {
        let windows_quit = windows.clone();
        let quitting = quitting.clone();
        let quit_action = gio::SimpleAction::new("quit", None);
        // 全部窗口关掉之后结束应用:窗口都关了 GTK 也会自己结束,这里明确退一次,
        // 窗口对象还被别处引用着的时候也一样退得掉。
        let app_for_quit = app.clone();
        let launch_update = launch_update.clone();
        quit_action.connect_activate(move |_, _| {
            let app = app_for_quit.clone();
            let next = REQUESTED_UPDATE.with(|pending| pending.borrow_mut().take());
            let launch_update = launch_update.clone();
            quit(&windows_quit, &quitting, move || {
                *launch_update.borrow_mut() = next.clone();
                app.quit();
            });
        });
        app.add_action(&quit_action);
    }

    // 正常退出:保存设置与会话清单。
    {
        let settings = settings.clone();
        let windows_shutdown = windows.clone();
        let archive_shutdown = archive.clone();
        app.connect_shutdown(move |_app| {
            save_sessions(&session_path(), &windows_shutdown, &archive_shutdown, &settings);
            persist_settings(&settings.borrow());
        });
    }

    let status = app.run();
    drop(app);
    if let Some(path) = launch_update.borrow_mut().take() {
        // Wait until GApplication has released its single-instance registration.
        if let Err(error) = std::process::Command::new(&path).spawn() {
            log::error!("[updates] could not open {}: {error}", path.display());
            let launcher = gio::File::for_path(&path);
            if let Some(folder) = launcher.parent() {
                let _ = gio::AppInfo::launch_default_for_uri(&folder.uri(), None::<&gio::AppLaunchContext>);
            }
        }
    }
    status
}

/// 恢复快照目录($XDG_STATE_HOME/markleaf/recovery)。
pub fn recovery_dir() -> PathBuf {
    storage_dirs().1.join("recovery")
}

/// 待恢复快照(最新的在前)。
pub(crate) fn pending_recoveries() -> Vec<crate::data::recovery::RecoveryEntry> {
    crate::ui::recovery_dialog::newest_first(crate::data::recovery::list_recovery(&recovery_dir()))
}

/// 建一个窗口,登记进窗口表,并给它会话存档。
fn new_window(
    app: &adw::Application,
    context: &webkit::WebContext,
    settings: &Rc<RefCell<AppSettings>>,
    windows: &Rc<RefCell<Vec<Rc<AppWindow>>>>,
    archive: &Rc<SessionArchive>,
) -> Rc<AppWindow> {
    let window = AppWindow::new(app, context, settings.clone(), windows.clone());
    window.set_session_archive(archive.clone());
    windows.borrow_mut().push(window.clone());
    window
}

/// 在一个新窗口里执行启动计划(data::session::resolve_startup 的结果):
/// 新建文档 / 打开工作区 / 打开上次的文件 / 工作区与文件。上次的东西不在了,
/// 在状态栏提示一句(文案与 macOS 相同)。
fn perform_startup_plan(window: &Rc<AppWindow>, plan: &StartupPlan) {
    // 提示先留下、再建标签:建标签的时候把它领走,载入完成时说。
    if let Some(notice) = plan.notice {
        let key = crate::data::session::notice_text_key(notice);
        window.show_after_next_load(crate::l10n::lookup(&window.language(), key).unwrap_or(key).to_string());
    }
    match &plan.operation {
        StartupOperation::NewDocument => window.create_tab_blank(),
        StartupOperation::OpenWorkspace(workspace) => {
            window.open_workspace(workspace);
            window.create_tab_blank();
        }
        StartupOperation::OpenFile(file) => window.open_document_in_tab(file),
        StartupOperation::OpenWorkspaceAndFile { workspace, file } => {
            window.open_workspace(workspace);
            window.open_document_in_tab(file);
        }
    }
    window.present();
}

/// 写出会话清单:存档里已有的记录(关闭时采集的),加上仍在窗口表里的窗口(退出时
/// 还开着的——这里现场采集)。两拨互不重复:关闭时采集过的窗口已经从表里移除了。
///
/// 顺带把「上次打开的是什么」(lastFolder / lastFile,启动选项的依据)写回设置。
pub fn save_sessions(
    path: &std::path::Path,
    windows: &RefCell<Vec<Rc<AppWindow>>>,
    archive: &SessionArchive,
    settings: &RefCell<AppSettings>,
) {
    for window in windows.borrow().iter() {
        window.archive_window(archive);
    }
    let manifest = archive.manifest();
    // 「上次打开的是什么」从要写下去的清单里推:先关掉的窗口已经不在窗口表里,
    // 只在存档里。
    let last = crate::data::session::last_opened(&crate::data::session::windows_of(&manifest));
    settings.borrow_mut().last_folder = last.folder;
    settings.borrow_mut().last_file = last.file;
    if let Err(err) = crate::data::session::write_manifest(path, &manifest) {
        log::warn!("[session] cannot write {}: {err}", path.display());
    }
}

/// 退出正进行到第几扇窗口:同一时刻只退一次(确认框开着的时候再按 Ctrl+Q 不重复发起)。
#[derive(Default)]
pub struct Quitting(std::cell::Cell<bool>);

/// 退出有没有在进行(有窗口正等着用户回答)。
impl Quitting {
    pub fn in_progress(&self) -> bool {
        self.0.get()
    }
}

/// 「退出 MarkLeaf」(对齐 macOS 的 terminateApplication):窗口一扇一扇关,每扇都走关窗的
/// 保存确认(未保存的标签逐个问,见 AppWindow::request_quit)。用户在任何一扇里点了取消,
/// 退出到此为止:这扇和后面的窗口都留着。全部关掉之后调 `done`——真实运行时应用随之结束
/// (最后一扇窗口关掉时 GTK 结束应用),清单在 shutdown 里照旧写出。
pub fn quit(windows: &Rc<RefCell<Vec<Rc<AppWindow>>>>, quitting: &Rc<Quitting>, done: impl Fn() + 'static) {
    if quitting.0.replace(true) {
        // 已经在退出了:不重复发起。
        return;
    }
    close_windows_for_quit(windows, quitting, Rc::new(done));
}

fn close_windows_for_quit(windows: &Rc<RefCell<Vec<Rc<AppWindow>>>>, quitting: &Rc<Quitting>, done: Rc<dyn Fn()>) {
    let Some(window) = windows.borrow().first().cloned() else {
        quitting.0.set(false);
        done();
        return;
    };
    let windows = windows.clone();
    let quitting = quitting.clone();
    window.set_close_observer(Box::new(move |closed| {
        if closed {
            close_windows_for_quit(&windows, &quitting, done.clone());
        } else {
            // 用户留下了这扇窗口:退出取消。
            quitting.0.set(false);
        }
    }));
    window.request_quit();
}

/// 「文件 → 恢复未保存的文件…」:有遗留快照则弹恢复对话框,没有则提示
/// (对齐 macOS showRecoveryDialog / Windows RecoverUnsavedFiles)。
pub fn show_recovery_dialog(window: &Rc<AppWindow>) {
    let pending = pending_recoveries();
    if pending.is_empty() {
        crate::ui::recovery_dialog::show_nothing_to_recover(window);
        return;
    }
    crate::ui::recovery_dialog::show(window, pending);
}

pub fn persist_settings(settings: &AppSettings) {
    let _ = save_settings(&settings_path(), settings);
}

/// 编辑器静态资源根查找链(发布链路核心):
/// 1. MARKLEAF_EDITOR_ROOT 环境变量(诊断/CI 显式指定)
/// 2. 可执行文件相对安装布局:AppImage(exe 在 usr/bin,资源在 share/markleaf/
///    editor)与 Flatpak(exe 在 /app/bin,资源在 /app/share/markleaf/editor)
///    共用 ../../share/markleaf/editor;另探 ../share/markleaf/editor 兼容
///    exe 与 share 同级的布局
/// 3. 开发目录(CARGO_MANIFEST_DIR/resources/editor,编译期路径)
///
/// 判定依据:index.html 存在。
pub fn editor_resources_root() -> PathBuf {
    if let Ok(root) = std::env::var("MARKLEAF_EDITOR_ROOT") {
        let root = PathBuf::from(root);
        if root.join("index.html").exists() {
            return root;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(bin_dir) = exe.parent() {
            for relative in ["../../share/markleaf/editor", "../share/markleaf/editor"] {
                let candidate = bin_dir.join(relative);
                if candidate.join("index.html").exists() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/editor")
}

/// 样式目录查找链(与 editor_resources_root 同构;判定依据:base.css 存在):
/// 1. MARKLEAF_STYLES_ROOT 环境变量
/// 2. 可执行文件相对安装布局(AppImage / Flatpak 的 share/markleaf/styles)
/// 3. prepare_resources.sh 装配的 resources/styles;未装配时直接回退到仓库的
///    packages/styles(开发目录从检出即可运行)
pub fn styles_root() -> PathBuf {
    fn has_base(path: &std::path::Path) -> bool {
        path.join("base.css").is_file()
    }
    if let Ok(root) = std::env::var("MARKLEAF_STYLES_ROOT") {
        let root = PathBuf::from(&root);
        if has_base(&root) {
            return root;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(bin_dir) = exe.parent() {
            for relative in ["../../share/markleaf/styles", "../share/markleaf/styles"] {
                let candidate = bin_dir.join(relative);
                if has_base(&candidate) {
                    return candidate;
                }
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let prepared = manifest_dir.join("resources/styles");
    if has_base(&prepared) {
        return prepared;
    }
    manifest_dir.join("../../../packages/styles")
}

/// 桌面集成(开发跑法免安装):把 resources/icon 的多尺寸图标装进用户
/// hicolor theme,并把 .desktop 写入用户 applications 目录(Exec 指向当前
/// 二进制,任务栏/启动器即可显示图标并可固定启动)。幂等:已存在则跳过。
fn ensure_desktop_integration() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Ok(home) = std::env::var("HOME") else {
        return;
    };
    let icon_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/icon");
    let hicolor = PathBuf::from(home.clone()).join(".local/share/icons/hicolor");

    let sizes = [
        ("16x16", "16"),
        ("24x24", "24"),
        ("32x32", "32"),
        ("48x48", "48"),
        ("64x64", "64"),
        ("128x128", "128"),
        ("256x256", "256"),
        ("512x512", "512"),
        ("scalable", "1024"),
    ];
    let mut installed = false;
    for (dir_size, file_size) in sizes {
        let source = icon_root.join(format!("markleaf-{file_size}.png"));
        let Ok(bytes) = fs::read(&source) else {
            continue;
        };
        let target_dir = hicolor.join(format!("{dir_size}/apps"));
        if fs::create_dir_all(&target_dir).is_err() {
            continue;
        }
        let target = target_dir.join("markleaf.png");
        match fs::read(&target) {
            Ok(existing) if existing == bytes => {}
            _ => {
                if fs::write(&target, bytes).is_ok() {
                    installed = true;
                }
            }
        }
    }

    let desktop_target = PathBuf::from(home.clone())
        .join(".local/share/applications/com.markleaf.MarkLeaf.desktop");
    let desktop_source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/icon/com.markleaf.MarkLeaf.desktop");
    if let Ok(template) = fs::read_to_string(&desktop_source) {
        let exe_line = format!("Exec={}", exe.display());
        let rendered = template
            .lines()
            .map(|line| if line.starts_with("Exec=") { exe_line.as_str() } else { line })
            .collect::<Vec<_>>()
            .join("\n");
        let needs_write = fs::read_to_string(&desktop_target)
            .map(|existing| existing != rendered)
            .unwrap_or(true);
        if needs_write && fs::write(&desktop_target, rendered).is_ok() {
            installed = true;
        }
    }

    if installed {
        // 刷新 icon theme 缓存(失败不致命;GTK 会在 theme 目录变化后自行重扫)。
        let _ = fs::create_dir_all(PathBuf::from(&home).join(".local/share/applications"));
        eprintln!("[desktop] 已安装 MarkLeaf 图标与 .desktop 到用户目录");
    }
}

/// 默认快捷键表 + 设置中的自定义映射(供窗口注册加速键)。
pub fn shortcuts(settings: &AppSettings) -> crate::ui::shortcuts::ShortcutTable {
    let mut table = crate::ui::shortcuts::default_table();
    table.apply_custom(&settings.shortcuts);
    table
}
