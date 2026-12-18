use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect, SelectObject, SetBkMode,
    SetTextColor, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, GetClientRect, GetWindowTextLengthW,
    GetWindowTextW, KillTimer, MoveWindow, PostQuitMessage, SendMessageW, SetTimer,
    SetWindowLongPtrW, SetWindowTextW, SystemParametersInfoW, ES_AUTOHSCROLL, GWL_WNDPROC,
    MINMAXINFO, SPI_GETCLIENTAREAANIMATION, WM_APP, WM_CHAR, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDPROC,
    WS_CHILD, WS_VISIBLE,
};

use crate::config::{Config, SETTINGS_PAGE_URL, START_PAGE_URL, WATCH_PAGE_URL};
use crate::gfx::{Canvas, RectF};
use crate::memory::{self, MemoryStats};
use crate::tab::{BrowserTab, TabPowerState};
use crate::theme::{resolve_theme, ThemePalette, CUSTOM_THEME_INDEX, THEMES};
use crate::zapret::{self, ZapretScope};

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::WindowsAndMessaging::{
    IsZoomed, PostMessageW, BS_OWNERDRAW, HMENU, HTCAPTION, HTCLIENT, HTTOP, NCCALCSIZE_PARAMS,
    SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WINDOW_STYLE, WM_COMMAND, WM_DRAWITEM,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_SYSCOMMAND,
};

use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GetWindowPlacement, SetWindowLongW, SetWindowPlacement, SetWindowPos,
    ShowWindow, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_RESTORE, SW_SHOWNA, WINDOWPLACEMENT, WS_THICKFRAME,
};

pub const MSG_FULLSCREEN: u32 = WM_APP + 2;
pub const MSG_ZAPRET_CHANGED: u32 = WM_APP + 3;
const CAPTION_ID: usize = 401;
const CAPTION_WIDTH: i32 = 31;
const FIRST_TAB_X: i32 = 104;
pub const TAB_BAR_H: i32 = 44;
pub const NAV_BAR_H: i32 = 48;
pub const CHROME_H: i32 = TAB_BAR_H + NAV_BAR_H;

pub const TIMER_RAM_GUARD: usize = 1;
pub const TIMER_ANIM: usize = 3;
pub const MSG_SHORTCUT: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavBtnKind {
    Back,
    Forward,
    Reload,
    Home,
    Theme,
    WatchParty,
    Settings,
    AdBlock,
    LiteMode,
    TrimRam,
}

#[derive(Clone, Copy)]
struct NavBtnRect {
    kind: NavBtnKind,
    rect: RECT,
}

pub struct AppState {
    pub hwnd: HWND,
    pub url_edit: HWND,
    caption_buttons: [HWND; 3],
    toolbar_width: i32,
    restore_window: Option<(WINDOWPLACEMENT, i32)>,
    pub app_dir: PathBuf,
    pub config: Config,
    pub env: Option<ICoreWebView2Environment>,
    pub browser_pid: Cell<u32>,
    pub adblock_enabled: Rc<Cell<bool>>,
    pub lite_enabled: Rc<Cell<bool>>,

    pub tabs: Vec<BrowserTab>,
    pub active_index: usize,
    pub next_tab_id: u64,

    pub last_stats: MemoryStats,
    pub last_auto_trim: Instant,

    // Тема + плавная анимация перехода тем
    pub theme_index: usize,
    theme_from: ThemePalette,
    theme_to: ThemePalette,
    theme_t: f32,

    // Анимации 60 FPS
    history_buttons: Cell<(bool, bool)>,
    anim_running: bool,
    last_frame: Instant,
    animate: bool,
    tracking_mouse: bool,
    url_focused: bool,
    url_focus_t: f32,
    ram_ratio_anim: f32,
    new_tab_hover_t: f32,
    tab_hover_t: Vec<f32>,
    nav_hover_t: [f32; 10],

    // Layout кэш
    tab_rects: Vec<RECT>,
    close_rects: Vec<RECT>,
    new_tab_rect: RECT,
    nav_btns: Vec<NavBtnRect>,
    url_pill_rect: RECT,
    ram_pill_rect: RECT,

    hover_tab: Option<usize>,
    hover_close: Option<usize>,
    hover_new_tab: bool,
    hover_nav: Option<NavBtnKind>,

    // Кэшированные GDI-объекты
    font_ui: HFONT,
    font_bold: HFONT,
    font_mono: HFONT,
    font_icons: HFONT,
    brush_input: HBRUSH,
}

thread_local! {
    pub static APP_STATE: RefCell<Option<Rc<RefCell<AppState>>>> = const { RefCell::new(None) };
    static ORIG_EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
}

fn nav_idx(kind: NavBtnKind) -> usize {
    match kind {
        NavBtnKind::Back => 0,
        NavBtnKind::Forward => 1,
        NavBtnKind::Reload => 2,
        NavBtnKind::Home => 3,
        NavBtnKind::Theme => 4,
        NavBtnKind::WatchParty => 5,
        NavBtnKind::Settings => 6,
        NavBtnKind::AdBlock => 7,
        NavBtnKind::LiteMode => 8,
        NavBtnKind::TrimRam => 9,
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

impl AppState {
    pub fn new(hwnd: HWND, app_dir: PathBuf, config: Config) -> Self {
        let theme_index = if config.theme_index == CUSTOM_THEME_INDEX {
            CUSTOM_THEME_INDEX
        } else {
            config.theme_index % THEMES.len()
        };
        let pal = resolve_theme(
            theme_index,
            &config.custom_color1,
            &config.custom_color2,
            config.custom_dark,
        );

        let font_ui = create_font("Segoe UI", -14, FW_NORMAL.0 as i32);
        let font_bold = create_font("Segoe UI", -14, FW_SEMIBOLD.0 as i32);
        let font_mono = create_font("Consolas", -13, FW_BOLD.0 as i32);
        let font_icons = create_font("Segoe MDL2 Assets", -15, FW_NORMAL.0 as i32);
        let brush_input = unsafe { CreateSolidBrush(pal.bg_input.colorref()) };

        let url_edit = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                168,
                TAB_BAR_H + 14,
                400,
                20,
                hwnd,
                None,
                None,
                None,
            )
            .unwrap_or(HWND::default())
        };

        unsafe {
            SendMessageW(url_edit, WM_SETFONT, WPARAM(font_ui.0 as usize), LPARAM(1));
            SendMessageW(
                url_edit,
                EM_SETCUEBANNER,
                WPARAM(1),
                LPARAM(w!("Поиск или адрес сайта").0 as isize),
            );
            let prev =
                SetWindowLongPtrW(url_edit, GWL_WNDPROC, url_edit_proc as *const () as isize);
            ORIG_EDIT_PROC.with(|c| {
                c.set(std::mem::transmute::<isize, WNDPROC>(prev));
            });
        }

        let labels = [
            w!("Свернуть"),
            w!("Развернуть или восстановить"),
            w!("Закрыть"),
        ];
        let caption_buttons = std::array::from_fn(|i| unsafe {
            let button = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                labels[i],
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                CAPTION_WIDTH,
                32,
                hwnd,
                HMENU((CAPTION_ID + i) as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            if !button.is_invalid() {
                let _ =
                    windows::Win32::UI::Shell::SetWindowSubclass(button, Some(caption_proc), 1, 0);
            }
            button
        });
        let adblock_enabled = Rc::new(Cell::new(config.adblock_enabled));
        let lite_enabled = Rc::new(Cell::new(config.lite_mode_enabled));

        let st = Self {
            hwnd,
            url_edit,
            caption_buttons,
            toolbar_width: -1,
            restore_window: None,
            app_dir,
            config,
            env: None,
            browser_pid: Cell::new(0),
            adblock_enabled,
            lite_enabled,
            tabs: Vec::new(),
            active_index: 0,
            next_tab_id: 1,
            last_stats: MemoryStats::default(),
            last_auto_trim: Instant::now(),
            theme_index,
            theme_from: pal,
            theme_to: pal,
            theme_t: 1.0,
            history_buttons: Cell::new((false, false)),
            anim_running: false,
            last_frame: Instant::now(),
            animate: animations_enabled(),
            tracking_mouse: false,
            url_focused: false,
            url_focus_t: 0.0,
            ram_ratio_anim: 0.0,
            new_tab_hover_t: 0.0,
            tab_hover_t: Vec::new(),
            nav_hover_t: [0.0; 10],
            tab_rects: Vec::new(),
            close_rects: Vec::new(),
            new_tab_rect: RECT::default(),
            nav_btns: Vec::new(),
            url_pill_rect: RECT::default(),
            ram_pill_rect: RECT::default(),
            hover_tab: None,
            hover_close: None,
            hover_new_tab: false,
            hover_nav: None,
            font_ui,
            font_bold,
            font_mono,
            font_icons,
            brush_input,
        };
        st.apply_window_theme(pal);
        st
    }

    pub fn current_palette(&self) -> ThemePalette {
        if self.theme_t >= 0.999 {
            self.theme_to
        } else {
            ThemePalette::lerp(self.theme_from, self.theme_to, ease_out_cubic(self.theme_t))
        }
    }

    fn apply_window_theme(&self, palette: ThemePalette) {
        unsafe {
            let dark: i32 = if palette.is_dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                size_of::<i32>() as u32,
            );
            let caption = palette.bg_toolbar.colorref();
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR,
                &caption as *const COLORREF as *const _,
                size_of::<COLORREF>() as u32,
            );
        }
    }

    fn refresh_input_brush(&mut self) {
        let pal = self.current_palette();
        unsafe {
            let _ = DeleteObject(self.brush_input);
            self.brush_input = CreateSolidBrush(pal.bg_input.colorref());
            let _ = InvalidateRect(self.url_edit, None, true);
        }
    }

    pub fn cycle_theme(&mut self) {
        let total = THEMES.len() + 1;
        self.select_theme((self.theme_index + 1) % total);
    }

    fn select_theme(&mut self, index: usize) {
        self.theme_from = self.current_palette();
        self.theme_index = if index == CUSTOM_THEME_INDEX {
            CUSTOM_THEME_INDEX
        } else {
            index % THEMES.len()
        };
        self.theme_to = resolve_theme(
            self.theme_index,
            &self.config.custom_color1,
            &self.config.custom_color2,
            self.config.custom_dark,
        );
        self.theme_t = 0.0;

        self.apply_window_theme(self.theme_to);
        self.config
            .save_theme_index(&self.app_dir, self.theme_index);
        self.sync_startpage_theme();
        self.ensure_anim_running();
    }

    pub fn sync_startpage_theme(&self) {
        let script = self.theme_to.startpage_sync_script();
        for tab in &self.tabs {
            if tab
                .url
                .to_ascii_lowercase()
                .starts_with("https://optic.local/")
            {
                tab.execute_script(&script);
            }
        }
    }

    pub fn open_settings_tab(state_rc: &Rc<RefCell<AppState>>) {
        let existing = {
            let st = state_rc.borrow();
            st.tabs
                .iter()
                .position(|t| t.url.eq_ignore_ascii_case(SETTINGS_PAGE_URL))
        };
        if let Some(idx) = existing {
            Self::activate_tab(state_rc, idx);
        } else {
            Self::open_new_tab(state_rc, SETTINGS_PAGE_URL.to_string(), true);
        }
    }

    pub fn open_watch_tab(state_rc: &Rc<RefCell<AppState>>) {
        let existing = {
            let st = state_rc.borrow();
            st.tabs
                .iter()
                .position(|t| t.url.to_ascii_lowercase().starts_with(WATCH_PAGE_URL))
        };
        if let Some(idx) = existing {
            Self::activate_tab(state_rc, idx);
        } else {
            Self::open_new_tab(state_rc, WATCH_PAGE_URL.to_string(), true);
        }
    }

    pub fn push_settings_state(&self) {
        let installed = zapret::is_installed(&self.app_dir);
        let scope = ZapretScope::from_str(&self.config.zapret_scope);
        let running = match scope {
            ZapretScope::BrowserOnly => {
                crate::dpi_proxy::DPI_ENABLED.load(std::sync::atomic::Ordering::Relaxed)
            }
            ZapretScope::SystemWinDivert => zapret::is_winws_running(),
        };
        let downloading = zapret::DOWNLOADING.load(std::sync::atomic::Ordering::SeqCst);
        let busy = zapret::SYSTEM_BUSY.load(std::sync::atomic::Ordering::SeqCst);
        let profile = zapret::profile_by_id(&self.config.zapret_profile);
        let prof = self.config.performance_profile();
        let script = format!(
            "if (window.__opticSettingsUpdate) {{ window.__opticSettingsUpdate({{ \
                zapretEnabled: {}, zapretProfile: '{}', zapretProfileLabel: '{}', \
                zapretScope: '{}', zapretInstalled: {}, \
                zapretRunning: {}, zapretDownloading: {}, zapretBusy: {}, \
                adblockEnabled: {}, liteEnabled: {}, \
                ramBudgetMb: {}, themeIndex: {}, \
                customColor1: '{}', customColor2: '{}', customDark: {}, \
                perfTier: '{}', perfRenderers: {}, perfV8Mb: {}, perfCacheMb: {}, \
                perfSuspendSec: {}, perfBfCache: {} \
            }}); }}",
            if self.config.zapret_enabled { "true" } else { "false" },
            profile.id,
            profile.label,
            scope.as_str(),
            if installed { "true" } else { "false" },
            if running { "true" } else { "false" },
            if downloading { "true" } else { "false" },
            if busy { "true" } else { "false" },
            if self.adblock_enabled.get() { "true" } else { "false" },
            if self.lite_enabled.get() { "true" } else { "false" },
            self.config.max_ram_budget_mb,
            self.theme_index,
            self.config.custom_color1,
            self.config.custom_color2,
            if self.config.custom_dark { "true" } else { "false" },
            prof.tier_name,
            prof.renderer_process_limit,
            prof.v8_max_old_space_mb,
            prof.disk_cache_mb,
            prof.suspend_after_sec,
            if prof.enable_bfcache { "true" } else { "false" }
        );
        for tab in &self.tabs {
            if tab
                .url
                .to_ascii_lowercase()
                .starts_with("https://optic.local/settings.html")
            {
                tab.execute_script(&script);
            }
        }
    }

    pub fn apply_current_zapret_state(&self) {
        let scope = ZapretScope::from_str(&self.config.zapret_scope);
        let prof_id = zapret::profile_by_id(&self.config.zapret_profile).id;
        match scope {
            ZapretScope::BrowserOnly => {
                zapret::stop_winws_async(self.hwnd, MSG_ZAPRET_CHANGED);
                zapret::apply_browser_proxy(self.config.zapret_enabled, prof_id);
            }
            ZapretScope::SystemWinDivert => {
                zapret::apply_browser_proxy(false, prof_id);
                if self.config.zapret_enabled {
                    zapret::start_winws_async(
                        self.app_dir.clone(),
                        prof_id.to_string(),
                        self.hwnd,
                        MSG_ZAPRET_CHANGED,
                    );
                } else {
                    zapret::stop_winws_async(self.hwnd, MSG_ZAPRET_CHANGED);
                }
            }
        }
    }

    pub fn handle_web_message(&mut self, msg: &str) {
        if msg == "settings:get" {
            self.push_settings_state();
            return;
        }
        if msg == "zapret:enable" {
            self.config.zapret_enabled = true;
            self.config.save_key(&self.app_dir, "ZapretEnabled", "true");
            self.apply_current_zapret_state();
            self.invalidate_chrome();
            self.push_settings_state();
            return;
        }
        if msg == "zapret:disable" {
            self.config.zapret_enabled = false;
            self.config
                .save_key(&self.app_dir, "ZapretEnabled", "false");
            self.apply_current_zapret_state();
            self.invalidate_chrome();
            self.push_settings_state();
            return;
        }
        if msg == "zapret:restart" {
            self.config.zapret_enabled = true;
            self.config.save_key(&self.app_dir, "ZapretEnabled", "true");
            self.apply_current_zapret_state();
            self.invalidate_chrome();
            self.push_settings_state();
            return;
        }
        if msg == "zapret:download" {
            zapret::start_download(self.app_dir.clone(), self.hwnd, MSG_ZAPRET_CHANGED);
            self.push_settings_state();
            return;
        }
        if let Some(sc) = msg.strip_prefix("zapret:scope:") {
            let scope = ZapretScope::from_str(sc);
            self.config.zapret_scope = scope.as_str().to_string();
            self.config
                .save_key(&self.app_dir, "ZapretScope", scope.as_str());
            self.apply_current_zapret_state();
            self.push_settings_state();
            return;
        }
        if let Some(p) = msg.strip_prefix("zapret:profile:") {
            let prof = zapret::profile_by_id(p);
            self.config.zapret_profile = prof.id.to_string();
            self.config
                .save_key(&self.app_dir, "ZapretProfile", prof.id);
            if self.config.zapret_enabled {
                self.apply_current_zapret_state();
            }
            self.push_settings_state();
            return;
        }
        if let Some(idx_str) = msg.strip_prefix("theme:select:") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                self.select_theme(idx);
                self.push_settings_state();
            }
            return;
        }
        if let Some(rest) = msg.strip_prefix("theme:custom:") {
            let mut parts = rest.split(':');
            if let (Some(c1), Some(c2), Some(dk)) = (parts.next(), parts.next(), parts.next()) {
                self.config.custom_color1 = c1.to_string();
                self.config.custom_color2 = c2.to_string();
                self.config.custom_dark = dk == "1" || dk.eq_ignore_ascii_case("true");
                self.config.save_key(&self.app_dir, "CustomColor1", c1);
                self.config.save_key(&self.app_dir, "CustomColor2", c2);
                self.config.save_key(
                    &self.app_dir,
                    "CustomDark",
                    if self.config.custom_dark { "true" } else { "false" },
                );
                self.select_theme(CUSTOM_THEME_INDEX);
                self.push_settings_state();
            }
            return;
        }
        if let Some(mb_str) = msg.strip_prefix("ram:budget:") {
            if let Ok(mb) = mb_str.parse::<u32>() {
                let clamped = mb.clamp(100, 4000);
                self.config.max_ram_budget_mb = clamped;
                self.config.sync_from_budget();
                let p = self.config.performance_profile();
                self.config
                    .save_key(&self.app_dir, "MaxRamBudgetMb", &clamped.to_string());
                self.config.save_key(
                    &self.app_dir,
                    "RendererProcessLimit",
                    &p.renderer_process_limit.to_string(),
                );
                self.config.save_key(
                    &self.app_dir,
                    "V8MaxOldSpaceMb",
                    &p.v8_max_old_space_mb.to_string(),
                );
                self.config.save_key(
                    &self.app_dir,
                    "SuspendAfterSeconds",
                    &p.suspend_after_sec.to_string(),
                );
                self.config.save_key(
                    &self.app_dir,
                    "DiscardAfterSeconds",
                    &p.discard_after_sec.to_string(),
                );
                if let Some(active_tab) = self.tabs.get(self.active_index) {
                    active_tab.set_memory_target(
                        p.active_normal_memory || crate::config::is_media_url(&active_tab.url),
                    );
                }
                self.run_ram_guard(false);
                self.invalidate_chrome();
                self.push_settings_state();
            }
            return;
        }
        if let Some(v) = msg.strip_prefix("adblock:set:") {
            let on = v == "1";
            self.adblock_enabled.set(on);
            self.config.save_key(
                &self.app_dir,
                "AdBlockEnabledByDefault",
                if on { "true" } else { "false" },
            );
            self.invalidate_chrome();
            self.push_settings_state();
            return;
        }
        if let Some(v) = msg.strip_prefix("lite:set:") {
            let on = v == "1";
            self.lite_enabled.set(on);
            self.config.save_key(
                &self.app_dir,
                "LiteModeEnabledByDefault",
                if on { "true" } else { "false" },
            );
            self.invalidate_chrome();
            self.push_settings_state();
            return;
        }
        if msg == "ram:trim" {
            self.run_ram_guard(true);
            self.push_settings_state();
        }
    }

    pub fn ensure_anim_running(&mut self) {
        if !self.animate {
            self.step_animations();
            return;
        }
        if !self.anim_running {
            self.anim_running = true;
            self.last_frame = Instant::now();
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_ANIM, 16, None);
            }
        }
    }

    pub fn step_animations(&mut self) {
        let mut active = false;
        let animate = self.animate;
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        let step = |rate: f32| {
            if animate {
                1.0 - (-rate * elapsed).exp()
            } else {
                1.0
            }
        };
        let hover_step = step(18.0);

        // 1. Плавный кроссфейд темы (~280 мс)
        if self.theme_t < 1.0 {
            self.theme_t = (self.theme_t + if animate { elapsed / 0.30 } else { 1.0 }).min(1.0);
            self.refresh_input_brush();
            for button in self.caption_buttons {
                let _ = unsafe { InvalidateRect(button, None, false) };
            }
            active = true;
        }

        // 3. Плавный фокус адресной строки
        let target_focus = if self.url_focused { 1.0 } else { 0.0 };
        if (self.url_focus_t - target_focus).abs() > 0.02 {
            self.url_focus_t += (target_focus - self.url_focus_t) * step(15.0);
            active = true;
        } else {
            self.url_focus_t = target_focus;
        }

        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let target = if index == self.active_index { 1.0 } else { 0.0 };
            let delta = target - tab.selection;
            if animate && delta.abs() > 0.012 {
                tab.selection += delta * step(26.0);
                active = true;
            } else {
                tab.selection = target;
            }
        }

        // 4. Плавный hover на вкладках
        if self.tab_hover_t.len() != self.tabs.len() {
            self.tab_hover_t.resize(self.tabs.len(), 0.0);
        }
        for i in 0..self.tab_hover_t.len() {
            let tgt = if self.hover_tab == Some(i) { 1.0 } else { 0.0 };
            if (self.tab_hover_t[i] - tgt).abs() > 0.02 {
                self.tab_hover_t[i] += (tgt - self.tab_hover_t[i]) * hover_step;
                active = true;
            } else {
                self.tab_hover_t[i] = tgt;
            }
        }

        // 5. Плавный hover на кнопке "+"
        let nt_tgt = if self.hover_new_tab { 1.0 } else { 0.0 };
        if (self.new_tab_hover_t - nt_tgt).abs() > 0.02 {
            self.new_tab_hover_t += (nt_tgt - self.new_tab_hover_t) * hover_step;
            active = true;
        } else {
            self.new_tab_hover_t = nt_tgt;
        }

        // 6. Плавный hover на кнопках тулбара
        for i in 0..self.nav_hover_t.len() {
            let tgt = if self.hover_nav.map(nav_idx) == Some(i) {
                1.0
            } else {
                0.0
            };
            if (self.nav_hover_t[i] - tgt).abs() > 0.02 {
                self.nav_hover_t[i] += (tgt - self.nav_hover_t[i]) * hover_step;
                active = true;
            } else {
                self.nav_hover_t[i] = tgt;
            }
        }

        // 7. Плавная полоска заполнения RAM
        let target_ram = (self.last_stats.total_mb() as f32
            / (self.config.max_ram_budget_mb.max(1) as f32))
            .clamp(0.0, 1.0);
        if (self.ram_ratio_anim - target_ram).abs() > 0.005 {
            self.ram_ratio_anim += (target_ram - self.ram_ratio_anim) * step(10.0);
            active = true;
        } else {
            self.ram_ratio_anim = target_ram;
        }

        self.invalidate_chrome();

        if (!active || !self.animate) && self.anim_running {
            self.anim_running = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }

    pub fn client_size(&self) -> (i32, i32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        (rc.right - rc.left, rc.bottom - rc.top)
    }

    pub fn webview_bounds(&self) -> RECT {
        let (w, h) = self.client_size();
        RECT {
            left: 0,
            top: if self.restore_window.is_some() {
                0
            } else {
                CHROME_H
            },
            right: w.max(100),
            bottom: h.max(CHROME_H + 100),
        }
    }

    pub fn relayout(&mut self) {
        let (w, _) = self.client_size();

        self.tab_rects.clear();
        self.close_rects.clear();
        let start = FIRST_TAB_X;
        let available = (w - start - 54 - 3 * CAPTION_WIDTH - 30).max(0);
        let visible = self.tabs.len().min((available / 117).max(1) as usize);
        let tab_width = (available / visible.max(1) as i32 - 5).clamp(72, 210);
        let first = self.active_index.saturating_sub(visible.saturating_sub(1));
        let end = first + visible;
        let mut x = start;
        for i in 0..self.tabs.len() {
            if i < first || i >= end {
                self.tab_rects.push(RECT::default());
                self.close_rects.push(RECT::default());
                continue;
            }
            let tab = RECT {
                left: x,
                top: 6,
                right: x + tab_width,
                bottom: TAB_BAR_H - 4,
            };
            let close = RECT {
                left: tab.right - 25,
                top: 12,
                right: tab.right - 5,
                bottom: 34,
            };
            self.tab_rects.push(tab);
            self.close_rects.push(close);
            x += tab_width + 5;
        }
        self.tab_hover_t.resize(self.tabs.len(), 0.0);
        self.new_tab_rect = RECT {
            left: x + 3,
            top: 8,
            right: x + 33,
            bottom: TAB_BAR_H - 6,
        };

        self.nav_btns.clear();
        let top = TAB_BAR_H + 8;
        let bottom = top + 32;
        let left_controls = [
            NavBtnKind::Back,
            NavBtnKind::Forward,
            NavBtnKind::Reload,
            NavBtnKind::Home,
        ];
        for (i, kind) in left_controls.into_iter().enumerate() {
            let left = 10 + i as i32 * 33;
            self.nav_btns.push(NavBtnRect {
                kind,
                rect: RECT {
                    left,
                    top,
                    right: left + 31,
                    bottom,
                },
            });
        }
        let mut right = w - 12;
        let ram = RECT {
            left: right - 148,
            top,
            right,
            bottom,
        };
        self.ram_pill_rect = ram;
        self.nav_btns.push(NavBtnRect {
            kind: NavBtnKind::TrimRam,
            rect: ram,
        });
        right = ram.left - 10;
        for (kind, width) in [
            (NavBtnKind::Settings, 32),
            (NavBtnKind::WatchParty, 32),
            (NavBtnKind::LiteMode, 43),
            (NavBtnKind::AdBlock, 40),
            (NavBtnKind::Theme, 58),
        ] {
            let left = right - width;
            self.nav_btns.push(NavBtnRect {
                kind,
                rect: RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
            });
            right = left - 4;
        }
        self.url_pill_rect = RECT {
            left: 149,
            top: top - 1,
            right: (right - 6).max(225),
            bottom: bottom + 1,
        };

        if self.toolbar_width != w {
            self.toolbar_width = w;
            unsafe {
                for (i, &button) in self.caption_buttons.iter().enumerate() {
                    let x = w - (3 - i as i32) * CAPTION_WIDTH;
                    let _ = MoveWindow(button, x, 6, CAPTION_WIDTH, 32, false);
                    let _ = InvalidateRect(button, None, false);
                }
            }
            unsafe {
                let _ = MoveWindow(
                    self.url_edit,
                    self.url_pill_rect.left + 28,
                    self.url_pill_rect.top + 7,
                    (self.url_pill_rect.right - self.url_pill_rect.left - 44).max(40),
                    20,
                    true,
                );
            }
        }
        let bounds = self.webview_bounds();
        if let Some(tab) = self.tabs.get(self.active_index) {
            tab.set_bounds(bounds);
        }
    }

    pub fn invalidate_chrome(&self) {
        let (w, _) = self.client_size();
        let rc = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: CHROME_H,
        };
        unsafe {
            let _ = InvalidateRect(self.hwnd, Some(&rc), false);
        }
    }

    fn refresh_history_buttons(&self) {
        let active = self.tabs.get(self.active_index);
        let state = (
            active.is_some_and(BrowserTab::can_go_back),
            active.is_some_and(BrowserTab::can_go_forward),
        );
        if self.history_buttons.replace(state) != state {
            self.invalidate_chrome();
        }
    }

    pub fn sync_url_bar_and_title(&self) {
        self.refresh_history_buttons();
        let Some(tab) = self.tabs.get(self.active_index) else {
            return;
        };
        let is_start = tab
            .url
            .to_ascii_lowercase()
            .starts_with("https://optic.local/");
        let display_url = if is_start { "" } else { tab.url.as_str() };
        let h_url = HSTRING::from(display_url);
        let h_title = HSTRING::from(format!("{} — Optic", tab.title));
        unsafe {
            let _ = SetWindowTextW(self.url_edit, &h_url);
            let _ = SetWindowTextW(self.hwnd, &h_title);
        }
    }

    pub fn open_new_tab(state_rc: &Rc<RefCell<AppState>>, url: String, activate: bool) {
        let new_idx = {
            let mut st = state_rc.borrow_mut();
            let id = st.next_tab_id;
            st.next_tab_id += 1;
            st.tabs.push(BrowserTab::new(id, url));
            if !activate {
                st.relayout();
                st.invalidate_chrome();
            }
            st.tabs.len() - 1
        };

        if activate {
            Self::activate_tab(state_rc, new_idx);
        }
    }

    pub fn activate_tab(state_rc: &Rc<RefCell<AppState>>, idx: usize) {
        let mut need_init = false;
        {
            let mut st = state_rc.borrow_mut();
            if idx >= st.tabs.len() {
                return;
            }
            let previous = st.active_index;
            if previous < st.tabs.len() && previous != idx {
                let prev = st.active_index;
                st.tabs[prev].last_active = Instant::now();
            }
            st.active_index = idx;
            st.relayout();
            let bounds = st.webview_bounds();
            let fade = st.animate && previous != idx;
            let active_normal = st.config.performance_profile().active_normal_memory;
            let tab = &mut st.tabs[idx];
            if tab.is_initialized() {
                if tab.power_state == TabPowerState::Suspended {
                    tab.resume_if_needed();
                }
                let is_media = crate::config::is_media_url(&tab.url);
                tab.set_memory_target(active_normal || is_media);
                tab.last_active = Instant::now();
                tab.set_visible(true);
                if fade {
                    tab.execute_script(
                        r#"(() => {
                        const root = document.documentElement;
                        if (!root || document.hidden || document.fullscreenElement ||
                            matchMedia("(prefers-reduced-motion: reduce)").matches) return;
                        if (root.getAnimations().some(a => a.id === "optic-tab-appearance")) return;
                        root.animate([{ opacity: 0.94 }, {}], {
                            id: "optic-tab-appearance", duration: 135, easing: "ease-out"
                        });
                    })()"#,
                    );
                }
            } else {
                need_init = true;
            }
            if previous != idx {
                if let Some(old) = st.tabs.get(previous) {
                    old.set_memory_target(false);
                    old.set_visible(false);
                }
            }
            st.sync_url_bar_and_title();
            st.ensure_anim_running();
            st.invalidate_chrome();
            if need_init {
                let _ = unsafe { InvalidateRect(st.hwnd, Some(&bounds), false) };
            }
        }

        let hwnd = state_rc.borrow().hwnd;
        let _ = unsafe { PostMessageW(hwnd, MSG_FULLSCREEN, WPARAM(0), LPARAM(0)) };
        if need_init {
            Self::init_tab_webview(state_rc, idx);
        }
    }

    fn init_tab_webview(state_rc: &Rc<RefCell<AppState>>, idx: usize) {
        let (hwnd, env_opt, app_dir, ab, lt) = {
            let st = state_rc.borrow();
            (
                st.hwnd,
                st.env.clone(),
                st.app_dir.clone(),
                st.adblock_enabled.clone(),
                st.lite_enabled.clone(),
            )
        };
        let Some(env) = env_opt else {
            return;
        };

        let rc_ready = state_rc.clone();
        let rc_meta = state_rc.clone();
        let rc_nw = state_rc.clone();
        let rc_pid = state_rc.clone();
        let rc_msg = state_rc.clone();

        let mut st = state_rc.borrow_mut();
        if let Some(tab) = st.tabs.get_mut(idx) {
            tab.start_init(
                hwnd,
                &env,
                &app_dir,
                ab,
                lt,
                move |tab_id, ctrl, wv| {
                    let mut s = rc_ready.borrow_mut();
                    use webview2_com::Microsoft::Web::WebView2::Win32::{
                        ICoreWebView2Controller2, COREWEBVIEW2_COLOR,
                    };
                    use windows::core::Interface;
                    if let Ok(controller) = ctrl.cast::<ICoreWebView2Controller2>() {
                        let bg = s.theme_to.bg_window;
                        let _ = unsafe {
                            controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                                A: 255,
                                R: bg.r,
                                G: bg.g,
                                B: bg.b,
                            })
                        };
                    }
                    let bounds = s.webview_bounds();
                    let active_id = s.tabs.get(s.active_index).map(|t| t.id);
                    if let Some(t) = s.tabs.iter_mut().find(|t| t.id == tab_id) {
                        t.controller = Some(ctrl);
                        t.webview = Some(wv);
                        t.initializing = false;
                        t.power_state = TabPowerState::Active;
                        let is_active = Some(tab_id) == active_id;
                        t.set_bounds(bounds);
                        t.set_visible(is_active);
                    } else {
                        let _ = unsafe { ctrl.Close() };
                    }
                    s.invalidate_chrome();
                },
                move |tab_id, title_opt, url_opt| {
                    let mut s = rc_meta.borrow_mut();
                    let active_id = s.tabs.get(s.active_index).map(|t| t.id);
                    let mut is_start_loaded = false;
                    if let Some(t) = s.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if let Some(title) = title_opt {
                            t.title = if title.trim().is_empty() {
                                t.url.clone()
                            } else {
                                title
                            };
                        }
                        if let Some(url) = url_opt {
                            t.url = url;
                        }
                        is_start_loaded = t
                            .url
                            .to_ascii_lowercase()
                            .starts_with("https://optic.local/");
                    }
                    if is_start_loaded {
                        if let Some(tab) = s.tabs.iter().find(|t| t.id == tab_id) {
                            tab.execute_script(&s.theme_to.startpage_sync_script());
                        }
                    }
                    if Some(tab_id) == active_id {
                        s.sync_url_bar_and_title();
                    }
                    s.invalidate_chrome();
                },
                move |new_url| {
                    AppState::open_new_tab(&rc_nw, new_url, true);
                },
                move |pid| {
                    let s = rc_pid.borrow();
                    s.browser_pid.set(pid);
                    memory::set_tracked_browser_pid(pid);
                },
                move |msg| {
                    if let Ok(mut s) = rc_msg.try_borrow_mut() {
                        s.handle_web_message(&msg);
                    }
                },
            );
        }
    }

    pub fn close_tab(state_rc: &Rc<RefCell<AppState>>, idx: usize) {
        let next_action = {
            let mut st = state_rc.borrow_mut();
            if idx >= st.tabs.len() {
                return;
            }
            let was_active = idx == st.active_index;
            let mut removed = st.tabs.remove(idx);
            removed.discard(true);

            if st.tabs.is_empty() {
                let home = st.config.home_url.clone();
                st.active_index = 0;
                Some((true, home, 0usize))
            } else if was_active {
                let next = idx.min(st.tabs.len() - 1);
                st.active_index = next;
                st.relayout();
                Some((false, String::new(), next))
            } else {
                if idx < st.active_index {
                    st.active_index -= 1;
                }
                st.relayout();
                st.ensure_anim_running();
                None
            }
        };

        if let Some((open_home, url, next_idx)) = next_action {
            if open_home {
                Self::open_new_tab(state_rc, url, true);
            } else {
                Self::activate_tab(state_rc, next_idx);
            }
        }
    }

    pub fn run_ram_guard(&mut self, manual: bool) {
        self.refresh_history_buttons();
        let now = Instant::now();
        let pid = self.browser_pid.get();
        let budget = self.config.max_ram_budget_mb;
        let profile = self.config.performance_profile();
        let mut tabs_changed = false;

        // 1. Заморозка / выгрузка старых фоновых вкладок по таймеру
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if index == self.active_index || !tab.is_initialized() {
                continue;
            }
            let prior_state = tab.power_state;
            let idle = now.duration_since(tab.last_active).as_secs();
            if manual || idle >= self.config.discard_after_sec {
                tab.discard(false);
            } else if idle >= self.config.suspend_after_sec {
                tab.suspend();
            }
            tabs_changed |= tab.power_state != prior_state;
        }

        // 2. LRU-ограничитель одновременно живых вкладок (чтобы 20-50 вкладок не роняли FPS)
        let live_count = self.tabs.iter().filter(|t| t.is_initialized()).count();
        if live_count > profile.max_live_tabs {
            let excess = live_count - profile.max_live_tabs;
            for _ in 0..excess {
                let oldest = self
                    .tabs
                    .iter_mut()
                    .enumerate()
                    .filter(|(index, tab)| {
                        *index != self.active_index
                            && tab.is_initialized()
                            && !tab.is_playing_audio()
                    })
                    .min_by_key(|(_, tab)| tab.last_active);
                if let Some((_, tab)) = oldest {
                    tab.discard(true);
                    tabs_changed = true;
                } else {
                    break;
                }
            }
        }

        // 3. Мгновенное чтение статистики ОЗУ из фонового монитора (0 мс на UI-потоке)
        let stats = memory::cached_stats();
        let used = stats.total_mb();
        let pressure = used >= f64::from(budget) * 0.90;

        // 4. При нехватке ОЗУ освобождаем память за счёт старых фоновых вкладок,
        //    сохраняя запас для плавной активной вкладки (YouTube 60 FPS)
        if pressure && !manual {
            let oldest = self
                .tabs
                .iter_mut()
                .enumerate()
                .filter(|(index, tab)| {
                    *index != self.active_index
                        && tab.is_initialized()
                        && (used >= f64::from(budget)
                            || now.duration_since(tab.last_active).as_secs() >= 3)
                        && !tab.is_playing_audio()
                })
                .min_by_key(|(_, tab)| tab.last_active);
            if let Some((_, tab)) = oldest {
                tab.discard(true);
                tabs_changed = true;
            }
        }

        // Защищаем плавность 60 FPS, когда на активной вкладке YouTube / видео / звук
        let protect_media = self.tabs.get(self.active_index).is_some_and(|t| {
            t.is_playing_audio() || crate::config::is_media_url(&t.url)
        });

        let interval = self.config.auto_trim_interval_sec;
        let auto_trim = used >= f64::from(budget)
            && interval > 0
            && now.duration_since(self.last_auto_trim).as_secs() >= interval;

        if manual {
            memory::trim_all_processes_async(pid, budget);
            self.last_auto_trim = now;
        } else if pressure || auto_trim {
            memory::enforce_ram_budget_async(pid, budget, protect_media);
            if auto_trim {
                self.last_auto_trim = now;
            }
        }

        let last_reading = self.last_stats.total_mb().round();
        self.last_stats = stats;
        if tabs_changed || manual || self.last_stats.total_mb().round() != last_reading {
            self.ensure_anim_running();
        }
    }

    fn paint_chrome(&self, hdc_win: HDC) {
        let (w, _) = self.client_size();
        if w <= 0 {
            return;
        }

        let pal = self.current_palette();
        let active = self.tabs.get(self.active_index);
        let (can_go_back, can_go_forward) = self.history_buttons.get();
        let is_https =
            active.is_some_and(|tab| tab.url.starts_with("https://") && tab.url != START_PAGE_URL);
        let total = self.last_stats.total_mb();
        let budget = self.config.max_ram_budget_mb;
        let ram_color = if total >= f64::from(budget) {
            pal.red
        } else if total >= f64::from(budget) * 0.88 {
            pal.amber
        } else {
            pal.accent
        };
        let center = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
        let left = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        let rectf = |r: RECT| {
            RectF::new(
                r.left as f32,
                r.top as f32,
                (r.right - r.left) as f32,
                (r.bottom - r.top) as f32,
            )
        };

        unsafe {
            let mem_dc = CreateCompatibleDC(hdc_win);
            let bitmap = CreateCompatibleBitmap(hdc_win, w, CHROME_H);
            let old = SelectObject(mem_dc, bitmap);
            if let Some(cv) = Canvas::from_hdc(mem_dc) {
                cv.fill_linear_gradient_rect(
                    RectF::new(0.0, 0.0, w as f32, CHROME_H as f32),
                    pal.bg_toolbar.argb(255),
                    pal.bg_window.argb(255),
                    false,
                );
                for line in [TAB_BAR_H, CHROME_H] {
                    let y = line as f32 - 0.5;
                    cv.draw_line_round(0.0, y, w as f32, y, pal.border_subtle.argb(168), 1.0);
                }

                cv.stroke_circle(15.0, 15.0, 14.0, pal.accent.argb(255), 1.35);
                cv.draw_line_round(14.0, 24.7, 30.0, 19.2, pal.accent.argb(255), 1.35);
                for (i, tab) in self.tabs.iter().enumerate() {
                    let rect = self.tab_rects[i];
                    if rect.right == 0 {
                        continue;
                    }
                    let selected = i == self.active_index;
                    let hover = self.tab_hover_t[i];
                    let fill = pal
                        .bg_tab_inactive
                        .lerp(pal.bg_tab_hover, hover)
                        .lerp(pal.bg_tab_active, tab.selection);
                    let stroke = Some((pal.border_subtle.argb((230.0 * tab.selection) as u8), 1.0));
                    cv.fill_rounded_rect(rectf(rect), 8.0, fill.argb(255), stroke);
                    let dot = (rect.left + 10) as f32;
                    if selected {
                        cv.fill_circle(dot, 19.5, 6.0, pal.accent.argb(255));
                    } else if tab.power_state == TabPowerState::Discarded {
                        cv.stroke_circle(dot, 19.5, 6.0, pal.text_muted.argb(155), 1.0);
                    } else {
                        let color = if tab.power_state == TabPowerState::Suspended {
                            pal.accent_secondary
                        } else {
                            pal.text_muted
                        };
                        cv.fill_circle(dot, 19.5, 6.0, color.argb(185));
                    }
                    if self.hover_close == Some(i) {
                        cv.fill_rounded_rect(
                            rectf(self.close_rects[i]),
                            5.0,
                            pal.red.argb(42),
                            None,
                        );
                    }
                }

                let plus = pal
                    .bg_toolbar
                    .lerp(pal.bg_button_hover, self.new_tab_hover_t);
                cv.fill_rounded_rect(rectf(self.new_tab_rect), 7.0, plus.argb(255), None);

                for button in &self.nav_btns {
                    let hover = self.nav_hover_t[nav_idx(button.kind)];
                    if button.kind == NavBtnKind::TrimRam {
                        let ram = rectf(button.rect);
                        let fill = pal.bg_input.lerp(pal.bg_button_hover, hover);
                        cv.fill_rounded_rect(
                            ram,
                            8.0,
                            fill.argb(255),
                            Some((pal.border_subtle.argb(205), 1.0)),
                        );
                        let track = RectF::new(ram.x + 10.0, ram.y + 24.0, ram.w - 20.0, 2.0);
                        cv.fill_rounded_rect(track, 1.0, pal.border_subtle.argb(255), None);
                        let used = track.w * self.ram_ratio_anim;
                        if used >= 2.0 {
                            cv.fill_rounded_rect(
                                RectF::new(track.x, track.y, used, 2.0),
                                1.0,
                                ram_color.argb(255),
                                None,
                            );
                        }
                        continue;
                    }
                    let on = match button.kind {
                        NavBtnKind::AdBlock => self.adblock_enabled.get(),
                        NavBtnKind::LiteMode => self.lite_enabled.get(),
                        NavBtnKind::WatchParty => self
                            .tabs
                            .get(self.active_index)
                            .map(|t| t.url.to_ascii_lowercase().starts_with(WATCH_PAGE_URL))
                            .unwrap_or(false),
                        _ => false,
                    };
                    if on || hover > 0.0 {
                        let base = if on {
                            pal.bg_toolbar.lerp(pal.accent, 0.12)
                        } else {
                            pal.bg_toolbar
                        };
                        let fill = base.lerp(pal.bg_button_hover, hover * 0.8);
                        cv.fill_rounded_rect(rectf(button.rect), 7.0, fill.argb(255), None);
                    }
                }

                let url = rectf(self.url_pill_rect);
                let border = pal.border_subtle.lerp(pal.accent, self.url_focus_t);
                cv.fill_rounded_rect(
                    url,
                    8.0,
                    pal.bg_input.argb(255),
                    Some((border.argb(255), 1.0)),
                );
                let x = url.x + 10.0;
                let y = url.y + 11.0;
                if is_https {
                    cv.stroke_circle(x + 2.5, y, 7.0, pal.accent.argb(255), 1.3);
                    cv.fill_rounded_rect(
                        RectF::new(x, y + 5.0, 12.0, 8.0),
                        2.0,
                        pal.accent.argb(255),
                        None,
                    );
                } else {
                    cv.stroke_circle(x, y, 9.0, pal.text_muted.argb(230), 1.4);
                    cv.draw_line_round(
                        x + 7.4,
                        y + 7.4,
                        x + 11.5,
                        y + 11.5,
                        pal.text_muted.argb(230),
                        1.4,
                    );
                }
            }

            SetBkMode(mem_dc, TRANSPARENT);
            let mut brand = RECT {
                left: 36,
                top: 0,
                right: FIRST_TAB_X - 8,
                bottom: TAB_BAR_H,
            };
            draw_text(
                mem_dc,
                "OPTIC",
                &mut brand,
                self.font_bold,
                pal.text_primary.colorref(),
                left,
            );
            for (i, tab) in self.tabs.iter().enumerate() {
                let rect = self.tab_rects[i];
                if rect.right == 0 {
                    continue;
                }
                let active = i == self.active_index;
                let mut title = RECT {
                    left: rect.left + 22,
                    right: rect.right - 27,
                    ..rect
                };
                let color = if active {
                    pal.text_primary
                } else {
                    pal.text_muted
                };
                draw_text(
                    mem_dc,
                    &tab.title,
                    &mut title,
                    self.font_ui,
                    color.colorref(),
                    left,
                );
                let mut close = self.close_rects[i];
                let color = if self.hover_close == Some(i) {
                    pal.red
                } else {
                    pal.text_muted
                };
                draw_text(
                    mem_dc,
                    "×",
                    &mut close,
                    self.font_bold,
                    color.colorref(),
                    center,
                );
            }
            draw_text(
                mem_dc,
                "+",
                &mut { self.new_tab_rect },
                self.font_bold,
                pal.text_primary.colorref(),
                center,
            );

            for button in &self.nav_btns {
                let (label, color, font) = match button.kind {
                    NavBtnKind::Back => (
                        "\u{e72b}",
                        if can_go_back {
                            pal.text_primary
                        } else {
                            pal.text_muted.lerp(pal.bg_toolbar, 0.48)
                        },
                        self.font_icons,
                    ),
                    NavBtnKind::Forward => (
                        "\u{e72a}",
                        if can_go_forward {
                            pal.text_primary
                        } else {
                            pal.text_muted.lerp(pal.bg_toolbar, 0.48)
                        },
                        self.font_icons,
                    ),
                    NavBtnKind::Reload => ("\u{e72c}", pal.text_primary, self.font_icons),
                    NavBtnKind::Home => ("\u{e80f}", pal.text_primary, self.font_icons),
                    NavBtnKind::Theme => ("Тема", pal.text_muted, self.font_ui),
                    NavBtnKind::WatchParty => (
                        "\u{e716}",
                        if self
                            .tabs
                            .get(self.active_index)
                            .map(|t| t.url.to_ascii_lowercase().starts_with(WATCH_PAGE_URL))
                            .unwrap_or(false)
                        {
                            pal.accent
                        } else {
                            pal.text_primary
                        },
                        self.font_icons,
                    ),
                    NavBtnKind::Settings => (
                        "\u{e713}",
                        if self.config.zapret_enabled {
                            pal.accent
                        } else {
                            pal.text_primary
                        },
                        self.font_icons,
                    ),
                    NavBtnKind::AdBlock => (
                        "AD",
                        if self.adblock_enabled.get() {
                            pal.accent
                        } else {
                            pal.text_muted
                        },
                        self.font_ui,
                    ),
                    NavBtnKind::LiteMode => (
                        "Lite",
                        if self.lite_enabled.get() {
                            pal.accent
                        } else {
                            pal.text_muted
                        },
                        self.font_ui,
                    ),
                    NavBtnKind::TrimRam => continue,
                };
                draw_text(
                    mem_dc,
                    label,
                    &mut { button.rect },
                    font,
                    color.colorref(),
                    center,
                );
            }

            let ram = self.ram_pill_rect;
            let mut label = RECT {
                left: ram.left + 10,
                bottom: ram.bottom - 6,
                ..ram
            };
            let mut value = RECT {
                left: ram.left + 32,
                bottom: ram.bottom - 6,
                ..ram
            };
            let reading = format!("{:.0} / {} МБ", total, budget);
            draw_text(
                mem_dc,
                "ОЗУ",
                &mut label,
                self.font_ui,
                pal.text_muted.colorref(),
                left,
            );
            draw_text(
                mem_dc,
                &reading,
                &mut value,
                self.font_mono,
                ram_color.colorref(),
                center,
            );

            let _ = BitBlt(hdc_win, 0, 0, w, CHROME_H, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(mem_dc);
        }
    }
}

fn sync_fullscreen(rc: &Rc<RefCell<AppState>>) {
    let (hwnd, edit, buttons, entering) = {
        let st = rc.borrow();
        let mut active = BOOL(0);
        if let Some(view) = st
            .tabs
            .get(st.active_index)
            .and_then(|tab| tab.webview.as_ref())
        {
            let _ = unsafe { view.ContainsFullScreenElement(&mut active) };
        }
        if active.as_bool() == st.restore_window.is_some() {
            return;
        }
        (st.hwnd, st.url_edit, st.caption_buttons, active.as_bool())
    };
    // These Win32 calls synchronously re-enter the window procedure.
    unsafe {
        if entering {
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            )
            .as_bool()
                || GetWindowPlacement(hwnd, &mut placement).is_err()
            {
                return;
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            rc.borrow_mut().restore_window = Some((placement, style));
            for control in buttons.into_iter().chain([edit]) {
                let _ = ShowWindow(control, SW_HIDE);
            }
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetWindowLongW(
                hwnd,
                GWL_STYLE,
                GetWindowLongW(hwnd, GWL_STYLE) & !(WS_THICKFRAME.0 as i32),
            );
            let bounds = monitor.rcMonitor;
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        } else {
            let previous = rc.borrow_mut().restore_window.take();
            if let Some((placement, style)) = previous {
                let _ = SetWindowLongW(
                    hwnd,
                    GWL_STYLE,
                    style & !(windows::Win32::UI::WindowsAndMessaging::WS_MAXIMIZE.0 as i32),
                );
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                let _ = SetWindowPlacement(hwnd, &placement);
                for control in buttons.into_iter().chain([edit]) {
                    let _ = ShowWindow(control, SW_SHOWNA);
                }
            }
        }
        rc.borrow_mut().relayout();
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn choose_theme(hwnd: HWND, anchor: RECT, current: usize) -> Option<usize> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, TrackPopupMenu, MF_CHECKED, MF_STRING,
        TPM_NONOTIFY, TPM_RETURNCMD,
    };
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (index, theme) in THEMES.iter().enumerate() {
            let flags = if index == current {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(menu, flags, index + 1, &HSTRING::from(theme.name));
        }
        let mut point = POINT {
            x: anchor.left,
            y: anchor.bottom,
        };
        let _ = ClientToScreen(hwnd, &mut point);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(menu);
        (1..=THEMES.len())
            .contains(&(id as usize))
            .then(|| id as usize - 1)
    }
}

fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            Default::default(),
        )
    };
    enabled.as_bool()
}

pub fn shortcut_modifiers() -> (bool, bool, bool) {
    unsafe {
        (
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
            GetKeyState(VK_MENU.0 as i32) < 0,
        )
    }
}

pub fn is_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
    !alt && (vk == 0x74
        || (ctrl && (matches!(vk, 0x09 | 0x4C | 0x52 | 0x54 | 0x57) || (shift && vk == 0x4D))))
}

fn handle_shortcut(
    rc: &Rc<RefCell<AppState>>,
    vk: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if !is_shortcut(vk, ctrl, shift, alt) {
        return false;
    }
    match (vk, shift) {
        (0x54, true) => rc.borrow_mut().cycle_theme(),
        (0x54, false) => {
            let home = rc.borrow().config.home_url.clone();
            AppState::open_new_tab(rc, home, true);
        }
        (0x57, _) => {
            let index = rc.borrow().active_index;
            AppState::close_tab(rc, index);
        }
        (0x4C, _) => unsafe {
            let edit = rc.borrow().url_edit;
            let _ = SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
        },
        (0x4D, true) => rc.borrow_mut().run_ram_guard(true),
        (0x09, _) => {
            let state = rc.borrow();
            let count = state.tabs.len();
            if count > 1 {
                let step = if shift { count - 1 } else { 1 };
                let next = (state.active_index + step) % count;
                drop(state);
                AppState::activate_tab(rc, next);
            }
        }
        (0x74 | 0x52, _) => {
            let mut state = rc.borrow_mut();
            let index = state.active_index;
            if let Some(tab) = state.tabs.get_mut(index) {
                tab.reload();
            }
        }
        _ => {}
    }
    true
}

fn create_font(face: &str, height: i32, weight: i32) -> HFONT {
    let h_face = HSTRING::from(face);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            DEFAULT_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            &h_face,
        )
    }
}

unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    rc: &mut RECT,
    font: HFONT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let old_font = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, &mut wide, rc, flags);
    SelectObject(hdc, old_font);
}

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn get_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

unsafe extern "system" fn caption_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        });
    }
    if msg == WM_MOUSEMOVE || msg == WM_MOUSELEAVE {
        let _ = InvalidateRect(hwnd, None, false);
    }
    windows::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn url_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_KEYDOWN && wparam.0 != 0x0D {
        let (ctrl, shift, alt) = shortcut_modifiers();
        let handled = APP_STATE.with(|cell| {
            let state = cell.borrow().clone();
            state.is_some_and(|rc| handle_shortcut(&rc, wparam.0 as u32, ctrl, shift, alt))
        });
        if handled {
            return LRESULT(0);
        }
    }
    if msg == WM_SETFOCUS {
        APP_STATE.with(|cell| {
            if let Some(rc) = cell.borrow().clone() {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.url_focused = true;
                st.ensure_anim_running();
            }
        });
    } else if msg == WM_KILLFOCUS {
        APP_STATE.with(|cell| {
            if let Some(rc) = cell.borrow().clone() {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.url_focused = false;
                st.ensure_anim_running();
            }
        });
    } else if msg == WM_KEYDOWN && wparam.0 == 0x0D {
        let raw = get_edit_text(hwnd);
        APP_STATE.with(|cell| {
            if let Some(rc) = cell.borrow().clone() {
                let mut st = rc.borrow_mut();
                if !raw.trim().is_empty() {
                    let target = st.config.resolve_input_to_url(&raw);
                    let idx = st.active_index;
                    if let Some(tab) = st.tabs.get_mut(idx) {
                        tab.navigate(&target);
                    }
                    let parent = st.hwnd;
                    drop(st);
                    let _ = SetFocus(parent);
                }
            }
        });
        return LRESULT(0);
    } else if msg == WM_CHAR && wparam.0 == 0x0D {
        return LRESULT(0);
    }

    let orig = ORIG_EDIT_PROC.with(|c| c.get());
    CallWindowProcW(orig, hwnd, msg, wparam, lparam)
}

pub unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_opt = APP_STATE.with(|c| c.borrow().clone());

    match msg {
        WM_NCCALCSIZE if wparam.0 != 0 => {
            let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
            let proposed = (*params).rgrc[0];
            DefWindowProcW(hwnd, msg, wparam, lparam);
            let area = &mut (*params).rgrc[0];
            // Retain the native resizing frame and the maximized work-area inset.
            area.top = proposed.top
                + if IsZoomed(hwnd).as_bool() {
                    area.left - proposed.left
                } else {
                    0
                };
            return LRESULT(0);
        }
        MSG_FULLSCREEN => {
            if let Some(rc) = state_opt {
                sync_fullscreen(&rc);
            }
            return LRESULT(0);
        }
        MSG_ZAPRET_CHANGED => {
            if let Some(rc) = state_opt {
                if let Ok(s) = rc.try_borrow() {
                    s.push_settings_state();
                }
            }
            return LRESULT(0);
        }
        WM_NCHITTEST => {
            if state_opt
                .as_ref()
                .is_some_and(|rc| rc.try_borrow().is_ok_and(|s| s.restore_window.is_some()))
            {
                return LRESULT(HTCLIENT as isize);
            }
            let mut point = POINT {
                x: lparam.0 as i16 as i32,
                y: (lparam.0 >> 16) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut point);
            let mut area = RECT::default();
            let _ = GetClientRect(hwnd, &mut area);
            if pt_in_rect(area, point.x, point.y) {
                if point.y < 4 && !IsZoomed(hwnd).as_bool() {
                    return LRESULT(HTTOP as isize);
                }
                if point.y < TAB_BAR_H {
                    if let Some(ref rc) = state_opt {
                        if let Ok(st) = rc.try_borrow() {
                            if !st
                                .tab_rects
                                .iter()
                                .chain(std::iter::once(&st.new_tab_rect))
                                .any(|&r| pt_in_rect(r, point.x, point.y))
                            {
                                return LRESULT(HTCAPTION as isize);
                            }
                        }
                    }
                }
                return LRESULT(HTCLIENT as isize);
            }
        }
        WM_COMMAND
            if wparam.0 >> 16 == 0
                && (CAPTION_ID..CAPTION_ID + 3).contains(&(wparam.0 & 0xffff)) =>
        {
            let command = match (wparam.0 & 0xffff) - CAPTION_ID {
                0 => SC_MINIMIZE,
                1 if IsZoomed(hwnd).as_bool() => SC_RESTORE,
                1 => SC_MAXIMIZE,
                _ => SC_CLOSE,
            };
            let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0));
            return LRESULT(0);
        }
        WM_DRAWITEM if (CAPTION_ID..CAPTION_ID + 3).contains(&wparam.0) => {
            if let Some(ref rc) = state_opt {
                if let Ok(st) = rc.try_borrow() {
                    let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                    let pal = st.current_palette();
                    let index = wparam.0 - CAPTION_ID;
                    let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
                    let mut cursor = POINT::default();
                    let hover = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cursor)
                        .is_ok()
                        && ScreenToClient(item.hwndItem, &mut cursor).as_bool()
                        && pt_in_rect(item.rcItem, cursor.x, cursor.y);
                    let r = item.rcItem;
                    let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
                    let color = if pressed {
                        pal.bg_tab_active
                    } else if hover {
                        pal.bg_toolbar.lerp(pal.text_muted, 0.10)
                    } else {
                        pal.bg_toolbar
                    };
                    let brush = CreateSolidBrush(pal.bg_toolbar.colorref());
                    windows::Win32::Graphics::Gdi::FillRect(item.hDC, &r, brush);
                    let _ = DeleteObject(brush);
                    if let Some(cv) = Canvas::from_hdc(item.hDC) {
                        if pressed || hover || focused {
                            cv.fill_rounded_rect(
                                RectF::new(2.0, 3.0, (r.right - 4) as f32, (r.bottom - 6) as f32),
                                4.0,
                                color.argb(255),
                                focused.then_some((pal.border_subtle.argb(255), 1.0)),
                            );
                        }
                        let x = (r.right / 2) as f32;
                        let y = (r.bottom / 2) as f32;
                        let ink = if hover || pressed {
                            pal.text_primary
                        } else {
                            pal.text_muted.lerp(pal.text_primary, 0.28)
                        }
                        .argb(255);
                        match index {
                            0 => cv.draw_line_round(x - 5.0, y, x + 5.0, y, ink, 1.0),
                            1 => {
                                let rect = |left, top, size| {
                                    cv.fill_rounded_rect(
                                        RectF::new(left, top, size, size),
                                        1.6,
                                        color.argb(255),
                                        Some((ink, 1.0)),
                                    )
                                };
                                if IsZoomed(hwnd).as_bool() {
                                    rect(x - 3.0, y - 5.0, 8.0);
                                    rect(x - 5.0, y - 3.0, 8.0);
                                } else {
                                    rect(x - 5.0, y - 5.0, 10.0);
                                }
                            }
                            _ => {
                                cv.draw_line_round(x - 4.5, y - 4.5, x + 4.5, y + 4.5, ink, 1.0);
                                cv.draw_line_round(x - 4.5, y + 4.5, x + 4.5, y - 4.5, ink, 1.0);
                            }
                        }
                    }
                    return LRESULT(1);
                }
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_GETMINMAXINFO => {
            let limits = &mut *(lparam.0 as *mut MINMAXINFO);
            limits.ptMinTrackSize.x = limits.ptMinTrackSize.x.max(600);
            limits.ptMinTrackSize.y = limits.ptMinTrackSize.y.max(360);
            return LRESULT(0);
        }
        WM_SETTINGCHANGE => {
            if let Some(rc) = state_opt {
                if let Ok(mut state) = rc.try_borrow_mut() {
                    state.animate = animations_enabled();
                    state.ensure_anim_running();
                }
            }
        }
        WM_MOUSELEAVE => {
            if let Some(rc) = state_opt {
                let mut state = rc.borrow_mut();
                state.tracking_mouse = false;
                state.hover_tab = None;
                state.hover_close = None;
                state.hover_new_tab = false;
                state.hover_nav = None;
                state.ensure_anim_running();
            }
            return LRESULT(0);
        }
        WM_SIZE => {
            if let Some(rc) = state_opt {
                let mut st = rc.borrow_mut();
                st.relayout();
                st.invalidate_chrome();
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(rc) = state_opt {
                let st = rc.borrow();
                if ps.rcPaint.bottom > CHROME_H
                    && !st
                        .tabs
                        .get(st.active_index)
                        .is_some_and(BrowserTab::is_initialized)
                {
                    let brush = CreateSolidBrush(st.current_palette().bg_window.colorref());
                    windows::Win32::Graphics::Gdi::FillRect(hdc, &st.webview_bounds(), brush);
                    let _ = DeleteObject(brush);
                }
                if st.restore_window.is_none() {
                    st.paint_chrome(hdc);
                }
            }
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_CTLCOLOREDIT => {
            if let Some(rc) = state_opt {
                let st = rc.borrow();
                let pal = st.current_palette();
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, pal.text_primary.colorref());
                SetBkMode(hdc, TRANSPARENT);
                return LRESULT(st.brush_input.0 as isize);
            }
        }
        WM_MOUSEMOVE => {
            if let Some(rc) = state_opt {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut st = rc.borrow_mut();
                if !st.tracking_mouse {
                    st.tracking_mouse = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    })
                    .is_ok();
                }
                let prev = (st.hover_tab, st.hover_close, st.hover_new_tab, st.hover_nav);
                st.hover_tab = None;
                st.hover_close = None;
                st.hover_new_tab = pt_in_rect(st.new_tab_rect, x, y);
                st.hover_nav = None;

                for (i, &tr) in st.tab_rects.iter().enumerate() {
                    if pt_in_rect(tr, x, y) {
                        st.hover_tab = Some(i);
                        if pt_in_rect(st.close_rects[i], x, y) {
                            st.hover_close = Some(i);
                        }
                        break;
                    }
                }
                for btn in &st.nav_btns {
                    if pt_in_rect(btn.rect, x, y) {
                        st.hover_nav = Some(btn.kind);
                        break;
                    }
                }
                if prev != (st.hover_tab, st.hover_close, st.hover_new_tab, st.hover_nav) {
                    st.ensure_anim_running();
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            if let Some(rc) = state_opt {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let is_middle = msg == WM_MBUTTONDOWN;

                let (hit_new, hit_tab, hit_close, hit_nav, home_url) = {
                    let st = rc.borrow();
                    let h_new = !is_middle && pt_in_rect(st.new_tab_rect, x, y);
                    let mut h_tab = None;
                    let mut h_close = None;
                    for (i, &tr) in st.tab_rects.iter().enumerate() {
                        if pt_in_rect(tr, x, y) {
                            h_tab = Some(i);
                            if is_middle || pt_in_rect(st.close_rects[i], x, y) {
                                h_close = Some(i);
                            }
                            break;
                        }
                    }
                    let mut h_nav = None;
                    if !is_middle {
                        for btn in &st.nav_btns {
                            if pt_in_rect(btn.rect, x, y) {
                                h_nav = Some(btn.kind);
                                break;
                            }
                        }
                    }
                    (h_new, h_tab, h_close, h_nav, st.config.home_url.clone())
                };

                if hit_new {
                    AppState::open_new_tab(&rc, home_url, true);
                } else if let Some(ci) = hit_close {
                    AppState::close_tab(&rc, ci);
                } else if let Some(ti) = hit_tab {
                    AppState::activate_tab(&rc, ti);
                } else if let Some(kind) = hit_nav {
                    let mut st = rc.borrow_mut();
                    let idx = st.active_index;
                    match kind {
                        NavBtnKind::Back => {
                            if let Some(t) = st.tabs.get(idx) {
                                t.go_back();
                            }
                        }
                        NavBtnKind::Forward => {
                            if let Some(t) = st.tabs.get(idx) {
                                t.go_forward();
                            }
                        }
                        NavBtnKind::Reload => {
                            if let Some(t) = st.tabs.get_mut(idx) {
                                t.reload();
                            }
                        }
                        NavBtnKind::Home => {
                            if let Some(t) = st.tabs.get_mut(idx) {
                                t.navigate(START_PAGE_URL);
                            }
                        }
                        NavBtnKind::Theme => {
                            let current = st.theme_index;
                            let anchor = st
                                .nav_btns
                                .iter()
                                .find(|btn| btn.kind == kind)
                                .unwrap()
                                .rect;
                            drop(st);
                            if let Some(index) = choose_theme(hwnd, anchor, current) {
                                rc.borrow_mut().select_theme(index);
                            }
                        }
                        NavBtnKind::WatchParty => {
                            drop(st);
                            AppState::open_watch_tab(&rc);
                        }
                        NavBtnKind::Settings => {
                            drop(st);
                            AppState::open_settings_tab(&rc);
                        }
                        NavBtnKind::AdBlock => {
                            st.adblock_enabled.set(!st.adblock_enabled.get());
                            if let Some(t) = st.tabs.get_mut(idx) {
                                t.reload();
                            }
                            st.invalidate_chrome();
                        }
                        NavBtnKind::LiteMode => {
                            st.lite_enabled.set(!st.lite_enabled.get());
                            if let Some(t) = st.tabs.get_mut(idx) {
                                t.reload();
                            }
                            st.invalidate_chrome();
                        }
                        NavBtnKind::TrimRam => {
                            st.run_ram_guard(true);
                        }
                    }
                } else if !is_middle {
                    let edit = {
                        let state = rc.borrow();
                        pt_in_rect(state.url_pill_rect, x, y).then_some(state.url_edit)
                    };
                    if let Some(edit) = edit {
                        let _ = SetFocus(edit);
                    }
                }
            }
            return LRESULT(0);
        }
        WM_KEYDOWN | MSG_SHORTCUT => {
            if let Some(rc) = state_opt {
                let (ctrl, shift, alt) = if msg == MSG_SHORTCUT {
                    (lparam.0 & 1 != 0, lparam.0 & 2 != 0, false)
                } else {
                    shortcut_modifiers()
                };
                if handle_shortcut(&rc, wparam.0 as u32, ctrl, shift, alt) {
                    return LRESULT(0);
                }
            }
        }
        WM_TIMER => {
            if let Some(rc) = state_opt {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    if wparam.0 == TIMER_ANIM {
                        st.step_animations();
                    } else if wparam.0 == TIMER_RAM_GUARD {
                        st.run_ram_guard(false);
                    }
                }
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            if let Some(rc) = state_opt {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    zapret::apply_browser_proxy(false, "alt1");
                    if zapret::is_winws_running() {
                        zapret::stop_winws_async(HWND::default(), 0);
                    }
                    for t in &mut st.tabs {
                        t.discard(true);
                    }
                    st.tabs.clear();
                }
            }
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
