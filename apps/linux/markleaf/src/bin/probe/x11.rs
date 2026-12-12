// 探针在 X11 上直接用到的几个 C 函数,以及经 XTest 扩展做的合成指针输入。
//
// GTK 没有合成拖放的办法(GdkDrop 只能由真实的拖动产生),探针只能走 X 服务器的指针:
// 两个真实的 GTK 拖放端之间跑的是和桌面上一样的 XDND 协议。只在 X11 后端上有;
// Wayland 没有不经合成器的合成输入。
//
// 不给探针添依赖:C 函数按名字从进程里的库中查出来(GModule)。只用于探针。
use std::ffi::{c_char, c_void, CString};

use adw::prelude::*;
use gtk::glib::translate::ToGlibPtr;

/// GModule 与 Xlib Display 的不透明句柄:只进出下面的 C 函数,从不解引用。
/// 带一个字段是为了让它们的 FFI 布局有定义(空结构体没有)。
#[repr(C)]
struct GModule {
    _opaque: [u8; 0],
}

#[repr(C)]
struct XDisplay {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    fn g_module_open(file_name: *const c_char, flags: u32) -> *mut GModule;
    fn g_module_symbol(module: *mut GModule, symbol: *const c_char, symbol_ptr: *mut *mut c_void) -> i32;
}

// G_MODULE_BIND_LAZY:只解析符号,不把模块里所有符号都绑定上。
const BIND_LAZY: u32 = 1;

/// 从进程里的库里按名字取一个符号。库或符号不存在时返回 None。
///
/// 模块句柄有意不关:libXtst 平时没有被进程加载,是这里现加载的,关掉句柄它就被卸载,
/// 取到的函数地址随之悬空(调用即段错误)。句柄留着,库在进程存活期间一直在。
pub(super) fn lookup<T>(library: &str, symbol: &str) -> Option<T> {
    let library = CString::new(library).ok()?;
    let symbol = CString::new(symbol).ok()?;
    let (found, address) = unsafe {
        let module = g_module_open(library.as_ptr(), BIND_LAZY);
        if module.is_null() {
            return None;
        }
        let mut address: *mut c_void = std::ptr::null_mut();
        let found = g_module_symbol(module, symbol.as_ptr(), &mut address);
        (found != 0, address)
    };
    found.then(|| {
        // SAFETY: 调用方给出与符号匹配的函数类型。
        unsafe { std::mem::transmute_copy(&address) }
    })
}

/// GDK 的 X11 符号所在的库,按新旧两种 GTK 各试一次:GTK 4.20 起 GDK 并进了 libgtk-4,
/// 之前(基线 Ubuntu 24.04 的 4.14,CI 也是)在单独的 libgdk-4 里。
const GDK_LIBRARIES: [&str; 2] = ["libgdk-4.so.1", "libgtk-4.so.1"];

/// 同 [`lookup`],找不到时打印是哪一个符号,免得场景只报一句「拿不到」。
fn need<T>(libraries: &[&str], symbol: &str) -> Option<T> {
    let found = libraries.iter().find_map(|library| lookup(library, symbol));
    if found.is_none() {
        println!("[probe] {} 里都没有符号 {symbol}", libraries.join("、"));
    }
    found
}

type Motion = unsafe extern "C" fn(*mut XDisplay, i32, i32, i32, u64) -> i32;
type Button = unsafe extern "C" fn(*mut XDisplay, u32, i32, u64) -> i32;
type Flush = unsafe extern "C" fn(*mut XDisplay);
type SurfaceXid = unsafe extern "C" fn(*mut c_void) -> u64;
type TranslateCoordinates = unsafe extern "C" fn(*mut XDisplay, u64, u64, i32, i32, *mut i32, *mut i32, *mut u64) -> i32;
type RootWindow = unsafe extern "C" fn(*mut XDisplay) -> u64;

/// 一个 X 显示上的合成指针。
pub struct Pointer {
    display: *mut XDisplay,
    motion: Motion,
    button: Button,
    flush: Flush,
    surface_xid: SurfaceXid,
    translate: TranslateCoordinates,
    root_window: RootWindow,
}

impl Pointer {
    /// 取 `display` 的合成指针。不是 X11 后端,或者库里没有 XTest 时返回 None。
    pub fn open(display: &gtk::gdk::Display) -> Option<Self> {
        if display.type_().name() != "GdkX11Display" {
            return None;
        }
        let xdisplay: unsafe extern "C" fn(*mut c_void) -> *mut XDisplay =
            need(&GDK_LIBRARIES, "gdk_x11_display_get_xdisplay")?;
        let raw: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
        let raw = unsafe { xdisplay(raw.cast()) };
        if raw.is_null() {
            return None;
        }
        Some(Self {
            display: raw,
            motion: need(&["libXtst.so.6"], "XTestFakeMotionEvent")?,
            button: need(&["libXtst.so.6"], "XTestFakeButtonEvent")?,
            flush: need(&["libX11.so.6"], "XFlush")?,
            surface_xid: need(&GDK_LIBRARIES, "gdk_x11_surface_get_xid")?,
            translate: need(&["libX11.so.6"], "XTranslateCoordinates")?,
            root_window: need(&["libX11.so.6"], "XDefaultRootWindow")?,
        })
    }

    /// 把指针移到屏幕坐标 (x, y)。
    pub fn move_to(&self, x: i32, y: i32) {
        // SAFETY: display 来自 GDK,XTest 的调用方线程与 GDK 相同(主线程),调用时 GDK 没有在用它。
        unsafe {
            (self.motion)(self.display, -1, x, y, 0);
            (self.flush)(self.display);
        }
    }

    /// 按下(`press` 为真)或松开鼠标主键。
    pub fn main_button(&self, press: bool) {
        self.fake_button(1, press);
    }

    /// 按下(`press` 为真)或松开鼠标右键。
    pub fn secondary_button(&self, press: bool) {
        self.fake_button(3, press);
    }

    /// 用当前键盘映射按下并松开指定的 X11 keysym。
    pub fn tap_key(&self, keysym: u64) {
        let keycode: unsafe extern "C" fn(*mut XDisplay, u64) -> u8 =
            need(&["libX11.so.6"], "XKeysymToKeycode").expect("XKeysymToKeycode");
        let key: unsafe extern "C" fn(*mut XDisplay, u32, i32, u64) -> i32 =
            need(&["libXtst.so.6"], "XTestFakeKeyEvent").expect("XTestFakeKeyEvent");
        // SAFETY: 和合成鼠标事件一样，使用 GDK 主线程持有的显示连接。
        unsafe {
            let code = u32::from(keycode(self.display, keysym));
            assert_ne!(code, 0);
            key(self.display, code, 1, 0);
            key(self.display, code, 0, 0);
            (self.flush)(self.display);
        }
    }

    /// 按下或松开 X11 的 `button` 号(1 是主键,3 是右键)。
    fn fake_button(&self, button: u32, press: bool) {
        // SAFETY: 同上。
        unsafe {
            (self.button)(self.display, button, press as i32, 0);
            (self.flush)(self.display);
        }
    }

    /// `surface` 左上角的屏幕坐标。X11 上顶层窗口的位置只有问 X 服务器才知道:
    /// Xvfb 没有窗口管理器,GTK 4 也没有给出它的接口。
    fn surface_origin(&self, surface: &gtk::gdk::Surface) -> Option<(i32, i32)> {
        let raw: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
        // SAFETY: 同上;XTranslateCoordinates 把窗口内的 (0, 0) 换算到根窗口的坐标。
        let (x, y, ok) = unsafe {
            let window = (self.surface_xid)(raw.cast());
            let root = (self.root_window)(self.display);
            let mut x = 0i32;
            let mut y = 0i32;
            let mut child = 0u64;
            let ok = (self.translate)(self.display, window, root, 0, 0, &mut x, &mut y, &mut child);
            (x, y, ok == 1)
        };
        ok.then_some((x, y))
    }
}

/// 控件内坐标 (x, y) 对应的屏幕坐标(拖放的两端可能不在同一个顶层窗口里)。
pub fn root_point(pointer: &Pointer, widget: &gtk::Widget, x: f64, y: f64) -> Option<(i32, i32)> {
    let native = widget.native()?;
    let point = widget.compute_point(native.upcast_ref::<gtk::Widget>(), &graphene::Point::new(x as f32, y as f32))?;
    let (origin_x, origin_y) = pointer.surface_origin(&native.surface()?)?;
    let screen_x = f64::from(point.x()) + f64::from(origin_x);
    let screen_y = f64::from(point.y()) + f64::from(origin_y);
    Some((screen_x.round() as i32, screen_y.round() as i32))
}

/// 控件中心的屏幕坐标。
pub fn root_center(pointer: &Pointer, widget: &gtk::Widget) -> Option<(i32, i32)> {
    let x = f64::from(widget.width()) / 2.0;
    let y = f64::from(widget.height()) / 2.0;
    root_point(pointer, widget, x, y)
}
