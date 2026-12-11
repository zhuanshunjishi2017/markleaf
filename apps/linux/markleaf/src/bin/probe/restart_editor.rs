// 场景 restart_editor:「视图 › 重启编辑器」(对齐 macOS 的 restartEditor)。
//   干净的文档:重启之后内容原样回来,照旧是干净的;
//   有未保存修改的文档:修改原样回来,照旧是未保存的状态;
//   只读、源码模式、缩放、标签的位置都留着;阅读位置回到顶部;
//   重启完成之后,重启前那份恢复快照被清掉,文档还脏的话再写一份新的;
//   空窗口里「重启编辑器」置灰。
// 页面确实重新载入过,每一步都用页面里的一个随机数核对(每次加载重新生成)。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, active_tab_index, find_active_editor, js, select, step, tab_count, tab_title, wait_status};
use super::{Scratch, Session};

/// 文档要够长才滚得动:阅读位置那一步要先确认真的滚下去了,「重启后回到顶部」才验证了东西。
fn markdown() -> String {
    let mut text = String::from("# 第一节\n\n第一段正文。\n\n第二段正文。\n\n");
    for index in 1..=60 {
        text.push_str(&format!(" filler 第 {index} 段,用来把文档撑长。\n\n"));
    }
    text
}

/// 此刻显示着的编辑器里的正文(源码模式是 CodeMirror,可视化模式是 ProseMirror)。
const TEXT: &str = r#"(() => {
  const visual = document.querySelector('.ProseMirror');
  const source = document.querySelector('.cm-content');
  const shown = source && !source.closest('[hidden]') ? source : visual;
  return shown ? shown.textContent : '';
})()"#;

/// 页面是不是真的重新载入过:每次页面加载都重新生成一个随机数,重启前后应当不同。
const PAGE_TOKEN: &str = "(() => { if (!window.__probeToken) window.__probeToken = Math.random(); return window.__probeToken; })()";

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
    /// 测试文档的路径(以只读方式再打开一次时用)。
    document: std::path::PathBuf,
}

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

/// 重启之后用来找编辑器的:页面重载的是同一个 WebView,控件没换。
fn webview(session: &Rc<Session>, window: &AppWindow) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 等状态栏出现 `status` 开头的话,再等 `settle` 毫秒,交给 `next`。
fn settled(session: &Rc<Session>, window: Rc<AppWindow>, status: &'static str, settle: u64, next: impl FnOnce(&Rc<Session>) + 'static) {
    wait_status(session, window, status, 60, move |session| step(session, settle, next));
}

/// 读页面里的一个值,交给 `next`。
fn read(session: &Rc<Session>, context: Rc<Context>, script: &'static str, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, context.webview.clone(), script, next);
}

/// 等编辑器载入文档再继续。
fn wait_loaded(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: fn(&Rc<Session>, Rc<Context>)) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    read(session, context.clone(), TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains("第一段正文")) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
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
    let scratch = Scratch::new("restart-editor");
    let document = scratch.path().join("notes").join("doc.md");
    let markdown = markdown();
    if let Err(error) = std::fs::create_dir_all(document.parent().expect("文档有目录")).and_then(|()| std::fs::write(&document, markdown.as_bytes())) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.restart-editor")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".to_string(),
        // 这个场景验的是重启;打开新标签不算切标签自动保存,关标签才有确认框。
        save_on_document_switch: false,
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    step(session, 1500, move |session| {
        let Some(webview) = webview(session, &window) else { return };
        let context = Rc::new(Context { _scratch: scratch, window: window.clone(), webview, document });
        wait_loaded(session, context, 60, clean_restart);
    });
}

/// 1. 刚打开的文档是干净的:重启之后内容回来,照旧干净,状态栏说「编辑器已重启」。
///    页面确实重新载入过(页面里的随机数变了),读的位置回到顶部。
fn clean_restart(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:干净的文档");
    let window = context.window.clone();
    expect!(session, tab_count(&window) == 1, "应只有一个标签:{:?}", tab_title(&window));
    expect!(session, tab_title(&window) == "doc.md", "刚打开的文档应是干净的:{:?}", tab_title(&window));
    // 有文档的时候这一条可点(空窗口里置灰的对照)。
    super::widgets::open_view_menu(session, window.clone(), move |session| {
        let item = super::widgets::menu_look(&window, "重启编辑器");
        println!("[probe] 有文档时「重启编辑器」:{item:?}");
        expect!(session, item.is_some_and(|item| item.sensitive), "有文档时「重启编辑器」应可点:{item:?}");
        super::widgets::close_main_menu(session, window.clone(), move |session| clean_restart_with_menu_checked(session, context.clone()));
    });
}

fn clean_restart_with_menu_checked(session: &Rc<Session>, context: Rc<Context>) {
    let window = context.window.clone();
    read(session, context.clone(), PAGE_TOKEN, move |session, before| {
        activate_command(&window, "restartEditor");
        settled(session, window.clone(), "编辑器已重启", 400, move |session| {
            let title = tab_title(&window);
            println!("[probe] 干净的文档重启之后:标题 {title:?},标签数 {}", tab_count(&window));
            expect!(session, title == "doc.md", "重启之后文档应照旧是干净的:{title:?}");
            expect!(session, tab_count(&window) == 1, "重启不该多出标签:{}", tab_count(&window));
            expect!(session, active_tab_index(&window) == Some(0), "重启之后活动的还是原来那个标签");
            // 页面重新载入过:随机数变了;内容回来了。
            read(session, context.clone(), PAGE_TOKEN, move |session, after| {
                // 两个数都是数字、而且不是同一个:页面确实重新载入过(每次加载重新生成)。
                let reloaded = before.is_number() && after.is_number() && !(before == after);
                println!("[probe] 页面重新载入过 = {reloaded}");
                expect!(session, reloaded, "重启应重新载入页面:之前 {before:?},之后 {after:?}");
                wait_loaded(session, context.clone(), 60, dirty_restart);
            });
        });
    });
}

/// 2. 有未保存修改:加粗一段文字,重启之后修改还在,标签照旧标着未保存。
fn dirty_restart(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:有未保存修改的文档");
    let window = context.window.clone();
    select(session, context.webview.clone(), "第二段正文", 0, 4, move |session| {
        activate_command(&window, "toggleBold");
        step(session, 700, move |session| {
            let title = tab_title(&window);
            expect!(session, title == "doc.md •", "加粗之后文档应是未保存的状态:{title:?}");
            activate_command(&window, "restartEditor");
            settled(session, window.clone(), "编辑器已重启", 400, move |session| {
                let title = tab_title(&window);
                println!("[probe] 有未保存修改的文档重启之后:标题 {title:?}");
                // 内容回来了没有要等页面载入;脏标记是宿主自己记的,回放之后 dirtyChanged 会再报一次。
                expect!(session, title.starts_with("doc.md"), "重启之后还是原来那个标签:{title:?}");
                let bold = "[...document.querySelectorAll('.ProseMirror strong, .ProseMirror b')].map((node) => node.textContent)";
                read(session, context.clone(), bold, move |session, bold| {
                    println!("[probe] 重启之后的粗体:{bold:?}");
                    expect!(session, bold == serde_json::json!(["第二段正"]), "未保存的加粗应原样回来:{bold:?}");
                    expect!(session, tab_title(&window) == "doc.md •", "重启之后文档应照旧是未保存的状态:{:?}", tab_title(&window));
                    state_survives(session, context.clone());
                });
            });
        });
    });
}

/// 3. 缩放与源码模式在重启前后不变。
///
/// 上一步留下的文档是脏的(有一处没保存的加粗)。重启不要求文档干净,就这样带着走:
/// 重启之后加粗还在、文档还是脏的,缩放与源码模式也都在。
fn state_survives(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:缩放与源码模式");
    let window = context.window.clone();
    expect!(session, tab_title(&window) == "doc.md •", "这一步从一份未保存的文档出发:{:?}", tab_title(&window));
    activate_command(&window, "setZoom150");
    activate_command(&window, "sourceMode");
    step(session, 1000, move |session| {
        // 前提:缩放 150%,源码编辑器显示着。
        expect!(session, zoom_label(&window).as_deref() == Some("150%"), "重启前缩放应是 150%:{:?}", zoom_label(&window));
        let source_shown = "!!(document.querySelector('.cm-content') && !document.querySelector('.cm-content').closest('[hidden]'))";
        read(session, context.clone(), source_shown, move |session, shown| {
            expect!(session, shown == serde_json::json!(true), "重启前应在源码模式:{shown:?}");
            activate_command(&window, "restartEditor");
            settled(session, window.clone(), "编辑器已重启", 500, move |session| {
                let title = tab_title(&window);
                let zoom = zoom_label(&window);
                println!("[probe] 重启后:标题 {title:?},缩放 {zoom:?}");
                expect!(session, zoom.as_deref() == Some("150%"), "重启之后缩放应还是 150%:{zoom:?}");
                expect!(session, title == "doc.md •", "重启之后文档应照旧是未保存的:{title:?}");
                read(session, context.clone(), source_shown, move |session, shown| {
                    println!("[probe] 重启之后源码模式还开着 = {shown}");
                    expect!(session, shown == serde_json::json!(true), "重启之后应还在源码模式:{shown:?}");
                    // 回放的内容:源码编辑器里读得到那处加粗的 Markdown 标记(加粗的写法
                    // 由内核的序列化决定,这里只要求标记包着的正是加粗的那几个字)。
                    let source = "(document.querySelector('.cm-content')?.textContent ?? '')";
                    read(session, context.clone(), source, move |session, source| {
                        let source = source.as_str().unwrap_or_default().to_string();
                        let marked = source.contains("**第二段正**") || source.contains("__第二段正__");
                        println!("[probe] 重启之后源码编辑器里有那处加粗的标记 = {marked}");
                        expect!(session, marked, "带着未保存的加粗重启,源码里应原样留着加粗:{source:?}");
                        reading_position(session, context.clone());
                    });
                });
            });
        });
    });
}

/// 3b. 阅读位置回到顶部。先退出源码模式(可视化编辑器才是 macOS 重启时对应的那个),
///     滚到中间去;前提要成立——真的滚下去了,「回到顶部」才验证了东西。
fn reading_position(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:阅读位置");
    let window = context.window.clone();
    activate_command(&window, "sourceMode");
    // 上一步刚重启过:重启会取消排到一半的恢复快照(防抖 3 秒),回放之后重新排。
    // 先等够一个防抖周期,「此刻有一份恢复快照」的前提才成立——重启之后第一次写
    // 恢复快照就发生在这几秒里。
    step(session, 4500, move |session| {
        let scroll = "(() => { const s = document.scrollingElement; s.scrollTop = 600; return s.scrollTop; })()";
        read(session, context.clone(), scroll, move |session, scrolled| {
            println!("[probe] 重启前滚动位置 {scrolled:?}");
            expect!(session, scrolled.as_f64().is_some_and(|value| value > 100.0), "文档应滚得动,不然「重启后回到顶部」验证不了:{scrolled:?}");
            // 文档从第二步起一直是脏的,早就过了恢复快照的防抖(3 秒):此刻应有一份。
            let before = recovery_files();
            println!("[probe] 重启前恢复目录里的文件:{before:?}");
            expect!(session, before.len() == 1, "文档未保存,重启前应有一份恢复快照:{before:?}");
            activate_command(&window, "restartEditor");
            settled(session, window.clone(), "编辑器已重启", 500, move |session| {
                let top = "document.scrollingElement.scrollTop";
                read(session, context.clone(), top, move |session, top| {
                    println!("[probe] 重启后滚动位置 {top:?}");
                    // 是个数字、而且已经在顶部(读不出数字不算通过)。
                    expect!(session, top.as_f64().is_some_and(|top| top < 5.0), "重启之后阅读位置应回到顶部:{top:?}");
                    recovery_snapshot(session, context.clone(), before);
                });
            });
        });
    });
}

/// 4. 恢复快照跟着换到新的 documentId 上。重启前那份以旧的 id 命名,重启完成时清掉;
///    文档还是脏的,防抖(3 秒)之后按新的 id 再写一份。所以等够一个防抖周期之后:
///    恰好一份,而且不是重启前那一份。
fn recovery_snapshot(session: &Rc<Session>, context: Rc<Context>, before: Vec<String>) {
    println!("[probe] 重启编辑器:恢复快照");
    // 重启刚完成、防抖还没到:旧的那份已经清掉,新的还没写。这一刻目录是空的——
    // 载入完成之前它才在(那是这段时间里这份内容唯一的备份)。
    let right_after = recovery_files();
    println!("[probe] 重启刚完成时恢复目录里的文件:{right_after:?}(重启前是 {before:?})");
    step(session, 4500, move |session| {
        let after = recovery_files();
        println!("[probe] 又过了 4.5 秒:{after:?}");
        expect!(session, after.len() == 1, "文档未保存,重启之后应按新的 id 再写一份恢复快照:{after:?}(重启前是 {before:?})");
        expect!(session, !(after == before), "恢复快照应换成新的 id,不该还是重启前那一份:{after:?}");
        // 再过一阵:还是这一份,不会越写越多。
        let ids = after;
        step(session, 4000, move |session| {
            let again = recovery_files();
            println!("[probe] 又过了 4 秒:{again:?}");
            expect!(session, again == ids, "恢复快照应只有一份:{again:?}");
            read_only(session, context.clone());
        });
    });
}

/// 5. 只读的文档重启之后还是只读。用的是文件系统只读的文件(打开即只读且锁定):
///    重启不能把这份锁定弄丢。
fn read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:只读的文档");
    let window = context.window.clone();
    let locked = context.document.parent().expect("文档有目录").join("locked.md");
    let markdown = std::fs::read_to_string(&context.document).unwrap_or_default();
    if std::fs::write(&locked, markdown.as_bytes()).and_then(|()| {
        let mut permissions = std::fs::metadata(&locked)?.permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&locked, permissions)
    })
    .is_err()
    {
        session.fail("写权限只读的测试文档失败");
        return;
    }
    // 源码模式下就不切回去了:先退出源码模式,免得下一个标签的判断受影响。
    activate_command(&window, "sourceMode");
    step(session, 900, move |session| {
        window.open_document_in_tab(&locked);
        step(session, 1500, move |session| {
            let title = tab_title(&window);
            println!("[probe] 权限只读的文档打开之后:{title:?}");
            expect!(session, title.starts_with("locked.md") && title.ends_with("只读"), "权限只读的文档打开即只读:{title:?}");
            expect!(session, tab_count(&window) == 2, "只读的文档应在新标签打开:{}", tab_count(&window));
            activate_command(&window, "restartEditor");
            settled(session, window.clone(), "编辑器已重启", 500, move |session| {
                let title = tab_title(&window);
                println!("[probe] 只读的文档重启之后:{title:?}");
                expect!(session, title.starts_with("locked.md") && title.ends_with("只读"), "重启之后文档应照旧是只读的:{title:?}");
                wait_loaded(session, context.clone(), 60, empty_window);
            });
        });
    });
}

/// 6. 空窗口:「重启编辑器」置灰;命令真的来一下也不出事。
///
/// 菜单的条目与动作是菜单弹出时才建的,所以要先打开菜单再读这一条此刻可不可点。
fn empty_window(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 重启编辑器:空窗口");
    let window = context.window.clone();
    expect!(session, tab_count(&window) == 2, "应有两个标签:{}", tab_count(&window));
    activate_command(&window, "closeCurrentTab");
    step(session, 800, move |session| {
        expect!(session, tab_count(&window) == 1, "只读的标签应已关掉:{}", tab_count(&window));
        activate_command(&window, "closeCurrentTab");
        step(session, 500, move |session| {
            let Some(dialog) = super::widgets::open_message_dialog("是否保存对“doc.md”的修改？") else {
                session.fail(format!("关掉未保存的标签应弹确认框;开着的:{:?}", super::widgets::message_dialog_headings()));
                return;
            };
            super::widgets::press_dialog_button(session, &dialog, "不保存");
            step(session, 900, move |session| {
                expect!(session, tab_count(&window) == 0, "应已关掉全部标签:{:?}", tab_count(&window));
                super::widgets::open_view_menu(session, window.clone(), move |session| {
                    let item = super::widgets::menu_look(&window, "重启编辑器");
                    println!("[probe] 空窗口里「重启编辑器」:{item:?}");
                    expect!(session, item.is_some_and(|item| !item.sensitive), "空窗口里「重启编辑器」应置灰:{item:?}");
                    super::widgets::close_main_menu(session, window.clone(), move |session| {
                        // 命令真的来一下也不该出事:没有活动标签,什么都不做。
                        activate_command(&window, "restartEditor");
                        step(session, 2600, move |session| {
                            expect!(session, tab_count(&window) == 0, "空窗口里重启不该多出标签:{}", tab_count(&window));
                            println!("[probe] 重启编辑器:未保存的修改、缩放、源码模式与只读都留着,空窗口里置灰");
                            session.finish(Ok(()));
                        });
                    });
                });
            });
        });
    });
}

/// 恢复目录里的文件名(探针进程的状态目录已指到临时目录)。
fn recovery_files() -> Vec<String> {
    let (_config, state_dir) = markleaf::app::storage_dirs();
    let dir = state_dir.join("recovery");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .map(|entries| entries.filter_map(|entry| entry.ok()).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    files.sort();
    files
}

/// 状态栏缩放按钮上的百分比(比如 150%)。
fn zoom_label(window: &AppWindow) -> Option<String> {
    super::widgets::zoom_label(window)
}
