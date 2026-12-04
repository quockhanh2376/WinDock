//! Keeps the widget on the desktop layer.
//!
//! The widget is a normal transparent top-level window that is forced to the
//! bottom of the z-order (just above the desktop), so every other window covers
//! it. When the desktop itself becomes the foreground window and nothing covers
//! the widget (e.g. after Win+D / "Show desktop"), it is temporarily raised so it
//! stays visible; as soon as another window takes the foreground it drops back.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static WIDGET: AtomicIsize = AtomicIsize::new(0);
static FRONT: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Set while `lift_above_desktop` places the widget at an explicit z-order slot.
static EXPLICIT: AtomicBool = AtomicBool::new(false);
static MOVE_END: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();
const SUBCLASS_ID: usize = 0x5744_4B;

/// Called once the user finishes dragging the widget (mouse released).
pub fn on_move_end(f: impl Fn() + Send + Sync + 'static) {
    let _ = MOVE_END.set(Box::new(f));
}

/// Must be called on the window's own (main/UI) thread, before the window is shown.
pub fn attach(hwnd: isize) {
    let h = hwnd as HWND;
    WIDGET.store(hwnd, Ordering::SeqCst);
    unsafe {
        SetWindowSubclass(h, Some(subclass_proc), SUBCLASS_ID, 0);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize);
        if !HOOKED.swap(true, Ordering::SeqCst) {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
        // WinDock usually runs elevated; UIPI drops messages from the
        // non-elevated Explorer unless they are explicitly allowed.
        ChangeWindowMessageFilterEx(h, taskbar_created_msg(), MSGFLT_ALLOW, null_mut());
        place(h, false);
    }
}

/// True once Explorer's desktop (Progman) and taskbar exist. At logon WinDock
/// can start before Explorer; placing the widget before the desktop exists can
/// leave it hidden underneath the desktop once Explorer creates it.
pub fn shell_ready() -> bool {
    let progman = super::wide("Progman");
    let tray = super::wide("Shell_TrayWnd");
    unsafe {
        !FindWindowW(progman.as_ptr(), std::ptr::null()).is_null()
            && !FindWindowW(tray.as_ptr(), std::ptr::null()).is_null()
    }
}

/// Explorer broadcasts this registered message to all top-level windows when it
/// (re)starts, e.g. after logon or after explorer.exe crashed/restarted.
fn taskbar_created_msg() -> u32 {
    static MSG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MSG.get_or_init(|| {
        let name = super::wide("TaskbarCreated");
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

unsafe fn place(h: HWND, front: bool) {
    FRONT.store(front, Ordering::SeqCst);
    SetWindowPos(
        h,
        if front { HWND_TOPMOST } else { HWND_BOTTOM },
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
}

unsafe extern "system" fn subclass_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == taskbar_created_msg() {
        // Explorer (re)started: its new desktop window may now sit above us.
        crate::log::write("explorer (re)started: re-placing widget on the desktop layer");
        place(h, false);
    }
    match msg {
        WM_WINDOWPOSCHANGING => {
            let pos = &mut *(lp as *mut WINDOWPOS);
            if pos.flags & SWP_NOZORDER == 0 && !EXPLICIT.load(Ordering::SeqCst) {
                pos.hwndInsertAfter = if FRONT.load(Ordering::SeqCst) { HWND_TOPMOST } else { HWND_BOTTOM };
            }
        }
        // tao re-applies its own extended style (e.g. on show); keep ours.
        WM_STYLECHANGING if wp as i32 == GWL_EXSTYLE => {
            let ss = &mut *(lp as *mut STYLESTRUCT);
            ss.styleNew = (ss.styleNew | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) & !WS_EX_APPWINDOW;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // End of the OS move loop started by start_dragging().
        WM_EXITSIZEMOVE => {
            if let Some(f) = MOVE_END.get() {
                f();
            }
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// Why the widget (shown, not hidden by the user) can't be seen on the desktop, if so.
/// At logon Explorer may (re)create its desktop window after WinDock is placed, which
/// leaves the widget underneath the desktop until it is re-placed.
pub fn hidden_reason() -> Option<&'static str> {
    let w = WIDGET.load(Ordering::SeqCst) as HWND;
    if w.is_null() {
        return None;
    }
    unsafe {
        if IsWindowVisible(w) == 0 {
            return Some("not visible");
        }
        if IsIconic(w) != 0 {
            return Some("minimized");
        }
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(
            w,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return Some("cloaked");
        }
        if !FRONT.load(Ordering::SeqCst) && under_desktop(w) {
            return Some(UNDER_DESKTOP);
        }
    }
    None
}

pub const UNDER_DESKTOP: &str = "under the desktop window";

/// A visible desktop window (Progman / WorkerW) sits above the widget in the z-order.
unsafe fn under_desktop(w: HWND) -> bool {
    let mut p = GetWindow(w, GW_HWNDPREV);
    while !p.is_null() {
        if IsWindowVisible(p) != 0 && is_desktop(p) {
            return true;
        }
        p = GetWindow(p, GW_HWNDPREV);
    }
    false
}

/// Put the widget back just above the desktop. Returns true when it is above it.
pub fn lift_above_desktop() -> bool {
    let w = WIDGET.load(Ordering::SeqCst) as HWND;
    if w.is_null() {
        return false;
    }
    unsafe {
        place(w, false);
        if !under_desktop(w) {
            return true;
        }
        // Still under it: insert the widget right above the top-most desktop window.
        let mut h = GetTopWindow(null_mut());
        while !h.is_null() && !(IsWindowVisible(h) != 0 && is_desktop(h)) {
            h = GetWindow(h, GW_HWNDNEXT);
        }
        if h.is_null() {
            return false;
        }
        let above = GetWindow(h, GW_HWNDPREV);
        EXPLICIT.store(true, Ordering::SeqCst);
        SetWindowPos(
            w,
            if above.is_null() { HWND_TOP } else { above },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        EXPLICIT.store(false, Ordering::SeqCst);
        !under_desktop(w)
    }
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    fg: HWND,
    _obj: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let w = WIDGET.load(Ordering::SeqCst) as HWND;
    if w.is_null() || fg == w || fg.is_null() {
        return;
    }
    let front = is_desktop(fg) && !covered(w);
    if cfg!(debug_assertions) {
        eprintln!("[desktop] foreground={} front={front}", class_name(fg));
    }
    place(w, front);
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn is_desktop(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW")
}

struct CoverCtx {
    widget: HWND,
    rect: RECT,
    hit: bool,
}

/// True when some real application window overlaps the widget.
unsafe fn covered(w: HWND) -> bool {
    let mut ctx = CoverCtx { widget: w, rect: std::mem::zeroed(), hit: false };
    GetWindowRect(w, &mut ctx.rect);
    EnumWindows(Some(cover_cb), &mut ctx as *mut CoverCtx as LPARAM);
    ctx.hit
}

unsafe extern "system" fn cover_cb(h: HWND, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp as *mut CoverCtx);
    if h == ctx.widget || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return 1;
    }
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) != 0 {
        return 1;
    }
    let mut cloaked: u32 = 0;
    DwmGetWindowAttribute(
        h,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut _,
        std::mem::size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return 1;
    }
    if matches!(
        class_name(h).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return 1;
    }
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut r);
    let a = &ctx.rect;
    let overlap = r.left < a.right && r.right > a.left && r.top < a.bottom && r.bottom > a.top;
    if overlap && r.right > r.left && r.bottom > r.top {
        ctx.hit = true;
        return 0;
    }
    1
}
