// EditorWebView:WebKitWebView 封装——桥注册、页面加载、缩放。
// glib 对象可克隆(Clone 语义 = 引用共享);消息回调经 connect_message
// 在构造后注册,便于桥/宿主以共享状态模式接线(规避构造期循环引用)。
use std::path::Path;

use gtk::glib;
use webkit::prelude::WebViewExt;
use webkit::{UserContentManager, WebView};

pub use webkit::WebContext;

use crate::bridge::messages::{EditorMessage, HostMessage};

/// 一次下载的限制(对齐两端读取原始图片的 30 秒与 64 MiB)。
#[derive(Debug, Clone, Copy)]
pub struct DownloadLimits {
    pub max_bytes: u64,
    pub timeout: std::time::Duration,
}

/// 下载失败的原因。`Failed` 带一句技术描述(HTTP 状态码或 WebKit 的错误信息),
/// 给日志和调试信息用,界面文案另由调用方按变体给出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// 超过大小上限,已取消。
    TooLarge,
    /// 等到超时仍未完成,已取消。
    TimedOut,
    Failed(String),
}

/// script message handler 名(与 native-shim.js 的 markleafHost 对齐)。
const HANDLER_NAME: &str = "markleafHost";

/// 创建并配置共享 WebContext:自定义 scheme 注册 + 拼写检查
/// (webkitgtk-6.0 将拼写检查从 Settings 移到 WebContext,由系统 Enchant 词典支撑;
/// 内核 main.ts 对非 Android 宿主启用 spellCheck)。
pub fn build_context(editor_root: &Path) -> WebContext {
    // glib 对象的 Default 约定返回 Option;WebKitGTK 的 WebContext 构建不会失败。
    let context = WebContext::default().expect("WebContext 构建失败");
    context.set_spell_checking_enabled(true);
    super::scheme::register_schemes(&context, editor_root);
    context
}

/// 每标签一个常驻 WebView(spec 决策 D3);页面 URI 与 macOS markleaf://editor 同构。
#[derive(Clone)]
pub struct EditorWebView {
    webview: WebView,
    // UserContentManager 由 WebView 引用但不拥有;持有以保证信号处理器存活。
    _content_manager: UserContentManager,
}

impl EditorWebView {
    /// 页面 URI 与 macOS markleaf://editor 同构。
    pub const PAGE_URI: &'static str = "markleaf://editor/index.html";

    pub fn new(context: &WebContext) -> Self {
        let content_manager = UserContentManager::new();
        content_manager.register_script_message_handler(HANDLER_NAME, None::<&str>);

        let webview = WebView::builder()
            .web_context(context)
            .user_content_manager(&content_manager)
            .build();
        // Ctrl+滚轮开关要能及时阻止内核的 wheel 监听器,否则关掉之后既不缩放,
        // 也不能正常滚动。捕获阶段只吞掉这个组合,普通滚轮与捏合手势不受影响。
        // 可视化正文会通知宿主，但未阻止 WebKit 同时创建默认菜单。
        // 仅取消默认动作，仍让编辑器处理选区、坐标和菜单会话。
        let editor_events = r#"
document.addEventListener('contextmenu', function (event) {
  if (event.target instanceof Element && event.target.closest('#editor, #source-editor')) {
    event.preventDefault();
  }
}, true);
window.__markleafLinuxCtrlWheelZoom = true;
document.addEventListener('wheel', function (event) {
  if (event.ctrlKey && window.__markleafLinuxCtrlWheelZoom === false) event.stopImmediatePropagation();
}, true);
"#;
        content_manager.add_script(&webkit::UserScript::new(
            editor_events,
            webkit::UserContentInjectedFrames::AllFrames,
            webkit::UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
        // The editor sends its context menu request to the GTK host. A second
        // popup from WebKit would compete for the Wayland input grab.
        webview.connect_context_menu(|_, _, _| true);

        Self {
            webview,
            _content_manager: content_manager,
        }
    }

    /// 注册编辑器→宿主消息回调(shim 走字符串传输,这里解出 JSON 文本再解析)。
    /// 同一 WebView 可注册多个处理器(逐个触发);按消息类型过滤的便捷封装
    /// 见 [`connect_on_message_type`]。
    pub fn connect_message(&self, handler: impl Fn(EditorMessage) + 'static) {
        self._content_manager
            .connect_script_message_received(Some(HANDLER_NAME), move |_manager, value| {
                // shim 传 JS 字符串;to_json(0) 得到 JSON 字符串字面量,再解出原文。
                let text = value
                    .to_json(0)
                    .and_then(|quoted| serde_json::from_str::<String>(&quoted).ok())
                    .unwrap_or_default();
                match crate::bridge::messages::parse_editor_message(&text) {
                    Ok(message) => handler(message),
                    Err(err) => eprintln!("[bridge] 消息解析失败:{err}"),
                }
            });
    }

    /// 按消息类型注册处理器(如 ready 握手)。
    pub fn connect_on_message_type(&self, message_type: crate::bridge::messages::EditorMessageType, handler: impl Fn() + 'static) {
        self.connect_message(move |message| {
            if message.message_type == message_type {
                handler();
            }
        });
    }

    pub fn widget(&self) -> &WebView {
        &self.webview
    }

    /// 在页面任何脚本之前执行的 JS(每次页面加载都注入)。供诊断和宿主级开关使用:
    /// 有些内核开关(如排版引擎的 trace)在页面脚本启动时读取,事后注入已太晚。
    pub fn inject_at_document_start(&self, script: &str) {
        use webkit::{UserContentInjectedFrames, UserScript, UserScriptInjectionTime};
        let user_script = UserScript::new(
            script,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        self._content_manager.add_script(&user_script);
    }

    pub fn load_editor_page(&self) {
        self.webview.load_uri(Self::PAGE_URI);
    }

    /// 重新载入编辑器页面(重启编辑器用)。页面脚本从头再跑一遍,ready、stylesApplied
    /// 这些握手消息会再来一轮;之前按消息类型接的一次性回调都已经触发过,不会重复,
    /// 要再走一遍握手得重新接(见 ui::window 的 send_after_ready)。
    pub fn reload_editor_page(&self) {
        self.webview.reload();
    }

    pub fn set_zoom_level(&self, level: f64) {
        self.webview.set_zoom_level(level);
    }

    /// Ctrl+滚轮缩放(对齐桌面偏好设置);捏合缩放始终可用。
    pub fn set_ctrl_wheel_zoom(&self, enabled: bool) {
        self.run_script(if enabled {
            "window.__markleafLinuxCtrlWheelZoom = true;"
        } else {
            "window.__markleafLinuxCtrlWheelZoom = false;"
        });
    }

    /// 在页面里执行一段脚本(不关心结果)。协议之外的宿主级入口走这里,
    /// 例如 native-shim.js 的选区看护。
    pub fn run_script(&self, script: &str) {
        self.webview.evaluate_javascript(
            script,
            None::<&str>,
            None::<&str>,
            None::<&gtk::gio::Cancellable>,
            |_| {},
        );
    }

    /// 经这个 WebView 的网络进程下载一个地址(沿用它的 Cookie、缓存与代理设置:页面里
    /// 显示的就是这条网络栈取回的数据),把收到的字节交给 `on_done`。只回调一次:成功、
    /// HTTP 状态不是 2xx、网络失败、超过 `limits.max_bytes`、等了 `limits.timeout` 仍未完成。
    ///
    /// WebKitGTK 只能把下载落到文件,所以先写进临时目录,读完即删。
    pub fn download(
        &self,
        uri: &str,
        limits: DownloadLimits,
        on_done: impl FnOnce(Result<Vec<u8>, DownloadError>) + 'static,
    ) {
        type Done = Box<dyn FnOnce(Result<Vec<u8>, DownloadError>)>;
        struct Pending {
            temporary: std::path::PathBuf,
            done: std::cell::RefCell<Option<Done>>,
        }
        // 先到的结局负责回调并清掉临时文件;之后的(超时取消会再触发一次 failed)无事可做。
        fn settle(pending: &std::rc::Rc<Pending>) -> Option<Done> {
            let done = pending.done.borrow_mut().take()?;
            let _ = std::fs::remove_file(&pending.temporary);
            Some(done)
        }
        let temporary = std::env::temp_dir().join(format!("markleaf-download-{}.part", glib::uuid_string_random()));
        let pending = std::rc::Rc::new(Pending { temporary, done: std::cell::RefCell::new(Some(Box::new(on_done))) });
        let Some(download) = self.webview.download_uri(uri) else {
            if let Some(done) = settle(&pending) {
                done(Err(DownloadError::Failed("unsupported URI".into())));
            }
            return;
        };
        // 不指定落点,WebKit 会直接取消这次下载。
        download.connect_decide_destination({
            let pending = pending.clone();
            move |download, _suggested| {
                download.set_allow_overwrite(true);
                download.set_destination(&pending.temporary.to_string_lossy());
                true
            }
        });
        download.connect_received_data({
            let pending = pending.clone();
            move |download, _length| {
                if download.received_data_length() > limits.max_bytes {
                    if let Some(done) = settle(&pending) {
                        download.cancel();
                        done(Err(DownloadError::TooLarge));
                    }
                }
            }
        });
        download.connect_failed({
            let pending = pending.clone();
            move |_download, error| {
                if let Some(done) = settle(&pending) {
                    done(Err(DownloadError::Failed(error.to_string())));
                }
            }
        });
        download.connect_finished({
            let pending = pending.clone();
            move |download| {
                let status = download.response().map(|response| response.status_code()).unwrap_or_default();
                let result = match status {
                    200..=299 => std::fs::read(&pending.temporary).map_err(|err| DownloadError::Failed(err.to_string())),
                    _ => Err(DownloadError::Failed(format!("HTTP {status}"))),
                };
                if let Some(done) = settle(&pending) {
                    done(result);
                }
            }
        });
        // 超时:取消下载;回调在这里就发出,随后 failed 因回调已被取走而不会再发一次。
        let expiring = download.clone();
        let pending = pending.clone();
        glib::timeout_add_local_once(limits.timeout, move || {
            if let Some(done) = settle(&pending) {
                expiring.cancel();
                done(Err(DownloadError::TimedOut));
            }
        });
    }

    /// 宿主→前端:与 macOS/Android 同构的 window.postMessage(JSON.parse('…')) 注入。
    pub fn post_to_editor(&self, message: &HostMessage) {
        let json = serde_json::to_string(message).expect("HostMessage 序列化");
        self.run_script(&format!(
            "window.postMessage(JSON.parse('{}'), '*')",
            crate::bridge::escape_for_js_literal(&json)
        ));
    }
}
