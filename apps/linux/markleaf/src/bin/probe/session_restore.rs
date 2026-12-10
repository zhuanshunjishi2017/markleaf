// 场景 session_restore:会话恢复(对齐 macOS 的 restoreFullSession / SessionManifest)。
//   用出一个会话再关窗:关窗时采下会话记录并移出窗口表;「退出」把它写成清单——窗口尺寸、
//   工作区、侧栏、标签的顺序与状态、已关闭的标签都在;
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
    window.open_document_recovered(None, long_document("草稿", "丁段正文"));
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
                    close_window(session, context, window);
                });
            });
        });
    });
}

/// 5. 关窗:会话记录进了存档,窗口从窗口表移除;「退出」把清单写出来。
fn close_window(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    println!("[probe] 关窗前的窗口尺寸:{}x{}", window.widget().width(), window.widget().height());
    window.widget().close();
    // 有未保存的修改时,关窗先等它们的恢复快照落盘(最多一秒),窗口才离开窗口表。
    wait_closed(session, context.clone(), window.clone(), 0, 30, |session, context| {
        expect!(session, context.windows.borrow().is_empty(), "第一个窗口关掉之后窗口表应是空的(这时还没有别的窗口)");
        expect!(session, context.archive.manifest().windows.len() == 1, "关窗时会话记录应进存档:{:?}", context.archive.manifest().windows.len());
        let manifest = context.archive.manifest();
        println!("[probe] 关窗时采下的会话:{}", serde_json::to_string_pretty(&manifest).unwrap_or_default());
        let record = &manifest.windows[0];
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
        context.save_sessions();
        save_then_restore(session, context);
    });
}

/// 6. 清单写出来了,内容与关窗时采下的一致;然后开一个新窗口,照清单恢复。
fn save_then_restore(session: &Rc<Session>, context: Rc<Context>) {
    let manifest = session::read_manifest(&context.manifest_path());
    println!("[probe] 写出来的清单:{}", serde_json::to_string_pretty(&manifest).unwrap_or_default());
    expect!(session, manifest.schema_version == session::SCHEMA_VERSION, "清单应记下格式版本:{}", manifest.schema_version);
    expect!(session, manifest.windows.len() == 1, "清单里应只有一个窗口:{}", manifest.windows.len());
    let record = manifest.windows[0].clone();
    expect!(session, record.tabs.len() == 3, "清单里应有三个标签:{}", record.tabs.len());
    // 启动选项的依据也写回了设置:工作区与活动标签成对。
    let settings = context.settings.borrow();
    expect!(session, settings.last_folder.as_deref() == Some(context.workspace.to_string_lossy().as_ref()), "退出时应记下 lastFolder:{:?}", settings.last_folder);
    expect!(session, settings.last_file.as_deref() == Some(context.first.to_string_lossy().as_ref()), "退出时应记下 lastFile(活动标签):{:?}", settings.last_file);
    drop(settings);

    let window = context.new_window();
    window.restore_session(&record);
    window.present();
    window.restore_maximized_if_needed();
    // 标签在线程池里读,读回来才建;三个都建出来再逐个看。
    wait_tabs(session, window.clone(), 3, 80, |session, window| {
        println!("[probe] 恢复之后的活动标签:{:?},标签 {:?}", tab_title(&window), window.tab_paths());
        expect!(session, window.tab_paths() == [&context.first, &context.locked].map(|path| path.to_string_lossy().into_owned()), "恢复出来的标签顺序应是 未命名 1、first、locked(未命名文档没有路径):{:?}", window.tab_paths());
        expect!(session, tab_title(&window) == "first.md", "恢复之后活动的应是 first.md:{:?}", tab_title(&window));
        expect!(session, context.windows.borrow().len() == 1, "新窗口应登记进窗口表:{:?}", context.windows.borrow().len());
        // 工作区、已关闭的标签回来了。
        expect!(session, window.workspace_path().as_deref() == Some(context.workspace.as_path()), "恢复之后工作区应回来:{:?}", window.workspace_path());
        expect!(session, window.closed_tab_count() == 1, "恢复之后应有一个已关闭的标签:{}", window.closed_tab_count());
        expect!(session, !window.sidebar_is_collapsed(), "关窗时侧栏是开着的,恢复后也应开着");
        restored_first(session, context, window);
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
                reopened_closed_tab(session, context, window);
            });
        });
    });
}

/// 10. 「重新打开关闭的标签」:恢复出来的已关闭记录能用来开 second.md。
fn reopened_closed_tab(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    activate_command(&window, "restoreClosedTab");
    wait_tabs(session, window.clone(), 4, 60, |session, window| {
        let paths = window.tab_paths();
        expect!(session, paths.iter().any(|path| path.ends_with("second.md")), "重新打开的应是 second.md:{paths:?}");
        expect!(session, window.closed_tab_count() == 0, "重新打开之后已关闭记录应清空:{}", window.closed_tab_count());
        v1_manifest(session, context, window);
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

/// 12. 改完立刻关窗(不到 3 秒的恢复快照防抖):关窗先把快照落盘,恢复之后最后这几秒的
///     修改还在。这是会话恢复最容易丢东西的地方。
fn edit_then_close_at_once(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    let Some(webview) = active_webview(session, &window) else { return };
    select(session, webview, "甲段正文", 0, 4, move |session| {
        activate_command(&window, "toggleItalic");
        step(session, 250, move |session| {
            let title = tab_title(&window);
            expect!(session, title == "first.md •", "斜体之后文档应是未保存的:{title:?}");
            println!("[probe] 加斜体后立刻关窗(防抖还没到)");
            // 关窗:这时恢复快照还没为这次修改写过(3 秒防抖),关窗要先把它落盘。
            let before = context.windows.borrow().len();
            // 存档里已有几份(前面的步骤关过窗):这一步只许再添一份。
            let archived = context.archive.manifest().windows.len();
            window.widget().close();
            // 等待快照期间再点一次关闭(改完就关、看着没反应又点了一下):第二次不重发
            // 请求、不重挂看门狗——否则多挂的那个到点会把同一份记录再记一遍,同一个窗口
            // 在清单里出现两份,下次启动开出两个一样的窗口。紧接着发:第一次关闭被拦下
            // (Stop)之后窗口还在等,这一次必然落在等待期间里。
            window.widget().close();
            wait_closed(session, context.clone(), window.clone(), 0, 30, move |session, context| {
                expect!(session, context.windows.borrow().len() == before - 1, "关窗之后窗口表应少一个窗口");
                // 再等过看门狗的时限(1 秒):等待期间多点了一次关闭的话,多挂的那个看门狗
                // 若还活着,就是这时候到点,把同一份记录再记一遍。
                step(session, 1_300, move |session| closed_once(session, context, archived));
            });
        });
    });
}

/// 关窗走完、又过了看门狗的时限:存档里这一窗只有一份记录(等待快照期间连点两次关闭,
/// 第二次不重发请求、不重挂看门狗)。然后看落盘的快照,再开一个窗口照记录恢复。
fn closed_once(session: &Rc<Session>, context: Rc<Context>, archived: usize) {
    let archived_now = context.archive.manifest().windows.len();
    expect!(session, archived_now == archived + 1, "等待快照期间连点两次关闭,存档里只应多一份记录:{archived} -> {archived_now}");
    let record = context.archive.manifest().windows.last().cloned().expect("关窗的记录进了存档");
    let tab = record.tabs.last().expect("窗口里有标签");
    expect!(session, tab.dirty, "关窗时文档是未保存的");
    let Some(document_id) = tab.document_id.clone() else {
        session.fail("未保存的文档要记下快照的 id");
        return;
    };
    let snapshot = markleaf::data::recovery::read_recovery(&context.state_dir.join("recovery"), &document_id);
    let Some(snapshot) = snapshot else {
        session.fail("关窗时没把恢复快照落盘:最后这几秒的修改会丢");
        return;
    };
    // 落盘的就是加斜体之后的内容。
    let marked = snapshot.markdown.contains("*甲段正文*") || snapshot.markdown.contains("_甲段正文_");
    println!("[probe] 关窗落盘的快照里有那处斜体 = {marked}");
    expect!(session, marked, "关窗时落盘的快照应是最后一次修改之后的内容:{}", snapshot.markdown.lines().take(3).collect::<Vec<_>>().join(" | "));
    let window = context.new_window();
    window.restore_session(&record);
    window.present();
    // Context 要带进后面的步骤:它持有 Scratch,场景没走完就 drop 的话,整个临时目录
    // (连同正在恢复的文档)会被删掉。
    let context_for_restore = context.clone();
    wait_tabs(session, window.clone(), 1, 80, move |session, window| {
        let _context = &context_for_restore;
        wait_text(session, window.clone(), "甲段正文", 80, |session, window| {
            let italic = "[...document.querySelectorAll('.ProseMirror em, .ProseMirror i')].map((node) => node.textContent)";
            read(session, window.clone(), italic, move |session, italic| {
                println!("[probe] 恢复之后的斜体:{italic:?}");
                expect!(session, italic == serde_json::json!(["甲段正文"]), "立刻关窗前做的修改应原样回来:{italic:?}");
                let title = tab_title(&window);
                expect!(session, title == "first.md •", "恢复之后文档应照旧是未保存的:{title:?}");
                println!("[probe] 改完立刻关窗:修改回来了");
                session.finish(Ok(()));
            });
        });
    });
}
