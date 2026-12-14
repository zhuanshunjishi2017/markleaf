// 无头探针(xvfb 下运行):启动真实的 WebKitGTK 组件,按场景驱动宿主并断言结果。
// 与 smoke 的分工:smoke 验证编辑器能起来、能编辑闭环;probe 按功能点断言宿主自己的行为。
//
// 用法: probe <场景名>;`probe list` 列出全部场景。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use webkit::prelude::*;

/// 探针会话:主循环 + 结果。场景结束时调用 [`Session::finish`]。
pub struct Session {
    pub main_loop: glib::MainLoop,
    outcome: RefCell<Option<Result<(), String>>>,
}

impl Session {
    /// 断言失败时结束场景。
    pub fn fail(&self, reason: impl Into<String>) {
        self.finish(Err(reason.into()));
    }

    pub fn finish(&self, outcome: Result<(), String>) {
        // 同一个 GTK 回调中，辅助函数断言失败后调用方仍可能报告成功。
        // 保留最早的失败，避免后续 finish(Ok(())) 把它覆盖。
        let mut result = self.outcome.borrow_mut();
        if !matches!(*result, Some(Err(_))) {
            *result = Some(outcome);
        }
        drop(result);
        self.main_loop.quit();
    }

    /// 场景是否已经结束(失败之后的后续步骤据此跳过)。
    pub fn is_finished(&self) -> bool {
        self.outcome.borrow().is_some()
    }
}

/// 场景结束后自动清掉的临时目录。
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("markleaf-probe-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        Self(dir)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 在 WebKitGTK 的异步回调里取得 JS 求值结果;求值失败把错误消息交给 `done`。
pub fn eval_js(
    webview: &webkit::WebView,
    script: &str,
    done: impl FnOnce(Result<String, String>) + 'static,
) {
    webview.evaluate_javascript(
        script,
        None::<&str>,
        None::<&str>,
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(value) => done(value.to_json(0).map(|json| json.to_string()).ok_or_else(|| "求值结果无法序列化".to_string())),
            Err(error) => done(Err(error.message().to_string())),
        },
    );
}

/// 断言:条件不成立就结束场景,并从当前闭包返回。
macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

// 场景放在 probe/ 子目录:每个功能点一个文件。
#[path = "probe/images.rs"]
mod images;
#[path = "probe/dialogs.rs"]
mod dialogs;
// 图片命令:真实的文件选择框,插入、更换、另存为的闭环。
#[path = "probe/insert_image.rs"]
mod insert_image;
// 代码块、脚注与查找的宿主接线。
#[path = "probe/objects.rs"]
mod objects;
// 复制与粘贴:内核导出选区写系统剪贴板,读系统剪贴板交给内核。
#[path = "probe/clipboard.rs"]
mod clipboard;
// 诊断场景:只打印不断言,取内核实际发出的状态载荷。
#[path = "probe/state.rs"]
mod state;
// 右键菜单:ui::context_menu::present 的生命周期约定,与走真实窗口的闭环。
#[path = "probe/menu_lifecycle.rs"]
mod menu_lifecycle;
#[path = "probe/menu.rs"]
mod menu;
// 场景共用的小工具。
#[path = "probe/widgets.rs"]
mod widgets;
// X11 上的符号查找与合成指针(XTest):拖放场景用。
#[path = "probe/x11.rs"]
mod x11;
#[path = "probe/drop.rs"]
mod drop;
#[path = "probe/readonly.rs"]
mod readonly;
#[path = "probe/save_conflict.rs"]
mod save_conflict;
#[path = "probe/encoding.rs"]
mod encoding;
#[path = "probe/external_change.rs"]
mod external_change;
// 「将图表另存为图片」:格式框、保存框与内核出图的闭环。
#[path = "probe/mermaid_save.rs"]
mod mermaid_save;
// 主菜单的置灰与勾选:随选区、剪贴板、有没有文档变化(菜单每次弹出按现状重建)。
#[path = "probe/menu_state.rs"]
mod menu_state;
// 标签页命令:切换、关闭其他、重新打开(视图 › 标签页管理)。
#[path = "probe/tabs.rs"]
mod tabs;
// 视图菜单:结构、侧栏设置、设置缩放、全屏幕模式(视图菜单对齐 macOS)。
#[path = "probe/view_menu.rs"]
mod view_menu;
#[path = "probe/workspace_click.rs"]
mod workspace_click;
// 重启编辑器:未保存的修改、只读、源码模式、缩放都留着;空窗口里置灰。
#[path = "probe/restart_editor.rs"]
mod restart_editor;
// 会话恢复:关窗采下记录、退出写清单、重开窗口恢复(几何、工作区、标签、未保存的修改、
// 选区、只读、已关闭的标签;旧版清单;文件没了的标签)。
#[path = "probe/session_restore.rs"]
mod session_restore;
// 标签的右键菜单:右键不切换标签,菜单对着被右键的标签;保存、另存为、拷贝路径、批量关闭
// (一次只问一个,取消即停)、不是标签的地方不弹、标签溢出时也认得出。
#[path = "probe/tab_menu.rs"]
mod tab_menu;
// 主菜单的两种形态:汉堡按钮与菜单栏(视图 › 显示菜单栏)。菜单栏每次弹出按现状重建,
// 选区看护、直接收起后的焦点与选区、对所有窗口生效。
#[path = "probe/menu_bar.rs"]
mod menu_bar;
// 关窗时对未保存的修改逐个确认:取消、不保存、保存、中途取消时先答的「不保存」不算数、
// 未命名文档的问法、干净的窗口不问。
#[path = "probe/close_confirm.rs"]
mod close_confirm;
// 编辑器设置下发:首次握手、运行时重发、新标签与源码缩进。
#[path = "probe/editor_settings.rs"]
mod editor_settings;
// 五页偏好设置:开关即时生效、恢复默认、切标签保存、定时自动保存、语言切换。
#[path = "probe/preferences.rs"]
mod preferences;
// 查找替换:边输入边查、计数、下一个/上一个、选项、替换一处/全部、只读置灰、收起。
#[path = "probe/find_replace.rs"]
mod find_replace;
// 快捷键窗口:列表、录制、冲突、清除、恢复默认、键位挂回动作。
#[path = "probe/shortcuts.rs"]
mod shortcuts;
// 主题设置:两页、颜色主题即时生效、跟随系统、排版样式应用到编辑器。
#[path = "probe/theme_settings.rs"]
mod theme_settings;
#[path = "probe/help_documents.rs"]
mod help_documents;
#[path = "probe/optional_fonts.rs"]
mod optional_fonts;
#[path = "probe/code_formatters.rs"]
mod code_formatters;
#[path = "probe/export_files.rs"]
mod export_files;

const DEADLINE_SECONDS: u64 = 120;

/// 场景表的一行:名字 + 运行函数。
type Scenario = (&'static str, fn(&Rc<Session>));

fn main() {
    // 配置、数据、缓存、状态目录都指到临时目录:走真实窗口的场景会按普通启动的流程读写设置。
    let sandbox = Scratch::new("xdg");
    for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
        std::env::set_var(name, sandbox.path());
    }
    // 默认只打警告;排错时用 RUST_LOG=markleaf=debug 看 scheme 的裁决。
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).try_init();
    let scenarios: &[Scenario] = &[
        ("images", images::run),
        ("dialogs", dialogs::run),
        ("insert_image", insert_image::run),
        ("objects", objects::run),
        ("clipboard", clipboard::run),
        ("drop", drop::run),
        ("readonly", readonly::run),
        ("save_conflict", save_conflict::run),
        ("encoding", encoding::run),
        ("external_change", external_change::run),
        ("mermaid_save", mermaid_save::run),
        ("lifecycle", menu_lifecycle::run),
        ("menu", menu::run),
        ("menu_state", menu_state::run),
        ("tabs", tabs::run),
        ("view_menu", view_menu::run),
        ("workspace_click", workspace_click::run),
        ("restart_editor", restart_editor::run),
        ("session_restore", session_restore::run),
        ("tab_menu", tab_menu::run),
        ("menu_bar", menu_bar::run),
        ("close_confirm", close_confirm::run),
        ("editor_settings", editor_settings::run),
        ("preferences", preferences::run),
        ("find_replace", find_replace::run),
        ("shortcuts", shortcuts::run),
        ("theme_settings", theme_settings::run),
        ("help_documents", help_documents::run),
        ("optional_fonts", optional_fonts::run),
        ("code_formatters", code_formatters::run),
        ("export_files", export_files::run),
        ("state", state::run),
    ];
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("list") {
        for (name, _) in scenarios {
            println!("{name}");
        }
        return;
    }
    let Some(name) = args.first() else {
        eprintln!("用法: probe <场景名> | list;场景:{}", scenario_names(scenarios));
        std::process::exit(2);
    };
    let Some((_, run)) = scenarios.iter().find(|(scenario, _)| scenario == name) else {
        eprintln!("[probe] 未知场景 {name:?};场景:{}", scenario_names(scenarios));
        std::process::exit(2);
    };

    // 要在 gtk::init() 之前:GTK 初始化之后就不接受这个开关了。
    disable_portals();
    gtk::init().expect("gtk init");
    let session = Rc::new(Session {
        main_loop: glib::MainLoop::new(None, false),
        outcome: RefCell::new(None),
    });
    // 死线:回调不来时打印场景名并以非零退出,免得挂死 CI。
    {
        let session = session.clone();
        glib::timeout_add_local(Duration::from_secs(DEADLINE_SECONDS), move || {
            session.fail(format!("死线({DEADLINE_SECONDS}s)到达,场景没有结束"));
            glib::ControlFlow::Break
        });
    }

    run(&session);
    session.main_loop.run();

    let outcome = session.outcome.borrow().clone();
    match outcome {
        Some(Ok(())) => println!("[probe] PASS {name}"),
        Some(Err(reason)) => {
            eprintln!("[probe] FAIL {name}: {reason}");
            std::process::exit(1);
        }
        None => {
            eprintln!("[probe] FAIL {name}: 主循环结束但场景没有报告结果");
            std::process::exit(1);
        }
    }
}

/// 让 `gtk::FileDialog` 不走桌面 portal,回落成进程内的文件选择框。
///
/// 有会话总线时 GTK 把文件选择框交给 xdg-desktop-portal——那是另一个进程,选择框弹在
/// 用户真正的桌面上,既不在这个进程的控件树里,也不一定在探针的虚拟显示上,探针无从驱动。
/// GTK 4.18 起有 `gtk_disable_portals()`;更早的 GTK(基线 Ubuntu 24.04 是 4.14,CI 也是)
/// 没有这个函数,那里通常也没有 portal,选择框本来就在进程内,不必也不能调用。
/// 所以运行时按名字查符号:查到才调用。
///
/// 只用于探针,宿主永远走用户桌面上的正常选择框。
fn disable_portals() {
    let found = (|| unsafe {
        let disable: unsafe extern "C" fn() = x11::lookup("libgtk-4.so.1", "gtk_disable_portals")?;
        disable();
        Some(())
    })();
    if found.is_none() {
        println!("[probe] 这里的 GTK 没有 gtk_disable_portals(4.18 之前),文件选择框按平台默认方式弹出");
    }
}

fn scenario_names(scenarios: &[Scenario]) -> String {
    scenarios.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
}
