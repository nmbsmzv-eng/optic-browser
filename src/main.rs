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
    CreateIconFromResourceEx, CreateWindowExW, DispatchMessageW, GetMessageW, LoadCursorW,
    RegisterClassW, SendMessageW, SetTimer, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, LR_DEFAULTCOLOR, MSG, SW_SHOW,
    WM_SETICON, WNDCLASSW, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

const EMBEDDED_ICON_ICO: &[u8] = include_bytes!("../assets/optic.ico");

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

    // Устанавливаем фирменную иконку OPTIC на панель задач и Alt+Tab
    unsafe {
        if let Some(big) = create_hicon_from_ico(EMBEDDED_ICON_ICO, 48) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                windows::Win32::Foundation::WPARAM(ICON_BIG as usize),
                windows::Win32::Foundation::LPARAM(big.0 as isize),
            );
        }
        if let Some(small) = create_hicon_from_ico(EMBEDDED_ICON_ICO, 16) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                windows::Win32::Foundation::WPARAM(ICON_SMALL as usize),
                windows::Win32::Foundation::LPARAM(small.0 as isize),
            );
        }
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

fn create_hicon_from_ico(ico: &[u8], target_size: u8) -> Option<HICON> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(usize, usize)> = None;
    let mut best_diff = i32::MAX;

    for i in 0..count {
        let entry = 6 + i * 16;
        if entry + 16 > ico.len() {
            break;
        }
        let w = ico[entry];
        let size_px = if w == 0 { 256 } else { w as i32 };
        let byte_len = u32::from_le_bytes([
            ico[entry + 8],
            ico[entry + 9],
            ico[entry + 10],
            ico[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            ico[entry + 12],
            ico[entry + 13],
            ico[entry + 14],
            ico[entry + 15],
        ]) as usize;

        if offset + byte_len <= ico.len() {
            let diff = (size_px - target_size as i32).abs();
            if diff < best_diff {
                best_diff = diff;
                best = Some((offset, byte_len));
            }
        }
    }

    let (offset, len) = best?;
    let slice = &ico[offset..offset + len];
    unsafe {
        CreateIconFromResourceEx(
            slice,
            true,
            0x0003_0000,
            target_size as i32,
            target_size as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}

fn create_main_window() -> HWND {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("OpticBrowserRustWindow");

        let hicon = create_hicon_from_ico(EMBEDDED_ICON_ICO, 32).unwrap_or_default();

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: hicon,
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
