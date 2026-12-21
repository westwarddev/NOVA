//! The dock as Windows' shell sees it, while it stands in for the taskbar: a hidden window
//! registered as a shell hook (RegisterShellHookWindow), as alternative taskbars do.
//!
//! - It hears when windows come, go or come to the front, so the dock's lights change at once
//!   instead of on the next look every two seconds.
//! - It hears when a window flashes for attention (a new message, a finished download): its app
//!   glows on the dock, as Explorer's taskbar turns the button orange, until it comes to the front.
//! - It knows where each app's icon is (`icon_of`): windows glide out of it and into it (glide.rs).
//!   It also answers Windows' question where a window minimizes to (HSHELL_GETMINRECT); Windows
//!   11 keeps to Explorer's own taskbar for its animation, but older versions may not.
//! - As a top-level window it hears what is said to every window: Explorer started again (its
//!   taskbar is back and must step aside again), the displays changed, the session ends (the
//!   taskbar comes back before Windows logs off or shuts down); and it is told when the session
//!   is locked and unlocked (away.rs).
//!
//! The hook window lives on a thread of its own with its own message loop, made once and kept
//! for the rest of the run: while the dock doesn't stand in for the taskbar it answers nothing.

#![cfg(windows)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW, TranslateMessage, HSHELL_GETMINRECT, HSHELL_HIGHBIT, HSHELL_REDRAW,
    HSHELL_WINDOWACTIVATED, HSHELL_WINDOWCREATED, HSHELL_WINDOWDESTROYED, MSG, SHELLHOOKINFO, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// Where each app's icon is on the screen: its program (as `WindowInfo::process` names it)
/// and the icon's rectangle (physical px).
static TARGETS: Mutex<Vec<(String, RECT)>> = Mutex::new(Vec::new());
/// A window came, went or came to the front since the dock last looked.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Explorer started again, or the displays changed: the dock takes its place anew.
static PLACE_CHANGED: AtomicBool = AtomicBool::new(false);
/// The dock stands in for the taskbar: the hook answers.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Apps (by program) one of whose windows flashed for attention, until one of them comes to the front.
static FLASHING: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The "SHELLHOOK" and "TaskbarCreated" messages.
static SHELL_MESSAGE: AtomicU32 = AtomicU32::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// The icons' places, after the dock drew or arranged its apps.
pub fn set_targets(targets: Vec<(String, RECT)>) {
    *TARGETS.lock().unwrap_or_else(|p| p.into_inner()) = targets;
}

/// Where the icon of the app running as `program` is, if it is on the dock.
pub fn icon_of(program: &str) -> Option<RECT> {
    TARGETS.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(p, _)| p == program).map(|(_, rect)| *rect)
}

/// Whether the app running as `program` asked for attention and wasn't looked at since.
pub fn flashing(program: &str) -> bool {
    FLASHING.lock().unwrap_or_else(|p| p.into_inner()).iter().any(|p| p == program)
}

/// Forgets the attention of apps that closed meanwhile (`running`: the programs with windows now).
pub fn keep_flashing(running: &[&str]) {
    FLASHING.lock().unwrap_or_else(|p| p.into_inner()).retain(|p| running.contains(&p.as_str()));
}

/// A window flashed (`flashed`) or came to the front: its app asks for attention, or no longer.
fn note_attention(hwnd: isize, flashed: bool) {
    if !flashed && FLASHING.lock().unwrap_or_else(|p| p.into_inner()).is_empty() {
        return;
    }
    // Whose window it is, asked without the list locked: the dock's poll reads it meanwhile.
    let program = crate::agent::pc::app_of_window(hwnd);
    if program.is_empty() {
        return;
    }
    let mut flashing = FLASHING.lock().unwrap_or_else(|p| p.into_inner());
    if flashed {
        if !flashing.contains(&program) {
            flashing.push(program);
        }
    } else {
        flashing.retain(|p| p != &program);
    }
}

/// Whether windows changed since the last call (and forgets it).
pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

/// Whether the dock must take its place anew since the last call (and forgets it).
pub fn place_changed() -> bool {
    PLACE_CHANGED.swap(false, Ordering::SeqCst)
}

/// The hook answers (its window is made the first time).
pub fn start() {
    ACTIVE.store(true, Ordering::SeqCst);
    PLACE_CHANGED.store(false, Ordering::SeqCst);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // SAFETY: the window, its class and its message loop all belong to this thread.
        unsafe { run() };
        STARTED.store(false, Ordering::SeqCst);
    });
}

/// The hook answers nothing anymore: Windows' taskbar does again.
pub fn stop() {
    ACTIVE.store(false, Ordering::SeqCst);
    set_targets(Vec::new());
}

#[link(name = "wtsapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn WTSRegisterSessionNotification(window: HWND, flags: u32) -> i32;
}

unsafe fn run() {
    // SAFETY (whole function): plain Win32 calls with this thread's own window.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("NovaDockShellHook");
        let description = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&description);
        // A top-level window (not message-only): it must hear what is said to every window.
        let Ok(window) = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("NOVA Dock Shell"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None) else { return };
        SHELL_MESSAGE.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::SeqCst);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::SeqCst);
        let _ = RegisterShellHookWindow(window);
        // Locked, unlocked, another account: only for this session.
        WTSRegisterSessionNotification(window, 0);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let active = ACTIVE.load(Ordering::SeqCst);
    let shell = SHELL_MESSAGE.load(Ordering::SeqCst);
    if shell != 0 && message == shell {
        if !active {
            return LRESULT(0);
        }
        // HSHELL_FLASH: HSHELL_REDRAW with the high bit, for a window that flashes.
        if wparam.0 as u32 == (HSHELL_REDRAW | HSHELL_HIGHBIT) && lparam.0 != 0 {
            note_attention(lparam.0, true);
            CHANGED.store(true, Ordering::SeqCst);
            return LRESULT(0);
        }
        let code = wparam.0 as u32 & !HSHELL_HIGHBIT;
        if code == HSHELL_WINDOWACTIVATED && lparam.0 != 0 {
            note_attention(lparam.0, false);
        }
        if code == HSHELL_GETMINRECT && lparam.0 != 0 {
            // SAFETY: for HSHELL_GETMINRECT, lParam points to the SHELLHOOKINFO Windows fills in.
            let info = unsafe { &mut *(lparam.0 as *mut SHELLHOOKINFO) };
            if let Some(rect) = icon_of(&crate::agent::pc::app_of_window(info.hwnd.0 as isize)) {
                info.rc = rect;
                return LRESULT(1);
            }
            return LRESULT(0);
        }
        if matches!(code, HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWACTIVATED) {
            CHANGED.store(true, Ordering::SeqCst);
        }
        return LRESULT(0);
    }
    let taskbar_created = TASKBAR_CREATED.load(Ordering::SeqCst);
    if active && ((taskbar_created != 0 && message == taskbar_created) || message == WM_DISPLAYCHANGE) {
        PLACE_CHANGED.store(true, Ordering::SeqCst);
    }
    if message == WM_WTSSESSION_CHANGE {
        super::away::look_again();
    }
    // Logging off or shutting down: the taskbar comes back now; NOVA may not get to say goodbye.
    if message == WM_ENDSESSION && wparam.0 != 0 && active {
        super::taskbar::restore(None);
    }
    // SAFETY: NOVA's own hook window, on its own thread.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
