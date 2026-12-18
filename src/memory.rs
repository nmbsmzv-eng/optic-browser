use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION,
    PROCESS_SET_QUOTA,
};

const QUOTA_LIMITS_HARDWS_MIN_DISABLE: u32 = 0x0000_0002;
const QUOTA_LIMITS_HARDWS_MAX_ENABLE: u32 = 0x0000_0004;

static MONITOR_STARTED: AtomicBool = AtomicBool::new(false);
static TRACKED_BROWSER_PID: AtomicU32 = AtomicU32::new(0);
static CACHED_HOST_BYTES: AtomicU64 = AtomicU64::new(0);
static CACHED_WV_BYTES: AtomicU64 = AtomicU64::new(0);
static CACHED_WV_PROCS: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[link(name = "psapi")]
extern "system" {
    fn EmptyWorkingSet(h_process: HANDLE) -> BOOL;
    fn GetProcessMemoryInfo(
        h_process: HANDLE,
        ppsmem_counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    fn SetProcessWorkingSetSize(
        h_process: HANDLE,
        dw_minimum_working_set_size: usize,
        dw_maximum_working_set_size: usize,
    ) -> BOOL;

    fn SetProcessWorkingSetSizeEx(
        h_process: HANDLE,
        dw_minimum_working_set_size: usize,
        dw_maximum_working_set_size: usize,
        flags: u32,
    ) -> BOOL;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryStats {
    pub host_ws_bytes: u64,
    pub webview_ws_bytes: u64,
    pub webview_process_count: u32,
}

impl MemoryStats {
    pub fn total_mb(&self) -> f64 {
        (self.host_ws_bytes + self.webview_ws_bytes) as f64 / (1024.0 * 1024.0)
    }
}

pub fn set_tracked_browser_pid(pid: u32) {
    if pid != 0 {
        TRACKED_BROWSER_PID.store(pid, Ordering::Relaxed);
    }
}

/// Мгновенное чтение статистики ОЗУ с UI-потока без системных вызовов (0 мс задержки).
pub fn cached_stats() -> MemoryStats {
    MemoryStats {
        host_ws_bytes: CACHED_HOST_BYTES.load(Ordering::Relaxed),
        webview_ws_bytes: CACHED_WV_BYTES.load(Ordering::Relaxed),
        webview_process_count: CACHED_WV_PROCS.load(Ordering::Relaxed),
    }
}

/// Запускает фоновый поток мониторинга ОЗУ (раз в 2 секунды), полностью разгружая UI-поток.
pub fn start_background_monitor() {
    if MONITOR_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(|| loop {
        let pid = TRACKED_BROWSER_PID.load(Ordering::Relaxed);
        let st = collect_stats(pid);
        CACHED_HOST_BYTES.store(st.host_ws_bytes, Ordering::Relaxed);
        CACHED_WV_BYTES.store(st.webview_ws_bytes, Ordering::Relaxed);
        CACHED_WV_PROCS.store(st.webview_process_count, Ordering::Relaxed);
        thread::sleep(Duration::from_secs(2));
    });
}

/// Быстрый обход дерева дочерних процессов без HashMap/HashSet-аллокаций.
pub fn get_descendant_pids(root_pid: u32, extra_root_pid: u32) -> Vec<u32> {
    let mut pairs: Vec<(u32, u32)> = Vec::with_capacity(256);

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        if snap == INVALID_HANDLE_VALUE || snap.is_invalid() {
            return Vec::new();
        }

        let mut pe = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                pairs.push((pe.th32ProcessID, pe.th32ParentProcessID));
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    let mut frontier: Vec<u32> = Vec::with_capacity(16);
    let mut result: Vec<u32> = Vec::with_capacity(16);

    if root_pid != 0 {
        frontier.push(root_pid);
    }
    if extra_root_pid != 0 && extra_root_pid != root_pid {
        frontier.push(extra_root_pid);
        result.push(extra_root_pid);
    }

    let mut cursor = 0;
    while cursor < frontier.len() {
        let parent = frontier[cursor];
        cursor += 1;
        for &(pid, ppid) in &pairs {
            if ppid == parent && pid != root_pid && !result.contains(&pid) {
                result.push(pid);
                frontier.push(pid);
            }
        }
    }

    result
}

fn query_working_set(h_process: HANDLE) -> u64 {
    let mut pmc = ProcessMemoryCounters {
        cb: size_of::<ProcessMemoryCounters>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetProcessMemoryInfo(h_process, &mut pmc, pmc.cb).as_bool() {
            pmc.working_set_size as u64
        } else {
            0
        }
    }
}

pub fn collect_stats(webview_browser_pid: u32) -> MemoryStats {
    let mut stats = MemoryStats::default();
    let self_pid = unsafe { GetCurrentProcessId() };
    stats.host_ws_bytes = query_working_set(unsafe { GetCurrentProcess() });

    let pids = get_descendant_pids(self_pid, webview_browser_pid);
    for pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
                if !h.is_invalid() {
                    stats.webview_ws_bytes += query_working_set(h);
                    stats.webview_process_count += 1;
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    stats
}

fn apply_hard_working_set_cap(h_process: HANDLE, min_bytes: usize, mut max_bytes: usize) {
    if max_bytes <= min_bytes {
        max_bytes = min_bytes + 2 * 1024 * 1024;
    }
    unsafe {
        let ok = SetProcessWorkingSetSizeEx(
            h_process,
            min_bytes,
            max_bytes,
            QUOTA_LIMITS_HARDWS_MAX_ENABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
        );
        if !ok.as_bool() {
            let _ = EmptyWorkingSet(h_process);
            let _ = SetProcessWorkingSetSize(h_process, usize::MAX, usize::MAX);
        }
    }
}

/// Мягкий, плавный тримминг в фоновом потоке (без page-fault фризов на 60 FPS видео).
/// Сбрасывает только реально неиспользуемые страницы и обновляет кэш статистики.
pub fn soft_trim_async(webview_browser_pid: u32) {
    thread::spawn(move || {
        let self_pid = unsafe { GetCurrentProcessId() };
        let self_handle = unsafe { GetCurrentProcess() };
        unsafe {
            let _ = SetProcessWorkingSetSize(self_handle, usize::MAX, usize::MAX);
        }
        for pid in get_descendant_pids(self_pid, webview_browser_pid) {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, pid)
                {
                    if !h.is_invalid() {
                        let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                        let _ = CloseHandle(h);
                    }
                }
            }
        }
        let st = collect_stats(webview_browser_pid);
        CACHED_HOST_BYTES.store(st.host_ws_bytes, Ordering::Relaxed);
        CACHED_WV_BYTES.store(st.webview_ws_bytes, Ordering::Relaxed);
        CACHED_WV_PROCS.store(st.webview_process_count, Ordering::Relaxed);
    });
}

/// Асинхронное применение потолка Working Set (вызывается в фоне, чтобы UI оставался 60 FPS).
/// Когда `protect_media_smoothness == true` (активный YouTube / видео), вместо жёсткого
/// QUOTA_LIMITS_HARDWS_MAX_ENABLE (вызывающего дропы FPS) выполняется мягкий тримминг.
pub fn enforce_ram_budget_async(
    webview_browser_pid: u32,
    max_budget_mb: u32,
    protect_media_smoothness: bool,
) {
    if protect_media_smoothness {
        soft_trim_async(webview_browser_pid);
        return;
    }

    thread::spawn(move || {
        enforce_ram_budget(webview_browser_pid, max_budget_mb);
        let st = collect_stats(webview_browser_pid);
        CACHED_HOST_BYTES.store(st.host_ws_bytes, Ordering::Relaxed);
        CACHED_WV_BYTES.store(st.webview_ws_bytes, Ordering::Relaxed);
        CACHED_WV_PROCS.store(st.webview_process_count, Ordering::Relaxed);
    });
}

pub fn enforce_ram_budget(webview_browser_pid: u32, max_budget_mb: u32) {
    let budget_mb = max_budget_mb.max(60) as u64;
    let self_pid = unsafe { GetCurrentProcessId() };
    let self_handle = unsafe { GetCurrentProcess() };

    let host_cap_mb = 8u64;
    apply_hard_working_set_cap(
        self_handle,
        1024 * 1024,
        (host_cap_mb * 1024 * 1024) as usize,
    );

    let pids = get_descendant_pids(self_pid, webview_browser_pid);
    if pids.is_empty() {
        return;
    }

    let wv_budget_bytes = budget_mb.saturating_sub(host_cap_mb + 4).max(40) * 1024 * 1024;

    let mut alive: Vec<(u32, u64)> = Vec::with_capacity(pids.len());
    let mut total_weight: u64 = 0;

    for pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
                if !h.is_invalid() {
                    let ws = query_working_set(h).max(2 * 1024 * 1024);
                    let _ = CloseHandle(h);
                    alive.push((pid, ws));
                    total_weight += ws;
                }
            }
        }
    }

    if alive.is_empty() || total_weight == 0 {
        return;
    }

    let min_child = 2 * 1024 * 1024usize;
    for (pid, weight) in alive {
        let share = (weight as f64) / (total_weight as f64);
        let cap = ((share * (wv_budget_bytes as f64)) as usize).max(6 * 1024 * 1024);
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, pid) {
                if !h.is_invalid() {
                    apply_hard_working_set_cap(h, min_child, cap);
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

pub fn trim_all_processes_async(webview_browser_pid: u32, max_budget_mb: u32) {
    thread::spawn(move || {
        let self_pid = unsafe { GetCurrentProcessId() };
        let self_handle = unsafe { GetCurrentProcess() };
        unsafe {
            let _ = EmptyWorkingSet(self_handle);
            let _ = SetProcessWorkingSetSize(self_handle, usize::MAX, usize::MAX);
        }

        for pid in get_descendant_pids(self_pid, webview_browser_pid) {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, pid)
                {
                    if !h.is_invalid() {
                        let _ = EmptyWorkingSet(h);
                        let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                        let _ = CloseHandle(h);
                    }
                }
            }
        }
        enforce_ram_budget(webview_browser_pid, max_budget_mb);
        let st = collect_stats(webview_browser_pid);
        CACHED_HOST_BYTES.store(st.host_ws_bytes, Ordering::Relaxed);
        CACHED_WV_BYTES.store(st.webview_ws_bytes, Ordering::Relaxed);
        CACHED_WV_PROCS.store(st.webview_process_count, Ordering::Relaxed);
    });
}
