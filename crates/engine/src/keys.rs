//! Global hotkeys (RegisterHotKey on a dedicated message thread) and synthetic key presses
//! for the push-to-talk helper (SendInput).
//!
//! Hotkey syntax: "Alt+2", "Ctrl+Shift+F", "Num7", "F14", "Pause". The binding set can be
//! replaced at any time (board switches); registration failures are reported per id.

use parking_lot::Mutex;
use std::sync::Arc;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    MAP_VIRTUAL_KEY_TYPE, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP,
    MOUSEINPUT, MapVirtualKeyW, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}

const VK_XBUTTON1: u32 = 0x05;
const VK_XBUTTON2: u32 = 0x06;

impl Hotkey {
    /// Parses "F9", "Alt+F10", "Ctrl+Shift+S", "Num7", "Mouse4" (mouse only for push-to-talk).
    pub fn parse(s: &str) -> Option<Self> {
        let mut modifiers = 0u32;
        let mut vk = None;
        for part in s.split('+').map(|p| p.trim().to_ascii_uppercase()) {
            match part.as_str() {
                "CTRL" | "CONTROL" => modifiers |= MOD_CONTROL.0,
                "ALT" => modifiers |= MOD_ALT.0,
                "SHIFT" => modifiers |= MOD_SHIFT.0,
                "WIN" => modifiers |= MOD_WIN.0,
                "" => return None,
                key => {
                    if vk.is_some() {
                        return None;
                    }
                    vk = Some(parse_key(key)?)
                }
            }
        }
        Some(Self { modifiers, vk: vk? })
    }

    pub fn is_mouse(&self) -> bool {
        matches!(self.vk, VK_XBUTTON1 | VK_XBUTTON2)
    }
}

fn parse_key(k: &str) -> Option<u32> {
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x70 + n - 1);
    }
    let b = k.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(b[0] as u32);
    }
    if let Some(n) = k.strip_prefix("NUM").and_then(|n| n.parse::<u32>().ok()) {
        return (n <= 9).then_some(0x60 + n);
    }
    Some(match k {
        "NUMMULTIPLY" => 0x6A,
        "NUMADD" => 0x6B,
        "NUMSUBTRACT" => 0x6D,
        "NUMDECIMAL" => 0x6E,
        "NUMDIVIDE" => 0x6F,
        "DELETE" | "DEL" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "INSERT" | "INS" => 0x2D,
        "PAUSE" => 0x13,
        "PRINTSCREEN" | "PRTSC" => 0x2C,
        "SCROLLLOCK" => 0x91,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "SPACE" => 0x20,
        "CAPSLOCK" => 0x14,
        "TAB" => 0x09,
        "MOUSE4" => VK_XBUTTON1,
        "MOUSE5" => VK_XBUTTON2,
        _ => return None,
    })
}

type PressFn = Box<dyn Fn(i32) + Send>;
type ResultFn = Box<dyn Fn(Vec<i32>) + Send>;

/// The hotkey thread. Dropping it does not stop the thread (it lives as long as the app).
pub struct Hotkeys {
    thread_id: u32,
    pending: Arc<Mutex<Vec<(i32, Hotkey)>>>,
}

impl Hotkeys {
    /// `on_press(id)` fires for each press; `on_result(failed_ids)` after every `set`.
    pub fn start(on_press: impl Fn(i32) + Send + 'static, on_result: impl Fn(Vec<i32>) + Send + 'static) -> Self {
        let pending: Arc<Mutex<Vec<(i32, Hotkey)>>> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let p = pending.clone();
        let on_press: PressFn = Box::new(on_press);
        let on_result: ResultFn = Box::new(on_result);
        std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || run(p, tx, on_press, on_result))
            .expect("spawn hotkey thread");
        let thread_id = rx.recv().expect("hotkey thread started");
        Self { thread_id, pending }
    }

    /// Replaces the registered set.
    pub fn set(&self, binds: Vec<(i32, Hotkey)>) {
        *self.pending.lock() = binds;
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(0));
        }
    }
}

fn run(pending: Arc<Mutex<Vec<(i32, Hotkey)>>>, ready: std::sync::mpsc::Sender<u32>, on_press: PressFn, on_result: ResultFn) {
    let mut msg = MSG::default();
    unsafe {
        // Creates this thread's message queue before anyone posts to it.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
    }
    let mut registered: Vec<i32> = Vec::new();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_HOTKEY {
            on_press(msg.wParam.0 as i32);
        } else if msg.message == WM_APP {
            for id in registered.drain(..) {
                unsafe {
                    let _ = UnregisterHotKey(None, id);
                }
            }
            let binds = pending.lock().clone();
            let mut failed = Vec::new();
            for (id, hk) in binds {
                if hk.is_mouse() {
                    failed.push(id);
                    continue;
                }
                let mods = HOT_KEY_MODIFIERS(hk.modifiers | MOD_NOREPEAT.0);
                match unsafe { RegisterHotKey(None, id, mods, hk.vk) } {
                    Ok(()) => registered.push(id),
                    Err(e) => {
                        tracing::warn!(?hk, "hotkey registration failed: {e}");
                        failed.push(id);
                    }
                }
            }
            on_result(failed);
        }
    }
}

/// Presses (`down`) or releases a key combination, e.g. Discord's push-to-talk key.
pub fn send(hk: Hotkey, down: bool) {
    let mut inputs: Vec<INPUT> = Vec::new();
    let key = |vk: u32| -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk, MAP_VIRTUAL_KEY_TYPE(0)) } as u16;
        let mut flags = KEYEVENTF_SCANCODE;
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk as u16), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    };
    let mods: Vec<u32> = [(MOD_CONTROL.0, 0x11), (MOD_ALT.0, 0x12), (MOD_SHIFT.0, 0x10), (MOD_WIN.0, 0x5B)]
        .into_iter()
        .filter(|(m, _)| hk.modifiers & m != 0)
        .map(|(_, vk)| vk)
        .collect();
    let main = if hk.is_mouse() {
        let xbutton = if hk.vk == VK_XBUTTON1 { 1 } else { 2 };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: xbutton,
                    dwFlags: if down { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    } else {
        key(hk.vk)
    };
    if down {
        inputs.extend(mods.iter().map(|&m| key(m)));
        inputs.push(main);
    } else {
        inputs.push(main);
        inputs.extend(mods.iter().rev().map(|&m| key(m)));
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Whether a key or mouse button combination is physically held right now. Reading state
/// (not injecting input) works in every game, including ones with kernel anti-cheat.
pub fn is_down(hk: Hotkey) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let held = |vk: u32| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
    let mods_ok = [(MOD_CONTROL.0, 0x11), (MOD_ALT.0, 0x12), (MOD_SHIFT.0, 0x10), (MOD_WIN.0, 0x5B)]
        .into_iter()
        .all(|(m, vk)| hk.modifiers & m == 0 || held(vk));
    mods_ok && held(hk.vk)
}

// ---------------------------------------------------------------------------------------
// Side-button capture. The web view uses the mouse back/forward buttons for navigation, so
// the settings page can't rely on seeing them; a short-lived low-level mouse hook does.

use std::sync::atomic::{AtomicU32, Ordering};
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static CAPTURE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

unsafe extern "system" fn side_button_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, LLMHF_INJECTED, MSLLHOOKSTRUCT, WM_XBUTTONDOWN};
    if code >= 0 && wparam.0 as u32 == WM_XBUTTONDOWN {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.flags & LLMHF_INJECTED == 0 {
            let which = (info.mouseData >> 16) & 0xffff;
            if which == 1 || which == 2 {
                CAPTURED.store(which, Ordering::Relaxed);
                // Swallow this press so the web view doesn't navigate back/forward.
                return windows::Win32::Foundation::LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Waits (up to `timeout`) for a physical side-button press: "Mouse4" (back) or "Mouse5"
/// (forward). `cancel` returning true stops early (a keyboard key was chosen instead).
pub fn capture_side_button(timeout: std::time::Duration, cancel: impl Fn() -> bool) -> Option<&'static str> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        MsgWaitForMultipleObjects, PM_REMOVE, QS_ALLINPUT, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL,
    };
    let _one_at_a_time = CAPTURE_LOCK.lock();
    CAPTURED.store(0, Ordering::Relaxed);
    let start = std::time::Instant::now();
    unsafe {
        let module = GetModuleHandleW(None).ok().map(|m| m.into());
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(side_button_hook), module, 0).ok()?;
        let mut msg = MSG::default();
        // Low-level hooks run while this thread pumps messages.
        while CAPTURED.load(Ordering::Relaxed) == 0 && start.elapsed() < timeout && !cancel() {
            MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT);
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {}
        }
        let _ = UnhookWindowsHookEx(hook);
    }
    match CAPTURED.swap(0, Ordering::Relaxed) {
        1 => Some("Mouse4"),
        2 => Some("Mouse5"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys() {
        assert_eq!(Hotkey::parse("F9"), Some(Hotkey { modifiers: 0, vk: 0x78 }));
        assert_eq!(Hotkey::parse("alt+2"), Some(Hotkey { modifiers: MOD_ALT.0, vk: b'2' as u32 }));
        assert_eq!(
            Hotkey::parse("Ctrl+Alt+PageDown"),
            Some(Hotkey { modifiers: MOD_CONTROL.0 | MOD_ALT.0, vk: 0x22 })
        );
        assert_eq!(Hotkey::parse("Num7"), Some(Hotkey { modifiers: 0, vk: 0x67 }));
        assert_eq!(Hotkey::parse("Mouse5").map(|h| h.is_mouse()), Some(true));
        assert_eq!(Hotkey::parse("Ctrl+"), None);
        assert_eq!(Hotkey::parse("A+B"), None);
        assert_eq!(Hotkey::parse("F25"), None);
    }
}
