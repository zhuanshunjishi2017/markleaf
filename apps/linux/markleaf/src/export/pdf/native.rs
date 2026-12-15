// Keep Poppler optional so a missing runtime never prevents application startup.
use super::*;
use glib::translate::from_glib_full;
use std::{
    ffi::{CString, c_void},
    io,
    sync::OnceLock,
};
type Ptr = *mut c_void;
type OpenFn =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut *mut glib::ffi::GError) -> Ptr;
type PageFn = unsafe extern "C" fn(Ptr, i32) -> Ptr;
type CountFn = unsafe extern "C" fn(Ptr) -> i32;
type SizeFn = unsafe extern "C" fn(Ptr, *mut f64, *mut f64);
type RenderFn = unsafe extern "C" fn(Ptr, *mut cairo::ffi::cairo_t);

struct Api {
    open: OpenFn,
    page: PageFn,
    count: CountFn,
    size: SizeFn,
    render: RenderFn,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        // The module stays loaded for the lifetime of the registered GTypes.
        let lib = libc::dlopen(c"libpoppler-glib.so.8".as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return None;
        }
        macro_rules! symbol {
            ($signature:ty, $name:expr) => {{
                let p = libc::dlsym(lib, $name.as_ptr());
                if p.is_null() {
                    return None;
                }
                std::mem::transmute::<Ptr, $signature>(p)
            }};
        }
        Some(Api {
            open: symbol!(OpenFn, c"poppler_document_new_from_file"),
            page: symbol!(PageFn, c"poppler_document_get_page"),
            count: symbol!(CountFn, c"poppler_document_get_n_pages"),
            size: symbol!(SizeFn, c"poppler_page_get_size"),
            render: symbol!(RenderFn, c"poppler_page_render"),
        })
    })
    .as_ref()
}

pub fn available() -> bool {
    api().is_some()
}

pub fn png(file: &Path, number: i32) -> io::Result<Vec<u8>> {
    let api = api().ok_or_else(|| io::Error::other("Poppler unavailable"))?;
    let uri = CString::new(gio::File::for_path(file).uri().as_bytes())?;
    let invalid = || io::Error::other("Invalid PDF page");
    // Both constructors return owned GObjects. Keep them on this worker thread.
    unsafe {
        let doc = (api.open)(uri.as_ptr(), std::ptr::null(), std::ptr::null_mut());
        if doc.is_null() {
            return Err(invalid());
        }
        let _doc: glib::Object = from_glib_full(doc.cast());
        if number < 1 || number > (api.count)(doc) {
            return Err(invalid());
        }
        let page = (api.page)(doc, number - 1);
        if page.is_null() {
            return Err(invalid());
        }
        let _page: glib::Object = from_glib_full(page.cast());
        let (mut w, mut h) = (0., 0.);
        (api.size)(page, &mut w, &mut h);
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            return Err(invalid());
        }
        let scale = 1600. / w.max(h);
        let surface = cairo::ImageSurface::create(
            cairo::Format::Rgb24,
            (w * scale).ceil() as i32,
            (h * scale).ceil() as i32,
        )
        .map_err(io::Error::other)?;
        let ctx = cairo::Context::new(&surface).map_err(io::Error::other)?;
        ctx.set_source_rgb(1., 1., 1.);
        ctx.paint().map_err(io::Error::other)?;
        ctx.scale(scale, scale);
        (api.render)(page, ctx.to_raw_none());
        ctx.status().map_err(io::Error::other)?;
        let mut bytes = Vec::new();
        surface.write_to_png(&mut bytes).map_err(io::Error::other)?;
        Ok(bytes)
    }
}
