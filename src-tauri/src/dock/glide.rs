//! Windows glide out of their icon on the dock and back into it, as they do with the
//! taskbar's buttons.
//!
//! Windows 11 takes a window's way to and from the taskbar from Explorer's own taskbar only
//! (answering HSHELL_GETMINRECT changes nothing, tried), and with that taskbar hidden a window
//! just fades in place. So the dock plays it itself: Windows' own animation is switched off for
//! the window for a moment (DWMWA_TRANSITIONS_FORCEDISABLED, allowed for any window), and a live
//! picture of it (a DWM thumbnail, which a minimized window has too) grows out of the icon to
//! where the window will be, or shrinks into the icon, in a borderless see-through window of
//! NOVA's own.
//!
//! Coming out, the hand-over to the real window needs care: a window that comes back from the
//! taskbar is blank (white) until its app has drawn it again, and the live picture would show
//! that too. So at the end the picture is frozen (a still of the screen there), the window comes
//! back underneath it, and the still fades out once the app had a moment to draw.

#![cfg(windows)]

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, GetStockObject, MonitorFromRect, ReleaseDC, SelectObject, AC_SRC_OVER, BLACK_BRUSH,
    BLENDFUNCTION, HBRUSH, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowPlacement, GetWindowRect, IsHungAppWindow, IsIconic, LoadCursorW, PeekMessageW, RegisterClassW, SetCursor, ShowWindow,
    ShowWindowAsync, TranslateMessage, UpdateLayeredWindow, HTTRANSPARENT, IDC_ARROW, MSG, PM_REMOVE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOWPLACEMENT, WM_NCHITTEST,
    WM_SETCURSOR, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Out of the icon: a little longer, settling with a soft overshoot.
const OPEN: Duration = Duration::from_millis(300);
/// Into the icon: quicker, speeding up.
const CLOSE: Duration = Duration::from_millis(230);

/// How the user wants windows to glide (the dock workshop): 0 off, 1 fast, 2 normal, 3 slow.
static SPEED: AtomicU8 = AtomicU8::new(2);

pub fn set_speed(glide: super::DockGlide) {
    let speed = match glide {
        super::DockGlide::Off => 0,
        super::DockGlide::Fast => 1,
        super::DockGlide::Normal => 2,
        super::DockGlide::Slow => 3,
    };
    SPEED.store(speed, Ordering::SeqCst);
}

/// Windows glide at all (off: Windows' own way).
pub fn enabled() -> bool {
    SPEED.load(Ordering::SeqCst) != 0
}

/// A way's length at the chosen speed.
fn paced(length: Duration) -> Duration {
    match SPEED.load(Ordering::SeqCst) {
        1 => length.mul_f64(0.65),
        3 => length.mul_f64(1.6),
        _ => length,
    }
}
/// How far past its place the picture overshoots on the way out (`ease_open`'s back).
const BACK: f64 = 0.8;
/// After the window came back under the still: time for its app to draw it, then the still fades.
const DRAW_TIME: Duration = Duration::from_millis(160);
const FADE: Duration = Duration::from_millis(120);

/// Where the window is (or will be): its whole rectangle, invisible borders included, as its
/// thumbnail draws it.
fn rect_of(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: a query about a window Windows just listed.
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

/// Where a minimized window will be once restored: its normal place, or its display's work
/// area (with the borders a maximized window has beyond it) when it comes back maximized.
fn restored_rect(window: HWND) -> Option<RECT> {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the struct is sized for the call.
    unsafe { GetWindowPlacement(window, &mut placement) }.ok()?;
    let normal = placement.rcNormalPosition;
    // SAFETY: queries about the displays.
    let monitor = unsafe { MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: as above.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return Some(normal);
    }
    if placement.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
        let work = info.rcWork;
        // A maximized window reaches past the work area by its resize border on every side.
        let border = 8;
        return Some(RECT { left: work.left - border, top: work.top - border, right: work.right + border, bottom: work.bottom + border });
    }
    // The normal place is in workspace coordinates: off by the work area's corner.
    let (dx, dy) = (info.rcWork.left - info.rcMonitor.left, info.rcWork.top - info.rcMonitor.top);
    Some(RECT { left: normal.left + dx, top: normal.top + dy, right: normal.right + dx, bottom: normal.bottom + dy })
}

fn set_transitions(window: HWND, enabled: bool) {
    let disabled = BOOL::from(!enabled);
    // SAFETY: sets one DWM attribute; Windows allows it for other programs' windows too.
    let _ = unsafe { DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const disabled).cast(), size_of::<BOOL>() as u32) };
}

/// Restores a minimized window out of `icon`; `focus` brings it to the front once it is back.
/// False when it couldn't glide (then the caller restores it the plain way), nor when its app
/// doesn't answer: nothing would come back under the still at the end.
pub fn restore_from(window: HWND, icon: RECT, focus: impl FnOnce()) -> bool {
    // SAFETY: queries about the window.
    if !unsafe { IsIconic(window) }.as_bool() || unsafe { IsHungAppWindow(window) }.as_bool() {
        return false;
    }
    let Some(to) = restored_rect(window) else { return false };
    set_transitions(window, false);
    let mut focus = Some(focus);
    let played = play(window, icon, to, paced(OPEN), true, || {
        // SAFETY: the still covers the window while it comes back (no fade of its own); async,
        // so this thread keeps answering Windows (and the pointer) meanwhile.
        unsafe {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        if let Some(focus) = focus.take() {
            focus();
        }
    });
    after_a_moment(window);
    played
}

/// Minimizes a window into `icon`. False when it couldn't glide (then nothing happened).
pub fn minimize_into(window: HWND, icon: RECT) -> bool {
    let Some(from) = rect_of(window) else { return false };
    set_transitions(window, false);
    let played = play(window, from, icon, paced(CLOSE), false, || {
        // SAFETY: the picture covers it: the window goes without a fade of its own.
        unsafe {
            let _ = ShowWindowAsync(window, SW_MINIMIZE);
        }
    });
    if !played {
        set_transitions(window, true);
        return false;
    }
    after_a_moment(window);
    true
}

/// Windows' own animation comes back once the window has settled.
fn after_a_moment(window: HWND) {
    let raw = window.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        set_transitions(HWND(raw as *mut _), true);
    });
}

/// NOVA's glide windows let the pointer through and show the plain arrow if it does land on
/// them: they are never in its way, and it never turns into a busy cursor over them.
unsafe extern "system" fn glide_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_SETCURSOR => {
            // SAFETY: the system's own arrow.
            unsafe {
                if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(Some(arrow));
                }
            }
            LRESULT(1)
        }
        // SAFETY: Windows' default handling for NOVA's own window.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

fn class() -> Option<windows::core::PCWSTR> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let class = w!("NovaDockGlide");
    let ok = *REGISTERED.get_or_init(|| {
        // SAFETY: registers NOVA's own window class: black (see-through once the frame is
        // extended over it), the arrow as its pointer.
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return false };
            let description = WNDCLASSW {
                lpfnWndProc: Some(glide_proc),
                hInstance: module.into(),
                lpszClassName: class,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&description) != 0
        }
    });
    ok.then_some(class)
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: this thread's own messages (the glide windows').
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Waits `length`, answering Windows meanwhile, a frame at a time.
fn wait(length: Duration) {
    let started = Instant::now();
    while started.elapsed() < length {
        pump();
        // SAFETY: waits for the next composed frame.
        let _ = unsafe { DwmFlush() };
    }
}

/// Where the picture is at `t` (0–1) on its way from `from` to `to`.
fn between(from: RECT, to: RECT, t: f64) -> RECT {
    let lerp = |a: i32, b: i32| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as i32;
    RECT { left: lerp(from.left, to.left), top: lerp(from.top, to.top), right: lerp(from.right, to.right), bottom: lerp(from.bottom, to.bottom) }
}

/// Out of the icon: quick at first, a touch past the end, then settling.
pub fn ease_open(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    let u = t - 1.0;
    1.0 + (BACK + 1.0) * u * u * u + BACK * u * u
}

/// How far past the end `ease_open` goes at most (a share of the way).
fn overshoot() -> f64 {
    let u = -2.0 * BACK / (3.0 * (BACK + 1.0));
    (1.0 + (BACK + 1.0) * u * u * u + BACK * u * u - 1.0).max(0.0)
}

/// Into the icon: slow at first, speeding up.
pub fn ease_close(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

/// The picture's opacity at `t`: it appears early on the way out, fades late on the way in.
pub fn opacity(t: f64, opening: bool) -> u8 {
    let t = t.clamp(0.0, 1.0);
    let alpha = if opening { (0.35 + t * 2.2).min(1.0) } else { (1.0 - (t - 0.55).max(0.0) * 2.3).max(0.0) };
    (alpha * 255.0).round() as u8
}

/// The area the glide window must cover: both places, and the overshoot past the end.
fn stage(from: RECT, to: RECT) -> RECT {
    let past = |a: i32, b: i32| ((f64::from(b) - f64::from(a)).abs() * overshoot()).ceil() as i32 + 24;
    RECT {
        left: from.left.min(to.left) - past(from.left, to.left),
        top: from.top.min(to.top) - past(from.top, to.top),
        right: from.right.max(to.right) + past(from.right, to.right),
        bottom: from.bottom.max(to.bottom) + past(from.bottom, to.bottom),
    }
}

fn create(class: windows::core::PCWSTR, area: RECT, layered: bool) -> Option<HWND> {
    let mut style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
    if layered {
        style |= WS_EX_LAYERED;
    }
    // SAFETY: NOVA's own short-lived window on this thread.
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        CreateWindowExW(style, class, w!(""), WS_POPUP, area.left, area.top, area.right - area.left, area.bottom - area.top, None, None, Some(module.into()), None).ok()
    }
}

/// A still of the screen at `area`, shown in a layered window over it (see-through for the
/// pointer). Its fade and its end are the caller's.
struct Still {
    window: HWND,
    memory: HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    previous: windows::Win32::Graphics::Gdi::HGDIOBJ,
    area: RECT,
}

impl Still {
    fn take(class: windows::core::PCWSTR, area: RECT) -> Option<Self> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        // SAFETY: a copy of the composed screen into NOVA's own bitmap; every handle is released
        // in `Drop` (or below when something fails).
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap.into());
            let copied = BitBlt(memory, 0, 0, width, height, Some(screen), area.left, area.top, SRCCOPY).is_ok();
            ReleaseDC(None, screen);
            let Some(window) = copied.then(|| create(class, area, true)).flatten() else {
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(memory);
                return None;
            };
            let still = Self { window, memory, bitmap, previous, area };
            still.show(255);
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            Some(still)
        }
    }

    fn show(&self, alpha: u8) {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 0 };
        let at = POINT { x: self.area.left, y: self.area.top };
        let size = SIZE { cx: self.area.right - self.area.left, cy: self.area.bottom - self.area.top };
        let from = POINT::default();
        // SAFETY: NOVA's own layered window and bitmap.
        unsafe {
            let _ = UpdateLayeredWindow(self.window, None, Some(&at), Some(&size), Some(self.memory), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        // SAFETY: releases what `take` made.
        unsafe {
            let _ = DestroyWindow(self.window);
            SelectObject(self.memory, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
        }
    }
}

/// The whole way: a see-through window over both places, the window's picture in it, moved
/// frame by frame. `swap` runs where the real window takes over: at the start on the way into
/// the icon (the picture already covers it), at the end on the way out (under a still).
fn play(window: HWND, from: RECT, to: RECT, length: Duration, opening: bool, mut swap: impl FnMut()) -> bool {
    let Some(class) = class() else { return false };
    let area = stage(from, to);
    let Some(host) = create(class, area, false) else { return false };
    // SAFETY (whole block): NOVA's own short-lived window on this thread, and a thumbnail of
    // the app's window in it.
    unsafe {
        let glass = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(host, &glass);
        set_transitions(host, false);
        let Ok(thumbnail) = DwmRegisterThumbnail(host, window) else {
            let _ = DestroyWindow(host);
            return false;
        };
        let place = |rect: RECT, alpha: u8| {
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: rect.left - area.left, top: rect.top - area.top, right: rect.right - area.left, bottom: rect.bottom - area.top },
                rcSource: RECT::default(),
                opacity: alpha,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            let _ = DwmUpdateThumbnailProperties(thumbnail, &properties);
        };
        let ease = if opening { ease_open } else { ease_close };
        place(from, opacity(0.0, opening));
        let _ = ShowWindow(host, SW_SHOWNOACTIVATE);
        pump();
        let _ = DwmFlush();
        if !opening {
            swap();
        }
        let started = Instant::now();
        loop {
            let t = (started.elapsed().as_secs_f64() / length.as_secs_f64()).min(1.0);
            place(between(from, to, ease(t)), opacity(t, opening));
            pump();
            let _ = DwmFlush();
            if t >= 1.0 {
                break;
            }
        }
        if !opening {
            let _ = DwmUnregisterThumbnail(thumbnail);
            let _ = DestroyWindow(host);
            pump();
            return true;
        }
        // The picture is where the window will be: frozen there, the window comes back under it
        // and draws itself, then the still fades away.
        let still = Still::take(class, to);
        let _ = DwmUnregisterThumbnail(thumbnail);
        let _ = DestroyWindow(host);
        swap();
        if let Some(still) = still {
            wait(DRAW_TIME);
            let started = Instant::now();
            loop {
                let t = (started.elapsed().as_secs_f64() / FADE.as_secs_f64()).min(1.0);
                still.show(((1.0 - t) * 255.0).round() as u8);
                pump();
                let _ = DwmFlush();
                if t >= 1.0 {
                    break;
                }
            }
        }
        pump();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_from_the_start_to_the_end() {
        for ease in [ease_open, ease_close] {
            assert!(ease(0.0).abs() < 1e-9);
            assert!((ease(1.0) - 1.0).abs() < 1e-9);
        }
        // Out of the icon it shoots a little past its place and settles back: no further than
        // `overshoot` says (the glide window is made that much bigger).
        let most = (0..=1000).map(|i| ease_open(f64::from(i) / 1000.0)).fold(0.0, f64::max);
        assert!(most > 1.0 && most - 1.0 <= overshoot() + 1e-6, "{most} vs {}", overshoot());
        // Into the icon it only speeds up.
        assert!(ease_close(0.5) < 0.5);
    }

    #[test]
    fn shows_the_picture_when_it_matters_and_never_cuts_it_off() {
        assert!(opacity(0.0, true) > 0 && opacity(0.4, true) == 255);
        assert_eq!(opacity(0.2, false), 255);
        assert_eq!(opacity(1.0, false), 0);
        let (from, to) = (RECT { left: 0, top: 0, right: 10, bottom: 10 }, RECT { left: 100, top: 100, right: 300, bottom: 200 });
        assert_eq!(between(from, to, 0.5), RECT { left: 50, top: 50, right: 155, bottom: 105 });
        // Every frame of the way out fits in the glide window.
        let icon = RECT { left: 900, top: 1030, right: 942, bottom: 1072 };
        let window = RECT { left: -8, top: -8, right: 1928, bottom: 1020 };
        let area = stage(icon, window);
        for i in 0..=100 {
            let r = between(icon, window, ease_open(f64::from(i) / 100.0));
            assert!(r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom, "frame {i} cut off: {r:?} in {area:?}");
        }
    }
}

#[cfg(test)]
mod demo {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;

    /// By hand, on a window of one's own (no focus moves): `NOVA_GLIDE_HWND=<hwnd> cargo test
    /// --lib -- --ignored glide_demo --nocapture`; the icon sits at the left display's bottom.
    #[test]
    #[ignore]
    fn glide_demo() {
        let raw: isize = std::env::var("NOVA_GLIDE_HWND").expect("NOVA_GLIDE_HWND").parse().unwrap();
        let window = HWND(raw as *mut _);
        let icon = RECT { left: -1000, top: 1030, right: -958, bottom: 1072 };
        std::thread::sleep(Duration::from_millis(1500));
        let to = restored_rect(window).expect("placement");
        set_transitions(window, false);
        // SAFETY: shows the test's own window without activating it.
        assert!(play(window, icon, to, OPEN, true, || unsafe {
            let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        }));
        std::thread::sleep(Duration::from_millis(1200));
        let from = rect_of(window).expect("rect");
        // SAFETY: as above.
        assert!(play(window, from, icon, CLOSE, false, || unsafe {
            let _ = ShowWindowAsync(window, SW_SHOWMINNOACTIVE);
        }));
        set_transitions(window, true);
    }
}
