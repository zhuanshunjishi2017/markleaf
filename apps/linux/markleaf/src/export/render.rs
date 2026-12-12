// 离屏渲染位:快照与打印都要求 WebView 已映射(在可见窗口里)。把 WebView 放进一个
// 1×1、overflow:hidden 的 GtkBox 里,窗口里看不到它。
// 渲染位里的视图不保证分到请求的宽度:Wayland 下窗口刚出现、主窗口没有别的重新布局时,
// 新加进来的视图会一直是 0×0(实测时有时无)。所以三条管线都不依赖视口宽度——PDF 的
// 分页由纸张设置决定,长图的文档宽度由样式强制,打印对话框自己排版。
use gtk::glib;
use gtk::prelude::*;
use webkit::prelude::*;

pub struct RenderBay {
    /// 嵌进窗口布局里的那个控件。
    slot: gtk::Box,
    /// 当前任务的容器:每个任务换一个新的 GtkFixed。往同一个 GtkFixed 里替换子控件时,
    /// 新 WebView 会沿用上一个视图的尺寸(或 0×0),页面就按旧宽度排版。
    fixed: std::cell::RefCell<Option<gtk::Fixed>>,
}

impl RenderBay {
    pub fn new() -> Self {
        let slot = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .width_request(1)
            .height_request(1)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .overflow(gtk::Overflow::Hidden)
            .can_focus(false)
            .build();
        Self { slot, fixed: std::cell::RefCell::new(None) }
    }

    /// 放进窗口布局里的那个控件(1×1)。
    pub fn widget(&self) -> &gtk::Box {
        &self.slot
    }

    /// 新建一个指定宽度(设备像素)的 WebView。先放进容器再提尺寸请求。
    /// 视图可能一直分不到这个宽度(见模块说明),加载前不要等它。
    pub fn spawn(&self, context: &webkit::WebContext, width_px: i32) -> webkit::WebView {
        self.release_current();
        let view = webkit::WebView::builder().web_context(context).can_focus(false).build();
        let fixed = gtk::Fixed::builder().overflow(gtk::Overflow::Hidden).build();
        fixed.put(&view, 0.0, 0.0);
        view.set_size_request(width_px.max(1), 1);
        self.slot.append(&fixed);
        fixed.queue_resize();
        *self.fixed.borrow_mut() = Some(fixed);
        view
    }

    fn release_current(&self) {
        if let Some(fixed) = self.fixed.borrow_mut().take() {
            self.slot.remove(&fixed);
        }
    }

    pub fn release(&self, view: &webkit::WebView) {
        let current = self.fixed.borrow().as_ref().and_then(|fixed| fixed.first_child());
        if current.as_ref() == Some(view.upcast_ref::<gtk::Widget>()) {
            self.release_current();
        }
    }
}

impl Default for RenderBay {
    fn default() -> Self {
        Self::new()
    }
}

/// 页面就绪:load 完成后等字体与图片(导出 HTML 里图片已是 data URI)和渲染后回调一次;
/// 给了期望视口宽度时,前 6 s 还要求页面的 `innerWidth` 等于它。
///
/// 必须在 `load_html` 之后、页面加载完成之前调用,且 base_uri 不能是 about:blank
/// (导出一律用 `markleaf://editor/`,字体等相对资源才能经 scheme handler 解析)。
/// 加载期间不能执行脚本:新建的 WebView 首次使用时还有一次 about:blank 初始加载,
/// 此时执行脚本会让后续加载停在 about:blank、脚本回调也不再返回。
/// 渲染位(1px 容器)里新视图可能一直是 0×0(见模块说明):PDF 的分页由纸张设置决定、
/// 长图的文档宽度由样式强制,两者都不依赖视口宽度。
pub fn when_page_settled(view: &webkit::WebView, expected_css_width: Option<u32>, on_settled: impl FnOnce() + 'static) {
    let on_settled: SettledCallback = std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(on_settled))));
    let state = std::cell::Cell::new(false);
    view.connect_load_changed(move |view, event| {
        // 新建 WebView 首次使用会先完成一次 about:blank 初始加载,那不是我们要等的内容。
        if event != webkit::LoadEvent::Finished || view.uri().as_deref() == Some("about:blank") || state.replace(true) {
            return;
        }
        inject_settle_script(view);
        poll_settled(view.clone(), 0, expected_css_width, on_settled.clone());
    });
}

fn inject_settle_script(view: &webkit::WebView) {
    const SCRIPT: &str = r#"(async () => {
      try {
        await document.fonts.ready;
        await Promise.all([...document.images].map((img) => img.complete ? null : new Promise((done) => {
          img.addEventListener('load', done, { once: true });
          img.addEventListener('error', done, { once: true });
        })));
      } catch (error) { /* 字体/图片等待失败不阻塞导出 */ }
      // 离屏视图只有 1px 高,动画帧可能一直不来:与一个短计时器赛跑。
      await Promise.race([
        new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
        new Promise((done) => setTimeout(done, 300)),
      ]);
      window.__markleafExportReady = true;
    })();
    // 脚本的求值结果要能回传:Promise / undefined 会让 WebKitGTK 报 "Unsupported result type"。
    true;"#;
    view.evaluate_javascript(SCRIPT, None, None, None::<&gtk::gio::Cancellable>, |result| {
        if let Err(err) = result {
            log::warn!("[export] 就绪脚本失败: {err}");
        }
    });
}

type Settled = Box<dyn FnOnce()>;
type SettledCallback = std::rc::Rc<std::cell::RefCell<Option<Settled>>>;

fn poll_settled(
    view: webkit::WebView,
    ticks: u32,
    expected_css_width: Option<u32>,
    on_settled: SettledCallback,
) {
    let next_view = view.clone();
    // 给了期望视口宽度时,前 60 拍(6 s)要求视口宽度也等于期望值;之后只看就绪标志。
    let width_guard = match expected_css_width {
        Some(width) if ticks < 60 => format!(" && Math.abs(innerWidth - {width}) < 1"),
        _ => String::new(),
    };
    let script = format!("window.__markleafExportReady === true{width_guard}");
    view.evaluate_javascript(&script, None, None, None::<&gtk::gio::Cancellable>, move |result| {
        let settled = matches!(&result, Ok(value) if value.to_boolean());
        let ticks = ticks + 1;
        if settled || ticks > 100 {
            if let Some(on_settled) = on_settled.borrow_mut().take() {
                on_settled();
            }
            return;
        }
        let callback = on_settled.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
            poll_settled(next_view, ticks, expected_css_width, callback);
        });
    });
}
