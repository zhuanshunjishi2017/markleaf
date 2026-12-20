// 场景 editor_settings:编辑器设置真的下发到页面(对齐 macOS applyPreferences)。
//   首次握手(stylesApplied → loadDocument 之前)就下发视觉变量与内核命令;
//   改设置后 apply_editor_settings 对所有已 ready 的标签重发;
//   新开的标签拿最新设置;源码模式的 Tab 使用设置里的缩进宽度。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, caret_in, find_active_editor, js, step, tab_count, tab_title};
use super::{Scratch, Session};

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const DOCUMENT: &str = "# 设置探针\n\n甲段正文,用来放光标。\n\n乙段正文。\n\n```js\nconst answer = 42;\n```\n";
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

/// 页面里能直接观察到的设置状态。
const STATE: &str = r#"(() => {
  const root = document.documentElement;
  const visual = document.querySelector('.markleaf-document');
  const source = document.querySelector('.cm-scroller');
  const handle = document.querySelector('.ml-block-handle');
  const css = name => root.style.getPropertyValue(name);
  return {
    text: document.querySelector('.ProseMirror')?.textContent ?? '',
    fontSize: css('--ml-font-size'),
    lineHeight: css('--ml-line-height'),
    maxWidth: css('--ml-max-width'),
    sourceFontSize: css('--ml-source-font-size'),
    sourceFontFamily: css('--ml-source-font-family'),
    cjkLanguage: root.getAttribute('lang'),
    cjkSpacing: root.classList.contains('markleaf-cjk-autospace'),
    ignoreMaxWidth: root.classList.contains('markleaf-ignore-max-width'),
    autoHideScrollbar: root.classList.contains('markleaf-auto-hide-scrollbar'),
    codeTokens: document.querySelectorAll('.ProseMirror .ml-code-keyword, .ProseMirror .ml-code-string, .ProseMirror .ml-code-number').length,
    handlePresent: !!handle,
    handleHidden: handle ? handle.hidden || handle.style.display === 'none' : true,
    handleLabel: handle ? handle.getAttribute('aria-label') : null,
    visualFontSize: visual ? getComputedStyle(visual).fontSize : null,
    visualLineHeight: visual ? getComputedStyle(visual).lineHeight : null,
    sourceFontSizeComputed: source ? getComputedStyle(source).fontSize : null,
    sourceFontFamilyComputed: source ? getComputedStyle(source).fontFamily : null,
  };
})()"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    settings: Rc<RefCell<AppSettings>>,
    document: std::path::PathBuf,
}

/// 此刻活动的编辑器;文档异步载入时 tolerate 一下,由调用方重试。
fn active_webview(session: &Rc<Session>, window: &Rc<AppWindow>) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

fn read(session: &Rc<Session>, webview: Rc<webkit::WebView>, script: &'static str, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, webview, script, next);
}

/// 等活动标签里出现 `needle`(文档载入完成),再继续。
fn wait_text(session: &Rc<Session>, window: Rc<AppWindow>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    if attempts == 0 {
        session.fail(format!("活动标签里没有在限定时间内出现「{needle}」"));
        return;
    }
    let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
        return step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
    };
    js(session, webview, TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains(needle)) {
            next(session, window);
        } else {
            step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
        }
    });
}

/// 轮询页面状态,等 `predicate` 成立再交给 `next`。
fn wait_state(
    session: &Rc<Session>,
    context: Rc<Context>,
    predicate: fn(&serde_json::Value) -> bool,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>, serde_json::Value) + 'static,
) {
    if attempts == 0 {
        session.fail("页面设置没有在限定时间内生效");
        return;
    }
    let Some(webview) = active_webview(session, &context.window) else { return };
    read(session, webview, STATE, move |session, state| {
        if predicate(&state) {
            next(session, context, state);
        } else {
            step(session, 100, move |session| wait_state(session, context, predicate, attempts - 1, next));
        }
    });
}

/// 第一扇窗口打开后,检查设置已经由首次握手下发。
fn initial_settings(session: &Rc<Session>, context: Rc<Context>, state: serde_json::Value) {
    println!("[probe] 设置下发:首次握手");
    expect!(session, state["fontSize"] == "21.00px", "可视化字号未下发:{state}");
    expect!(session, state["lineHeight"] == "2.20", "行高未下发:{state}");
    expect!(session, state["maxWidth"] == "950.00px", "最大宽度未下发:{state}");
    expect!(session, state["sourceFontSize"] == "18.00px", "源码字号未下发:{state}");
    expect!(session, state["sourceFontFamily"].as_str().is_some_and(|font| font.contains("Probe Mono")), "源码字体未下发:{state}");
    expect!(session, state["cjkLanguage"] == "ja", "CJK 语言未下发:{state}");
    expect!(session, state["cjkSpacing"] == false, "CJK 自动间距开关未下发:{state}");
    expect!(session, state["ignoreMaxWidth"] == true, "无视最大宽度开关未下发:{state}");
    expect!(session, state["autoHideScrollbar"] == false, "自动隐藏滚动条开关未下发:{state}");
    expect!(session, state["codeTokens"] == 0, "前提:代码高亮应关着:{state}");
    expect!(session, state["handleHidden"] == true, "前提:段落句柄应关着:{state}");
    expect!(session, state["visualFontSize"].as_str().is_some_and(|size| size == "21px"), "页面实际字号应是 21px:{state}");
    let computed_line_height = state["visualLineHeight"].as_str().and_then(|height| height.trim_end_matches("px").parse::<f64>().ok());
    expect!(session, computed_line_height.is_some_and(|height| (height - 46.2).abs() < 0.01), "页面实际行高应是 2.2 × 21px:{state}");

    // 改设置后重发:代码高亮、句柄、滚动条、语言、字号、缩进都变了。
    println!("[probe] 设置下发:运行时重发");
    {
        let mut settings = context.settings.borrow_mut();
        settings.visual_font_size = 22;
        settings.visual_line_height = 2.3;
        settings.visual_max_content_width = 1_000;
        settings.source_font_size = 19;
        settings.source_indent_width = 6;
        settings.show_code_highlight = true;
        settings.show_paragraph_block_handle = true;
        settings.auto_hide_scrollbars = true;
        settings.display_language = "ja-JP".into();
        settings.markdown_code_fence = "tilde".into();
        settings.markdown_emphasis_marker = "underscore".into();
        settings.markdown_bullet_marker = "plus".into();
        settings.normalize();
    }
    context.window.apply_editor_settings();
    wait_state(
        session,
        context.clone(),
        |state| state["codeTokens"].as_u64().unwrap_or(0) > 0 && state["autoHideScrollbar"] == true,
        60,
        reapplied_settings,
    );
}

fn reapplied_settings(session: &Rc<Session>, context: Rc<Context>, state: serde_json::Value) {
    expect!(session, state["fontSize"] == "22.00px", "重发后可视化字号未更新:{state}");
    expect!(session, state["lineHeight"] == "2.30", "重发后行高未更新:{state}");
    expect!(session, state["maxWidth"] == "1000.00px", "重发后最大宽度未更新:{state}");
    expect!(session, state["sourceFontSize"] == "19.00px", "重发后源码字号未更新:{state}");
    expect!(session, state["codeTokens"].as_u64().unwrap_or(0) > 0, "代码高亮应重新出现:{state}");
    expect!(session, state["autoHideScrollbar"] == true, "自动隐藏滚动条应重新打开:{state}");
    // setLanguage 改了内核的块手柄标签,证明语言命令确实到了页面。
    // 初始是英文,运行时切到日文:块手柄标签跟着变,证明 setLanguage 真的到了页面。
    expect!(session, state["handleLabel"] == "段落操作", "内核语言命令应把块手柄标签改成日文:{state}");

    // 句柄要编辑器拿到焦点、光标折叠在正文里才显示(非空选区不显示)。
    let Some(webview) = active_webview(session, &context.window) else { return };
    caret_in(session, webview.clone(), ".ProseMirror p", 0, move |session| {
        step(session, 250, move |session| {
            read(session, webview, STATE, move |session, state| {
                expect!(session, state["handlePresent"] == true && state["handleHidden"] == false, "段落句柄应重新显示:{state}");
                open_second_tab(session, context);
            });
        });
    });
}

/// 新标签的首次握手也要拿到最新设置。
fn open_second_tab(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 设置下发:新标签");
    let document = context.document.with_file_name("second.md");
    let second = DOCUMENT.replace("甲段正文", "第二个标签独有的正文");
    if let Err(error) = std::fs::write(&document, second) {
        session.fail(format!("写第二个测试文档失败:{error}"));
        return;
    }
    context.window.open_document_in_tab(&document);
    // 两个文档都有「甲段正文」,只等文字会出现第一个标签已经载入的假象。
    // 先等标签数与标题,再等第二个标签独有的正文,确保命令发给已经 ready 的新标签。
    wait_second_tab(session, context.clone(), 80, move |session, context| {
        // 正文先于异步高亮到达，沿用运行时设置变更的等待逻辑。
        wait_state(session, context, |state| state["codeTokens"].as_u64().unwrap_or(0) > 0, 60, move |session, context, state| {
            expect!(session, state["text"].as_str().is_some_and(|text| text.contains("第二个标签独有的正文")), "读到的应是第二个标签:{state}");
            expect!(session, state["fontSize"] == "22.00px", "新标签应拿到最新字号:{state}");
            expect!(session, state["codeTokens"].as_u64().unwrap_or(0) > 0, "新标签应拿到最新代码高亮:{state}");
            expect!(session, state["autoHideScrollbar"] == true, "新标签应拿到最新滚动条设置:{state}");
            source_indent(session, context);
        });
    });
}

/// 等第二个标签真正建出来、成为活动标签并载入独有正文。
fn wait_second_tab(
    session: &Rc<Session>,
    context: Rc<Context>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("第二个标签没有在限定时间内载入:标题 {:?}", tab_title(&context.window)));
        return;
    }
    if tab_count(&context.window) == 2 && tab_title(&context.window) == "second.md" {
        let Some(webview) = active_webview(session, &context.window) else { return };
        read(session, webview, TEXT, move |session, text| {
            if text.as_str().is_some_and(|text| text.contains("第二个标签独有的正文")) {
                next(session, context);
            } else {
                step(session, 150, move |session| wait_second_tab(session, context, attempts - 1, next));
            }
        });
    } else {
        step(session, 150, move |session| wait_second_tab(session, context, attempts - 1, next));
    }
}

/// 源码模式的 Tab 使用设置里的缩进宽度(6 个空格)。
fn source_indent(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 设置下发:源码缩进");
    activate_command(&context.window, "sourceMode");
    wait_source(session, context.clone(), 60, move |session, context| {
        let Some(webview) = active_webview(session, &context.window) else { return };
        read(
            session,
            webview,
            r#"(() => {
  const content = document.querySelector('.cm-content');
  const view = content && content.cmView ? content.cmView.view : null;
  if (!view) return { placed: false };
  const source = document.querySelector('.cm-scroller');
  const computed = source ? getComputedStyle(source) : null;
  view.dispatch({ selection: { anchor: 0 } });
  view.focus();
  view.contentDOM.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true, cancelable: true }));
  return {
    placed: true,
    text: content.textContent,
    fontSize: computed ? computed.fontSize : null,
    fontFamily: computed ? computed.fontFamily : null,
  };
})()"#,
            move |session, value| {
                expect!(session, value["placed"] == true, "没能把光标放进源码编辑器:{value}");
                expect!(session, value["fontSize"] == "19px", "源码模式实际字号应是 19px:{value}");
                expect!(session, value["fontFamily"].as_str().is_some_and(|font| font.contains("Probe Mono")), "源码字体设置应影响实际计算样式:{value}");
                let prefix = value["text"].as_str().map(|text| text.chars().take_while(|ch| *ch == ' ').count()).unwrap_or(0);
                expect!(session, prefix == 6, "Tab 应插入设置里的 6 个空格,实际 {prefix}:{value}");
                println!("[probe] 全部通过");
                session.finish(Ok(()));
            },
        );
    });
}

/// 等源码编辑器出现再继续。
fn wait_source(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail("源码编辑器没有出现");
        return;
    }
    let Some(webview) = active_webview(session, &context.window) else { return };
    read(session, webview, "!!document.querySelector('.cm-content')", move |session, shown| {
        if shown == true {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_source(session, context, attempts - 1, next));
        }
    });
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("editor-settings");
    let document = scratch.path().join("first.md");
    if let Err(error) = std::fs::write(&document, DOCUMENT) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.editor-settings")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "en-US".into(),
        visual_font_size: 21,
        visual_line_height: 2.2,
        visual_max_content_width: 950,
        visual_ignore_max_width: true,
        visual_cjk_auto_spacing: false,
        source_font_size: 18,
        source_font_family: "Probe Mono".into(),
        source_indent_width: 4,
        cjk_language_tag: "ja".into(),
        show_code_highlight: false,
        show_paragraph_block_handle: false,
        auto_hide_scrollbars: false,
        ..AppSettings::default()
    }));
    settings.borrow_mut().normalize();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web_context = build_context(&root);
    let window = AppWindow::new(&app, &web_context, settings.clone(), windows.clone());
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());

    let context = Rc::new(Context { _scratch: scratch, window, settings, document });
    let started = context.clone();
    step(session, 400, move |session| {
        wait_text(session, started.window.clone(), "甲段正文", 80, move |session, window| {
            let context_for_read = started.clone();
            let Some(webview) = active_webview(session, &window) else { return };
            read(session, webview, STATE, move |session, state| initial_settings(session, context_for_read, state));
        });
    });
}
