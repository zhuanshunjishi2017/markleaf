// 场景 session_restore:会话恢复(对齐 macOS 的 restoreFullSession / SessionManifest)。
//   用出一个会话;窗口还开着的时候采下会话记录(应用没走关窗确认就结束时的样子:崩溃、
//   被系统结束)。「退出」把它写成清单——窗口尺寸、工作区、侧栏、标签的顺序与状态、
//   已关闭的标签都在。正常关窗现在会逐个问未保存的修改(见场景 close_confirm),答过之后
//   窗口里就没有未保存的标签了,所以这里采的是不经确认的那一种;
//   重开窗口恢复:标签按原顺序回来、活动标签不变、没保存的修改照旧是脏的、未命名文档沿用
//   序号、只读的还是只读、选区放回原处、工作区与已关闭的标签也回来;
//   旧版清单(只有路径)照样恢复;文件已经不在了的标签不建,其余照常。
// 「退出」在这里是直接调 app::save_sessions——真实退出走的也是它。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::session::{self, SessionArchive, SessionWindow};
use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, find_active_editor, focus_editor, js, select, step, tab_count, tab_title};
use super::{Scratch, Session};

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

/// 粗体文字(没保存的修改就看它在不在)。
const BOLD: &str = "[...document.querySelectorAll('.ProseMirror strong, .ProseMirror b')].map((node) => node.textContent)";

/// 活动编辑器里的选区(展开的文本),没有选中时是空串。
const SELECTED_TEXT: &str = "window.getSelection().toString()";

struct Context {
    normal_content_size: std::cell::Cell<(i32, i32)>,
    _scratch: Scratch,
    /// 状态目录(探针的 XDG_STATE_HOME 之下):清单与恢复快照都写在这里。
    state_dir: PathBuf,
    workspace: PathBuf,
    first: PathBuf,
    second: PathBuf,
    locked: PathBuf,
    /// 清单里有、磁盘上没有的文件。
    gone: PathBuf,
    app: adw::Application,
    context: webkit::WebContext,
    settings: Rc<RefCell<AppSettings>>,
    windows: Rc<RefCell<Vec<Rc<AppWindow>>>>,
    archive: Rc<SessionArchive>,
}

impl Context {
    /// 建一个窗口,登记进窗口表,给它会话存档(与 app 层同一个做法)。
    fn new_window(self: &Rc<Self>) -> Rc<AppWindow> {
        let window = AppWindow::new(&self.app, &self.context, self.settings.clone(), self.windows.clone());
        window.set_session_archive(self.archive.clone());
        self.windows.borrow_mut().push(window.clone());
        window
    }

    fn manifest_path(&self) -> PathBuf {
        self.state_dir.join("session/manifest.json")
    }

    /// 「退出」:与 app 层的 shutdown 同一个函数。
    fn save_sessions(&self) {
        markleaf::app::save_sessions(&self.manifest_path(), &self.windows, &self.archive, &self.settings);
    }
}

/// 够长才滚得动的文档。
fn long_document(title: &str, body: &str) -> String {
    let mut text = format!("# {title}\n\n{body},第一句。\n\n{body},第二句。\n\n");
    for index in 1..=60 {
        text.push_str(&format!(" filler 第 {index} 段,用来把文档撑长。\n\n"));
    }
    text
}

/// 此刻活动的编辑器;找不到就结束场景(场景里会切标签、关标签,每次都现找)。
fn active_webview(session: &Rc<Session>, window: &AppWindow) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 在此刻活动的编辑器里求值一段脚本。
fn read(session: &Rc<Session>, window: Rc<AppWindow>, script: &'static str, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let Some(webview) = active_webview(session, &window) else { return };
    js(session, webview, script, next);
}

/// 等窗口里正好有 `count` 个标签。
fn wait_tabs(session: &Rc<Session>, window: Rc<AppWindow>, count: usize, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    if attempts == 0 {
        session.fail(format!("标签数没有变成 {count},现在是 {}", tab_count(&window)));
        return;
    }
    if tab_count(&window) == count {
        next(session, window);
    } else {
        step(session, 150, move |session| wait_tabs(session, window, count, attempts - 1, next));
    }
}

/// 依次打开 `files`,每个等它建出标签再开下一个(窗口里原本只有一个未命名文档)。
fn open_one_by_one(
    session: &Rc<Session>,
    context: Rc<Context>,
    window: Rc<AppWindow>,
    files: Rc<Vec<PathBuf>>,
    next: impl FnOnce(&Rc<Session>, Rc<Context>, Rc<AppWindow>) + 'static,
) {
    open_next(session, context, window, files, 0, next)
}

fn open_next(
    session: &Rc<Session>,
    context: Rc<Context>,
    window: Rc<AppWindow>,
    files: Rc<Vec<PathBuf>>,
    index: usize,
    next: impl FnOnce(&Rc<Session>, Rc<Context>, Rc<AppWindow>) + 'static,
) {
    let Some(file) = files.get(index).cloned() else {
        return next(session, context, window);
    };
    // 已有的标签:1(未命名文档)+ 已经开出来的。
    let expected = 1 + index + 1;
    window.open_document_in_tab(&file);
    wait_tabs(session, window.clone(), expected, 80, move |session, window| {
        open_next(session, context, window, files, index + 1, next);
    });
}

/// 等关窗走完:这扇窗口离开窗口表(别的窗口可能还开着)。有未保存的修改时它先等快照
/// 落盘,所以要轮询。
fn wait_closed(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>, waited_ms: u32, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let gone = !context.windows.borrow().iter().any(|other| Rc::ptr_eq(other, &window));
    if gone {
        println!("[probe] 关窗走完,等了约 {waited_ms} 毫秒");
        next(session, context);
        return;
    }
    if attempts == 0 {
        session.fail(format!("关窗之后这扇窗口应从窗口表移除(等了约 {waited_ms} 毫秒):窗口表里还有 {} 个窗口", context.windows.borrow().len()));
        return;
    }
    step(session, 100, move |session| wait_closed(session, context, window, waited_ms + 100, attempts - 1, next));
}

/// 活动编辑器里的正文(源码模式是 CodeMirror,可视化模式是 ProseMirror)。
const TEXT: &str = r#"(() => {
  const visual = document.querySelector('.ProseMirror');
  const source = document.querySelector('.cm-content');
  const shown = source && !source.closest('[hidden]') ? source : visual;
  return shown ? shown.textContent : '';
})()"#;

/// 等活动标签里出现 `needle`:文档真的载入了才算。编辑器元素在页面 ready 时就在了,
/// 那时 loadDocument 还没到——只看元素在不在就往下走,读到的选区、正文都还是空的。
fn wait_text(session: &Rc<Session>, window: Rc<AppWindow>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    if attempts == 0 {
        session.fail(format!("活动标签里没有在限定时间内出现「{needle}」"));
        return;
    }
    read(session, window.clone(), TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains(needle)) {
            next(session, window);
        } else {
            step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
        }
    });
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,状态栏与标题的文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("session-restore");
    let workspace = scratch.path().join("ws");
    let first = workspace.join("first.md");
    let second = workspace.join("second.md");
    let locked = workspace.join("locked.md");
    let gone = workspace.join("gone.md");
    let written = std::fs::create_dir_all(&workspace).and_then(|()| {
        for (path, title, body) in [(&first, "第一份", "甲段正文"), (&second, "第二份", "乙段正文"), (&locked, "锁定的", "丙段正文")] {
            std::fs::write(path, long_document(title, body))?;
        }
        Ok(())
    });
    if let Err(error) = written {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }
    // 权限只读的文档:打开即只读,而且是锁定的。
    use std::os::unix::fs::PermissionsExt;
    // 写全路径:`metadata` 在 gtk::prelude 里另有其名(信号的 metadata)。
    let read_only = ::std::fs::metadata(&locked).map(|metadata| {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o444);
        permissions
    });
    match read_only.and_then(|permissions| std::fs::set_permissions(&locked, permissions)) {
        Ok(()) => {}
        Err(error) => {
            session.fail(format!("把文档改成只读失败:{error}"));
            return;
        }
    }

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.session-restore")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let context = Rc::new(Context {
        normal_content_size: std::cell::Cell::default(),
        _scratch: scratch,
        state_dir: markleaf::app::storage_dirs().1,
        workspace,
        first,
        second,
        locked,
        gone,
        context: build_context(&root),
        app,
        settings,
        windows: Rc::new(RefCell::new(Vec::new())),
        archive: Rc::new(SessionArchive::new()),
    });

    // ---- 1. 用出一个会话:一个未命名文档,开着工作区,然后依次开三个文件(一个只读) ----
    // 文件一个一个开:open_document_in_tab 在线程池里读盘、读完才建标签;一口气全发出去的话,
    // 标签顺序取决于谁先读完。
    let window = context.new_window();
    // 未命名文档:带着内容打开(未保存的未命名文档都是这样来的),之后在里面加粗一段。
    context.settings.borrow_mut().default_encoding = "GB2312".into();
    context.settings.borrow_mut().new_line_style = "crlf".into();
    window.open_document_recovered(None, long_document("草稿", "丁段正文"));
    context.settings.borrow_mut().default_encoding = "UTF-8".into();
    context.settings.borrow_mut().new_line_style = "lf".into();
    window.open_workspace(&context.workspace);
    window.present();
    let files = Rc::new(vec![context.first.clone(), context.second.clone(), context.locked.clone()]);
    open_one_by_one(session, context.clone(), window.clone(), files, move |session, context, window| {
        expect!(session, tab_count(&window) == 4, "应打开四个标签,现在是 {}", tab_count(&window));
        // 前提:工作区开着、侧栏开着。
        expect!(session, window.workspace_path().as_deref() == Some(context.workspace.as_path()), "工作区没开:{:?}", window.workspace_path());
        expect!(session, !window.sidebar_is_collapsed(), "前提:侧栏开着");
        // 顺序:未命名 1、first、second、locked(最后打开的成为活动标签)。
        expect!(session, tab_title(&window) == "locked.md · 只读", "活动的应是最后打开的 locked.md:{:?}", tab_title(&window));
        expect!(
            session,
            window.tab_paths() == [&context.first, &context.second, &context.locked].map(|path| path.to_string_lossy().into_owned()),
            "三个文件的顺序应是 first、second、locked:{:?}",
            window.tab_paths()
        );
        wait_text(session, window, "丙段正文", 60, |session, window| close_one_tab(session, context, window));
    });
}

/// 2. 切到第二个标签,关掉它:它进「已关闭」,会话恢复之后要回来。
fn close_one_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    // switchToTabN 从 1 起(Alt+N):second 是第三个标签。
    activate_command(&window, "switchToTab3");
    step(session, 500, move |session| {
        expect!(session, tab_title(&window) == "second.md", "要关的是 second:{:?}", tab_title(&window));
        expect!(session, context.windows.borrow().len() == 1, "前提:窗口表里有一个窗口");
        activate_command(&window, "toggleReadOnlyMode");
        step(session, 500, move |session| {
            expect!(session, tab_title(&window).ends_with("只读"), "关闭前应切到只读");
            // GTK 有分配尺寸并不代表 WebKit 拿到了视口。物理尺寸为 0 mm 的
            // Wayland 虚拟显示器上，即使正文已经载入，页面也可能始终为 0×0。
            let scroll = "[innerWidth, innerHeight, document.scrollingElement.scrollTop = 600]";
            read(session, window.clone(), scroll, move |session, viewport| {
                let width = viewport[0].as_f64().unwrap_or_default();
                let height = viewport[1].as_f64().unwrap_or_default();
                println!("[probe] 切换标签后 WebKit 视口 {width}×{height}");
                expect!(session, width > 0.0 && height > 0.0, "编辑器视口为空: {viewport}");
                step(session, 250, move |session| close_scrolled_tab(session, context, window));
            });
        });
    });
}

fn close_scrolled_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    read(session, window.clone(), "document.scrollingElement.scrollTop", move |session, top| {
        expect!(session, top.as_f64().is_some_and(|y| y > 500.0), "关闭前应已滚动:{top}");
        activate_command(&window, "closeCurrentTab");
        wait_tabs(session, window.clone(), 3, 40, |session, window| {
            expect!(session, window.closed_tab_count() == 1, "关掉的标签应进「已关闭」:{}", window.closed_tab_count());
            // 关掉 second 之后活动的是它后面那个,或者前一个;标签是 未命名 1、first、locked。
            expect!(session, window.tab_paths() == [&context.first, &context.locked].map(|path| path.to_string_lossy().into_owned()), "关掉 second 之后应剩 first 与 locked:{:?}", window.tab_paths());
            dirty_the_untitled(session, context, window);
        });
    });
}

/// 3. 未命名文档加粗一段:它变成脏的,粗体文字会话恢复之后要回来。
fn dirty_the_untitled(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "switchToTab1");
    step(session, 500, move |session| {
        let title = tab_title(&window);
        expect!(session, title.starts_with("未命名 1"), "活动的应是未命名文档:{title:?}");
        wait_text(session, window.clone(), "丁段正文", 60, |session, window| {
            let Some(webview) = active_webview(session, &window) else { return };
            select(session, webview, "丁段正文", 0, 4, move |session| {
                activate_command(&window, "toggleBold");
                step(session, 700, move |session| {
                    let title = tab_title(&window);
                    expect!(session, title.starts_with("未命名 1") && title.contains('•'), "加粗之后未命名文档应是未保存的状态:{title:?}");
                    println!("[probe] 加粗之后未命名文档的标题:{title:?}");
                    end_on_first(session, context, window);
                });
            });
        });
    });
}

/// 4. 回到第一个标签,选中「甲段正文」:恢复之后选区要回到这里。
fn end_on_first(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "switchToTab2");
    step(session, 500, move |session| {
        expect!(session, tab_title(&window) == "first.md", "要停在 first 上:{:?}", tab_title(&window));
        wait_text(session, window.clone(), "甲段正文", 60, |session, window| {
            let Some(webview) = active_webview(session, &window) else { return };
            select(session, webview, "甲段正文", 0, 4, move |session| {
                // 前提:确实选中了。
                read(session, window.clone(), SELECTED_TEXT, move |session, selected| {
                    println!("[probe] 关窗前的选区:{selected:?}");
                    expect!(session, selected == serde_json::json!("甲段正文"), "关窗前应选中「甲段正文」:{selected:?}");
                    record_session(session, context, window);
                });
            });
        });
    });
}

/// 5. 会话记录:窗口还开着、里面有未保存的修改,这时采下的记录带着「未保存」的标记和
///    快照的 id(应用没走关窗确认就结束时的样子);「退出」把它写成清单。
fn record_session(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "outlineTab");
    if detached_probe() {
        activate_command(&window, "toggleDetachedOutline");
    }
    activate_command(&window, "toggleStatusBar");
    let split = super::widgets::find_of_type(window.gtk_window(), gtk::Paned::static_type())
        .unwrap().downcast::<gtk::Paned>().unwrap();
    split.set_position(325);
    if std::env::var_os("MARKLEAF_PROBE_WM").is_some() {
        window.gtk_window().set_default_size(920, 660);
        step(session, 600, move |session| {
            expect!(session, window.gtk_window().default_size() == (920, 660), "普通窗口尺寸未生效");
            // 客户区不含 GTK 的窗口装饰，与 default_size 分开比较。
            context.normal_content_size.set((window.gtk_window().width(), window.gtk_window().height()));
            window.gtk_window().maximize();
            step(session, 600, move |session| {
                expect!(session, window.gtk_window().is_maximized(), "窗口管理器未最大化窗口");
                capture_session(session, context, window);
            });
        });
    } else {
        capture_session(session, context, window);
    }
}

fn detached_probe() -> bool {
    std::env::var_os("MARKLEAF_PROBE_RIGHT_OUTLINE").is_some()
}

fn right_split(window: &AppWindow) -> gtk::Paned {
    super::widgets::find_all_of_type(window.gtk_window(), gtk::Paned::static_type())
        .into_iter().filter_map(|widget| widget.downcast::<gtk::Paned>().ok())
        .find(|split| split.end_child().is_some_and(|child| child.widget_name() == "right-outline"))
        .expect("right outline split")
}

fn capture_session(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    println!("[probe] 采会话记录前的窗口尺寸:{}x{}", window.widget().width(), window.widget().height());
    if detached_probe() {
        let split = right_split(&window);
        step(session, 800, move |session| {
            expect!(session, split.end_child().unwrap().is_mapped(), "右侧大纲未展开");
            split.set_position(split.width() - 285);
        });
    }
    // 恢复快照是 3 秒防抖写的:加粗之后还没到。先等它落盘,恢复的时候才取得到内容。
    step(session, 3_500, move |session| {
        // 「退出」:窗口表里还开着的窗口在这里现场采集(见 app::save_sessions)。
        context.save_sessions();
        expect!(session, context.windows.borrow().len() == 1, "窗口还开着:窗口表里应还是这一个窗口");
        expect!(session, context.archive.manifest().windows.len() == 1, "退出时现场采集:存档里应有这一扇窗口:{:?}", context.archive.manifest().windows.len());
        let record = &session::read_manifest(&context.manifest_path()).windows[0];
        // 标签按原顺序:未命名 1、first、locked(second 关掉了)。
        let titles: Vec<&str> = record.tabs.iter().map(|tab| tab.title.as_str()).collect();
        expect!(session, titles == ["未命名 1", "first.md", "locked.md"], "会话里的标签应是 未命名 1、first、locked,顺序不变:{titles:?}");
        expect!(session, record.active_tab == 1, "活动标签应是 first:{}", record.active_tab);
        // 未命名文档是脏的,正文在恢复快照里;其余是干净的。
        let dirty: Vec<bool> = record.tabs.iter().map(|tab| tab.dirty).collect();
        expect!(session, dirty == [true, false, false], "只有未命名文档应是未保存的:{dirty:?}");
        expect!(session, record.tabs[0].document_id.is_some(), "未保存的文档要记下快照的 id");
        expect!(session, record.tabs[0].untitled_sequence == Some(1), "未命名文档的序号应是 1:{:?}", record.tabs[0].untitled_sequence);
        expect!(session, record.tabs[0].path.is_none(), "未命名文档没有路径:{:?}", record.tabs[0].path);
        expect!(session, record.tabs[2].read_only && record.tabs[2].read_only_locked, "权限只读的文档应是锁定的只读:{:?}", record.tabs[2]);
        expect!(session, !record.tabs[1].read_only, "first.md 不是只读的");
        // 选区记下了。
        expect!(session, record.tabs[1].visual_selection.is_some_and(|range| range.from < range.to), "first.md 的选区应记下:{:?}", record.tabs[1].visual_selection);
        // 工作区、已关闭的标签、尺寸。
        expect!(session, record.workspace_path.as_deref() == Some(context.workspace.to_string_lossy().as_ref()), "工作区应记下:{:?}", record.workspace_path);
        let second = context.second.to_string_lossy().into_owned();
        expect!(session, record.closed_tabs.len() == 1 && record.closed_tabs[0].path.as_deref() == Some(second.as_str()), "已关闭的标签应记下 second.md:{:?}", record.closed_tabs);
        expect!(session, record.width >= 200 && record.height >= 200, "窗口尺寸应记下:{}x{}", record.width, record.height);
        println!("[probe] 采下的会话记录带着未保存的标记与快照 id");
        // 原来的窗口留在窗口表里(它没有关);照清单恢复用的是新窗口。
        save_then_restore(session, context);
    });
}

/// 6. 清单写出来了,内容与关窗时采下的一致;然后开一个新窗口,照清单恢复。
fn save_then_restore(session: &Rc<Session>, context: Rc<Context>) {
    let manifest = session::read_manifest(&context.manifest_path());
    println!("[probe] 写出来的清单:{}", serde_json::to_string_pretty(&manifest).unwrap_or_default());
    expect!(session, manifest.schema_version == session::SCHEMA_VERSION, "清单应记下格式版本:{}", manifest.schema_version);
    expect!(session, manifest.windows.len() == 1, "清单里应只有一个窗口:{}", manifest.windows.len());
    let mut record = manifest.windows[0].clone();
    if std::env::var_os("MARKLEAF_PROBE_POSITION").is_some() {
        expect!(session, record.monitor_connector.is_some() && record.monitor_offset.is_some(),
            "X11 未记录显示器及坐标 {:?} {:?}", record.monitor_connector, record.monitor_offset);
        record.monitor_offset = Some((110, 75));
    }
    expect!(session, record.tabs.len() == 3, "清单里应有三个标签:{}", record.tabs.len());
    if std::env::var_os("MARKLEAF_PROBE_WM").is_some() {
        expect!(session, record.maximized && (record.width, record.height) == (920, 660),
            "最大化退出应保留普通窗口尺寸: {}x{}", record.width, record.height);
    }
    expect!(session, record.sidebar_width == Some(325) && record.sidebar_tab.as_deref() == Some(if detached_probe() { "workspace" } else { "outline" })
        && record.status_bar_visible == Some(false), "侧栏和状态栏未按窗口保存");
    if detached_probe() {
        expect!(session, record.outline_detached && record.outline_width == Some(285), "右侧宽度保存错误 {:?}", record.outline_width);
    }
    context.settings.borrow_mut().sidebar_width = 260;
    // 启动选项的依据也写回了设置:工作区与活动标签成对。
    let settings = context.settings.borrow();
    expect!(session, settings.last_folder.as_deref() == Some(context.workspace.to_string_lossy().as_ref()), "退出时应记下 lastFolder:{:?}", settings.last_folder);
    expect!(session, settings.last_file.as_deref() == Some(context.first.to_string_lossy().as_ref()), "退出时应记下 lastFile(活动标签):{:?}", settings.last_file);
    drop(settings);

    let window = context.new_window();
    window.restore_session(&record);
    // 模拟恢复期间的外部打开：此时活动文件也存在于另一窗口。
    // 必须先恢复本窗口，再优先激活这里的副本。
    window.open_external_documents(std::slice::from_ref(&context.first));
    window.present();
    window.restore_maximized_if_needed();
    // 标签在线程池里读,读回来才建;三个都建出来再逐个看。
    wait_tabs(session, window.clone(), 3, 80, |session, window| {
        if std::env::var_os("MARKLEAF_PROBE_WM").is_some() {
            expect!(session, window.gtk_window().is_maximized(), "重开后未最大化");
            let restored = window.session_record();
            expect!(session, (restored.width, restored.height) == (920, 660), "重开后丢失普通窗口尺寸");
        }
        println!("[probe] 恢复之后的活动标签:{:?},标签 {:?}", tab_title(&window), window.tab_paths());
        expect!(session, window.tab_paths() == [&context.first, &context.locked].map(|path| path.to_string_lossy().into_owned()), "恢复出来的标签顺序应是 未命名 1、first、locked(未命名文档没有路径):{:?}", window.tab_paths());
        expect!(session, tab_title(&window) == "first.md", "恢复之后活动的应是 first.md:{:?}", tab_title(&window));
        // 采记录的那个窗口还开着(它没有关),加上恢复出来的新窗口。
        expect!(session, context.windows.borrow().len() == 2, "新窗口应登记进窗口表(采记录的那个窗口还开着):{:?}", context.windows.borrow().len());
        let split = super::widgets::find_of_type(window.gtk_window(), gtk::Paned::static_type())
            .unwrap().downcast::<gtk::Paned>().unwrap();
        let layout = window.session_record();
        if std::env::var_os("MARKLEAF_PROBE_POSITION").is_some() {
            expect!(session, layout.monitor_offset == Some((110, 75)), "恢复坐标错误 {:?}", layout.monitor_offset);
            println!("[probe] X11 restored {:?} {:?}", layout.monitor_connector, layout.monitor_offset);
        }
        expect!(session, split.position() == 325 && layout.sidebar_tab.as_deref() == Some(if detached_probe() { "workspace" } else { "outline" })
            && layout.status_bar_visible == Some(false), "窗口布局未恢复: {} {:?} {:?}", split.position(), layout.sidebar_tab, layout.status_bar_visible);
        if detached_probe() {
            let split = right_split(&window);
            expect!(session, layout.outline_detached && split.end_child().unwrap().is_mapped()
                && layout.outline_width == Some(285), "右侧大纲恢复错误 {:?}", layout.outline_width);
            activate_command(&window, "outlineTab");
            expect!(session, window.session_record().outline_detached, "定位大纲不应更改布局");
            activate_command(&window, "toggleFocusMode");
            expect!(session, !split.end_child().unwrap().get_visible() && window.session_record().outline_detached,
                "最简模式应隐藏右侧大纲并保留布局");
            activate_command(&window, "toggleFocusMode");
            expect!(session, split.end_child().unwrap().get_visible(), "退出最简模式未恢复右侧大纲");
            activate_command(&window, "toggleDetachedOutline");
            expect!(session, !window.session_record().outline_detached && window.session_record().sidebar_tab.as_deref() == Some("outline"), "大纲未归位");
            println!("[probe] 右侧大纲宽度 285 已恢复，可移回左侧");
        }
        // 工作区、已关闭的标签回来了。
        expect!(session, window.workspace_path().as_deref() == Some(context.workspace.as_path()), "恢复之后工作区应回来:{:?}", window.workspace_path());
        expect!(session, window.closed_tab_count() == 1, "恢复之后应有一个已关闭的标签:{}", window.closed_tab_count());
        expect!(session, !window.sidebar_is_collapsed(), "关窗时侧栏是开着的,恢复后也应开着");
        if std::env::var_os("MARKLEAF_PROBE_WM").is_some() {
            window.gtk_window().unmaximize();
            step(session, 600, move |session| {
                let win = window.gtk_window();
                expect!(session, !win.is_maximized() && (win.width(), win.height()) == context.normal_content_size.get(),
                    "退出最大化后的实际尺寸为 {}x{}", win.width(), win.height());
                win.fullscreen();
                step(session, 600, move |session| {
                    let record = window.session_record();
                    expect!(session, window.gtk_window().is_fullscreen() && (record.width, record.height) == (920, 660),
                        "全屏时普通窗口尺寸丢失");
                    window.gtk_window().unfullscreen();
                    step(session, 600, move |session| {
                        let win = window.gtk_window();
                        expect!(session, !win.is_fullscreen() && (win.width(), win.height()) == context.normal_content_size.get(),
                            "退出全屏后的实际尺寸为 {}x{}", win.width(), win.height());
                        restored_first(session, context, window);
                    });
                });
            });
        } else {
            restored_first(session, context, window);
        }
    });
}

/// 7. first:干净的,选区放回原处。
fn restored_first(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    expect!(session, tab_title(&window) == "first.md", "这一步看 first:{:?}", tab_title(&window));
    wait_text(session, window.clone(), "甲段正文", 80, move |session, window| {
        let Some(webview) = active_webview(session, &window) else { return };
        // 内核放回选区时故意不抢焦点,没焦点的编辑器里 window.getSelection() 读不到它:
        // 先把焦点交给编辑器再读。
        focus_editor(session, webview, move |session| {
            read(session, window.clone(), SELECTED_TEXT, move |session, selected| {
                println!("[probe] 恢复之后的选区:{selected:?}");
                expect!(session, selected == serde_json::json!("甲段正文"), "恢复之后选区应放回「甲段正文」:{selected:?}");
                read(session, window.clone(), BOLD, move |session, bold| {
                    expect!(session, bold == serde_json::json!([]), "干净的文档恢复后不该有粗体:{bold:?}");
                    restored_locked(session, context, window);
                });
            });
        });
    });
}

/// 8. locked:权限只读的文档,恢复后还是只读的(标题带「只读」)。
fn restored_locked(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "switchToTab3");
    step(session, 700, move |session| {
        let title = tab_title(&window);
        println!("[probe] 恢复之后的 locked:{title:?}");
        expect!(session, title.starts_with("locked.md") && title.ends_with("只读"), "权限只读的文档恢复后应还是只读:{title:?}");
        expect!(session, !title.contains('•'), "只读的文档是干净的:{title:?}");
        restored_untitled(session, context, window);
    });
}

/// 9. 未命名文档:序号还是 1,没保存的加粗回来了,照旧是未保存的状态。
fn restored_untitled(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "switchToTab1");
    step(session, 700, move |session| {
        let title = tab_title(&window);
        expect!(session, title.starts_with("未命名 1"), "未命名文档恢复后应沿用序号 1:{title:?}");
        wait_text(session, window.clone(), "丁段正文", 80, move |session, window| {
            read(session, window.clone(), BOLD, move |session, bold| {
                println!("[probe] 恢复之后的粗体:{bold:?}");
                expect!(session, bold == serde_json::json!(["丁段正文"]), "未保存的加粗应原样回来:{bold:?}");
                let title = tab_title(&window);
                expect!(session, title == "未命名 1 •", "恢复之后未命名文档应照旧是未保存的:{title:?}");
                let buttons = super::widgets::find_all_of_type(window.gtk_window(), gtk::MenuButton::static_type())
                    .into_iter().filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok()?.label()).collect::<Vec<_>>();
                for label in ["GB2312", "CRLF"] {
                    expect!(session, buttons.iter().any(|value| value == label), "恢复后应保留 {label}:{buttons:?}");
                }
                reopened_closed_tab(session, context, window);
            });
        });
    });
}

/// 10. 「重新打开关闭的标签」:恢复出来的已关闭记录能用来开 second.md。
fn reopened_closed_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    let moved = context.second.with_extension("moved");
    std::fs::rename(&context.second, &moved).unwrap();
    activate_command(&window, "restoreClosedTab");
    step(session, 600, move |session| {
        expect!(session, window.closed_tab_count() == 1 && tab_count(&window) == 3,
            "文件暂不可读时应保留关闭记录");
        std::fs::rename(moved, &context.second).unwrap();
        retry_closed_tab(session, context, window);
    });
}

fn retry_closed_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "restoreClosedTab");
    wait_tabs(session, window.clone(), 4, 60, |session, window| {
        let paths = window.tab_paths();
        expect!(session, paths.iter().any(|path| path.ends_with("second.md")), "重新打开的应是 second.md:{paths:?}");
        expect!(session, window.closed_tab_count() == 0, "重新打开之后已关闭记录应清空:{}", window.closed_tab_count());
        wait_text(session, window.clone(), "乙段正文", 80, |session, window| {
            expect!(session, tab_title(&window).ends_with("只读"), "重新打开应保持只读");
            step(session, 600, move |session| {
                read(session, window.clone(), "document.scrollingElement.scrollTop", move |session, top| {
                    println!("[probe] 重新打开后的阅读位置 {top}");
                    expect!(session, top.as_f64().is_some_and(|y| (y - 600.0).abs() < 75.0), "阅读位置未恢复:{top}");
                    reopen_source_tab(session, context, window);
                });
            });
        });
    });
}

fn reopen_source_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    const SOURCE_VISIBLE: &str = "!!document.querySelector('#source-editor:not([hidden]) .cm-content')";
    activate_command(&window, "sourceMode");
    step(session, 600, move |session| {
        read(session, window.clone(), SOURCE_VISIBLE, move |session, shown| {
            expect!(session, shown == true, "关闭前应已切到源码模式:{shown}");
            activate_command(&window, "closeCurrentTab");
            wait_tabs(session, window, 3, 40, move |session, window| {
                activate_command(&window, "restoreClosedTab");
                wait_tabs(session, window, 4, 60, move |session, window| {
                    wait_text(session, window, "乙段正文", 80, move |session, window| {
                        step(session, 600, move |session| {
                            read(session, window.clone(), SOURCE_VISIBLE, move |session, shown| {
                                expect!(session, shown == true, "重新打开应恢复源码模式:{shown}");
                                v1_manifest(session, context, window);
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 11. 旧版清单(只有路径)照样恢复:文件在的都回来,活动标签也对。
fn v1_manifest(session: &Rc<Session>, context: Rc<Context>, _previous: Rc<AppWindow>) {
    let text = format!(
        r#"{{"windows":[{{"tabs":["{}","{}"],"active_tab":1,"width":0,"height":0}}]}}"#,
        context.first.display(),
        context.gone.display()
    );
    let manifest = session::parse_manifest(&text);
    let record: SessionWindow = manifest.windows.into_iter().next().expect("旧版清单解析出窗口");
    // 旧版清单的标签只有路径:标题按文件名补上。
    expect!(session, record.tabs.len() == 2 && record.tabs[0].title == "first.md", "旧版清单应解析出两个标签:{:?}", record.tabs);
    let window = context.new_window();
    window.restore_session(&record);
    // first.md 读得回来,gone.md 不在磁盘上:只建出一个标签;活动标签退到它。
    wait_tabs(session, window.clone(), 1, 80, |session, window| {
        let paths = window.tab_paths();
        expect!(session, paths.len() == 1 && paths[0].ends_with("first.md"), "文件没了的标签不建,其余照常:{paths:?}");
        wait_text(session, window.clone(), "甲段正文", 80, |session, window| {
            expect!(session, tab_title(&window) == "first.md", "活动标签应退到建出来的第一个:{:?}", tab_title(&window));
            println!("[probe] 旧版清单恢复:只建出还在的标签,活动标签退到第一个");
            edit_then_close_at_once(session, context, window);
        });
    });
}

/// 12. 改完立刻关窗(不到 3 秒的恢复快照防抖):关窗先弹确认框,这时恢复快照还没为这次
///     修改写过。答「保存」——最后这几秒的修改由保存写进文件,不会丢。这是会话恢复最容易
///     丢东西的地方。
///
///     确认框开着的时候再点一次关闭(改完就关、看着没反应又点了一下):不重复发问,
///     存档里也只多一份记录。
fn edit_then_close_at_once(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    let Some(webview) = active_webview(session, &window) else { return };
    select(session, webview, "甲段正文", 0, 4, move |session| {
        activate_command(&window, "toggleItalic");
        step(session, 250, move |session| {
            let title = tab_title(&window);
            expect!(session, title == "first.md •", "斜体之后文档应是未保存的:{title:?}");
            println!("[probe] 加斜体后立刻关窗(防抖还没到)");
            let archived = context.archive.manifest().windows.len();
            let file = context.first.clone();
            window.widget().close();
            super::widgets::with_message_dialog(session, "是否保存对“first.md”的修改？", String::new, 30, move |session, dialog| {
                // 确认框开着,再关一次:不重复发问(仍然只有这一个确认框)。
                window.widget().close();
                step(session, 300, move |session| {
                    expect!(session, super::widgets::message_dialog_headings().len() == 1, "确认框开着时再关一次,不该多弹一个确认框:{:?}", super::widgets::message_dialog_headings());
                    super::widgets::press_dialog_button(session, &dialog, "保存");
                    wait_closed(session, context.clone(), window.clone(), 0, 40, move |session, context| {
                        // 文件里是加斜体之后的内容:最后这几秒的修改没丢。
                        let disk = std::fs::read_to_string(&file).unwrap_or_default();
                        let marked = disk.contains("*甲段正文*") || disk.contains("_甲段正文_");
                        println!("[probe] 关窗时答「保存」,文件里那处斜体 = {marked}");
                        expect!(session, marked, "关窗时答「保存」应把防抖还没写过的修改写进文件:{}", disk.lines().take(3).collect::<Vec<_>>().join(" | "));
                        // 存档里这一窗只多一份记录:重复点关闭没有多记。
                        let archived_now = context.archive.manifest().windows.len();
                        expect!(session, archived_now == archived + 1, "确认框开着时再关一次,存档里只应多一份记录:{archived} -> {archived_now}");
                        let record = context.archive.manifest().windows.last().cloned().expect("关窗的记录进了存档");
                        // 答了「保存」:文档已经写出去,会话记录里它是干净的。
                        let dirty: Vec<bool> = record.tabs.iter().map(|tab| tab.dirty).collect();
                        expect!(session, dirty == [false], "答「保存」之后会话记录里文档应是干净的:{dirty:?}");
                        closed_clean(session, context, record);
                    });
                });
            });
        });
    });
}

/// 关窗之后照记录恢复:干净的文件从磁盘读,刚存进去的修改自然在。
fn closed_clean(session: &Rc<Session>, context: Rc<Context>, record: SessionWindow) {
    let window = context.new_window();
    window.restore_session(&record);
    window.present();
    // Context 要带进后面的步骤:它持有 Scratch,场景没走完就 drop 的话,整个临时目录
    // (连同正在恢复的文档)会被删掉。
    let context_for_restore = context.clone();
    wait_tabs(session, window.clone(), 1, 80, move |session, window| {
        wait_text(session, window.clone(), "甲段正文", 80, move |session, window| {
            let italic = "[...document.querySelectorAll('.ProseMirror em, .ProseMirror i')].map((node) => node.textContent)";
            read(session, window.clone(), italic, move |session, italic| {
                println!("[probe] 恢复之后的斜体:{italic:?}");
                expect!(session, italic == serde_json::json!(["甲段正文"]), "关窗前存的修改应在文件里,恢复后原样回来:{italic:?}");
                let title = tab_title(&window);
                expect!(session, title == "first.md", "存过盘的文档恢复后是干净的:{title:?}");
                println!("[probe] 改完立刻关窗并保存:修改在文件里,恢复后回来");
                recovery_dialog(session, window, context_for_restore);
            });
        });
    });
}

fn recovery_dialog(session: &Rc<Session>, window: Rc<AppWindow>, context: Rc<Context>) {
    use markleaf::data::recovery::{RecoveryEntry, read_recovery, save_recovery};
    let dir = markleaf::app::recovery_dir();
    let entry = |id: &str, when| RecoveryEntry {
        document_id: id.into(), path: None, markdown: "恢复窗口草稿".into(), saved_at: when,
        revision: "1".into(), display_name: None, save_format: None,
    };
    let alias = context.workspace.join("alias.txt");
    std::os::unix::fs::symlink(&context.first, &alias).unwrap();
    let before = std::fs::read(&context.first).unwrap();
    let mut opened = entry("opened", 30);
    opened.path = Some(alias.to_string_lossy().into_owned());
    let changed = entry("changed", 20);
    let discard = entry("discard", 10);
    for item in [&opened, &changed, &discard] {
        save_recovery(&dir, item).unwrap();
    }
    markleaf::ui::recovery_dialog::show(&window, vec![opened.clone(), changed, discard]);
    let dialog = gtk::Window::list_toplevels().into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Dialog>().ok())
        .find(|dialog| dialog.is_visible() && dialog.title().as_deref() == Some("恢复未保存的文档"))
        .expect("恢复窗口应打开");
    let save = dialog.widget_for_response(gtk::ResponseType::Accept).unwrap();
    expect!(session, !save.is_sensitive(), "原文件已打开时应禁用恢复覆盖");
    dialog.response(gtk::ResponseType::Accept);
    expect!(session, std::fs::read(&alias).unwrap() == before, "不能通过别名覆盖已打开的文件");
    dialog.response(gtk::ResponseType::Ok);
    expect!(session, read_recovery(&dir, "opened") == Some(opened), "编辑器载入前应保留快照");
    save_recovery(&dir, &entry("later", 40)).unwrap();
    save_recovery(&dir, &entry("changed", 50)).unwrap();
    dialog.response(gtk::ResponseType::Yes);
    expect!(session, read_recovery(&dir, "discard").is_none(), "未变化的列表项应丢弃");
    for id in ["opened", "changed", "later"] {
        expect!(session, read_recovery(&dir, id).is_some(), "不应误删 {id}");
    }
    wait_text(session, window, "恢复窗口草稿", 80, move |session, window| {
        let record = window.session_record();
        expect!(session, record.tabs.len() == 2 && record.tabs[0].path.is_some() && !record.tabs[0].dirty, "原标签应保持不变");
        let copy = &record.tabs[1];
        expect!(session, copy.document_id.as_deref() == Some("opened") && copy.path.is_none() && copy.dirty, "应恢复为未命名副本");
        let backup = read_recovery(&dir, "opened").unwrap();
        expect!(session, backup.path.is_none() && backup.save_format.is_some_and(|f| f.plain_text), "副本快照应保留 TXT 类型并解除路径关联");
        activate_command(&window, "closeCurrentTab");
        super::widgets::with_message_dialog(session, "是否保存此文档？", super::widgets::status_of(window.clone()), 30, move |session, dialog| {
            super::widgets::press_dialog_button(session, &dialog, "删除");
            wait_tabs(session, window, 1, 40, move |session, window| {
                expect!(session, read_recovery(&dir, "opened").is_none(), "明确删除草稿后应清理原快照");
                expect!(session, std::fs::read(&context.first).unwrap() == before, "丢弃副本不能影响原件");
                println!("[probe] 恢复窗口同路径保护、打开和全部丢弃通过");
                let mut record = window.session_record();
                let tab = &mut record.tabs[0];
                tab.dirty = true;
                tab.document_id = Some("parallel".into());
                let mut draft = entry("parallel", 60);
                draft.path = tab.path.clone();
                draft.markdown = "另一窗口的草稿".into();
                save_recovery(&dir, &draft).unwrap();
                // 清单仍引用旧文件，快照已随重命名移到当前窗口正在编辑的文件。
                tab.path = Some(context.workspace.join("stale.md").to_string_lossy().into_owned());
                let format = markleaf::data::recovery::SaveFormat {
                    encoding: "UTF-8".into(), bom: true, new_line: "CRLF".into(), plain_text: true,
                };
                let mut detached = entry("detached", 70);
                detached.markdown = "已解除路径关联".into();
                detached.save_format = Some(format.clone());
                save_recovery(&dir, &detached).unwrap();
                let mut stale = tab.clone();
                stale.document_id = Some("detached".into());
                record.tabs.push(stale);
                let other = context.new_window();
                other.restore_session(&record);
                other.present();
                wait_tabs(session, other, 2, 80, move |session, other| {
                    wait_text(session, other, "另一窗口的草稿", 80, move |session, other| {
                        let record = other.session_record();
                        let detached = &record.tabs[1];
                        expect!(session, detached.dirty && detached.path.is_none() && detached.save_format.as_ref() == Some(&format),
                            "快照的 TXT 类型、BOM、CRLF 与解除关联状态应优先于旧清单:{:?}", detached.save_format);
                        let copy = &record.tabs[0];
                        expect!(session, copy.dirty && copy.path.is_none(), "另一窗口恢复同一文件的草稿应创建副本");
                        expect!(session, read_recovery(&dir, "parallel").unwrap().path.is_none(), "副本快照不能继续指向原件");
                        expect!(session, window.tab_paths().len() == 1 && std::fs::read(&context.first).unwrap() == before, "原窗口和磁盘应保持不变");
                        session.finish(Ok(()));
                    });
                });
            });
        });
    });
}
