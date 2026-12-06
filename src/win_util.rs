use crate::settings::MonitorMode;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use tray_icon::Icon;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, FILETIME, HWND, LPARAM, POINT, RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAKED,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, InvalidateRect, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GetTickCount, GetTickCount64, SYSTEM_INFO,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, ShellExecuteW, QUNS_BUSY, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetLayeredWindowAttributes, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    IsIconic, IsWindow, IsWindowVisible, KillTimer, MessageBoxW, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, WindowFromPoint, GWL_EXSTYLE,
    GW_HWNDPREV, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    MB_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

const MONITORINFOF_PRIMARY_FLAG: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: String,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work_x0: i32,
    pub work_y0: i32,
    pub work_x1: i32,
    pub work_y1: i32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn overlay_width(&self) -> u32 {
        self.width.max(640) as u32
    }

    pub fn overlay_height(&self) -> u32 {
        // Keep 1px margin at the bottom so DWM does not treat the topmost window as exclusive fullscreen.
        (self.height.max(480) - 1).max(1) as u32
    }

    pub fn capture_rect(&self) -> (i32, i32, u32, u32) {
        (
            self.x,
            self.y,
            self.width.max(1) as u32,
            self.height.max(1) as u32,
        )
    }

    /// Monitor-local work area `[x0, y0, x1, y1]` clamped to the overlay surface dimensions.
    /// Excludes any docked taskbar (top, bottom, left, or right) and equals `[0, 0, ow, oh]`
    /// when the taskbar is hidden or absent on this monitor.
    pub fn work_rect_local(&self) -> [f32; 4] {
        let ow = self.overlay_width() as f32;
        let oh = self.overlay_height() as f32;
        let x0 = (self.work_x0 as f32).clamp(0.0, ow);
        let y0 = (self.work_y0 as f32).clamp(0.0, oh);
        let x1 = (self.work_x1 as f32).clamp(x0, ow);
        let y1 = (self.work_y1 as f32).clamp(y0, oh);
        if x1 - x0 < 120.0 || y1 - y0 < 120.0 {
            [0.0, 0.0, ow, oh]
        } else {
            [x0, y0, x1, y1]
        }
    }

    pub fn same_geometry(&self, other: &Self) -> bool {
        self.id == other.id
            && self.x == other.x
            && self.y == other.y
            && self.width == other.width
            && self.height == other.height
    }
}

unsafe extern "system" fn enum_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(hmon, (&mut mi as *mut MONITORINFOEXW).cast()).as_bool() } {
        let rc = mi.monitorInfo.rcMonitor;
        let wr = mi.monitorInfo.rcWork;
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let work_x0 = (wr.left - rc.left).clamp(0, w);
        let work_y0 = (wr.top - rc.top).clamp(0, h);
        let work_x1 = (wr.right - rc.left).clamp(work_x0, w);
        let work_y1 = (wr.bottom - rc.top).clamp(work_y0, h);
        let nul = mi
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(mi.szDevice.len());
        let id = String::from_utf16_lossy(&mi.szDevice[..nul]);
        let is_primary = (mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY_FLAG) != 0;
        out.push(MonitorInfo {
            id,
            label: String::new(),
            x: rc.left,
            y: rc.top,
            width: w,
            height: h,
            work_x0,
            work_y0,
            work_x1,
            work_y1,
            is_primary,
        });
    }
    BOOL(1)
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitors_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }

    if monitors.is_empty() {
        let (x, y, w, h) = primary_overlay_rect();
        let full_h = (h + 1) as i32;
        monitors.push(MonitorInfo {
            id: "\\\\.\\DISPLAY1".to_string(),
            label: format!("Монитор 1 (Основной, {w}x{full_h})"),
            x,
            y,
            width: w as i32,
            height: full_h,
            work_x0: 0,
            work_y0: 0,
            work_x1: w as i32,
            work_y1: full_h,
            is_primary: true,
        });
        return monitors;
    }

    monitors.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
    });
    for (idx, m) in monitors.iter_mut().enumerate() {
        let n = idx + 1;
        m.label = if m.is_primary {
            format!("Монитор {n} (Основной, {}x{})", m.width, m.height)
        } else {
            format!("Монитор {n} ({}x{}, {},{})", m.width, m.height, m.x, m.y)
        };
    }
    monitors
}

pub fn resolve_target_monitors(
    all: &[MonitorInfo],
    mode: MonitorMode,
    target_id: &str,
) -> Vec<MonitorInfo> {
    if all.is_empty() {
        return enumerate_monitors();
    }
    match mode {
        MonitorMode::Primary => vec![all
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| all.first())
            .cloned()
            .unwrap()],
        MonitorMode::Single => vec![all
            .iter()
            .find(|m| m.id == target_id)
            .or_else(|| all.iter().find(|m| m.is_primary))
            .or_else(|| all.first())
            .cloned()
            .unwrap()],
        MonitorMode::All => all.iter().take(6).cloned().collect(),
    }
}

pub fn primary_overlay_rect() -> (i32, i32, u32, u32) {
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640);
    let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480);
    // Keep 1px margin at the bottom so DWM does not treat the topmost window as exclusive fullscreen.
    (0, 0, w as u32, (h - 1).max(1) as u32)
}

pub fn move_resize_overlay(window: &Window, x: i32, y: i32, w: u32, h: u32, topmost: bool) {
    window.set_outer_position(PhysicalPosition::new(x, y));
    let _ = window.request_inner_size(PhysicalSize::new(w, h));
    if let Some(hwnd) = hwnd_from_winit(window) {
        let z_target = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(z_target),
                x,
                y,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
        }
    }
}

pub fn cursor_screen_pos() -> (f32, f32) {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            return (pt.x as f32, pt.y as f32);
        }
    }
    (-9999.0, -9999.0)
}

pub fn cursor_local_pos(global: (f32, f32), mon: &MonitorInfo) -> (f32, f32) {
    if global.0 <= -9000.0 || global.1 <= -9000.0 {
        (-9999.0, -9999.0)
    } else {
        (global.0 - mon.x as f32, global.1 - mon.y as f32)
    }
}

pub fn is_left_mouse_down() -> bool {
    // Bit 15 indicates key/mouse button is currently held down.
    let state = unsafe { GetAsyncKeyState(0x01) };
    (state as u16 & 0x8000) != 0
}

fn idle_elapsed_sec_from_ticks(now_tick_ms: u32, last_input_tick_ms: u32) -> f32 {
    let elapsed_ms = now_tick_ms.wrapping_sub(last_input_tick_ms);
    (elapsed_ms as f32) * 0.001
}

/// Returns how many seconds have elapsed since the last system-wide keyboard or mouse input.
pub fn system_idle_seconds() -> f32 {
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut lii).as_bool() } {
        let now_ms = unsafe { GetTickCount() };
        idle_elapsed_sec_from_ticks(now_ms, lii.dwTime)
    } else {
        0.0
    }
}

fn hwnd_from_winit(window: &Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

pub fn configure_overlay_window_win32(window: &Window, edit_mode: bool, topmost: bool) {
    // Keep winit's WindowFlags::IGNORE_CURSOR_EVENT synchronized with Win32 WS_EX_LAYERED | WS_EX_TRANSPARENT.
    let _ = window.set_cursor_hittest(edit_mode);
    if let Some(hwnd) = hwnd_from_winit(window) {
        let z_target = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut next = (ex_style | (WS_EX_TOOLWINDOW.0 as isize)) & !(WS_EX_APPWINDOW.0 as isize);
            if edit_mode {
                next &= !(WS_EX_LAYERED.0 as isize);
                next &= !(WS_EX_TRANSPARENT.0 as isize);
                next &= !(WS_EX_NOACTIVATE.0 as isize);
            } else {
                next |= (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) as isize;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                Some(z_target),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn lift_ui_above_overlays(
    ui_window: &Window,
    preview_window: Option<&Window>,
    keep_ui_on_top: bool,
) {
    if !keep_ui_on_top {
        return;
    }
    for win in [Some(ui_window), preview_window].into_iter().flatten() {
        if let Some(hwnd) = hwnd_from_winit(win) {
            if unsafe { IsWindowVisible(hwnd).as_bool() } {
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
}

/// Locates the top-level Explorer window (`Progman` or `WorkerW`) that owns `SHELLDLL_DefView`
/// (the desktop wallpaper & icon layer) across Windows 10 and Windows 11.
pub fn find_desktop_host_hwnd() -> Option<HWND> {
    let progman_w: Vec<u16> = "Progman\0".encode_utf16().collect();
    let defview_w: Vec<u16> = "SHELLDLL_DefView\0".encode_utf16().collect();
    let workerw_w: Vec<u16> = "WorkerW\0".encode_utf16().collect();

    let progman = unsafe { FindWindowW(PCWSTR(progman_w.as_ptr()), PCWSTR::null()) }
        .ok()
        .filter(|h| !h.0.is_null());

    if let Some(pm) = progman {
        if let Ok(dv) = unsafe {
            FindWindowExW(Some(pm), None, PCWSTR(defview_w.as_ptr()), PCWSTR::null())
        } {
            if !dv.0.is_null() {
                return Some(pm);
            }
        }
    }

    let mut cur_worker: Option<HWND> = None;
    for _ in 0..64 {
        let Ok(worker) = (unsafe {
            FindWindowExW(None, cur_worker, PCWSTR(workerw_w.as_ptr()), PCWSTR::null())
        }) else {
            break;
        };
        if worker.0.is_null() {
            break;
        }
        if let Ok(dv) = unsafe {
            FindWindowExW(Some(worker), None, PCWSTR(defview_w.as_ptr()), PCWSTR::null())
        } {
            if !dv.0.is_null() {
                return Some(worker);
            }
        }
        cur_worker = Some(worker);
    }

    progman
}

/// Keeps click-through overlay windows in the non-topmost band immediately above the desktop
/// (`Progman`/`WorkerW` hosting `SHELLDLL_DefView`) and below all normal application windows,
/// including after `Win+D` (Show Desktop).
pub fn ensure_overlays_desktop_only(overlays: &[&Window]) {
    let ov_hwnds: Vec<HWND> = overlays
        .iter()
        .filter_map(|w| hwnd_from_winit(w))
        .filter(|&h| unsafe { IsWindowVisible(h).as_bool() })
        .collect();
    if ov_hwnds.is_empty() {
        return;
    }

    let mut stripped_topmost = false;
    for &h in &ov_hwnds {
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        if (ex & WS_EX_TOPMOST.0) != 0 {
            unsafe {
                let _ = SetWindowPos(
                    h,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            stripped_topmost = true;
        }
    }

    let Some(desktop_hwnd) = find_desktop_host_hwnd() else {
        for &h in &ov_hwnds {
            unsafe {
                let _ = SetWindowPos(
                    h,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        return;
    };

    // Fast path: if all visible overlays are already stacked directly above `desktop_hwnd`, do nothing.
    if !stripped_topmost {
        let mut cur = desktop_hwnd;
        let mut all_in_place = true;
        for _ in 0..ov_hwnds.len() {
            match unsafe { GetWindow(cur, GW_HWNDPREV) } {
                Ok(prev) if !prev.0.is_null() && ov_hwnds.contains(&prev) => {
                    cur = prev;
                }
                _ => {
                    all_in_place = false;
                    break;
                }
            }
        }
        if all_in_place {
            return;
        }
    }

    // Find the lowest non-overlay window directly above the desktop host.
    let mut cur = desktop_hwnd;
    let mut anchor: Option<HWND> = None;
    for _ in 0..128 {
        let Ok(prev) = (unsafe { GetWindow(cur, GW_HWNDPREV) }) else {
            break;
        };
        if prev.0.is_null() || prev == cur {
            break;
        }
        if !ov_hwnds.contains(&prev) {
            anchor = Some(prev);
            break;
        }
        cur = prev;
    }

    let insert_start = match anchor {
        Some(prev) => {
            let ex = unsafe { GetWindowLongPtrW(prev, GWL_EXSTYLE) } as u32;
            if (ex & WS_EX_TOPMOST.0) == 0 {
                prev
            } else {
                // Only topmost windows sit above desktop (e.g. empty desktop or Win+D):
                // place overlays at the top of the non-topmost band, directly above desktop.
                HWND_TOP
            }
        }
        None => HWND_TOP,
    };

    let mut insert_after = insert_start;
    for &h in &ov_hwnds {
        let ok = unsafe {
            SetWindowPos(
                h,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .is_ok();
        if !ok {
            // UIPI fallback if `insert_after` belongs to a higher-integrity window.
            unsafe {
                let _ = SetWindowPos(
                    h,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        insert_after = h;
    }
}

/// Keeps click-through overlay windows layered directly above the Windows taskbar
/// (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`) without stealing focus or covering
/// popups / always-on-top UI windows.
pub fn ensure_overlays_above_taskbar(
    overlays: &[&Window],
    ui_window: &Window,
    preview_window: Option<&Window>,
    keep_ui_on_top: bool,
) {
    let mut lifted_to_topmost = false;
    let mut class_buf = [0u16; 64];

    for ov in overlays {
        let Some(ov_hwnd) = hwnd_from_winit(ov) else {
            continue;
        };
        if unsafe { !IsWindowVisible(ov_hwnd).as_bool() } {
            continue;
        }

        // Walk upward in Z-order (GW_HWNDPREV) to check if a visible taskbar sits above this overlay.
        let mut highest_tray: Option<HWND> = None;
        let mut cur = ov_hwnd;
        for _ in 0..128 {
            let Ok(prev) = (unsafe { GetWindow(cur, GW_HWNDPREV) }) else {
                break;
            };
            if prev.0.is_null() || prev == cur {
                break;
            }
            if unsafe { IsWindowVisible(prev).as_bool() } {
                let clen = unsafe { GetClassNameW(prev, &mut class_buf) } as usize;
                if clen > 0 {
                    let cname = String::from_utf16_lossy(&class_buf[..clen]);
                    if matches!(cname.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                        highest_tray = Some(prev);
                    }
                }
            }
            cur = prev;
        }

        if let Some(tray_hwnd) = highest_tray {
            let insert_after = unsafe { GetWindow(tray_hwnd, GW_HWNDPREV) }
                .ok()
                .filter(|h| !h.0.is_null() && *h != ov_hwnd && *h != tray_hwnd);
            if let Some(above_tray) = insert_after {
                // Place overlay immediately above the taskbar while staying below Start menu / flyouts / UI.
                unsafe {
                    let _ = SetWindowPos(
                        ov_hwnd,
                        Some(above_tray),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        ov_hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                lifted_to_topmost = true;
            }
        }
    }

    if lifted_to_topmost {
        lift_ui_above_overlays(ui_window, preview_window, keep_ui_on_top);
    }
}

pub fn overlay_clickthrough_check(
    overlay: &Window,
    underlying: &Window,
    px: i32,
    py: i32,
) -> (bool, bool, isize) {
    let (Some(ov_hwnd), Some(ui_hwnd)) = (hwnd_from_winit(overlay), hwnd_from_winit(underlying)) else {
        return (false, false, 0);
    };
    unsafe {
        let ex_style = GetWindowLongPtrW(ov_hwnd, GWL_EXSTYLE);
        let hit = WindowFromPoint(POINT { x: px, y: py });
        (hit != ov_hwnd, hit == ui_hwnd, ex_style)
    }
}

/// Excludes (or restores) the overlay HWND from Windows screen capture (`WDA_EXCLUDEFROMCAPTURE`),
/// preventing feedback loops when Desktop Duplication reads underlying desktop pixels.
pub fn set_exclude_from_capture(window: &Window, exclude: bool) -> bool {
    let Some(hwnd) = hwnd_from_winit(window) else {
        return false;
    };
    let affinity = if exclude {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    unsafe { SetWindowDisplayAffinity(hwnd, affinity).is_ok() }
}

/// Returns false when another running copy already holds the named lock.
/// The handle is left open on purpose: Windows releases it when the process exits.
pub fn acquire_single_instance(name: &str) -> bool {
    let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        match CreateMutexW(None, false, PCWSTR(name_w.as_ptr())) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            // Denied means a copy with other rights owns the lock; any other failure
            // must not keep the app from starting.
            Err(e) => e.code() != ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

/// Opens a validated GitHub release HTTPS URL in the user's default browser.
pub fn open_github_url(url: &str) -> bool {
    if !url.starts_with("https://github.com/Nyashers/AmbientDesk") {
        return false;
    }
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    (res.0 as isize) > 32
}

/// Blocking dialog; the release build has no console to print to.
pub fn show_message_box(text: &str, error: bool) {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (text_w, title_w) = (wide(text), wide("AmbientDesk"));
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_TOPMOST | if error { MB_ICONERROR } else { MB_ICONINFORMATION },
        );
    }
}

/// Asks Windows 11 to round the corners of a frameless window. Returns false on Windows 10,
/// which has no such option.
pub fn round_window_corners(window: &Window) -> bool {
    let Some(hwnd) = hwnd_from_winit(window) else {
        return false;
    };
    let pref = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    }
    .is_ok()
}

/// Colours the thin border Windows 11 draws around a rounded window.
pub fn set_window_border_color(window: &Window, rgb: [u8; 3]) {
    let Some(hwnd) = hwnd_from_winit(window) else {
        return;
    };
    let colorref: u32 = rgb[0] as u32 | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&colorref as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub fn load_cyrillic_font_bytes() -> Option<Vec<u8>> {
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ];
    for p in candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}

const APP_ICON_ICO: &[u8] = include_bytes!("../assets/ambientdesk.ico");

/// Extracts an embedded PNG frame from a multi-resolution `.ico` buffer as RGBA8 pixels.
fn extract_ico_png_rgba(ico: &[u8], preferred_dim: u32) -> Option<(Vec<u8>, u32, u32)> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if ico.len() < 6 + count * 16 {
        return None;
    }
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let e = 6 + i * 16;
        let dim = match ico[e] {
            0 => 256u32,
            v => v as u32,
        };
        let size = u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]) as usize;
        let off = u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]) as usize;
        if off.checked_add(size).is_some_and(|end| end <= ico.len()) {
            let slice = &ico[off..off + size];
            // PNG signature check
            if slice.starts_with(b"\x89PNG\r\n\x1a\n") {
                if dim == preferred_dim {
                    best = Some((dim, slice));
                    break;
                }
                let dist = dim.abs_diff(preferred_dim);
                if best.is_none_or(|(bd, _)| dist < bd.abs_diff(preferred_dim)) {
                    best = Some((dim, slice));
                }
            }
        }
    }
    let (_, png_bytes) = best?;
    let img = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

pub fn build_tray_icon() -> Option<Icon> {
    if let Some((rgba, w, h)) = extract_ico_png_rgba(APP_ICON_ICO, 32) {
        if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
            return Some(icon);
        }
    }
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
            return;
        }
        let idx = ((y as usize) * size + (x as usize)) * 4;
        buf[idx..idx + 4].copy_from_slice(&c);
    };

    for i in 4..28 {
        set_px(&mut rgba, 15, i, [125, 211, 252, 255]);
        set_px(&mut rgba, 16, i, [240, 249, 255, 255]);
        set_px(&mut rgba, i, 15, [125, 211, 252, 255]);
        set_px(&mut rgba, i, 16, [240, 249, 255, 255]);
    }
    for i in 7..25 {
        set_px(&mut rgba, i, i, [255, 240, 185, 240]);
        set_px(&mut rgba, i, 31 - i, [255, 240, 185, 240]);
    }
    Icon::from_rgba(rgba, size as u32, size as u32).ok()
}

/// Small window icon (48x48) used for window captions and standard DPI taskbar slots.
pub fn build_window_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = extract_ico_png_rgba(APP_ICON_ICO, 48)?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

/// High-resolution icon (256x256) used by Windows taskbar and Alt-Tab switcher.
pub fn build_taskbar_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = extract_ico_png_rgba(APP_ICON_ICO, 256)?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

/// Detects exclusive or borderless fullscreen games/presentations/video players so the
/// overlay can pause and yield GPU/CPU automatically without disturbing foreground apps.
pub fn is_fullscreen_app_active(
    overlays: &[&Window],
    ui_window: &Window,
    preview_window: Option<&Window>,
) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return false;
    }

    // Never self-pause while any of our own overlays, settings UI, or preview window is focused.
    if overlays.iter().any(|w| hwnd_from_winit(w) == Some(fg))
        || hwnd_from_winit(ui_window) == Some(fg)
        || preview_window.and_then(hwnd_from_winit) == Some(fg)
    {
        return false;
    }

    if unsafe { IsIconic(fg).as_bool() } {
        return false;
    }

    let mut class_buf = [0u16; 64];
    let len = unsafe { GetClassNameW(fg, &mut class_buf) } as usize;
    let class_name = String::from_utf16_lossy(&class_buf[..len]);
    if matches!(
        class_name.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "Windows.UI.Core.CoreWindow"
    ) {
        return false;
    }

    let Ok(state) = (unsafe { SHQueryUserNotificationState() }) else {
        return false;
    };

    if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
        return true;
    }

    if state == QUNS_BUSY {
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(fg, &mut rc).is_ok() } {
            let hmon = unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            let (mw, mh) = if unsafe {
                GetMonitorInfoW(hmon, (&mut mi as *mut MONITORINFOEXW).cast()).as_bool()
            } {
                let mrc = mi.monitorInfo.rcMonitor;
                ((mrc.right - mrc.left).max(1), (mrc.bottom - mrc.top).max(1))
            } else {
                (
                    unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1),
                    unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1),
                )
            };
            let rw = rc.right - rc.left;
            let rh = rc.bottom - rc.top;
            return rw >= mw - 2 && rh >= mh - 2;
        }
    }

    false
}

#[derive(Debug, Clone, Copy)]
pub struct RawWindowLedge {
    pub hwnd: isize,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    pub is_taskbar: bool,
}

struct LedgeCollectCtx {
    exclude_hwnds: Vec<isize>,
    mon_x: f32,
    mon_y: f32,
    screen_w: f32,
    screen_h: f32,
    skip_bottom_taskbar: bool,
    occluders: Vec<[f32; 4]>,
    spans_scratch: Vec<(f32, f32)>,
    next_spans_scratch: Vec<(f32, f32)>,
    raw: Vec<RawWindowLedge>,
}

fn subtract_occluder_spans(
    spans: &mut Vec<(f32, f32)>,
    next_spans: &mut Vec<(f32, f32)>,
    ox0: f32,
    ox1: f32,
) {
    next_spans.clear();
    for &(sx0, sx1) in spans.iter() {
        if ox1 <= sx0 || ox0 >= sx1 {
            next_spans.push((sx0, sx1));
        } else {
            if ox0 - sx0 >= 48.0 {
                next_spans.push((sx0, ox0));
            }
            if sx1 - ox1 >= 48.0 {
                next_spans.push((ox1, sx1));
            }
        }
    }
    std::mem::swap(spans, next_spans);
}

unsafe extern "system" fn enum_window_ledges_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut LedgeCollectCtx) };
    let h_id = hwnd.0 as isize;
    if h_id == 0 || ctx.exclude_hwnds.contains(&h_id) {
        return BOOL(1);
    }

    if unsafe { !IsWindowVisible(hwnd).as_bool() } || unsafe { IsIconic(hwnd).as_bool() } {
        return BOOL(1);
    }

    let mut cloaked: u32 = 0;
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    let mut class_buf = [0u16; 64];
    let clen = unsafe { GetClassNameW(hwnd, &mut class_buf) } as usize;
    let class_name = String::from_utf16_lossy(&class_buf[..clen]);
    let is_taskbar = matches!(
        class_name.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    );

    if matches!(
        class_name.as_str(),
        "Progman"
            | "WorkerW"
            | "EdgeUiInputTopWndClass"
            | "DummyDwmListenerWindow"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostWindow"
            | "NotifyIconOverflowWindow"
    ) {
        return BOOL(1);
    }

    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if (ex_style & WS_EX_TRANSPARENT.0) != 0 {
        return BOOL(1);
    }
    if !is_taskbar && (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }
    if (ex_style & WS_EX_LAYERED.0) != 0 {
        let mut alpha: u8 = 255;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)) }
            .is_ok()
            && (flags.0 & LWA_ALPHA.0) != 0
            && alpha < 36
        {
            return BOOL(1);
        }
    }

    let mut rc = RECT::default();
    let got_bounds = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rc as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        || unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok();
    if !got_bounds {
        return BOOL(1);
    }

    let raw_w = (rc.right - rc.left) as f32;
    let raw_h = (rc.bottom - rc.top) as f32;
    let min_h = if is_taskbar { 20.0 } else { 36.0 };
    if raw_w < 88.0 || raw_h < min_h {
        return BOOL(1);
    }

    let local_left = rc.left as f32 - ctx.mon_x;
    let local_right = rc.right as f32 - ctx.mon_x;
    let ry0 = rc.top as f32 - ctx.mon_y;
    let ry1 = rc.bottom as f32 - ctx.mon_y;
    if local_right <= 0.0
        || local_left >= ctx.screen_w
        || ry1 <= 0.0
        || ry0 >= ctx.screen_h
    {
        return BOOL(1);
    }

    let rx0 = local_left.clamp(0.0, ctx.screen_w);
    let rx1 = local_right.clamp(0.0, ctx.screen_w);
    if rx1 - rx0 < 48.0 {
        return BOOL(1);
    }

    // Skip duplicate bottom-taskbar ledge when bottom drifts already handle the taskbar edge
    let skip_this_ledge = is_taskbar && ctx.skip_bottom_taskbar && ry0 > ctx.screen_h * 0.5;
    // Collect unoccluded visible horizontal segments along the window's top frame border
    if !skip_this_ledge && ry0 >= 22.0 && ry0 <= ctx.screen_h - 14.0 {
        ctx.spans_scratch.clear();
        ctx.spans_scratch.push((rx0, rx1));
        for occ in &ctx.occluders {
            if occ[1] <= ry0 + 1.5 && occ[3] > ry0 + 3.0 {
                subtract_occluder_spans(
                    &mut ctx.spans_scratch,
                    &mut ctx.next_spans_scratch,
                    occ[0] - 2.0,
                    occ[2] + 2.0,
                );
                if ctx.spans_scratch.is_empty() {
                    break;
                }
            }
        }
        for &(sx0, sx1) in &ctx.spans_scratch {
            if sx1 - sx0 >= 48.0 {
                ctx.raw.push(RawWindowLedge {
                    hwnd: h_id,
                    x0: sx0,
                    x1: sx1,
                    y: ry0,
                    is_taskbar,
                });
            }
        }
    }

    // Register this opaque window as an occluder for windows further down the Z-order
    if ctx.occluders.len() < 48 {
        ctx.occluders.push([
            rx0,
            ry0.clamp(0.0, ctx.screen_h),
            rx1,
            ry1.clamp(0.0, ctx.screen_h),
        ]);
    }

    BOOL(1)
}

/// Enumerates visible top-level windows and the taskbar in top-to-bottom Z-order, returning
/// non-occluded horizontal top-edge ledges (`x0..x1` in monitor-local pixels at `y`) where snow can settle.
pub fn collect_window_ledges(
    exclude_overlays: &[&Window],
    mon_x: f32,
    mon_y: f32,
    screen_w: f32,
    screen_h: f32,
    max_ledges: usize,
    skip_bottom_taskbar: bool,
) -> Vec<RawWindowLedge> {
    let exclude_hwnds: Vec<isize> = exclude_overlays
        .iter()
        .filter_map(|w| hwnd_from_winit(w).map(|h| h.0 as isize))
        .collect();
    let mut ctx = LedgeCollectCtx {
        exclude_hwnds,
        mon_x,
        mon_y,
        screen_w: screen_w.max(1.0),
        screen_h: screen_h.max(1.0),
        skip_bottom_taskbar,
        occluders: Vec::with_capacity(24),
        spans_scratch: Vec::with_capacity(4),
        next_spans_scratch: Vec::with_capacity(4),
        raw: Vec::with_capacity(max_ledges.max(8)),
    };

    unsafe {
        let _ = EnumWindows(
            Some(enum_window_ledges_proc),
            LPARAM(&mut ctx as *mut LedgeCollectCtx as isize),
        );
    }

    if ctx.raw.len() > max_ledges {
        // Keep taskbar segments first, then widest visible top edges
        ctx.raw.sort_by(|a, b| {
            b.is_taskbar
                .cmp(&a.is_taskbar)
                .then_with(|| (b.x1 - b.x0).total_cmp(&(a.x1 - a.x0)))
        });
        ctx.raw.truncate(max_ledges);
    }
    ctx.raw
}

const MODAL_TIMER_ID: usize = 0x5753_0001;
const MODAL_MAX_OVERLAYS: usize = 8;
static MODAL_HOST_HWND: AtomicIsize = AtomicIsize::new(0);
static MODAL_LAST_WAIT_MS: AtomicU64 = AtomicU64::new(0);
static MODAL_OVERLAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static MODAL_PREVIEW_ACTIVE: AtomicBool = AtomicBool::new(false);
static MODAL_PREVIEW_HWND: AtomicIsize = AtomicIsize::new(0);
static MODAL_TIMER_ARMED: AtomicBool = AtomicBool::new(false);
static MODAL_TIMER_INTERVAL_MS: AtomicU32 = AtomicU32::new(33);
static MODAL_OVERLAY_HWNDS: [AtomicIsize; MODAL_MAX_OVERLAYS] = [
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
    AtomicIsize::new(0),
];

unsafe extern "system" fn modal_keepalive_proc(_: HWND, _: u32, _: usize, _: u32) {
    let now_ms = unsafe { GetTickCount64() };
    let last_ms = MODAL_LAST_WAIT_MS.load(Ordering::Relaxed);
    // Only invalidate when a Win32 modal loop (tray TrackPopupMenu, window move/size drag)
    // has stalled winit's `about_to_wait` for > 28 ms.
    if now_ms.saturating_sub(last_ms) <= 28 {
        return;
    }

    if MODAL_OVERLAY_ACTIVE.load(Ordering::Relaxed) {
        for slot in &MODAL_OVERLAY_HWNDS {
            let raw = slot.load(Ordering::Relaxed);
            if raw != 0 {
                let h = HWND(raw as *mut std::ffi::c_void);
                if unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() } {
                    unsafe {
                        let _ = InvalidateRect(Some(h), None, false);
                    }
                }
            }
        }
    }

    if MODAL_PREVIEW_ACTIVE.load(Ordering::Relaxed) {
        let raw = MODAL_PREVIEW_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let h = HWND(raw as *mut std::ffi::c_void);
            if unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() } {
                unsafe {
                    let _ = InvalidateRect(Some(h), None, false);
                }
            }
        }
    }
}

/// Returns true while Windows is running a modal move/size/menu loop that stalled `about_to_wait`.
pub fn is_in_modal_loop() -> bool {
    let last_ms = MODAL_LAST_WAIT_MS.load(Ordering::Relaxed);
    if last_ms == 0 {
        return false;
    }
    let now_ms = unsafe { GetTickCount64() };
    now_ms.saturating_sub(last_ms) > 32
}

pub fn install_modal_keepalive_timer(host_win: &Window, interval_ms: u32) {
    if let Some(h) = hwnd_from_winit(host_win) {
        MODAL_HOST_HWND.store(h.0 as isize, Ordering::Relaxed);
        MODAL_LAST_WAIT_MS.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
        let interval = interval_ms.clamp(14, 50);
        MODAL_TIMER_INTERVAL_MS.store(interval, Ordering::Relaxed);
        MODAL_TIMER_ARMED.store(true, Ordering::Relaxed);
        unsafe {
            let _ = SetTimer(Some(h), MODAL_TIMER_ID, interval, Some(modal_keepalive_proc));
        }
    }
}

pub fn update_modal_keepalive_targets(
    overlays: &[&Window],
    preview: Option<&Window>,
    active_overlay: bool,
    active_preview: bool,
) {
    MODAL_OVERLAY_ACTIVE.store(active_overlay, Ordering::Relaxed);
    MODAL_PREVIEW_ACTIVE.store(active_preview, Ordering::Relaxed);
    for (i, slot) in MODAL_OVERLAY_HWNDS.iter().enumerate() {
        let raw = overlays
            .get(i)
            .and_then(|w| hwnd_from_winit(w))
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        slot.store(raw, Ordering::Relaxed);
    }
    let pv_raw = preview
        .and_then(hwnd_from_winit)
        .map(|h| h.0 as isize)
        .unwrap_or(0);
    MODAL_PREVIEW_HWND.store(pv_raw, Ordering::Relaxed);

    // The timer only repaints overlay/preview during Win32 modal loops (never ui_window itself,
    // which owns the SC_MOVE DirectComposition surface being dragged).
    let want_timer = active_overlay || active_preview;
    if MODAL_TIMER_ARMED.swap(want_timer, Ordering::Relaxed) != want_timer {
        let raw = MODAL_HOST_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let host = HWND(raw as *mut std::ffi::c_void);
            unsafe {
                if want_timer {
                    let _ = SetTimer(
                        Some(host),
                        MODAL_TIMER_ID,
                        MODAL_TIMER_INTERVAL_MS.load(Ordering::Relaxed),
                        Some(modal_keepalive_proc),
                    );
                } else {
                    let _ = KillTimer(Some(host), MODAL_TIMER_ID);
                }
            }
        }
    }
}

pub fn notify_about_to_wait_alive() {
    MODAL_LAST_WAIT_MS.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

pub fn uninstall_modal_keepalive_timer() {
    MODAL_OVERLAY_ACTIVE.store(false, Ordering::Relaxed);
    MODAL_PREVIEW_ACTIVE.store(false, Ordering::Relaxed);
    MODAL_TIMER_ARMED.store(false, Ordering::Relaxed);
    let raw = MODAL_HOST_HWND.swap(0, Ordering::Relaxed);
    if raw != 0 {
        let h = HWND(raw as *mut std::ffi::c_void);
        if unsafe { IsWindow(Some(h)).as_bool() } {
            unsafe {
                let _ = KillTimer(Some(h), MODAL_TIMER_ID);
            }
        }
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_process_cpu_and_ram_raw() -> (u64, f32) {
    unsafe {
        let proc = GetCurrentProcess();
        let (mut creation, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let cpu_100ns = if GetProcessTimes(proc, &mut creation, &mut exit, &mut kernel, &mut user)
            .is_ok()
        {
            filetime_to_u64(kernel).saturating_add(filetime_to_u64(user))
        } else {
            0
        };

        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ram_mb = if GetProcessMemoryInfo(
            proc,
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .is_ok()
        {
            (pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)) as f32
        } else {
            0.0
        };
        (cpu_100ns, ram_mb)
    }
}

/// Periodically samples real OS process CPU utilization (% of all logical cores)
/// and working-set RAM footprint (MB) using Win32 process counters.
pub struct ProcessPerfSampler {
    prev_proc_100ns: u64,
    prev_wall: std::time::Instant,
    logical_cpus: u32,
    pub cpu_percent: f32,
    pub ram_mb: f32,
}

impl Default for ProcessPerfSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessPerfSampler {
    pub fn new() -> Self {
        let mut sys = SYSTEM_INFO::default();
        unsafe { GetSystemInfo(&mut sys) };
        let logical_cpus = sys.dwNumberOfProcessors.max(1);
        let (cpu_100ns, ram_mb) = read_process_cpu_and_ram_raw();
        Self {
            prev_proc_100ns: cpu_100ns,
            prev_wall: std::time::Instant::now(),
            logical_cpus,
            cpu_percent: 0.0,
            ram_mb,
        }
    }

    pub fn logical_cpus(&self) -> u32 {
        self.logical_cpus
    }

    pub fn maybe_refresh(&mut self, min_interval_ms: u64) {
        let elapsed = self.prev_wall.elapsed();
        if elapsed < std::time::Duration::from_millis(min_interval_ms) {
            return;
        }
        let wall_100ns = elapsed.as_secs_f64() * 10_000_000.0;
        let (cur_100ns, ram_mb) = read_process_cpu_and_ram_raw();
        self.ram_mb = ram_mb;

        if wall_100ns > 1.0 && cur_100ns >= self.prev_proc_100ns {
            let delta_proc = (cur_100ns - self.prev_proc_100ns) as f64;
            let raw_pct =
                ((delta_proc / (wall_100ns * (self.logical_cpus as f64))) * 100.0).clamp(0.0, 100.0)
                    as f32;
            self.cpu_percent = if self.cpu_percent <= 0.001 {
                raw_pct
            } else {
                self.cpu_percent * 0.55 + raw_pct * 0.45
            };
        }
        self.prev_proc_100ns = cur_100ns;
        self.prev_wall = std::time::Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                id: "\\\\.\\DISPLAY1".to_string(),
                label: "M1".to_string(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                work_x0: 0,
                work_y0: 40,
                work_x1: 1920,
                work_y1: 1080,
                is_primary: true,
            },
            MonitorInfo {
                id: "\\\\.\\DISPLAY2".to_string(),
                label: "M2".to_string(),
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
                work_x0: 0,
                work_y0: 0,
                work_x1: 1920,
                work_y1: 1040,
                is_primary: false,
            },
        ]
    }

    #[test]
    fn monitor_work_rect_local_covers_all_taskbar_positions() {
        let base = MonitorInfo {
            id: "D1".to_string(),
            label: "M1".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x0: 0,
            work_y0: 0,
            work_x1: 1920,
            work_y1: 1080,
            is_primary: true,
        };
        // Hidden / absent taskbar -> full overlay bounds (1920 x 1079)
        assert_eq!(base.work_rect_local(), [0.0, 0.0, 1920.0, 1079.0]);

        // Top taskbar (40px)
        let top = MonitorInfo { work_y0: 40, ..base.clone() };
        assert_eq!(top.work_rect_local(), [0.0, 40.0, 1920.0, 1079.0]);
        assert!(base.same_geometry(&top));
        assert_ne!(base, top);

        // Bottom taskbar (40px)
        let bottom = MonitorInfo { work_y1: 1040, ..base.clone() };
        assert_eq!(bottom.work_rect_local(), [0.0, 0.0, 1920.0, 1040.0]);

        // Left taskbar (62px)
        let left = MonitorInfo { work_x0: 62, ..base.clone() };
        assert_eq!(left.work_rect_local(), [62.0, 0.0, 1920.0, 1079.0]);

        // Right taskbar (62px)
        let right = MonitorInfo { work_x1: 1858, ..base };
        assert_eq!(right.work_rect_local(), [0.0, 0.0, 1858.0, 1079.0]);
    }

    #[test]
    fn resolve_monitors_handles_modes_and_negative_coords() {
        let all = sample_monitors();
        let prim = resolve_target_monitors(&all, MonitorMode::Primary, "\\\\.\\DISPLAY2");
        assert_eq!(prim.len(), 1);
        assert!(prim[0].is_primary);

        let single = resolve_target_monitors(&all, MonitorMode::Single, "\\\\.\\DISPLAY2");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].x, -1920);
        assert_eq!(cursor_local_pos((-1000.0, 200.0), &single[0]), (920.0, 200.0));

        let both = resolve_target_monitors(&all, MonitorMode::All, "");
        assert_eq!(both.len(), 2);
    }

    #[test]
    fn second_single_instance_lock_is_refused() {
        let name = format!("WinterSnow_Rust_test_lock_{}", std::process::id());
        assert!(acquire_single_instance(&name));
        assert!(!acquire_single_instance(&name));
    }

    #[test]
    fn embedded_ico_decodes_for_tray_window_and_taskbar() {
        assert!(build_tray_icon().is_some());
        assert!(build_window_icon().is_some());
        assert!(build_taskbar_icon().is_some());
    }

    #[test]
    fn idle_elapsed_handles_u32_tick_wrap() {
        assert!((idle_elapsed_sec_from_ticks(15_000, 10_000) - 5.0).abs() < 1e-4);
        // Simulate GetTickCount wrapping past u32::MAX after 49.7 days of uptime.
        let before_wrap = u32::MAX - 1_500;
        let after_wrap = 2_500;
        assert!((idle_elapsed_sec_from_ticks(after_wrap, before_wrap) - 4.001).abs() < 1e-3);
    }
}
