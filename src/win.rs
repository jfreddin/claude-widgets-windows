//! Small Win32 helpers: an invisible window frame, tool-window style and z-layer,
//! the monitor list (with work areas), and "is the desktop covered?".

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::Foundation::{LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{STYLESTRUCT, WINDOWPOS, WM_DISPLAYCHANGE, WM_STYLECHANGING, WM_WINDOWPOSCHANGING};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_BOTTOM, HWND_TOPMOST, MONITORINFOF_PRIMARY,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// A connected display, in physical pixels. `work` excludes the taskbar.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub rect: Rect,
    pub work: Rect,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

/// Called (from the UI thread) when any widget window receives WM_DISPLAYCHANGE.
static ON_DISPLAY_CHANGE: OnceLock<Mutex<Box<dyn Fn() + Send>>> = OnceLock::new();

pub fn on_display_change(f: impl Fn() + Send + 'static) {
    let _ = ON_DISPLAY_CHANGE.set(Mutex::new(Box::new(f)));
}

/// Hook a widget window:
/// - WM_WINDOWPOSCHANGING: while `pinned` is false, every z-order change is forced to
///   HWND_BOTTOM, so clicking a widget or another window (on any monitor) never lifts
///   it above apps or pushes it out of sight. Pinned widgets pass through untouched.
/// - WM_STYLECHANGING: keeps WS_EX_TOOLWINDOW set even when tao rewrites the style.
/// - WM_DISPLAYCHANGE: forwarded to the host so it can rescue off-screen widgets.
/// `pinned` must outlive the window (the host keeps it in the same struct, dropped last).
pub fn install_layer_guard(hwnd: isize, pinned: &AtomicBool) {
    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, data: usize) -> LRESULT {
        unsafe {
            match msg {
                WM_WINDOWPOSCHANGING => {
                    let pinned = &*(data as *const AtomicBool);
                    let pos = &mut *(lp as *mut WINDOWPOS);
                    if !pinned.load(Ordering::Relaxed) && pos.flags & SWP_NOZORDER == 0 {
                        pos.hwndInsertAfter = HWND_BOTTOM;
                    }
                }
                // tao rewrites the extended style whenever it applies its own window flags,
                // which would drop WS_EX_TOOLWINDOW (and put the widget back in Alt-Tab
                // and the taskbar's window shuffling). Keep it a tool window, always.
                WM_STYLECHANGING if wp as i32 == GWL_EXSTYLE => {
                    let st = &mut *(lp as *mut STYLESTRUCT);
                    st.styleNew = (st.styleNew | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
                }
                WM_DISPLAYCHANGE => {
                    if let Some(f) = ON_DISPLAY_CHANGE.get() {
                        if let Ok(f) = f.lock() {
                            f();
                        }
                    }
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
    }
    unsafe {
        SetWindowSubclass(hwnd as HWND, Some(proc_), 1, pinned as *const AtomicBool as usize);
    }
}

/// Every active monitor with its work area. One cheap call; safe to run often.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        unsafe {
            let out = &mut *(data as *mut Vec<Monitor>);
            let mut mi: MONITORINFOEXW = std::mem::zeroed();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
                let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
                out.push(Monitor {
                    name: String::from_utf16_lossy(&mi.szDevice[..n]),
                    rect: mi.monitorInfo.rcMonitor.into(),
                    work: mi.monitorInfo.rcWork.into(),
                    primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        1
    }
    let mut out: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut out as *mut _ as LPARAM);
    }
    out
}

/// A stable name for a monitor setup, e.g. `\\.\DISPLAY1 2560x1440@0,0 | \\.\DISPLAY2 ...`.
/// Positions are saved per signature, so returning to a setup restores its layout.
pub fn layout_signature(mons: &[Monitor]) -> String {
    let mut parts: Vec<String> = mons
        .iter()
        .map(|m| {
            let r = m.rect;
            format!("{} {}x{}@{},{}", m.name, r.right - r.left, r.bottom - r.top, r.left, r.top)
        })
        .collect();
    parts.sort();
    parts.join(" | ")
}

/// WS_EX_TOOLWINDOW keeps widgets out of the taskbar and Alt+Tab.
pub fn set_tool_window(hwnd: isize) {
    unsafe {
        let hwnd = hwnd as HWND;
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = (ex | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | 0x0020 /* FRAMECHANGED */);
    }
}

/// Show without stealing focus and put the window in its layer:
/// pinned = above everything (HWND_TOPMOST), otherwise the desktop layer (HWND_BOTTOM).
pub fn show_in_layer(hwnd: isize, pinned: bool) {
    unsafe {
        let hwnd = hwnd as HWND;
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let after = if pinned { HWND_TOPMOST } else { HWND_BOTTOM };
        SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// Move and resize in one step (physical px), so a resize never shows a half-moved frame.
pub fn set_bounds(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        SetWindowPos(hwnd as HWND, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// True while the left mouse button is held (used to wait for the end of a drag).
pub fn mouse_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
}

/// Tell DWM to draw nothing of its own around a widget: no 8px corner clip, no 1px
/// border, no backdrop material. The page's CSS then owns the shape and the shadow.
pub fn make_frame_invisible(hwnd: isize) {
    let hwnd = hwnd as HWND;
    unsafe {
        let set = |attr: i32, value: u32| {
            DwmSetWindowAttribute(hwnd, attr as u32, &value as *const u32 as _, std::mem::size_of::<u32>() as u32);
        };
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32);
        set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE as u32);
    }
}

/// The monitor whose desktop is hidden by a maximized or full-screen foreground
/// window, if any. Unpinned widgets on that monitor only get their data paused;
/// their windows stay shown, so they're already there when the app is restored.
pub fn covered_monitor() -> Option<Rect> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == GetCurrentProcessId() {
            return None;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(fg, buf.as_mut_ptr(), buf.len() as i32);
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return None;
        }
        let m = mi.rcMonitor;
        if IsZoomed(fg) != 0 {
            return Some(m.into());
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(fg, &mut r) == 0 {
            return None;
        }
        (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then(|| m.into())
    }
}

// ---- Single instance ------------------------------------------------------------

use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

const MUTEX_NAME: &str = "Local\\ClaudeDeskWidgets.Host";
const OPEN_EVENT_NAME: &str = "Local\\ClaudeDeskWidgets.OpenManager";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Claim the one-host-per-user lock. Returns false when a host is already running.
/// The lock is held until this process exits.
pub fn claim_single_instance() -> bool {
    unsafe {
        let name = wide(MUTEX_NAME);
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !(h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS)
    }
}

/// From a second launch: ask the running host to open its Widget Manager. Lets that
/// process take the foreground, since this one (just launched by the user) may.
pub fn signal_open_manager() -> bool {
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        let name = wide(OPEN_EVENT_NAME);
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        !h.is_null() && SetEvent(h) != 0
    }
}

/// In the running host: call `f` every time another launch signals.
pub fn listen_open_manager(f: impl Fn() + Send + 'static) {
    let name = wide(OPEN_EVENT_NAME);
    let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) } as usize;
    if h == 0 {
        return;
    }
    std::thread::spawn(move || loop {
        if unsafe { WaitForSingleObject(h as HANDLE, INFINITE) } != 0 {
            return;
        }
        f();
    });
}

// ---- Recycle Bin ------------------------------------------------------------------

use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
};

/// Move a file or folder to the Recycle Bin, silently. Err holds the shell's code.
pub fn recycle(path: &std::path::Path) -> Result<(), i32> {
    // pFrom is a list of paths, each NUL-terminated, ending with an extra NUL.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && op.fAnyOperationsAborted == 0 { Ok(()) } else { Err(r) }
}

// ---- Cursor ownership: shadows are cosmetic ----------------------------------------
//
// Each widget window is its card plus a 16px transparent shadow margin, and neighbors
// sit 16px apart, so one widget's margin lies over the next one's edge (and its hover
// pill). A low-level mouse hook watches the cursor and picks the single widget that
// owns it; every other widget is made click-through (WS_EX_TRANSPARENT), so hovers and
// clicks over a shadow fall through to whatever is underneath. Nothing is focused or
// raised. The hook only does a few rectangle tests per move and wakes the host only
// when the owner changes.

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetMessageW, SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
};
use std::sync::atomic::{AtomicIsize, AtomicU32};

/// One widget as the cursor sees it, in physical screen px.
#[derive(Clone, Copy, Debug)]
pub struct HitTarget {
    pub hwnd: isize,
    /// The visible card: the window inset by the shadow buffer.
    pub card: Rect,
    /// The hover pill while it shows.
    pub pill: Option<Rect>,
    pub pinned: bool,
}

/// Which widget owns the cursor at (x, y), if any.
/// 1. A widget whose pill is showing keeps the cursor over its card or its pill, even
///    where the pill hangs over a neighbor.
/// 2. Otherwise only a card's own rectangle counts (pinned widgets first, since they
///    float above). Shadow margins never own the cursor.
pub fn cursor_owner(targets: &[HitTarget], x: i32, y: i32) -> Option<isize> {
    let pinned_first = |a: &&HitTarget| !a.pinned;
    let mut with_pill: Vec<&HitTarget> = targets.iter().filter(|t| t.pill.is_some()).collect();
    with_pill.sort_by_key(pinned_first);
    if let Some(t) = with_pill.into_iter().find(|t| t.card.contains(x, y) || t.pill.is_some_and(|p| p.contains(x, y))) {
        return Some(t.hwnd);
    }
    let mut on_card: Vec<&HitTarget> = targets.iter().filter(|t| t.card.contains(x, y)).collect();
    on_card.sort_by_key(pinned_first);
    on_card.first().map(|t| t.hwnd)
}

static TARGETS: Mutex<Vec<HitTarget>> = Mutex::new(Vec::new());
/// The owner last reported (0 = none).
static OWNER: AtomicIsize = AtomicIsize::new(0);
/// Mouse buttons held: ownership is frozen while any is down, so a click or a drag
/// never loses its window halfway.
static BUTTONS: AtomicU32 = AtomicU32::new(0);
static ON_OWNER: OnceLock<Box<dyn Fn(Option<isize>) + Send + Sync>> = OnceLock::new();

fn update_owner(x: i32, y: i32) -> Option<Option<isize>> {
    if BUTTONS.load(Ordering::Relaxed) != 0 {
        return None;
    }
    let owner = TARGETS.lock().ok().and_then(|t| cursor_owner(&t, x, y)).unwrap_or(0);
    (OWNER.swap(owner, Ordering::Relaxed) != owner).then_some((owner != 0).then_some(owner))
}

/// Replace the widget rectangles (after a spawn, move, resize, pin or hover change).
/// Returns the owner at the current cursor position, for the host to apply now.
pub fn set_hit_targets(targets: Vec<HitTarget>) -> Option<isize> {
    if let Ok(mut t) = TARGETS.lock() {
        *t = targets;
    }
    let mut pt = windows_sys::Win32::Foundation::POINT { x: i32::MIN, y: i32::MIN };
    unsafe { GetCursorPos(&mut pt) };
    update_owner(pt.x, pt.y);
    let o = OWNER.load(Ordering::Relaxed);
    (o != 0).then_some(o)
}

/// Start the hook on its own thread; `f` runs (on that thread) when the owner changes.
pub fn watch_cursor(f: impl Fn(Option<isize>) + Send + Sync + 'static) {
    if ON_OWNER.set(Box::new(f)).is_err() {
        return;
    }
    unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if code >= 0 {
                let pt = (*(lp as *const MSLLHOOKSTRUCT)).pt;
                let msg = wp as u32;
                let bit = match msg {
                    WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
                    WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
                    WM_MBUTTONDOWN | WM_MBUTTONUP => 4,
                    _ => 0,
                };
                match msg {
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                        BUTTONS.fetch_or(bit, Ordering::Relaxed);
                    }
                    WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                        BUTTONS.fetch_and(!bit, Ordering::Relaxed);
                    }
                    _ => {}
                }
                if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                    if let (Some(changed), Some(f)) = (update_owner(pt.x, pt.y), ON_OWNER.get()) {
                        f(changed);
                    }
                }
            }
            CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
        }
    }
    std::thread::Builder::new()
        .name("cursor-watch".into())
        .spawn(|| unsafe {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(std::ptr::null()), 0);
            if hook.is_null() {
                eprintln!("[widgets] cursor watcher failed to start; shadows will catch the cursor");
                return;
            }
            // A low-level hook runs inside this thread's message loop.
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        })
        .ok();
}
