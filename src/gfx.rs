use std::ffi::c_void;
use std::mem::transmute;
use std::ptr;
use std::sync::OnceLock;

use windows::core::{s, w};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

const SMOOTHING_MODE_HIGH_QUALITY: i32 = 2;
const FILL_MODE_ALTERNATE: i32 = 0;
const LINEAR_GRADIENT_HORIZONTAL: i32 = 0;
const LINEAR_GRADIENT_VERTICAL: i32 = 1;
const WRAP_MODE_TILE_FLIP_XY: i32 = 3;
const LINE_CAP_ROUND: i32 = 2;

struct GdipApi {
    startup: unsafe extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32,
    shutdown: unsafe extern "system" fn(usize),
    create_from_hdc: unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32,
    delete_graphics: unsafe extern "system" fn(*mut c_void) -> i32,
    set_smoothing_mode: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    create_path: unsafe extern "system" fn(i32, *mut *mut c_void) -> i32,
    delete_path: unsafe extern "system" fn(*mut c_void) -> i32,
    add_path_arc: unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, f32, f32) -> i32,
    close_path_figure: unsafe extern "system" fn(*mut c_void) -> i32,
    create_solid_fill: unsafe extern "system" fn(u32, *mut *mut c_void) -> i32,
    create_line_brush:
        unsafe extern "system" fn(*const RectF, u32, u32, i32, i32, *mut *mut c_void) -> i32,
    delete_brush: unsafe extern "system" fn(*mut c_void) -> i32,
    create_pen1: unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32,
    set_pen_start_cap: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    set_pen_end_cap: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    delete_pen: unsafe extern "system" fn(*mut c_void) -> i32,
    fill_path: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
    draw_path: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
    fill_rect: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
    fill_ellipse: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
    draw_ellipse: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
    draw_line: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
}

static GDIP: OnceLock<Option<GdipApi>> = OnceLock::new();

fn api() -> Option<&'static GdipApi> {
    GDIP.get_or_init(|| unsafe {
        let Ok(hmod) = LoadLibraryW(w!("gdiplus.dll")) else {
            return None;
        };
        macro_rules! load {
            ($name:literal) => {
                transmute(GetProcAddress(hmod, s!($name))?)
            };
        }
        Some(GdipApi {
            startup: load!("GdiplusStartup"),
            shutdown: load!("GdiplusShutdown"),
            create_from_hdc: load!("GdipCreateFromHDC"),
            delete_graphics: load!("GdipDeleteGraphics"),
            set_smoothing_mode: load!("GdipSetSmoothingMode"),
            create_path: load!("GdipCreatePath"),
            delete_path: load!("GdipDeletePath"),
            add_path_arc: load!("GdipAddPathArc"),
            close_path_figure: load!("GdipClosePathFigure"),
            create_solid_fill: load!("GdipCreateSolidFill"),
            create_line_brush: load!("GdipCreateLineBrushFromRect"),
            delete_brush: load!("GdipDeleteBrush"),
            create_pen1: load!("GdipCreatePen1"),
            set_pen_start_cap: load!("GdipSetPenStartCap"),
            set_pen_end_cap: load!("GdipSetPenEndCap"),
            delete_pen: load!("GdipDeletePen"),
            fill_path: load!("GdipFillPath"),
            draw_path: load!("GdipDrawPath"),
            fill_rect: load!("GdipFillRectangle"),
            fill_ellipse: load!("GdipFillEllipse"),
            draw_ellipse: load!("GdipDrawEllipse"),
            draw_line: load!("GdipDrawLine"),
        })
    })
    .as_ref()
}

pub struct GdiPlusGuard {
    token: usize,
}

impl GdiPlusGuard {
    pub fn init() -> Self {
        let mut token = 0usize;
        if let Some(a) = api() {
            let input = GdiplusStartupInput {
                gdiplus_version: 1,
                debug_event_callback: ptr::null(),
                suppress_background_thread: 0,
                suppress_external_codecs: 0,
            };
            unsafe {
                let _ = (a.startup)(&mut token, &input, ptr::null_mut());
            }
        }
        Self { token }
    }
}

impl Drop for GdiPlusGuard {
    fn drop(&mut self) {
        if self.token != 0 {
            if let Some(a) = api() {
                unsafe {
                    (a.shutdown)(self.token);
                }
            }
        }
    }
}

pub struct Canvas {
    g: *mut c_void,
    a: &'static GdipApi,
}

impl Canvas {
    pub fn from_hdc(hdc: HDC) -> Option<Self> {
        let a = api()?;
        let mut g = ptr::null_mut();
        unsafe {
            if (a.create_from_hdc)(hdc, &mut g) == 0 && !g.is_null() {
                let _ = (a.set_smoothing_mode)(g, SMOOTHING_MODE_HIGH_QUALITY);
                return Some(Self { g, a });
            }
        }
        None
    }

    pub fn fill_linear_gradient_rect(&self, r: RectF, c1: u32, c2: u32, horizontal: bool) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let mut brush = ptr::null_mut();
        let mode = if horizontal {
            LINEAR_GRADIENT_HORIZONTAL
        } else {
            LINEAR_GRADIENT_VERTICAL
        };
        unsafe {
            if (self.a.create_line_brush)(&r, c1, c2, mode, WRAP_MODE_TILE_FLIP_XY, &mut brush) == 0
                && !brush.is_null()
            {
                let _ = (self.a.fill_rect)(self.g, brush, r.x, r.y, r.w, r.h);
                let _ = (self.a.delete_brush)(brush);
            }
        }
    }

    pub fn fill_rounded_rect(
        &self,
        r: RectF,
        radius: f32,
        fill_argb: u32,
        border_argb: Option<(u32, f32)>,
    ) {
        if r.w <= 0.5 || r.h <= 0.5 {
            return;
        }
        let path = create_rounded_path(self.a, r, radius);
        if path.is_null() {
            return;
        }
        unsafe {
            let mut brush = ptr::null_mut();
            if (self.a.create_solid_fill)(fill_argb, &mut brush) == 0 && !brush.is_null() {
                let _ = (self.a.fill_path)(self.g, brush, path);
                let _ = (self.a.delete_brush)(brush);
            }
            if let Some((b_col, b_w)) = border_argb {
                let mut pen = ptr::null_mut();
                if (self.a.create_pen1)(b_col, b_w, 2, &mut pen) == 0 && !pen.is_null() {
                    let _ = (self.a.draw_path)(self.g, pen, path);
                    let _ = (self.a.delete_pen)(pen);
                }
            }
            let _ = (self.a.delete_path)(path);
        }
    }

    pub fn fill_circle(&self, x: f32, y: f32, d: f32, argb: u32) {
        unsafe {
            let mut brush = ptr::null_mut();
            if (self.a.create_solid_fill)(argb, &mut brush) == 0 && !brush.is_null() {
                let _ = (self.a.fill_ellipse)(self.g, brush, x, y, d, d);
                let _ = (self.a.delete_brush)(brush);
            }
        }
    }

    pub fn stroke_circle(&self, x: f32, y: f32, d: f32, argb: u32, width: f32) {
        unsafe {
            let mut pen = ptr::null_mut();
            if (self.a.create_pen1)(argb, width, 2, &mut pen) == 0 && !pen.is_null() {
                let _ = (self.a.draw_ellipse)(self.g, pen, x, y, d, d);
                let _ = (self.a.delete_pen)(pen);
            }
        }
    }

    pub fn draw_line_round(&self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32) {
        unsafe {
            let mut pen = ptr::null_mut();
            if (self.a.create_pen1)(argb, width, 2, &mut pen) == 0 && !pen.is_null() {
                let _ = (self.a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
                let _ = (self.a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
                let _ = (self.a.draw_line)(self.g, pen, x1, y1, x2, y2);
                let _ = (self.a.delete_pen)(pen);
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if !self.g.is_null() {
            unsafe {
                let _ = (self.a.delete_graphics)(self.g);
            }
        }
    }
}

fn create_rounded_path(a: &GdipApi, r: RectF, radius: f32) -> *mut c_void {
    let mut path = ptr::null_mut();
    let d = (radius * 2.0).min(r.w).min(r.h).max(1.0);
    unsafe {
        if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) != 0 || path.is_null() {
            return ptr::null_mut();
        }
        let _ = (a.add_path_arc)(path, r.x, r.y, d, d, 180.0, 90.0);
        let _ = (a.add_path_arc)(path, r.x + r.w - d, r.y, d, d, 270.0, 90.0);
        let _ = (a.add_path_arc)(path, r.x + r.w - d, r.y + r.h - d, d, d, 0.0, 90.0);
        let _ = (a.add_path_arc)(path, r.x, r.y + r.h - d, d, d, 90.0, 90.0);
        let _ = (a.close_path_figure)(path);
    }
    path
}
