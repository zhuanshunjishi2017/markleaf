// 无头探针(xvfb 下运行):启动真实的 WebKitGTK 组件,按场景驱动宿主并断言结果。
// 与 smoke 的分工:smoke 验证编辑器能起来、能编辑闭环;probe 按功能点断言宿主自己的行为。
//
// 用法: probe <场景名>;`probe list` 列出全部场景。
use std::cell::RefCell;
use std::ffi::CString;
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
        *self.outcome.borrow_mut() = Some(outcome);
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
        ("lifecycle", menu_lifecycle::run),
        ("menu", menu::run),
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
/// `glib` 的 FFI 层没有带 `g_module_*`,这里直接声明用到的三个(链接到进程里已经加载的
/// glib),不给探针添依赖。只用于探针,宿主永远走用户桌面上的正常选择框。
fn disable_portals() {
    // GModule 的不透明句柄:只进出下面三个 C 函数,从不解引用。带一个字段是为了让它的
    // FFI 布局有定义(空结构体没有)。
    #[repr(C)]
    struct GModule {
        _opaque: [u8; 0],
    }
    unsafe extern "C" {
        fn g_module_open(file_name: *const std::ffi::c_char, flags: u32) -> *mut GModule;
        fn g_module_symbol(module: *mut GModule, symbol: *const std::ffi::c_char, symbol_ptr: *mut *mut ()) -> i32;
        fn g_module_close(module: *mut GModule) -> i32;
    }
    // G_MODULE_BIND_LAZY:只解析符号,不把模块里所有符号都绑定上。
    const BIND_LAZY: u32 = 1;

    let found = (|| unsafe {
        let library = CString::new("libgtk-4.so.1").expect("库名里没有 NUL");
        let symbol = CString::new("gtk_disable_portals").expect("符号名里没有 NUL");
        let module = g_module_open(library.as_ptr(), BIND_LAZY);
        if module.is_null() {
            return false;
        }
        let mut address = std::ptr::null_mut();
        let looked_up = g_module_symbol(module, symbol.as_ptr(), &mut address);
        g_module_close(module);
        if looked_up == 0 || address.is_null() {
            return false;
        }
        let disable: unsafe extern "C" fn() = std::mem::transmute(address);
        disable();
        true
    })();
    if !found {
        println!("[probe] 这里的 GTK 没有 gtk_disable_portals(4.18 之前),文件选择框按平台默认方式弹出");
    }
}

fn scenario_names(scenarios: &[Scenario]) -> String {
    scenarios.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
}
