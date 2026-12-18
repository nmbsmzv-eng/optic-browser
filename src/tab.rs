use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use crate::ui::{is_shortcut, shortcut_modifiers, MSG_SHORTCUT};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2_19,
    ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, CreateCoreWebView2ControllerCompletedHandler,
    DocumentTitleChangedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, ProcessFailedEventHandler, SourceChangedEventHandler,
    TrySuspendCompletedHandler, WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
};
use windows::core::{w, Interface, HSTRING, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::adblock;
use crate::config;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabPowerState {
    Active,
    Suspended,
    Discarded,
}

pub struct BrowserTab {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub power_state: TabPowerState,
    pub last_active: Instant,
    pub blocked_count: Rc<Cell<u32>>,
    pub controller: Option<ICoreWebView2Controller>,
    pub webview: Option<ICoreWebView2>,
    pub initializing: bool,
    pub selection: f32,
    last_bounds: Cell<Option<RECT>>,
}

impl BrowserTab {
    pub fn new(id: u64, initial_url: String) -> Self {
        Self {
            id,
            url: initial_url,
            title: "Новая вкладка".to_string(),
            power_state: TabPowerState::Discarded,
            last_active: Instant::now(),
            blocked_count: Rc::new(Cell::new(0)),
            controller: None,
            webview: None,
            initializing: false,
            selection: 0.0,
            last_bounds: Cell::new(None),
        }
    }

    pub fn is_initialized(&self) -> bool {
        self.webview.is_some() && self.controller.is_some()
    }

    pub fn is_playing_audio(&self) -> bool {
        let Some(ref wv) = self.webview else {
            return false;
        };
        if let Ok(wv8) = wv.cast::<ICoreWebView2_8>() {
            let mut playing = windows::Win32::Foundation::BOOL(0);
            if unsafe { wv8.IsDocumentPlayingAudio(&mut playing) }.is_ok() {
                return playing.as_bool();
            }
        }
        false
    }

    pub fn set_bounds(&self, rect: RECT) {
        if let Some(ref ctrl) = self.controller {
            if self.last_bounds.get() != Some(rect) && unsafe { ctrl.SetBounds(rect) }.is_ok() {
                self.last_bounds.set(Some(rect));
            }
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if let Some(ref ctrl) = self.controller {
            let _ = unsafe { ctrl.SetIsVisible(visible) };
        }
    }

    pub fn navigate(&mut self, url: &str) {
        self.url = url.to_string();
        self.last_active = Instant::now();
        if self.webview.is_some() {
            self.resume_if_needed();
            if let Some(ref wv) = self.webview {
                let h = HSTRING::from(url);
                let _ = unsafe { wv.Navigate(&h) };
            }
        }
    }

    pub fn go_back(&self) {
        if let Some(ref wv) = self.webview {
            let _ = unsafe { wv.GoBack() };
        }
    }

    pub fn go_forward(&self) {
        if let Some(ref wv) = self.webview {
            let _ = unsafe { wv.GoForward() };
        }
    }

    pub fn reload(&mut self) {
        if self.webview.is_some() {
            self.resume_if_needed();
            if let Some(ref wv) = self.webview {
                let _ = unsafe { wv.Reload() };
            }
        }
    }

    pub fn execute_script(&self, script: &str) {
        if let Some(ref wv) = self.webview {
            let h = HSTRING::from(script);
            let _ = unsafe { wv.ExecuteScript(&h, None) };
        }
    }

    pub fn set_memory_target(&self, normal: bool) {
        if let Some(ref wv) = self.webview {
            if let Ok(wv19) = wv.cast::<ICoreWebView2_19>() {
                let level = if normal {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                let _ = unsafe { wv19.SetMemoryUsageTargetLevel(level) };
            }
        }
    }

    pub fn can_go_back(&self) -> bool {
        let Some(ref wv) = self.webview else {
            return false;
        };
        let mut can = windows::Win32::Foundation::BOOL(0);
        unsafe { wv.CanGoBack(&mut can) }.is_ok() && can.as_bool()
    }

    pub fn can_go_forward(&self) -> bool {
        let Some(ref wv) = self.webview else {
            return false;
        };
        let mut can = windows::Win32::Foundation::BOOL(0);
        unsafe { wv.CanGoForward(&mut can) }.is_ok() && can.as_bool()
    }

    pub fn resume_if_needed(&mut self) {
        self.last_active = Instant::now();
        if let Some(ref wv) = self.webview {
            if self.power_state == TabPowerState::Suspended {
                if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                    let _ = unsafe { wv3.Resume() };
                }
            }
            if let Ok(wv19) = wv.cast::<ICoreWebView2_19>() {
                let level = if config::is_media_url(&self.url) {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                let _ = unsafe { wv19.SetMemoryUsageTargetLevel(level) };
            }
            self.power_state = TabPowerState::Active;
        }
    }

    pub fn suspend(&mut self) {
        if self.power_state != TabPowerState::Active || self.is_playing_audio() {
            return;
        }
        let Some(ref wv) = self.webview else {
            return;
        };
        self.set_visible(false);
        if let Ok(wv19) = wv.cast::<ICoreWebView2_19>() {
            let _ = unsafe {
                wv19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)
            };
        }
        if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_hr, _ok| Ok(())));
            let _ = unsafe { wv3.TrySuspend(&handler) };
            self.power_state = TabPowerState::Suspended;
        }
    }

    pub fn discard(&mut self, force: bool) {
        if self.power_state == TabPowerState::Discarded {
            return;
        }
        if !force && self.is_playing_audio() {
            return;
        }
        if let Some(ctrl) = self.controller.take() {
            let _ = unsafe { ctrl.Close() };
        }
        self.last_bounds.set(None);
        self.webview = None;
        self.initializing = false;
        self.power_state = TabPowerState::Discarded;
    }

    pub fn start_init<F, G, H, N, M>(
        &mut self,
        parent_hwnd: HWND,
        env: &ICoreWebView2Environment,
        app_dir: &Path,
        adblock_flag: Rc<Cell<bool>>,
        lite_flag: Rc<Cell<bool>>,
        on_ready: F,
        on_title_or_url: G,
        on_new_window: N,
        on_browser_pid: H,
        on_web_message: M,
    ) where
        F: FnOnce(u64, ICoreWebView2Controller, ICoreWebView2) + 'static,
        G: Fn(u64, Option<String>, Option<String>) + 'static,
        N: Fn(String) + 'static,
        H: FnOnce(u32) + 'static,
        M: Fn(String) + 'static,
    {
        if self.is_initialized() || self.initializing {
            return;
        }
        self.initializing = true;

        let tab_id = self.id;
        let initial_url = self.url.clone();
        let app_dir_str = app_dir.to_string_lossy().to_string();
        let env_clone = env.clone();
        let blocked_counter = self.blocked_count.clone();

        let on_title_or_url = Rc::new(on_title_or_url);
        let on_new_window = Rc::new(on_new_window);
        let on_web_message = Rc::new(on_web_message);

        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |_hr, controller_opt| {
                let Some(ctrl) = controller_opt else {
                    return Ok(());
                };
                let Ok(wv) = (unsafe { ctrl.CoreWebView2() }) else {
                    return Ok(());
                };

                let fullscreen = webview2_com::ContainsFullScreenElementChangedEventHandler::create(
                    Box::new(move |_, _| {
                        let _ = unsafe {
                            PostMessageW(
                                parent_hwnd,
                                crate::ui::MSG_FULLSCREEN,
                                WPARAM(0),
                                LPARAM(0),
                            )
                        };
                        Ok(())
                    }),
                );
                let _ = unsafe {
                    wv.add_ContainsFullScreenElementChanged(&fullscreen, &mut Default::default())
                };

                let accelerator =
                    AcceleratorKeyPressedEventHandler::create(Box::new(move |_sender, args| {
                        if let Some(args) = args {
                            let mut kind = Default::default();
                            let mut key = 0;
                            let (ctrl, shift, alt) = shortcut_modifiers();
                            unsafe {
                                if args.KeyEventKind(&mut kind).is_ok()
                                    && kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                                    && args.VirtualKey(&mut key).is_ok()
                                    && is_shortcut(key, ctrl, shift, alt)
                                {
                                    let _ = args.SetHandled(true);
                                    let mut status = Default::default();
                                    if args.PhysicalKeyStatus(&mut status).is_ok()
                                        && !status.WasKeyDown.as_bool()
                                    {
                                        let modifiers = ctrl as isize | ((shift as isize) << 1);
                                        let _ = PostMessageW(
                                            parent_hwnd,
                                            MSG_SHORTCUT,
                                            WPARAM(key as usize),
                                            LPARAM(modifiers),
                                        );
                                    }
                                }
                            }
                        }
                        Ok(())
                    }));
                let _ = unsafe {
                    ctrl.add_AcceleratorKeyPressed(&accelerator, &mut Default::default())
                };

                // Browser PID для RamGuard
                let mut pid = 0u32;
                if unsafe { wv.BrowserProcessId(&mut pid) }.is_ok() && pid != 0 {
                    on_browser_pid(pid);
                }

                // Виртуальный хост optic.local -> папка со startpage.html
                if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                    let folder = HSTRING::from(app_dir_str.as_str());
                    let _ = unsafe {
                        wv3.SetVirtualHostNameToFolderMapping(
                            w!("optic.local"),
                            &folder,
                            COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                        )
                    };
                }

                // Normal для YouTube/медиа, Low для стартовой и обычных страниц
                if let Ok(wv19) = wv.cast::<ICoreWebView2_19>() {
                    let level = if config::is_media_url(&initial_url) {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                    } else {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                    };
                    let _ = unsafe { wv19.SetMemoryUsageTargetLevel(level) };
                }

                // Отключаем лишние подсистемы UI
                if let Ok(settings) = unsafe { wv.Settings() } {
                    let _ = unsafe { settings.SetIsStatusBarEnabled(false) };
                    let _ = unsafe { settings.SetAreDefaultContextMenusEnabled(true) };
                    let _ = unsafe { settings.SetAreDevToolsEnabled(true) };
                }

                // Не перехватываем Media и Fetch — видеопотоки YouTube (googlevideo.com) идут
                // напрямую без синхронных задержек на UI-потоке
                for ctx in [
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
                ] {
                    let _ = unsafe { wv.AddWebResourceRequestedFilter(w!("*"), ctx) };
                }

                // WebResourceRequested (AdBlock + Lite)
                {
                    let env_req = env_clone.clone();
                    let ab = adblock_flag.clone();
                    let lt = lite_flag.clone();
                    let cnt = blocked_counter.clone();
                    let mut token = Default::default();
                    let req_handler = WebResourceRequestedEventHandler::create(Box::new(
                        move |_sender, args_opt| {
                            if !ab.get() && !lt.get() {
                                return Ok(());
                            }
                            let Some(args) = args_opt else {
                                return Ok(());
                            };
                            let Ok(req) = (unsafe { args.Request() }) else {
                                return Ok(());
                            };
                            let mut uri_raw = PWSTR::null();
                            if unsafe { req.Uri(&mut uri_raw) }.is_err() {
                                return Ok(());
                            }
                            let uri = take_pwstr(uri_raw);
                            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT;
                            let _ = unsafe { args.ResourceContext(&mut ctx) };

                            if adblock::should_block(&uri, ctx, ab.get(), lt.get()) {
                                if let Ok(resp) = unsafe {
                                    env_req.CreateWebResourceResponse(
                                        None,
                                        200,
                                        w!("OK"),
                                        w!("Access-Control-Allow-Origin: *\r\nContent-Type: text/plain"),
                                    )
                                } {
                                    let _ = unsafe { args.SetResponse(&resp) };
                                    cnt.set(cnt.get().saturating_add(1));
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { wv.add_WebResourceRequested(&req_handler, &mut token) };
                }

                // NavigationStarting (сброс счётчика)
                {
                    let cnt = blocked_counter.clone();
                    let mut token = Default::default();
                    let nav_handler =
                        NavigationStartingEventHandler::create(Box::new(move |_sender, _args| {
                            cnt.set(0);
                            Ok(())
                        }));
                    let _ = unsafe { wv.add_NavigationStarting(&nav_handler, &mut token) };
                }

                // SourceChanged + переключение memory level для YouTube/медиа
                {
                    let cb = on_title_or_url.clone();
                    let mut token = Default::default();
                    let src_handler =
                        SourceChangedEventHandler::create(Box::new(move |sender_opt, _args| {
                            if let Some(sender) = sender_opt {
                                let mut raw = PWSTR::null();
                                if unsafe { sender.Source(&mut raw) }.is_ok() {
                                    let url = take_pwstr(raw);
                                    if let Ok(wv19) = sender.cast::<ICoreWebView2_19>() {
                                        let level = if config::is_media_url(&url) {
                                            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                                        } else {
                                            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                                        };
                                        let _ = unsafe { wv19.SetMemoryUsageTargetLevel(level) };
                                    }
                                    cb(tab_id, None, Some(url));
                                }
                            }
                            Ok(())
                        }));
                    let _ = unsafe { wv.add_SourceChanged(&src_handler, &mut token) };
                }

                // DocumentTitleChanged
                {
                    let cb = on_title_or_url.clone();
                    let mut token = Default::default();
                    let title_handler = DocumentTitleChangedEventHandler::create(Box::new(
                        move |sender_opt, _args| {
                            if let Some(sender) = sender_opt {
                                let mut raw = PWSTR::null();
                                if unsafe { sender.DocumentTitle(&mut raw) }.is_ok() {
                                    cb(tab_id, Some(take_pwstr(raw)), None);
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { wv.add_DocumentTitleChanged(&title_handler, &mut token) };
                }

                // NewWindowRequested -> открыть в новой вкладке
                {
                    let cb = on_new_window.clone();
                    let mut token = Default::default();
                    let nw_handler = NewWindowRequestedEventHandler::create(Box::new(
                        move |_sender, args_opt| {
                            if let Some(args) = args_opt {
                                let _ = unsafe { args.SetHandled(true) };
                                let mut raw = PWSTR::null();
                                if unsafe { args.Uri(&mut raw) }.is_ok() {
                                    let u = take_pwstr(raw);
                                    if !u.is_empty() {
                                        cb(u);
                                    }
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { wv.add_NewWindowRequested(&nw_handler, &mut token) };
                }

                // ProcessFailed -> мягкая перезагрузка рендерера
                {
                    let mut token = Default::default();
                    let pf_handler = ProcessFailedEventHandler::create(Box::new(
                        move |sender_opt, args_opt| {
                            if let (Some(sender), Some(args)) = (sender_opt, args_opt) {
                                let mut kind =
                                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
                                if unsafe { args.ProcessFailedKind(&mut kind) }.is_ok()
                                    && (kind
                                        == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                                        || kind
                                            == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE)
                                {
                                    let _ = unsafe { sender.Reload() };
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { wv.add_ProcessFailed(&pf_handler, &mut token) };
                }

                // WebMessageReceived -> управление настройками и Zapret только со страниц optic.local
                {
                    let cb = on_web_message.clone();
                    let mut token = Default::default();
                    let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                        move |_sender, args_opt| {
                            if let Some(args) = args_opt {
                                let mut src_raw = PWSTR::null();
                                if unsafe { args.Source(&mut src_raw) }.is_ok() {
                                    let src = take_pwstr(src_raw);
                                    if src.to_ascii_lowercase().starts_with("https://optic.local/")
                                    {
                                        let mut msg_raw = PWSTR::null();
                                        if unsafe { args.TryGetWebMessageAsString(&mut msg_raw) }
                                            .is_ok()
                                        {
                                            cb(take_pwstr(msg_raw));
                                        }
                                    }
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { wv.add_WebMessageReceived(&msg_handler, &mut token) };
                }

                // Навигация на начальный URL
                let h_url = HSTRING::from(initial_url.as_str());
                let _ = unsafe { wv.Navigate(&h_url) };

                on_ready(tab_id, ctrl, wv);
                Ok(())
            },
        ));

        let _ = unsafe { env.CreateCoreWebView2Controller(parent_hwnd, &handler) };
    }
}
