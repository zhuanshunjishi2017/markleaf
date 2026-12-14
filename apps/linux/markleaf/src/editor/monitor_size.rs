// Mutter 的虚拟输出可能同时报告 0 mm 宽和高。WebKitGTK 2.52.6 在这种
// 输出上加载了 DOM，但视口会一直是 0×0。GdkMonitor 的物理尺寸是只读的，
// WebKit 自己读取这两个 C 接口，因此只在宿主进程内为缺失值提供回退。
// 不修改显示器配置、GTK 缩放或子进程的环境。
use std::ffi::c_int;
use std::sync::OnceLock;

use gdk::ffi::{GdkMonitor, GdkRectangle};

type Measure = unsafe extern "C" fn(*mut GdkMonitor) -> c_int;

fn millimeters(reported: i32, logical_pixels: impl FnOnce() -> i32) -> i32 {
    if reported > 0 {
        return reported;
    }
    // 以 96 个逻辑像素/英寸估算。屏幕刚接入、尚无几何数据时也不能除以零。
    (f64::from(logical_pixels()) * 25.4 / 96.0).round().max(1.0) as i32
}

macro_rules! monitor_dimension {
    ($getter:ident, $axis:ident) => {
        #[no_mangle]
        unsafe extern "C" fn $getter(monitor: *mut GdkMonitor) -> c_int {
            static ORIGINAL: OnceLock<Option<Measure>> = OnceLock::new();
            let original = ORIGINAL.get_or_init(|| {
                // SAFETY: RTLD_NEXT skips this executable. GTK is linked for the
                // process lifetime and both GDK getters have the Measure ABI.
                let ptr = unsafe {
                    libc::dlsym(libc::RTLD_NEXT, concat!(stringify!($getter), "\0").as_ptr().cast())
                };
                if ptr.is_null() {
                    None
                } else {
                    Some(unsafe { std::mem::transmute::<*mut libc::c_void, Measure>(ptr) })
                }
            });
            if monitor.is_null() {
                return 0;
            }
            // SAFETY: the caller supplies the live monitor required by GDK.
            let reported = original.map_or(0, |get| unsafe { get(monitor) });
            millimeters(reported, || {
                let mut rect = GdkRectangle { x: 0, y: 0, width: 0, height: 0 };
                unsafe { gdk::ffi::gdk_monitor_get_geometry(monitor, &mut rect) };
                rect.$axis
            })
        }
    };
}

monitor_dimension!(gdk_monitor_get_width_mm, width);
monitor_dimension!(gdk_monitor_get_height_mm, height);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_real_measurements_and_estimate_missing_axes() {
        assert_eq!(millimeters(344, || unreachable!()), 344);
        assert_eq!(millimeters(0, || 1600), 423);
        assert_eq!(millimeters(-1, || 1100), 291);
        assert_eq!(millimeters(0, || 0), 1);
    }
}
