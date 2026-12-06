use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, TranslateMessage,
    HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_HOTKEY,
};

const WM_APPLY_HOTKEYS: u32 = 0x8001;
const WM_QUIT_HOTKEYS: u32 = 0x8002;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    TogglePause = 1,
    ToggleFrost = 2,
    MeltDrifts = 3,
    NextProfile = 4,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 4] = [
        Self::TogglePause,
        Self::ToggleFrost,
        Self::MeltDrifts,
        Self::NextProfile,
    ];

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::TogglePause => "Пауза / продолжить снег",
            Self::ToggleFrost => "Вкл / выкл иней",
            Self::MeltDrifts => "Растопить сугробы",
            Self::NextProfile => "Следующий профиль",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk: u32,
}

pub const HOTKEY_COMBO_CHOICES: &[&str] = &[
    "Выкл",
    "Ctrl+Alt+S",
    "Ctrl+Alt+I",
    "Ctrl+Alt+M",
    "Ctrl+Alt+P",
    "Ctrl+Shift+S",
    "Ctrl+Shift+I",
    "Ctrl+Shift+M",
    "Ctrl+Shift+P",
    "Alt+Shift+S",
    "F8",
    "F9",
    "F10",
    "F11",
];

pub fn parse_hotkey(raw: &str) -> Option<HotkeyBinding> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("выкл")
        || trimmed.eq_ignore_ascii_case("пусто")
    {
        return None;
    }

    let mut mods = 0u32;
    let mut key_tok: Option<&str> = None;
    for part in trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "alt" => mods |= MOD_ALT.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" => mods |= MOD_WIN.0,
            _ => key_tok = Some(part),
        }
    }

    let key = key_tok?;
    let vk = parse_vk(key)?;
    Some(HotkeyBinding { modifiers: mods, vk })
}

fn parse_vk(tok: &str) -> Option<u32> {
    let upper = tok.trim().to_ascii_uppercase();
    if upper.len() == 1 {
        let ch = upper.as_bytes()[0];
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x70 + (n - 1));
            }
        }
    }
    match upper.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "PAUSE" => Some(0x13),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PGUP" | "PAGEUP" => Some(0x21),
        "PGDN" | "PAGEDOWN" => Some(0x22),
        _ => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct HotkeyDesired {
    pub enabled: bool,
    pub combos: [String; 4],
}

#[derive(Debug, Clone, Default)]
pub struct HotkeyStatuses {
    pub errors: [Option<String>; 4],
}

struct HotkeyShared {
    desired: Mutex<HotkeyDesired>,
    statuses: Mutex<HotkeyStatuses>,
    hwnd_raw: AtomicIsize,
}

pub struct HotkeyManager {
    shared: Arc<HotkeyShared>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HotkeyManager {
    pub fn new<F>(desired: HotkeyDesired, on_hotkey: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        let shared = Arc::new(HotkeyShared {
            desired: Mutex::new(desired),
            statuses: Mutex::new(HotkeyStatuses::default()),
            hwnd_raw: AtomicIsize::new(0),
        });
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(1);
        let st = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("global-hotkeys".to_string())
            .spawn(move || hotkey_thread_loop(st, ready_tx, Box::new(on_hotkey)))
            .ok();
        let _ = ready_rx.recv_timeout(std::time::Duration::from_millis(500));
        Self { shared, handle }
    }

    pub fn update(&self, desired: HotkeyDesired) {
        let changed = if let Ok(mut g) = self.shared.desired.lock() {
            if g.enabled == desired.enabled && g.combos == desired.combos {
                false
            } else {
                *g = desired;
                true
            }
        } else {
            false
        };
        if changed {
            let raw = self.shared.hwnd_raw.load(Ordering::Acquire);
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(raw as *mut c_void)),
                        WM_APPLY_HOTKEYS,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    pub fn statuses(&self) -> [Option<String>; 4] {
        self.shared
            .statuses
            .lock()
            .map(|g| g.errors.clone())
            .unwrap_or_default()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        let raw = self.shared.hwnd_raw.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_QUIT_HOTKEYS,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn apply_registrations(hwnd: HWND, shared: &HotkeyShared) {
    let desired = match shared.desired.lock() {
        Ok(g) => g.clone(),
        Err(_) => return,
    };
    let mut errors: [Option<String>; 4] = Default::default();

    for (idx, action) in HotkeyAction::ALL.iter().enumerate() {
        let id = *action as i32;
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        if !desired.enabled {
            continue;
        }
        let combo = desired.combos[idx].trim();
        if combo.is_empty()
            || combo.eq_ignore_ascii_case("выкл")
            || combo.eq_ignore_ascii_case("none")
        {
            continue;
        }
        match parse_hotkey(combo) {
            Some(b) => {
                let res = unsafe {
                    RegisterHotKey(
                        Some(hwnd),
                        id,
                        HOT_KEY_MODIFIERS(b.modifiers | MOD_NOREPEAT.0),
                        b.vk,
                    )
                };
                if res.is_err() {
                    errors[idx] = Some("Занято / конфликт".to_string());
                }
            }
            None => {
                errors[idx] = Some("Неверный формат".to_string());
            }
        }
    }

    if let Ok(mut s) = shared.statuses.lock() {
        s.errors = errors;
    }
}

fn hotkey_thread_loop(
    shared: Arc<HotkeyShared>,
    ready_tx: mpsc::SyncSender<()>,
    on_hotkey: Box<dyn Fn(HotkeyAction) + Send>,
) {
    let class_w = to_wide_null("STATIC");
    let title_w = to_wide_null("AmbientDeskHotkeys");
    let hinst = unsafe { GetModuleHandleW(None) }.ok();
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            hinst.map(|h| h.into()),
            None,
        )
    };

    let Ok(hwnd) = hwnd else {
        let _ = ready_tx.try_send(());
        return;
    };

    shared.hwnd_raw.store(hwnd.0 as isize, Ordering::Release);
    apply_registrations(hwnd, &shared);
    let _ = ready_tx.try_send(());

    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, Some(hwnd), 0, 0) };
        if r.0 <= 0 {
            break;
        }
        match msg.message {
            WM_APPLY_HOTKEYS => apply_registrations(hwnd, &shared),
            WM_QUIT_HOTKEYS => break,
            WM_HOTKEY => {
                let id = msg.wParam.0 as i32;
                if let Some(action) = HotkeyAction::ALL.iter().copied().find(|a| *a as i32 == id) {
                    on_hotkey(action);
                }
            }
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    for action in HotkeyAction::ALL {
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), action as i32);
        }
    }
    shared.hwnd_raw.store(0, Ordering::Release);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid_and_invalid_hotkeys() {
        let b = parse_hotkey("Ctrl+Alt+S").expect("valid hotkey");
        assert_eq!(b.modifiers, MOD_CONTROL.0 | MOD_ALT.0);
        assert_eq!(b.vk, b'S' as u32);

        let f9 = parse_hotkey("F9").expect("F9");
        assert_eq!(f9.modifiers, 0);
        assert_eq!(f9.vk, 0x78);

        assert!(parse_hotkey("Выкл").is_none());
        assert!(parse_hotkey("").is_none());
        assert!(parse_hotkey("Ctrl+Alt+???").is_none());
    }
}
