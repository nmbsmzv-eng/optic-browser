use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::size_of;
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

pub fn get_descendant_pids(root_pid: u32, extra_root_pid: u32) -> Vec<u32> {
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();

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
                children_map
                    .entry(pe.th32ParentProcessID)
                    .or_default()
                    .push(pe.th32ProcessID);
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    let mut result = Vec::new();

    if root_pid != 0 {
        visited.insert(root_pid);
        queue.push_back(root_pid);
    }
    if extra_root_pid != 0 && visited.insert(extra_root_pid) {
        queue.push_back(extra_root_pid);
        result.push(extra_root_pid);
    }

    while let Some(curr) = queue.pop_front() {
        if let Some(kids) = children_map.get(&curr) {
            for &kid in kids {
                if visited.insert(kid) {
                    result.push(kid);
                    queue.push_back(kid);
                }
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

const MIB: u64 = 1024 * 1024;
const PAGE: u64 = 4096;

fn apply_hard_working_set_cap(handle: HANDLE, bytes: u64) {
    unsafe {
        // Windows expects a positive minimum and may reject quota changes.
        let result = SetProcessWorkingSetSizeEx(
            handle,
            PAGE as usize,
            bytes as usize,
            QUOTA_LIMITS_HARDWS_MAX_ENABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
        );
        if !result.as_bool() {
            let _ = EmptyWorkingSet(handle);
        }
    }
}

fn working_set_limits(weights: &[u64], budget: u64) -> Vec<u64> {
    let count = weights.len() as u64;
    let floor = (budget / count.max(1) / 4).min(8 * MIB) / PAGE * PAGE;
    let remainder = budget - floor * count;
    let total: u64 = weights.iter().sum();
    weights
        .iter()
        .map(|&weight| {
            let share =
                (u128::from(remainder) * u128::from(weight) / u128::from(total.max(1))) as u64;
            floor + share / PAGE * PAGE
        })
        .collect()
}

/// Apply per-process resident limits with a reserve for processes that start between samples.
pub fn enforce_ram_budget(webview_browser_pid: u32, max_budget_mb: u32) {
    let budget = u64::from(max_budget_mb) * MIB;
    let host_limit = (budget / 10).min(24 * MIB) / PAGE * PAGE;
    let webview_limit = budget * 94 / 100 - host_limit;
    let self_pid = unsafe { GetCurrentProcessId() };
    let processes: Vec<_> = get_descendant_pids(self_pid, webview_browser_pid)
        .into_iter()
        .filter_map(|pid| unsafe {
            let handle =
                OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, pid).ok()?;
            Some((handle, query_working_set(handle).max(2 * MIB)))
        })
        .collect();
    if processes.is_empty() {
        return;
    }
    let weights: Vec<_> = processes.iter().map(|(_, weight)| *weight).collect();
    apply_hard_working_set_cap(unsafe { GetCurrentProcess() }, host_limit);
    for ((handle, _), limit) in processes
        .into_iter()
        .zip(working_set_limits(&weights, webview_limit))
    {
        apply_hard_working_set_cap(handle, limit.max(PAGE));
        let _ = unsafe { CloseHandle(handle) };
    }
}

pub fn trim_all_processes(webview_browser_pid: u32) {
    let self_pid = unsafe { GetCurrentProcessId() };
    for pid in get_descendant_pids(self_pid, webview_browser_pid) {
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SET_QUOTA, false, pid) {
                let _ = EmptyWorkingSet(handle);
                let _ = CloseHandle(handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_limits_fit_even_with_many_small_renderers() {
        let budget = 445 * MIB;
        let mut weights = vec![2 * MIB; 32];
        weights[0] = 220 * MIB;
        let limits = working_set_limits(&weights, budget);
        assert!(limits.iter().sum::<u64>() <= budget);
        assert!(limits
            .iter()
            .all(|limit| *limit >= PAGE && *limit % PAGE == 0));
        assert!(limits[0] > limits[1]);
    }
}
