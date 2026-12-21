//! What the desktop layer asks of Windows' shell: which windows lie where, whether the desktop
//! was called up (Win+D), and what is said to every window (displays, wallpaper, Explorer).
//! All of it is reading; the only windows moved are NOVA's own.
//!
//! "Show the desktop" doesn't minimize anything: Explorer lifts the window with the icons above
//! all others. Widgets that lie at the very bottom are under it then and must be lifted too. To
//! notice it, a small window that is never shown keeps to the bottom: when the icons' window is
//! above it, the desktop was called up (the way Rainmeter found and has used for years).

#![cfg(windows)]

use std::cell::Cell;

use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, DISPLAY_DEVICEW, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetLayeredWindowAttributes, GetShellWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW, RegisterWindowMessageW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GW_HWNDPREV, HWND_BOTTOM, HWND_TOP,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MSG, PM_REMOVE, QS_ALLINPUT, SPI_SETDESKWALLPAPER, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WNDCLASSW,
    WS_DISABLED, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::cover::Span;

/// What was said to every window since the helper last listened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Heard {
    /// The displays, or what the taskbar leaves free of them, may have changed; or Explorer is back.
    pub place: bool,
    pub wallpaper: bool,
}

thread_local! {
    static HEARD: Cell<Heard> = const { Cell::new(Heard { place: false, wallpaper: false }) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// The window at the very bottom. It lives on the thread that made it, which must keep calling `rest`.
pub struct Helper(HWND);

impl Helper {
    pub fn new() -> Option<Self> {
        // SAFETY: a window of this thread's own, never shown; its class stays registered.
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let class = w!("NovaDesktopHelper");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module.into(), lpszClassName: class, ..Default::default() });
            TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("NOVA Desktop Helper"), WS_POPUP | WS_DISABLED, 0, 0, 0, 0, None, None, Some(module.into()), None).ok()?;
            let helper = Helper(window);
            helper.sink();
            Some(helper)
        }
    }

    /// Back to the bottom (Explorer may have started again, or lowered its own window).
    pub fn sink(&self) {
        sink(self.0.0 as isize);
    }

    /// Waits up to `millis`, answering what Windows says meanwhile.
    pub fn rest(&self, millis: u32) {
        // SAFETY: the message queue of this thread.
        unsafe {
            MsgWaitForMultipleObjects(None, false, millis, QS_ALLINPUT);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    pub fn heard(&self) -> Heard {
        HEARD.take()
    }

    /// Whether the desktop was called up: its icons lie above the bottom, and no app lies over
    /// them (one that came since ends it; and whatever else Explorer does with that window, the
    /// widgets never go above an app).
    pub fn desktop_is_up(&self, windows: &[Window]) -> bool {
        let Some(icons) = icons_window() else { return false };
        // SAFETY: looks for the helper below the icons' window.
        let above_helper = unsafe { FindWindowExW(None, Some(icons), w!("NovaDesktopHelper"), None) }.is_ok_and(|found| found == self.0);
        above_helper && icons_are_up(windows, icons.0 as isize)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // SAFETY: the thread's own window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut heard = HEARD.get();
    if message == WM_DISPLAYCHANGE || message == WM_SETTINGCHANGE || (message != 0 && message == TASKBAR_CREATED.get()) {
        heard.place = true;
    }
    if message == WM_SETTINGCHANGE && wparam.0 as u32 == SPI_SETDESKWALLPAPER.0 {
        heard.wallpaper = true;
    }
    HEARD.set(heard);
    // SAFETY: Windows' own handling of everything else.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// A top-level window, from the front to the back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub hwnd: isize,
    pub rect: Span,
    /// An app's window, shown and opaque: it hides what lies under it.
    pub covers: bool,
    /// Always above the others (it lies over the raised desktop too).
    pub topmost: bool,
}

/// No app's own window lies over the desktop's icons.
pub fn icons_are_up(windows: &[Window], icons: isize) -> bool {
    !windows.iter().take_while(|w| w.hwnd != icons).any(|w| w.covers && !w.topmost)
}

/// Every top-level window on the screen. `main`: NOVA's own window, the only one of NOVA's that counts.
pub fn windows(main: isize) -> Vec<Window> {
    struct Found {
        main: isize,
        own: u32,
        list: Vec<Window>,
    }
    unsafe extern "system" fn add(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: the pointer handed to EnumWindows below, which waits for this.
        let found = unsafe { &mut *(lparam.0 as *mut Found) };
        // SAFETY: plain queries about a window, with valid out pointers.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            let mut process = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut rect = RECT::default();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut rect).cast(), size_of::<RECT>() as u32).is_err() {
                let _ = GetWindowRect(hwnd, &mut rect);
            }
            let mine = process == found.own;
            let covers = if mine { hwnd.0 as isize == found.main && !IsIconic(hwnd).as_bool() } else { hides_the_desktop(hwnd, style) };
            found.list.push(Window { hwnd: hwnd.0 as isize, rect: (rect.left, rect.top, rect.right, rect.bottom), covers, topmost: style & WS_EX_TOPMOST.0 != 0 });
        }
        true.into()
    }
    // SAFETY: `found` outlives the call.
    let mut found = Found { main, own: unsafe { GetCurrentProcessId() }, list: Vec::with_capacity(160) };
    // SAFETY: the callback only reads, and only while EnumWindows runs.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut found as isize)) };
    found.list
}

/// An ordinary window one can't see through. When in doubt it doesn't count: then the widgets
/// stay awake for nothing, rather than vanish where they could be seen.
unsafe fn hides_the_desktop(hwnd: HWND, style: u32) -> bool {
    // SAFETY (whole function): plain queries about a window, with valid out pointers.
    unsafe {
        if style & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 || IsIconic(hwnd).as_bool() {
            return false;
        }
        if style & WS_EX_LAYERED.0 != 0 {
            let (mut alpha, mut how) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut how)).is_err() || how != LWA_ALPHA || alpha < 255 {
                return false;
            }
        }
        // On another virtual desktop, or a Store app that sleeps.
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32).is_ok() && cloaked != 0 {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        // The shell's own, the input panel (it fills the display, and nothing of it shows), and the
        // Terminal, which many have see-through.
        !matches!(String::from_utf16_lossy(&class[..len]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "CASCADIA_HOSTING_WINDOW_CLASS")
    }
}

/// The window that holds the desktop's icons: the shell's own, or one Explorer made for them.
fn icons_window() -> Option<HWND> {
    // SAFETY: looks through Explorer's windows.
    unsafe {
        let holds_icons = |window: HWND| FindWindowExW(Some(window), None, w!("SHELLDLL_DefView"), None).is_ok();
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return None;
        }
        if holds_icons(shell) {
            return Some(shell);
        }
        let mut after: Option<HWND> = None;
        for _ in 0..64 {
            let worker = FindWindowExW(None, after, w!("WorkerW"), None).ok()?;
            if holds_icons(worker) && IsWindowVisible(worker).as_bool() {
                return Some(worker);
            }
            after = Some(worker);
        }
        None
    }
}

pub fn icons() -> isize {
    icons_window().map_or(0, |window| window.0 as isize)
}

/// One of NOVA's own windows right above the desktop's icons, wherever those are now.
pub fn lift(hwnd: isize) {
    let window = HWND(hwnd as *mut _);
    // SAFETY: moves NOVA's own window in the order of windows, behind the one next above the icons.
    unsafe {
        let above = icons_window().and_then(|icons| GetWindow(icons, GW_HWNDPREV).ok()).filter(|above| !above.0.is_null());
        if above == Some(window) {
            return;
        }
        let _ = SetWindowPos(window, Some(above.unwrap_or(HWND_TOP)), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING);
    }
}

/// One of NOVA's own windows to the very bottom, without touching anything else.
pub fn sink(hwnd: isize) {
    // SAFETY: moves NOVA's own window in the order of windows.
    let _ = unsafe { SetWindowPos(HWND(hwnd as *mut _), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING) };
}

/// Out of Alt+Tab. The window library writes its own styles again whenever a flag changes.
pub fn tool_window(hwnd: isize) {
    // SAFETY: the extended style of NOVA's own window.
    unsafe {
        let window = HWND(hwnd as *mut _);
        let now = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let wanted = (now | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if wanted != now {
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
        }
    }
}

pub fn in_front() -> isize {
    // SAFETY: a query.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// The keyboard back to a window that still exists.
pub fn bring_back(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
    let window = HWND(hwnd as *mut _);
    // SAFETY: the window that had the keyboard before gets it back.
    unsafe {
        if hwnd != 0 && IsWindow(Some(window)).as_bool() {
            let _ = SetForegroundWindow(window);
        }
    }
}

/// Where the pointer is, and whether its button is held.
pub fn pointer() -> Option<((i32, i32), bool)> {
    let mut point = windows::Win32::Foundation::POINT::default();
    // SAFETY: fills a POINT; asks for a button.
    unsafe {
        GetCursorPos(&mut point).ok()?;
        Some(((point.x, point.y), GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0))
    }
}

/// The display the window in front is on: its rectangle.
pub fn screen_in_front() -> Option<Span> {
    // SAFETY: queries with valid out pointers.
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info).as_bool().then_some((info.rcMonitor.left, info.rcMonitor.top, info.rcMonitor.right, info.rcMonitor.bottom))
    }
}

/// The displays and what is free of them, only to notice that something changed.
pub fn screens() -> Vec<(Span, Span)> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, lparam: LPARAM) -> BOOL {
        // SAFETY: the pointer handed over below, while EnumDisplayMonitors runs.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<(Span, Span)>) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: fills a MONITORINFO.
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let span = |r: RECT| (r.left, r.top, r.right, r.bottom);
            list.push((span(info.rcMonitor), span(info.rcWork)));
        }
        true.into()
    }
    let mut list: Vec<(Span, Span)> = Vec::new();
    // SAFETY: `list` outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize)) };
    list
}

/// Windows' own name for the display behind "\\.\DISPLAY1": the same for as long as it hangs at
/// the same port, and what the wallpaper is asked by.
pub fn device_of(name: &str) -> Option<String> {
    /// EDD_GET_DEVICE_INTERFACE_NAME
    const INTERFACE_NAME: u32 = 1;
    let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: fills a DISPLAY_DEVICEW whose size is set.
    let found = unsafe { EnumDisplayDevicesW(&windows::core::HSTRING::from(name), 0, &mut device, INTERFACE_NAME) }.as_bool();
    let len = device.DeviceID.iter().position(|c| *c == 0).unwrap_or(device.DeviceID.len());
    (found && len > 0).then(|| String::from_utf16_lossy(&device.DeviceID[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_is_up_only_while_no_app_lies_over_its_icons() {
        let window = |hwnd, covers, topmost| Window { hwnd, rect: (0, 0, 100, 100), covers, topmost };
        const ICONS: isize = 7;
        // Called up: the taskbar and a topmost app above the icons, the apps below.
        assert!(icons_are_up(&[window(1, false, true), window(2, true, true), window(ICONS, false, false), window(3, true, false)], ICONS));
        // An app was opened since.
        assert!(!icons_are_up(&[window(1, false, true), window(3, true, false), window(ICONS, false, false)], ICONS));
    }

    /// Reading only: what is on this screen now, whatever it is.
    #[test]
    fn looks_at_the_screen() {
        let list = windows(0);
        assert!(list.iter().all(|w| w.rect.0 <= w.rect.2 && w.rect.1 <= w.rect.3));
        let screens = screens();
        assert!(screens.iter().all(|(screen, work)| screen.0 <= work.0 && work.2 <= screen.2));
    }

    /// The helper is a window of the test's own that never shows.
    #[test]
    fn the_helper_listens() {
        let Some(helper) = Helper::new() else { return };
        helper.rest(1);
        helper.heard();
        // SAFETY: a message to the test's own window.
        unsafe { windows::Win32::UI::WindowsAndMessaging::SendMessageW(helper.0, WM_SETTINGCHANGE, Some(WPARAM(SPI_SETDESKWALLPAPER.0 as usize)), None) };
        assert_eq!(helper.heard(), Heard { place: true, wallpaper: true });
        assert_eq!(helper.heard(), Heard::default());
    }
}
