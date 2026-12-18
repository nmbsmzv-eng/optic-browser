use std::env;
use std::fs;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_HIDE};

use crate::dpi_proxy;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Опциональный встроенный бандл (вшивается при наличии assets/zapret_bundle.zip на ПК;
/// в git-репозиторий бинарный архив не коммитится).
const EMBEDDED_ZAPRET_ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded_zapret.zip"));

pub static DOWNLOADING: AtomicBool = AtomicBool::new(false);
pub static SYSTEM_BUSY: AtomicBool = AtomicBool::new(false);

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: HWND,
        lp_operation: PCWSTR,
        lp_file: PCWSTR,
        lp_parameters: PCWSTR,
        lp_directory: PCWSTR,
        n_show_cmd: i32,
    ) -> isize;
}

#[derive(Clone, Copy)]
pub struct ZapretProfileInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub bat: &'static str,
}

/// Все 24 официальных профиля из zapret-discord-youtube 2.0.0.
pub const ZAPRET_PROFILES: &[ZapretProfileInfo] = &[
    ZapretProfileInfo { id: "general", label: "General", bat: "general.bat" },
    ZapretProfileInfo { id: "alt1", label: "Alt 1", bat: "general (ALT).bat" },
    ZapretProfileInfo { id: "alt2", label: "Alt 2", bat: "general (ALT2).bat" },
    ZapretProfileInfo { id: "alt3", label: "Alt 3", bat: "general (ALT3).bat" },
    ZapretProfileInfo { id: "alt4", label: "Alt 4", bat: "general (ALT4).bat" },
    ZapretProfileInfo { id: "alt5", label: "Alt 5", bat: "general (ALT5).bat" },
    ZapretProfileInfo { id: "alt6", label: "Alt 6", bat: "general (ALT6).bat" },
    ZapretProfileInfo { id: "alt7", label: "Alt 7", bat: "general (ALT7).bat" },
    ZapretProfileInfo { id: "alt8", label: "Alt 8", bat: "general (ALT8).bat" },
    ZapretProfileInfo { id: "alt9", label: "Alt 9", bat: "general (ALT9).bat" },
    ZapretProfileInfo { id: "alt10", label: "Alt 10", bat: "general (ALT10).bat" },
    ZapretProfileInfo { id: "alt11", label: "Alt 11", bat: "general (ALT11).bat" },
    ZapretProfileInfo { id: "alt12", label: "Alt 12", bat: "general (ALT12).bat" },
    ZapretProfileInfo { id: "alt13", label: "Alt 13", bat: "general (ALT13).bat" },
    ZapretProfileInfo { id: "alt14", label: "Alt 14", bat: "general (ALT14).bat" },
    ZapretProfileInfo { id: "exp", label: "EXP", bat: "general (EXP).bat" },
    ZapretProfileInfo { id: "fake_tls_auto", label: "Fake TLS Auto", bat: "general (FAKE TLS AUTO).bat" },
    ZapretProfileInfo { id: "fake_tls_auto_alt1", label: "Fake TLS Auto Alt 1", bat: "general (FAKE TLS AUTO ALT).bat" },
    ZapretProfileInfo { id: "fake_tls_auto_alt2", label: "Fake TLS Auto Alt 2", bat: "general (FAKE TLS AUTO ALT2).bat" },
    ZapretProfileInfo { id: "fake_tls_auto_alt3", label: "Fake TLS Auto Alt 3", bat: "general (FAKE TLS AUTO ALT3).bat" },
    ZapretProfileInfo { id: "fake_tls_auto_alt4", label: "Fake TLS Auto Alt 4", bat: "general (FAKE TLS AUTO ALT4).bat" },
    ZapretProfileInfo { id: "simple_fake", label: "Simple Fake", bat: "general (SIMPLE FAKE).bat" },
    ZapretProfileInfo { id: "simple_fake_alt1", label: "Simple Fake Alt 1", bat: "general (SIMPLE FAKE ALT).bat" },
    ZapretProfileInfo { id: "simple_fake_alt2", label: "Simple Fake Alt 2", bat: "general (SIMPLE FAKE ALT2).bat" },
];

pub fn profile_index(id: &str) -> usize {
    let norm = id.trim().to_ascii_lowercase();
    ZAPRET_PROFILES
        .iter()
        .position(|p| p.id == norm)
        .unwrap_or(1) // Alt 1 по умолчанию
}

pub fn profile_by_id(id: &str) -> &'static ZapretProfileInfo {
    &ZAPRET_PROFILES[profile_index(id)]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZapretScope {
    BrowserOnly,
    SystemWinDivert,
}

impl ZapretScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BrowserOnly => "browser",
            Self::SystemWinDivert => "system",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("system") {
            Self::SystemWinDivert
        } else {
            Self::BrowserOnly
        }
    }
}

/// Применяет режим «Только браузер» мгновенно (без UAC, без блокировки UI-потока).
pub fn apply_browser_proxy(enabled: bool, profile_id: &str) {
    dpi_proxy::DPI_PROFILE_INDEX.store(profile_index(profile_id), Ordering::Relaxed);
    dpi_proxy::DPI_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn zapret_dir(exe_dir: &Path) -> PathBuf {
    let local_next = exe_dir.join("zapret");
    if local_next.join("bin").join("winws2.exe").exists() {
        return local_next;
    }
    env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| exe_dir.to_path_buf())
        .join("OpticBrowserRust")
        .join("zapret")
}

fn has_extracted_files(dir: &Path) -> bool {
    let has_bin = dir.join("bin").join("winws2.exe").exists()
        || dir.join("bin").join("winws.exe").exists();
    let has_bat = dir.join("general (ALT).bat").exists();
    has_bin && has_bat
}

pub fn is_installed(_exe_dir: &Path) -> bool {
    !EMBEDDED_ZAPRET_ZIP.is_empty()
}

pub fn ensure_extracted(exe_dir: &Path) -> Option<PathBuf> {
    let dir = zapret_dir(exe_dir);
    if has_extracted_files(&dir) {
        return Some(dir);
    }
    if EMBEDDED_ZAPRET_ZIP.is_empty() {
        return None;
    }

    let _ = fs::create_dir_all(&dir);
    let tmp_zip = dir.join("_embedded_zapret.zip");
    if fs::write(&tmp_zip, EMBEDDED_ZAPRET_ZIP).is_err() {
        return None;
    }

    let status = Command::new("tar.exe")
        .args([
            "-xf",
            &tmp_zip.to_string_lossy(),
            "-C",
            &dir.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    let ok = status.map(|s| s.success()).unwrap_or(false);
    if !ok {
        let ps = format!(
            "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
            tmp_zip.to_string_lossy().replace('\'', "''"),
            dir.to_string_lossy().replace('\'', "''")
        );
        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &ps,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    let _ = fs::remove_file(&tmp_zip);
    let chk = dir.join("utils").join("check_updates.enabled");
    if chk.exists() {
        let _ = fs::remove_file(&chk);
    }

    if has_extracted_files(&dir) {
        Some(dir)
    } else {
        None
    }
}

pub fn is_winws_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        if snap == INVALID_HANDLE_VALUE || snap.is_invalid() {
            return false;
        }
        let mut pe = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                if name == "winws2.exe" || name == "winws.exe" {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Асинхронная остановка winws2.exe в фоновом потоке (не блокирует UI и не вызывает RefCell-панику).
pub fn stop_winws_async(notify_hwnd: HWND, notify_msg: u32) {
    if !is_winws_running() {
        return;
    }
    let hwnd_raw = notify_hwnd.0 as usize;
    thread::spawn(move || {
        let params = HSTRING::from("/F /IM winws2.exe /IM winws.exe");
        unsafe {
            let _ = ShellExecuteW(
                HWND::default(),
                w!("runas"),
                w!("taskkill.exe"),
                PCWSTR(params.as_ptr()),
                PCWSTR::null(),
                SW_HIDE.0,
            );
        }
        if hwnd_raw != 0 && notify_msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), notify_msg, WPARAM(0), LPARAM(0));
            }
        }
    });
}

/// Асинхронный запуск выбранного из 24 профилей winws2.exe в фоновом потоке.
/// Использует HWND::default(), чтобы не запускать вложенный цикл сообщений окна браузера.
pub fn start_winws_async(
    exe_dir: PathBuf,
    profile_id: String,
    notify_hwnd: HWND,
    notify_msg: u32,
) {
    if SYSTEM_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = notify_hwnd.0 as usize;
    thread::spawn(move || {
        if let Some(dir) = ensure_extracted(&exe_dir) {
            let prof = profile_by_id(&profile_id);
            let bat = dir.join(prof.bat);
            if bat.exists() {
                let chk = dir.join("utils").join("check_updates.enabled");
                if chk.exists() {
                    let _ = fs::remove_file(&chk);
                }
                let cmd_line = format!(
                    "/c taskkill /F /IM winws2.exe /IM winws.exe >nul 2>&1 & call \"{}\"",
                    bat.to_string_lossy()
                );
                let h_params = HSTRING::from(cmd_line);
                let h_dir = HSTRING::from(dir.to_string_lossy().as_ref());
                unsafe {
                    let _ = ShellExecuteW(
                        HWND::default(),
                        w!("runas"),
                        w!("cmd.exe"),
                        PCWSTR(h_params.as_ptr()),
                        PCWSTR(h_dir.as_ptr()),
                        SW_HIDE.0,
                    );
                }
            }
        }
        SYSTEM_BUSY.store(false, Ordering::SeqCst);
        if hwnd_raw != 0 && notify_msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), notify_msg, WPARAM(0), LPARAM(0));
            }
        }
    });
}

pub fn start_download(exe_dir: PathBuf, hwnd: HWND, notify_msg: u32) {
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = hwnd.0 as usize;
    thread::spawn(move || {
        let zdir = zapret_dir(&exe_dir);
        let zdir_str = zdir.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "$ErrorActionPreference='Stop'; \
             $rel = Invoke-RestMethod -Uri 'https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest' -Headers @{{'User-Agent'='OPTIC'}}; \
             $asset = $rel.assets | Where-Object {{ $_.name -like '*.zip' }} | Select-Object -First 1; \
             if (-not $asset) {{ throw 'No zip asset' }}; \
             $zdir = '{zdir_str}'; \
             New-Item -ItemType Directory -Force -Path $zdir | Out-Null; \
             $zip = Join-Path $zdir 'zapret.zip'; \
             Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zip -UseBasicParsing; \
             Expand-Archive -Path $zip -DestinationPath $zdir -Force; \
             Remove-Item -Force $zip; \
             $sub = Get-ChildItem $zdir -Directory | Where-Object {{ $_.Name -like 'zapret-discord-youtube*' }} | Select-Object -First 1; \
             if ($sub) {{ Move-Item -Force \"$($sub.FullName)\\*\" $zdir; Remove-Item -Recurse -Force $sub.FullName }}; \
             $chk = Join-Path $zdir 'utils\\check_updates.enabled'; \
             if (Test-Path $chk) {{ Remove-Item -Force $chk }}"
        );

        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &ps,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        DOWNLOADING.store(false, Ordering::SeqCst);
        unsafe {
            let _ = PostMessageW(HWND(hwnd_raw as *mut _), notify_msg, WPARAM(0), LPARAM(0));
        }
    });
}
