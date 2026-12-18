#![windows_subsystem = "windows"]

mod adblock;
mod config;
mod dpi_proxy;
mod gfx;
mod memory;
mod tab;
mod theme;
mod ui;
mod zapret;

use std::cell::RefCell;
use std::env;
use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2EnvironmentOptions,
};
use webview2_com::{CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwareness, PROCESS_PER_MONITOR_DPI_AWARE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetMessageW, LoadCursorW, RegisterClassW, SetTimer,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, IDC_ARROW, MSG, SW_SHOW,
    WNDCLASSW, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

use crate::config::Config;
use crate::ui::{main_wnd_proc, AppState, APP_STATE, TIMER_RAM_GUARD};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let _gdiplus = gfx::GdiPlusGuard::init();

    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    let mut cfg = Config::load_from_dir(&exe_dir);
    if let Some(arg_url) = env::args().nth(1) {
        if !arg_url.trim().is_empty() {
            cfg.home_url = arg_url;
        }
    }

    let hwnd = create_main_window();
    if hwnd.is_invalid() {
        unsafe { CoUninitialize() };
        return;
    }

    // Включаем тёмный заголовок окна Windows 10/11
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            size_of::<i32>() as u32,
        );
    }

    let state = Rc::new(RefCell::new(AppState::new(hwnd, exe_dir, cfg.clone())));
    state.borrow_mut().relayout();

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state.clone());
    });

    // Проверка бюджета и фоновых вкладок каждые 2 секунды (меньше нагрузки на CPU).
    unsafe {
        let _ = SetTimer(hwnd, TIMER_RAM_GUARD, 2000, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    // Запускаем фоновый монитор ОЗУ (UI-поток читает атомики за 0 мс)
    memory::start_background_monitor();

    // Запускаем локальный DPI-прокси (работает строго только для OPTIC Browser)
    let proxy_port = dpi_proxy::start_local_proxy();
    let scope = zapret::ZapretScope::from_str(&cfg.zapret_scope);
    zapret::apply_browser_proxy(
        cfg.zapret_enabled && scope == zapret::ZapretScope::BrowserOnly,
        &cfg.zapret_profile,
    );

    if cfg.zapret_enabled && scope == zapret::ZapretScope::SystemWinDivert {
        let exe_dir_ref = state.borrow().app_dir.clone();
        zapret::start_winws_async(
            exe_dir_ref,
            cfg.zapret_profile.clone(),
            hwnd,
            crate::ui::MSG_ZAPRET_CHANGED,
        );
    }

    // Инициализация WebView2 Environment с флагами Chromium и локальным прокси
    let user_data_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("OpticBrowserRust")
        .join("Profile");

    let chromium_args = cfg.build_chromium_args(proxy_port);
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(chromium_args);
    }

    let state_env = state.clone();
    let home_url = cfg.home_url.clone();
    let env_handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |_hr, env_opt| {
            if let Some(env) = env_opt {
                state_env.borrow_mut().env = Some(env);
                AppState::open_new_tab(&state_env, home_url.clone(), true);
            }
            Ok(())
        }));

    let h_user_data = HSTRING::from(user_data_dir.to_string_lossy().as_ref());
    let env_options: ICoreWebView2EnvironmentOptions = options.into();
    unsafe {
        let _ = CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &h_user_data,
            &env_options,
            &env_handler,
        );
    }

    // Главный цикл сообщений Win32
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CoUninitialize();
    }
}

fn create_main_window() -> HWND {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("OpticBrowserRustWindow");

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };

        RegisterClassW(&wc);

        CreateWindowExW(
            Default::default(),
            class_name,
            w!("OPTIC Browser (Rust)"),
            WS_POPUP
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_CLIPCHILDREN
                | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1320,
            840,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or(HWND::default())
    }
}
