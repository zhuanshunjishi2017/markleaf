// X11 的置顶是 _NET_WM_STATE 集合中的一项。已映射窗口通过 ClientMessage
// 请求窗口管理器增删该项，直接写属性既不会置顶，也可能破坏最大化等其他状态。
use std::ffi::{c_long, c_ulong};
use std::sync::OnceLock;
// Xlib 符号从进程已加载的库里取,不给 Linux 宿主新增链接依赖。
use std::ffi::{c_char, c_void, CString};

use adw::prelude::*;
use gtk::glib::translate::ToGlibPtr;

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
    fn g_module_symbol(
        module: *mut GModule,
        symbol: *const c_char,
        symbol_ptr: *mut *mut c_void,
    ) -> i32;
}

const BIND_LAZY: u32 = 1;

/// 查找库符号。模块句柄有意保留到进程结束:取到的函数地址才一直有效。
unsafe fn lookup<T>(library: &str, symbol: &str) -> Option<T> {
    let library = CString::new(library).ok()?;
    let symbol = CString::new(symbol).ok()?;
    let module = unsafe { g_module_open(library.as_ptr(), BIND_LAZY) };
    if module.is_null() {
        return None;
    }
    let mut address: *mut c_void = std::ptr::null_mut();
    let found = unsafe { g_module_symbol(module, symbol.as_ptr(), &mut address) };
    (found != 0).then(|| {
        // SAFETY: 下面的函数类型与同名 C 符号一致。
        unsafe { std::mem::transmute_copy(&address) }
    })
}

type GetDisplay = unsafe extern "C" fn(*mut c_void) -> *mut XDisplay;
type Xid = c_ulong;
type SurfaceXid = unsafe extern "C" fn(*mut c_void) -> Xid;
type InternAtom = unsafe extern "C" fn(*mut XDisplay, *const c_char, i32) -> Xid;
type SendEvent = unsafe extern "C" fn(*mut XDisplay, Xid, i32, c_long, *mut XEvent) -> i32;
type Flush = unsafe extern "C" fn(*mut XDisplay) -> i32;
type GetScreen = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type Supports = unsafe extern "C" fn(*mut c_void, *const c_char) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct ClientMessage {
    kind: i32,
    serial: c_ulong,
    send_event: i32,
    display: *mut XDisplay,
    window: Xid,
    message_type: Xid,
    format: i32,
    data: [c_long; 5],
}

// Xlib defines XEvent as a union padded to 24 longs.
#[repr(C)]
union XEvent {
    message: ClientMessage,
    pad: [c_long; 24],
}

type Translate = unsafe extern "C" fn(*mut XDisplay, Xid, Xid, i32, i32, *mut i32, *mut i32, *mut Xid) -> i32;
type MoveWindow = unsafe extern "C" fn(*mut XDisplay, Xid, i32, i32) -> i32;

struct Api {
    translate: Translate,
    move_window: MoveWindow,
    display: GetDisplay,
    screen: GetScreen,
    supports: Supports,
    root: SurfaceXid,
    xid: SurfaceXid,
    intern: InternAtom,
    send: SendEvent,
    flush: Flush,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    // SAFETY: signatures match GDK X11 and Xlib; lookup keeps the modules loaded.
    API.get_or_init(|| unsafe {
        let gtk = "libgtk-4.so.1";
        let x = "libX11.so.6";
        Some(Api {
            display: lookup(gtk, "gdk_x11_display_get_xdisplay")?,
            screen: lookup(gtk, "gdk_x11_display_get_screen")?,
            supports: lookup(gtk, "gdk_x11_screen_supports_net_wm_hint")?,
            root: lookup(gtk, "gdk_x11_display_get_xrootwindow")?,
            xid: lookup(gtk, "gdk_x11_surface_get_xid")?,
            intern: lookup(x, "XInternAtom")?,
            send: lookup(x, "XSendEvent")?,
            translate: lookup(x, "XTranslateCoordinates")?,
            move_window: lookup(x, "XMoveWindow")?,
            flush: lookup(x, "XFlush")?,
        })
    })
    .as_ref()
}

pub fn supported(display: &gtk::gdk::Display) -> bool {
    if display.type_().name() != "GdkX11Display" {
        return false;
    }
    let Some(api) = api() else { return false };
    let raw: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
    // SAFETY: the X11 display owns the screen for the duration of this call.
    unsafe {
        let screen = (api.screen)(raw.cast());
        !screen.is_null() && (api.supports)(screen, c"_NET_WM_STATE_ABOVE".as_ptr()) != 0
    }
}

pub fn set(window: &impl IsA<gtk::Window>, above: bool) -> bool {
    let window = window.as_ref();
    if !window.is_mapped() {
        return false;
    }
    let Some(surface) = window.surface() else {
        return false;
    };
    let display = surface.display();
    if !supported(&display) {
        return false;
    }
    let Some(api) = api() else { return false };
    let raw: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
    let raw_surface: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
    // SAFETY: the surface belongs to this live X11 display on the GTK main thread.
    unsafe {
        let d = (api.display)(raw.cast());
        if d.is_null() {
            return false;
        }
        let root = (api.root)(raw.cast());
        let xid = (api.xid)(raw_surface.cast());
        let state = (api.intern)(d, c"_NET_WM_STATE".as_ptr(), 0);
        let atom = (api.intern)(d, c"_NET_WM_STATE_ABOVE".as_ptr(), 0);
        if root == 0 || xid == 0 || state == 0 || atom == 0 {
            return false;
        }
        let mut event = XEvent { pad: [0; 24] };
        event.message = ClientMessage {
            kind: 33, // ClientMessage
            serial: 0,
            send_event: 0,
            display: d,
            window: xid,
            message_type: state,
            format: 32,
            // REMOVE/ADD, property, unused property, source = normal application.
            data: [above.into(), atom as c_long, 0, 1, 0],
        };
        let mask = (1 << 19) | (1 << 20); // SubstructureNotifyMask | SubstructureRedirectMask
        let sent = (api.send)(d, root, 0, mask, &mut event);
        (api.flush)(d);
        sent != 0
    }
}

// 根窗口坐标使用物理像素，GTK 会话使用逻辑像素。定位不依赖置顶协议。
pub(super) fn origin(surface: &gtk::gdk::Surface, target: Option<(i32, i32)>) -> Option<(i32, i32)> {
    let display = surface.display();
    if display.type_().name() != "GdkX11Display" || surface.is_destroyed() {
        return None;
    }
    let api = api()?;
    let raw: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
    let raw_surface: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
    let scale = surface.scale_factor().max(1);
    // SAFETY: validated live X11 surface, on the GTK thread. All output pointers are local.
    unsafe {
        let d = (api.display)(raw.cast());
        let xid = (api.xid)(raw_surface.cast());
        if d.is_null() || xid == 0 {
            return None;
        }
        if let Some((x, y)) = target {
            (api.move_window)(d, xid, x.saturating_mul(scale), y.saturating_mul(scale));
            (api.flush)(d);
            return target;
        }
        let (mut x, mut y, mut child) = (0, 0, 0);
        let root = (api.root)(raw.cast());
        ((api.translate)(d, xid, root, 0, 0, &mut x, &mut y, &mut child) != 0)
            .then_some((x / scale, y / scale))
    }
}
