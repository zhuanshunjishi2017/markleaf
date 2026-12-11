// 窗口置顶:GTK4 没有公开的 keep-above API。X11 下直接写 EWMH 的
// _NET_WM_STATE_ABOVE;Wayland 由合成器决定,不越过安全边界去改它的状态。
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
    fn g_module_symbol(module: *mut GModule, symbol: *const c_char, symbol_ptr: *mut *mut c_void) -> i32;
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
type SurfaceXid = unsafe extern "C" fn(*mut c_void) -> u64;
type InternAtom = unsafe extern "C" fn(*mut XDisplay, *const c_char, i32) -> u64;
type ChangeProperty = unsafe extern "C" fn(*mut XDisplay, u64, u64, u64, i32, i32, *const u8, i32) -> i32;
type DeleteProperty = unsafe extern "C" fn(*mut XDisplay, u64, u64) -> i32;
type Flush = unsafe extern "C" fn(*mut XDisplay) -> i32;

/// 设置置顶状态。X11 下返回是否写进了 EWMH 属性;Wayland 或尚未映射时返回 false。
pub fn set(window: &impl IsA<gtk::Window>, above: bool) -> bool {
    let Some(display) = gtk::gdk::Display::default() else { return false };
    if display.type_().name() != "GdkX11Display" {
        return false;
    }
    let Some(native) = window.as_ref().native() else {
        schedule_after_map(window.as_ref().downgrade(), above);
        return false;
    };
    let Some(surface) = native.surface() else {
        schedule_after_map(window.as_ref().downgrade(), above);
        return false;
    };
    write_x11_property(&display, &surface, above)
}

fn schedule_after_map(window: gtk::glib::WeakRef<gtk::Window>, above: bool) {
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
        if let Some(window) = window.upgrade() {
            set(&window, above);
        }
    });
}

fn write_x11_property(display: &gtk::gdk::Display, surface: &gtk::gdk::Surface, above: bool) -> bool {
    const GDK_LIBRARIES: [&str; 2] = ["libgdk-4.so.1", "libgtk-4.so.1"];
    let get_display = unsafe {
        GDK_LIBRARIES.iter().find_map(|library| lookup::<GetDisplay>(library, "gdk_x11_display_get_xdisplay"))
    };
    let surface_xid = unsafe {
        GDK_LIBRARIES.iter().find_map(|library| lookup::<SurfaceXid>(library, "gdk_x11_surface_get_xid"))
    };
    let (Some(get_display), Some(surface_xid)) = (get_display, surface_xid) else { return false };
    let intern = unsafe { lookup::<InternAtom>("libX11.so.6", "XInternAtom") };
    let change = unsafe { lookup::<ChangeProperty>("libX11.so.6", "XChangeProperty") };
    let delete = unsafe { lookup::<DeleteProperty>("libX11.so.6", "XDeleteProperty") };
    let flush = unsafe { lookup::<Flush>("libX11.so.6", "XFlush") };
    let (Some(intern), Some(change), Some(delete), Some(flush)) = (intern, change, delete, flush) else { return false };
    let name = CString::new("_NET_WM_STATE_ABOVE").expect("static atom name");
    let xa_atom = CString::new("ATOM").expect("static atom name");
    let raw_display: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
    let raw_surface: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
    // SAFETY: 两个 GDK 对象由 GTK 保活;Xlib 调用与 GDK 在同一主线程。
    unsafe {
        let xdisplay = get_display(raw_display.cast());
        if xdisplay.is_null() {
            return false;
        }
        let xid = surface_xid(raw_surface.cast());
        let atom = intern(xdisplay, name.as_ptr(), 0);
        if atom == 0 {
            return false;
        }
        if above {
            let state = [atom].map(u64::from);
            change(xdisplay, xid, atom, intern(xdisplay, xa_atom.as_ptr(), 0), 32, 0, state.as_ptr().cast(), 1);
        } else {
            delete(xdisplay, xid, atom);
        }
        flush(xdisplay);
    }
    true
}
