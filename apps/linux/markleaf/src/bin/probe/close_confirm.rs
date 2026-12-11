// 场景 close_confirm:关窗口时对未保存的修改逐个确认(对齐 macOS 的 windowShouldClose)。
//   有未保存的标签就一个一个问「保存 / 不保存 / 取消」,一次只问一个;
//   取消:窗口留着,文档照旧是未保存的;问着的时候再关一次不重复发问;
//   不保存:窗口关掉,恢复快照清掉,会话记录里它不再算未保存;
//   保存:文件写出去了,窗口关掉;
//   两个未保存的标签,第一个答「不保存」、第二个点取消:窗口留着,第一个的修改也还在
//   (「不保存」等全部问完才真的丢);
//   未命名文档:问的是「是否保存此文档?」,按钮是「保存… / 删除」;
//   窗口里没有未保存的标签:不问,直接关;
//   「退出」:窗口一扇一扇关,每扇都走关窗确认;在其中一扇里点取消,退出到此为止、后面的窗口
//   都留着;全部关掉之后退出才算完。退出的流程函数(应用怎么结束)在探针里换成报告结果。
//   「关闭窗口」动作(Ctrl+Shift+W)关的是它所在的那扇窗口,不是最后建的那扇。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::session::SessionArchive;
use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    message_dialog_headings, no_message_dialog_open, open_message_dialog, press_dialog_button, select, step, tab_count, tab_title,
};
use super::{Scratch, Session};

macro_rules! expect_eq {
    ($session:expr, $left:expr, $right:expr, $($arg:tt)+) => {
        if $left != $right {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const ASKS_A: &str = "是否保存对“a.md”的修改？";
const ASKS_C: &str = "是否保存对“c.md”的修改？";
const ASKS_D: &str = "是否保存对“d.md”的修改？";
const ASKS_UNTITLED: &str = "是否保存此文档？";

/// 活动编辑器里的正文。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

struct Context {
    _scratch: Scratch,
    app: adw::Application,
    web_context: webkit::WebContext,
    windows: Rc<RefCell<Vec<Rc<AppWindow>>>>,
    settings: Rc<RefCell<AppSettings>>,
    archive: Rc<SessionArchive>,
    a: PathBuf,
    /// 后面几步各自的文档(每一步用自己的文件:上一步存过盘的文件再开,文档目录的轮询
    /// 会把那次保存当成外部修改弹提示)。
    c: PathBuf,
    d: PathBuf,
    e: PathBuf,
}

impl Context {
    /// 建一个窗口,登记进窗口表,给它会话存档(与 app 层同一个做法)。
    fn new_window(self: &Rc<Self>) -> Rc<AppWindow> {
        let window = AppWindow::new(&self.app, &self.web_context, self.settings.clone(), self.windows.clone());
        window.set_session_archive(self.archive.clone());
        self.windows.borrow_mut().push(window.clone());
        window
    }

    /// 窗口表里还有没有这扇窗口。
    fn is_open(&self, window: &Rc<AppWindow>) -> bool {
        self.windows.borrow().iter().any(|other| Rc::ptr_eq(other, window))
    }

    /// 恢复快照目录(探针的 XDG_STATE_HOME 之下)。
    fn recovery_dir(&self) -> PathBuf {
        markleaf::app::storage_dirs().1.join("recovery")
    }

    /// 恢复快照有几份。
    fn recovery_count(&self) -> usize {
        std::fs::read_dir(self.recovery_dir()).map(|entries| entries.count()).unwrap_or(0)
    }
}

/// 此刻活动的编辑器;找不到就结束场景(用在文档已经载入之后)。
fn active_webview(session: &Rc<Session>, window: &Rc<AppWindow>) -> Option<Rc<webkit::WebView>> {
    let found = super::widgets::find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 等活动标签里出现 `needle`(文档载入完成),再继续。文档是异步读盘建的标签:页面还没
/// 建出来的时候不算失败,接着等。
fn wait_text(session: &Rc<Session>, window: Rc<AppWindow>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    if attempts == 0 {
        session.fail(format!("活动标签里没有在限定时间内出现「{needle}」"));
        return;
    }
    let Some(webview) = super::widgets::find_active_editor(window.gtk_window()).map(Rc::new) else {
        return step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
    };
    super::widgets::js(session, webview, TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains(needle)) {
            next(session, window);
        } else {
            step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
        }
    });
}

/// 等标题为 `heading` 的确认框弹出,交给 `next`。
fn with_prompt(session: &Rc<Session>, heading: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static) {
    if attempts == 0 {
        session.fail(format!("确认框「{heading}」没有弹出;开着的:{:?}", message_dialog_headings()));
        return;
    }
    step(session, 150, move |session| match open_message_dialog(heading) {
        Some(dialog) => next(session, dialog),
        None => with_prompt(session, heading, attempts - 1, next),
    });
}

/// 弄脏活动的标签:选中 `needle` 加粗,等标题带上未保存的标记。
fn dirty_active(session: &Rc<Session>, window: Rc<AppWindow>, needle: &'static str, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    let Some(webview) = active_webview(session, &window) else { return };
    select(session, webview, needle, 0, 4, move |session| {
        super::widgets::activate_command(&window, "toggleBold");
        step(session, 700, move |session| {
            let title = tab_title(&window);
            expect!(session, title.contains('•'), "加粗之后文档应是未保存的:{title:?}");
            next(session, window);
        });
    });
}

/// 等确认框全部关掉(答完之后窗口可能还在,也可能已经关了)。
fn wait_no_prompt(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        let bodies: Vec<String> = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|widget| widget.downcast::<adw::MessageDialog>().ok())
            .filter(|dialog| dialog.is_mapped())
            .map(|dialog| format!("{:?}: {:?}", dialog.heading(), dialog.body()))
            .collect();
        session.fail(format!("确认框没有在限定时间内关闭;开着的:{bodies:#?}"));
        return;
    }
    step(session, 150, move |session| {
        if no_message_dialog_open() {
            next(session);
        } else {
            wait_no_prompt(session, attempts - 1, next);
        }
    });
}

/// 等窗口离开窗口表(关窗走完)。
fn wait_closed(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if !context.is_open(&window) {
        next(session);
        return;
    }
    if attempts == 0 {
        session.fail("关窗之后这扇窗口应从窗口表移除");
        return;
    }
    step(session, 100, move |session| wait_closed(session, context, window, attempts - 1, next));
}

/// 等 `ms` 毫秒再继续。
fn wait_ms(session: &Rc<Session>, ms: u64, next: impl FnOnce(&Rc<Session>) + 'static) {
    step(session, ms, move |session| next(session));
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,确认框的文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("close-confirm");
    let a = scratch.path().join("a.md");
    let c = scratch.path().join("c.md");
    let d = scratch.path().join("d.md");
    let e = scratch.path().join("e.md");
    let written = std::fs::write(&a, "# 甲\n\n甲段正文。\n\n乙段正文。\n");
    let written = written.and_then(|()| std::fs::write(&c, "# 丙\n\n戊段正文。\n\n己段正文。\n"));
    let written = written.and_then(|()| std::fs::write(&d, "# 丁\n\n庚段正文。\n\n辛段正文。\n"));
    let written = written.and_then(|()| std::fs::write(&e, "# 戊\n\n壬段正文。\n\n癸段正文。\n"));
    if let Err(error) = written {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let context = Rc::new(Context {
        _scratch: scratch,
        app: adw::Application::builder()
            .application_id("com.markleaf.probe.close-confirm")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build(),
        web_context: build_context(&root),
        windows: Rc::new(RefCell::new(Vec::new())),
        // 这个场景验的是关窗确认;切标签自动保存会提前把脏文档存掉。
        settings: Rc::new(RefCell::new(AppSettings {
            save_on_document_switch: false,
            ..AppSettings::default()
        })),
        archive: Rc::new(SessionArchive::new()),
        a: a.clone(),
        c,
        d,
        e,
    });
    if let Err(error) = context.app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    context.settings.borrow_mut().display_language = "zh-Hans".to_string();

    let window = context.new_window();
    window.open_document_in_tab(&a);
    window.present();
    // Context 要带进后面的步骤:它持有 Scratch,场景没走完就 drop 的话,临时目录会被删掉。
    let started = context.clone();
    step(session, 300, move |session| wait_text(session, window.clone(), "甲段正文", 80, move |session, window| cancel_keeps_window(session, started, window)));
}

/// 1. 取消:窗口留着,文档照旧是未保存的;再关一次还是问它。
fn cancel_keeps_window(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    println!("[probe] 关窗确认:取消");
    dirty_active(session, window.clone(), "甲段正文", move |session, window| {
        window.widget().close();
        with_prompt(session, ASKS_A, 30, move |session, dialog| {
            press_dialog_button(session, &dialog, "取消");
            wait_ms(session, 600, move |session| {
                expect!(session, context.is_open(&window), "取消之后窗口应留着");
                expect!(session, tab_title(&window).contains('•'), "取消之后文档应照旧是未保存的:{:?}", tab_title(&window));
                // 再关一次:还是问它(上一次的取消没有留下任何状态)。
                window.widget().close();
                with_prompt(session, ASKS_A, 30, move |session, dialog| {
                    press_dialog_button(session, &dialog, "取消");
                    wait_ms(session, 600, move |session| {
                        expect!(session, context.is_open(&window), "第二次取消之后窗口也应留着");
                        println!("[probe] 取消:窗口留着,文档还是未保存的");
                        discard_closes(session, context, window);
                    });
                });
            });
        });
    });
}

/// 2. 不保存:窗口关掉,恢复快照清掉,会话记录里它不再算未保存。
fn discard_closes(session: &Rc<Session>, context: Rc<Context>, window: Rc<AppWindow>) {
    println!("[probe] 关窗确认:不保存");
    // 恢复快照是 3 秒防抖写的;等它落盘,好验「不保存」把它清掉。
    wait_ms(session, 3_500, move |session| {
        let before = context.recovery_count();
        expect!(session, before == 1, "前提:弄脏的文档应有一份恢复快照:{before}");
        let before_windows = context.windows.borrow().len();
        window.widget().close();
        with_prompt(session, ASKS_A, 30, move |session, dialog| {
            press_dialog_button(session, &dialog, "不保存");
            wait_closed(session, context.clone(), window.clone(), 30, move |session| {
                let after = context.recovery_count();
                expect_eq!(session, after, 0, "「不保存」之后恢复快照应清掉:{before} -> {after}");
                let archived = context.archive.manifest().windows.len();
                expect_eq!(session, archived, before_windows, "关掉的窗口应在存档里留一份会话记录:{archived}");
                let record = context.archive.manifest().windows.last().cloned().expect("关窗的记录进了存档");
                let dirty: Vec<bool> = record.tabs.iter().map(|tab| tab.dirty).collect();
                expect_eq!(session, dirty, [false], "会话记录里答了「不保存」的文档不再算未保存:{dirty:?}");
                println!("[probe] 不保存:窗口关了,快照清了");
                // 上一扇窗口刚关掉:让主循环把它收完再开下一扇,免得新窗口的标签还没建出来。
                wait_ms(session, 700, move |session| save_closes(session, context));
            });
        });
    });
}

/// 3. 保存:文件写出去了,窗口关掉。
fn save_closes(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 关窗确认:保存");
    let window = context.new_window();
    window.open_document_in_tab(&context.a);
    window.present();
    wait_text(session, window.clone(), "甲段正文", 80, move |session, window| {
        let disk = std::fs::read_to_string(&context.a).unwrap_or_default();
        expect!(session, !disk.contains("**"), "前提:文件里还没有粗体:{disk:?}");
        dirty_active(session, window.clone(), "乙段正文", move |session, window| {
            window.widget().close();
            with_prompt(session, ASKS_A, 30, move |session, dialog| {
                press_dialog_button(session, &dialog, "保存");
                wait_closed(session, context.clone(), window.clone(), 40, move |session| {
                    let disk = std::fs::read_to_string(&context.a).unwrap_or_default();
                    expect!(session, disk.contains("**乙段正文**"), "「保存」应把修改写进文件:{disk:?}");
                    println!("[probe] 保存:文件写出去了,窗口关了");
                    wait_ms(session, 700, move |session| two_unsaved_cancel_keeps_both(session, context.clone()));
                });
            });
        });
    });
}

/// 4. 两个未保存的标签:第一个答「不保存」,第二个点取消——窗口留着,第一个的修改也还在。
fn two_unsaved_cancel_keeps_both(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 关窗确认:两个未保存,中途取消");
    let window = context.new_window();
    window.open_document_in_tab(&context.c);
    wait_text(session, window.clone(), "戊段正文", 80, move |session, window| {
        window.open_document_in_tab(&context.d);
        wait_text(session, window.clone(), "庚段正文", 80, move |session, window| {
            // 从最后一个标签开始弄脏,活动的标签最后回到第一个(c)。
            dirty_active(session, window.clone(), "庚段正文", move |session, window| {
                super::widgets::activate_command(&window, "switchToTab1");
                step(session, 500, move |session| {
                    expect_eq!(session, tab_title(&window), "c.md", "应切到第一个标签:{:?}", tab_title(&window));
                    dirty_active(session, window.clone(), "己段正文", move |session, window| {
                        // 关窗:先问第一个未保存的标签(c)。
                        window.widget().close();
                        with_prompt(session, ASKS_C, 30, move |session, dialog| {
                            press_dialog_button(session, &dialog, "不保存");
                            // 紧接着问第二个(d)。
                            with_prompt(session, ASKS_D, 30, move |session, dialog| {
                                press_dialog_button(session, &dialog, "取消");
                                wait_no_prompt(session, 20, move |session| {
                                    wait_ms(session, 600, move |session| {
                                        expect!(session, context.is_open(&window), "中途取消之后窗口应留着");
                                        expect_eq!(session, tab_count(&window), 2, "两个标签都应还在:{}", tab_count(&window));
                                        // 第一个的修改没丢:它还是未保存的。
                                        let title = tab_title(&window);
                                        expect!(session, title.contains('•'), "答了「不保存」又被后面的取消拦下,第一个的修改应还在:{title:?}");
                                        println!("[probe] 中途取消:窗口与两处修改都留着");
                                        untitled_prompt(session, context.clone());
                                    });
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 5. 未命名文档:问法与按钮都不一样。
fn untitled_prompt(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 关窗确认:未命名文档");
    let window = context.new_window();
    window.open_document_recovered(None, "# 草稿\n\n戊段正文。\n\n己段正文。\n".to_string());
    window.present();
    wait_text(session, window.clone(), "戊段正文", 80, move |session, window| {
        dirty_active(session, window.clone(), "戊段正文", move |session, window| {
            window.widget().close();
            with_prompt(session, ASKS_UNTITLED, 30, move |session, dialog| {
                // 按钮是「保存… / 删除」(不是「保存 / 不保存」)。
                let headings = message_dialog_headings();
                expect_eq!(session, headings, [ASKS_UNTITLED.to_string()], "未命名文档应问「是否保存此文档?」:{headings:?}");
                let has = |label: &str| super::widgets::find_button(dialog.upcast_ref::<gtk::Widget>(), label).is_some();
                expect!(session, has("保存…") && has("删除") && has("取消"), "未命名文档的按钮应是「保存… / 删除 / 取消」");
                expect!(session, !has("保存") && !has("不保存"), "未命名文档的按钮里不该有「保存」「不保存」");
                // 「删除」:内容就此没了,窗口关掉。
                press_dialog_button(session, &dialog, "删除");
                wait_closed(session, context.clone(), window.clone(), 30, move |session| {
                    println!("[probe] 未命名文档:问法与按钮都对,删除后窗口关了");
                    clean_window_closes_without_asking(session, context.clone());
                });
            });
        });
    });
}

/// 6. 没有未保存的标签:不问,直接关。
fn clean_window_closes_without_asking(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 关窗确认:干净的窗口");
    let window = context.new_window();
    window.open_document_in_tab(&context.e);
    window.present();
    wait_text(session, window.clone(), "壬段正文", 80, move |session, window| {
        window.widget().close();
        wait_closed(session, context.clone(), window.clone(), 30, move |session| {
            expect!(session, no_message_dialog_open(), "干净的窗口关掉时不应弹确认框:{:?}", message_dialog_headings());
            println!("[probe] 干净的窗口:不问,直接关");
            discard_leftover_before_close_action(session, context.clone());
        });
    });
}

/// 第 4 步故意留了一扇没关的窗口(里面两个未保存的标签)。先把它关掉,后面的
/// 「关闭窗口动作」与「退出」才能从已知的窗口表开始。
fn discard_leftover_before_close_action(session: &Rc<Session>, context: Rc<Context>) {
    let stale = context.windows.borrow().first().cloned();
    let Some(stale) = stale else {
        session.fail("前提:第 4 步应留着一扇窗口");
        return;
    };
    stale.widget().close();
    with_prompt(session, ASKS_C, 30, move |session, dialog| {
        press_dialog_button(session, &dialog, "不保存");
        with_prompt(session, ASKS_D, 30, move |session, dialog| {
            press_dialog_button(session, &dialog, "不保存");
            wait_closed(session, context.clone(), stale.clone(), 40, move |session| {
                expect_eq!(session, context.windows.borrow().len(), 0, "旧窗口关掉之后窗口表应是空的");
                close_action_targets_its_own_window(session, context.clone());
            });
        });
    });
}

/// 6b. 开两扇干净的窗口,在第一扇上触发「关闭窗口」动作:只关第一扇,第二扇留着。
///     原先动作关的是窗口表里最后建的那扇(第二扇),开着两个窗口时会关错。
fn close_action_targets_its_own_window(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 关闭窗口:关当前窗口");
    wait_ms(session, 500, move |session| {
        let first = context.new_window();
        first.open_document_in_tab(&context.e);
        first.present();
        wait_text(session, first.clone(), "壬段正文", 80, move |session, first| {
            let second = context.new_window();
            second.open_document_in_tab(&context.e);
            second.present();
            wait_text(session, second.clone(), "壬段正文", 80, move |session, second| {
                expect_eq!(session, context.windows.borrow().len(), 2, "前提:应有两扇窗口");
                // 直接激活第一扇窗口 ActionMap 上的 close-window:等价于快捷键,但能先断言动作确实注册在当前窗口。
                let action = gio::prelude::ActionMapExt::lookup_action(first.widget(), "close-window");
                let Some(action) = action else {
                    session.fail("第一扇窗口上没有注册 close-window 动作");
                    return;
                };
                expect!(session, action.is_enabled(), "close-window 动作应可点");
                gio::prelude::ActionExt::activate(&action, None);
                wait_closed(session, context.clone(), first.clone(), 30, move |session| {
                    expect!(session, context.is_open(&second), "第一扇关了,第二扇应留着:窗口表 {:?}", context.windows.borrow().len());
                    expect_eq!(session, context.windows.borrow().len(), 1, "应只剩第二扇窗口");
                    // 收尾:把剩下的那扇也关掉,不让它带着未保存的修改之类的状态进入后面的退出步骤。
                    second.widget().close();
                    wait_closed(session, context.clone(), second.clone(), 30, move |session| {
                        expect_eq!(session, context.windows.borrow().len(), 0, "两扇都关掉之后窗口表应是空的");
                        println!("[probe] 关闭窗口动作:只关它所在的那扇");
                        quit_with_two_fresh_windows(session, context.clone());
                    });
                });
            });
        });
    });
}

/// 7. 「退出」:两扇窗口都有未保存的标签。第一扇里点取消——退出到此为止,两扇窗口都留着。
///    退出的「结束」在探针里只是报个数:真的退出会让场景没法报告结果。
fn quit_with_two_fresh_windows(session: &Rc<Session>, context: Rc<Context>) {
    wait_ms(session, 700, move |session| {
        let first = context.new_window();
        first.open_document_in_tab(&context.a);
        wait_text(session, first.clone(), "甲段正文", 80, move |session, first| {
            dirty_active(session, first.clone(), "乙段正文", move |session, first| {
                let second = context.new_window();
                second.open_document_in_tab(&context.c);
                wait_text(session, second.clone(), "戊段正文", 80, move |session, second| {
                    dirty_active(session, second.clone(), "己段正文", move |session, second| {
                        expect_eq!(session, context.windows.borrow().len(), 2, "前提:应有两扇窗口");
                        // 退出:先关表里的第一扇(先建的那扇,a)。
                        let finished = Rc::new(std::cell::Cell::new(false));
                        markleaf::app::quit(&context.windows, &Rc::new(markleaf::app::Quitting::default()), {
                            let finished = finished.clone();
                            move || finished.set(true)
                        });
                        with_prompt(session, ASKS_A, 30, move |session, dialog| {
                            // 退出进行中。
                            press_dialog_button(session, &dialog, "取消");
                            wait_no_prompt(session, 20, move |session| {
                                wait_ms(session, 600, move |session| {
                                    expect!(session, !finished.get(), "退出被取消,不该算走完");
                                    expect_eq!(session, context.windows.borrow().len(), 2, "取消之后两扇窗口都应留着:{}", context.windows.borrow().len());
                                    expect!(session, context.is_open(&first) && context.is_open(&second), "两扇窗口都应还在窗口表里");
                                    expect!(session, tab_title(&first).contains('•'), "取消的那扇窗口里,文档应照旧是未保存的:{:?}", tab_title(&first));
                                    // 第二扇没被问到:它的确认框没弹过。
                                    expect!(session, no_message_dialog_open(), "退出取消之后不该再问第二扇:{:?}", message_dialog_headings());
                                    println!("[probe] 退出中途取消:两扇窗口都留着");
                                    quit_all_closes_every_window(session, context.clone(), first.clone(), second.clone());
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 8. 再退一次,这回都答「不保存」:两扇窗口依次关掉,退出走完。
fn quit_all_closes_every_window(session: &Rc<Session>, context: Rc<Context>, first: Rc<AppWindow>, second: Rc<AppWindow>) {
    println!("[probe] 退出:全部不保存");
    let finished = Rc::new(std::cell::Cell::new(false));
    let quitting = Rc::new(markleaf::app::Quitting::default());
    markleaf::app::quit(&context.windows, &quitting, {
        let finished = finished.clone();
        move || finished.set(true)
    });
    expect!(session, quitting.in_progress(), "退出发起之后应在进行中");
    with_prompt(session, ASKS_A, 30, move |session, dialog| {
        press_dialog_button(session, &dialog, "不保存");
        // 第一扇关掉了,接着问第二扇窗口(先等它的确认框,别在第一扇还没关完时就去数窗口)。
        with_prompt(session, ASKS_C, 30, move |session, dialog| {
            press_dialog_button(session, &dialog, "不保存");
            wait_no_prompt(session, 20, move |session| {
                wait_ms(session, 800, move |session| {
                    expect!(session, !context.is_open(&first) && !context.is_open(&second), "两扇窗口应都关掉:第一扇 {} 第二扇 {}", context.is_open(&first), context.is_open(&second));
                    expect!(session, finished.get(), "全部窗口关掉之后退出应走完");
                    expect!(session, !quitting.in_progress(), "退出走完之后不再算进行中");
                    println!("[probe] 全部通过");
                    session.finish(Ok(()));
                });
            });
        });
    });
}
