//! Foreground app tracking (auto-switching boards per game) and the list of running apps
//! a board can be linked to.

use serde::Serialize;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, GW_OWNER, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

fn exe_of(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path).file_name().map(|f| f.to_string_lossy().to_lowercase())
    }
}

fn title_of(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

/// Lowercase exe name of the foreground window ("valorant-win64-shipping.exe").
pub fn foreground_exe() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    exe_of(hwnd)
}

/// Calls `on_change(exe)` whenever the foreground app changes (polled once a second).
pub fn watch(on_change: impl Fn(String) + Send + 'static) {
    std::thread::Builder::new()
        .name("foreground".into())
        .spawn(move || {
            let mut last = String::new();
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                if let Some(exe) = foreground_exe() {
                    if exe != last {
                        last = exe.clone();
                        on_change(exe);
                    }
                }
            }
        })
        .expect("spawn foreground watcher");
}

#[derive(Clone, Debug, Serialize)]
pub struct RunningApp {
    pub exe: String,
    pub title: String,
}

/// Never offered for linking: the shell and common non-game apps would only cause flapping.
const SKIP: &[&str] = &["explorer.exe", "textinputhost.exe", "shellexperiencehost.exe", "searchhost.exe", "applicationframehost.exe", "systemsettings.exe", "startmenuexperiencehost.exe", "lockapp.exe"];

/// Apps with a visible top-level window, one entry per exe.
pub fn running_apps() -> Vec<RunningApp> {
    let mut out: Vec<RunningApp> = Vec::new();
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lp.0 as *mut Vec<RunningApp>) };
        unsafe {
            let visible = IsWindowVisible(hwnd).as_bool();
            let owned = GetWindow(hwnd, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false);
            let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if visible && !owned && !tool {
                let title = title_of(hwnd);
                if !title.trim().is_empty() {
                    if let Some(exe) = exe_of(hwnd) {
                        if !SKIP.contains(&exe.as_str()) && !out.iter().any(|a| a.exe == exe) {
                            out.push(RunningApp { exe, title });
                        }
                    }
                }
            }
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out
}
