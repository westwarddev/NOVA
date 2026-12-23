//! NOVA Vision's screenshots. Only taken when the user asks: the panel's
//! screen button, a confirmed `look_at_screen` request, or a spoken "look at
//! my screen". NOVA's own dot and panel are excluded from every capture, and
//! images stay in memory for the conversation only.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

type CommandResult<T> = Result<T, String>;

/// Longest image edge sent to vision models; larger screenshots are scaled down.
pub const MAX_EDGE: u32 = 1568;
/// In NOVA Live, where every round counts: a third fewer tokens to read, still sharp enough
/// for buttons and menus.
const LIVE_EDGE: u32 = 1280;
/// Good enough for small text in the picture, about a tenth of a PNG to send.
const QUALITY: u8 = 80;

/// The longest edge of the pictures the model gets right now, of something `longest` pixels long
/// where Windows draws things `scale` times as large. LIVE_EDGE shows 2560 pixels at 100 % half as
/// large; an ultrawide screen, or 4K at 100 %, would shrink to a third and less, and its words
/// to a blur: more pixels then.
fn model_edge(longest: u32, scale: f64) -> u32 {
    if crate::nova_live::on() { live_edge(longest, scale) } else { MAX_EDGE }
}

fn live_edge(longest: u32, scale: f64) -> u32 {
    (f64::from(longest) / (2.0 * scale.max(1.0))).round().clamp(f64::from(LIVE_EDGE), f64::from(MAX_EDGE)) as u32
}

/// A model takes a picture in squares of this many pixels, and one that would need more than so
/// many it makes smaller by itself. Its x and y are then those of the smaller picture, and every
/// click lands too far up and left, on the right of the screen by a hundred pixels and more.
/// (From the providers' own documentation; larger models would take three times as many.)
const PATCH: u32 = 28;
const MOST_PATCHES: u32 = 1568;

/// The longest edge a picture of `width` × `height` may have: at most `max_edge`, and never so
/// much that the model would make it smaller itself.
fn seen_edge(width: u32, height: u32, max_edge: u32) -> u32 {
    let stays = |(w, h): (u32, u32)| w.max(h).div_ceil(PATCH) * PATCH <= MAX_EDGE && w.div_ceil(PATCH) * h.div_ceil(PATCH) <= MOST_PATCHES;
    let mut edge = width.max(height).min(max_edge);
    while edge > PATCH && !stays(fitted(width, height, edge)) {
        edge -= 1;
    }
    edge
}

/// The window the user was in before opening NOVA AI (raw HWND, 0 = none).
static PREVIOUS_WINDOW: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    /// A display by its index in `targets().screens`.
    Screen { index: usize },
    /// The window the user was working in before opening NOVA AI.
    Window,
    /// Every display at once, side by side as they are arranged (1.12.2).
    All,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenInfo {
    index: usize,
    label: String,
    primary: bool,
    width: u32,
    height: u32,
    /// The screen the user's window (or the dot) is on.
    current: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Targets {
    screens: Vec<ScreenInfo>,
    window: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Screenshot {
    pub label: String,
    /// "image/jpeg" for the model, "image/png" for the phone.
    pub mime: &'static str,
    /// The picture itself, in base64.
    pub data: String,
    pub width: u32,
    pub height: u32,
    /// Where the picture sits on the virtual desktop (1.13): image pixels back to screen pixels.
    pub geometry: Geometry,
}

/// The area a screenshot shows, in physical virtual-desktop pixels, and the size the
/// model saw it in. NOVA 1.13's pointing, clicking and aiming tools take coordinates in
/// the model's picture and map them back with this.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub image_width: u32,
    pub image_height: u32,
}

impl Geometry {
    /// A point in the picture → the screen pixel it shows; `None` outside the picture.
    pub fn to_screen(&self, ix: f64, iy: f64) -> Option<(i32, i32)> {
        let inside = ix.is_finite() && iy.is_finite() && ix >= 0.0 && iy >= 0.0 && ix <= self.image_width as f64 && iy <= self.image_height as f64;
        if !inside || self.image_width == 0 || self.image_height == 0 {
            return None;
        }
        let sx = self.x as f64 + ix * self.width as f64 / self.image_width as f64;
        let sy = self.y as f64 + iy * self.height as f64 / self.image_height as f64;
        let right = (self.x + self.width as i32 - 1) as f64;
        let bottom = (self.y + self.height as i32 - 1) as f64;
        Some((sx.round().min(right) as i32, sy.round().min(bottom) as i32))
    }

    /// Screen pixels per picture pixel.
    pub fn scale(&self) -> f64 {
        if self.image_width == 0 { 1.0 } else { self.width as f64 / self.image_width as f64 }
    }
}

/// The last screenshot's geometry: what "x, y" in the pointing tools refer to.
static LAST_SHOT: Mutex<Option<Geometry>> = Mutex::new(None);

pub fn last_geometry() -> Option<Geometry> {
    *LAST_SHOT.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn remember(geometry: Geometry) {
    *LAST_SHOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(geometry);
}

/// The size a picture of `width` × `height` gets when its longest edge may be `max_edge`.
fn fitted(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge {
        return (width, height);
    }
    let scale = max_edge as f64 / longest as f64;
    (((width as f64 * scale).round() as u32).max(1), ((height as f64 * scale).round() as u32).max(1))
}

/// Averages blocks of pixels so the longest edge is at most `max_edge`.
pub fn downscale(rgba: &[u8], width: u32, height: u32, max_edge: u32) -> (Vec<u8>, u32, u32) {
    let (dw, dh) = fitted(width, height, max_edge);
    if (dw, dh) == (width, height) || width == 0 || height == 0 {
        return (rgba.to_vec(), width, height);
    }
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = (dy as u64 * height as u64 / dh as u64) as u32;
        let y1 = (((dy + 1) as u64 * height as u64 / dh as u64) as u32).max(y0 + 1).min(height);
        for dx in 0..dw {
            let x0 = (dx as u64 * width as u64 / dw as u64) as u32;
            let x1 = (((dx + 1) as u64 * width as u64 / dw as u64) as u32).max(x0 + 1).min(width);
            let mut sum = [0u32; 4];
            for y in y0..y1 {
                let row = (y * width) as usize * 4;
                for x in x0..x1 {
                    let i = row + x as usize * 4;
                    for c in 0..4 {
                        sum[c] += rgba[i + c] as u32;
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            let o = ((dy * dw + dx) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (sum[c] / n) as u8;
            }
        }
    }
    (out, dw, dh)
}

#[cfg(windows)]
mod win {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HALFTONE, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, ROP_CODE, SRCCOPY,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, SetWindowDisplayAffinity, GWL_EXSTYLE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_TOPMOST,
    };

    pub fn hwnd(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    /// The foreground window, unless it belongs to NOVA itself.
    pub fn foreign_foreground() -> Option<isize> {
        // SAFETY: plain queries on window handles.
        unsafe {
            let window = GetForegroundWindow();
            if window.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, Some(&mut pid));
            (pid != std::process::id()).then_some(window.0 as isize)
        }
    }

    pub fn window_title(raw: isize) -> Option<String> {
        let window = hwnd(raw);
        // SAFETY: the buffer outlives the call; the handle is checked first.
        unsafe {
            if !IsWindow(Some(window)).as_bool() || !IsWindowVisible(window).as_bool() {
                return None;
            }
            let mut buffer = [0u16; 256];
            let len = GetWindowTextW(window, &mut buffer);
            let title = String::from_utf16_lossy(&buffer[..len.max(0) as usize]);
            (!title.trim().is_empty()).then_some(title)
        }
    }

    fn class_of(raw: isize) -> String {
        let mut class = [0u16; 64];
        // SAFETY: the buffer outlives the call; a handle that has gone away just fails.
        let len = unsafe { GetClassNameW(hwnd(raw), &mut class) };
        String::from_utf16_lossy(&class[..len.max(0) as usize])
    }

    /// The desktop, the taskbar, the hidden icons or the list of windows (Alt+Tab): no window
    /// anybody works in.
    pub fn is_shell(raw: isize) -> bool {
        super::shell_class(&class_of(raw))
    }

    pub fn is_desktop(raw: isize) -> bool {
        super::desktop_class(&class_of(raw))
    }

    /// A point on the display this window is on, also when it is minimized (the display it comes
    /// back to) or its middle is off the screen. The desktop is one window over all displays:
    /// there the mouse says which one.
    pub fn display_point(raw: isize) -> Option<(i32, i32)> {
        if is_desktop(raw) {
            let mut point = POINT::default();
            // SAFETY: valid out pointer.
            unsafe { GetCursorPos(&mut point).ok()? };
            return Some((point.x, point.y));
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: plain queries; the struct says its size.
        unsafe {
            if !IsWindow(Some(hwnd(raw))).as_bool() || !GetMonitorInfoW(MonitorFromWindow(hwnd(raw), MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                return None;
            }
        }
        let area = info.rcMonitor;
        Some(((area.left + area.right) / 2, (area.top + area.bottom) / 2))
    }

    /// Left, top, width and height of a window that is on view.
    pub fn visible_rect(raw: isize) -> Option<(i32, i32, i32, i32)> {
        let mut rect = RECT::default();
        // SAFETY: plain queries, valid out pointer.
        unsafe {
            if !IsWindowVisible(hwnd(raw)).as_bool() || GetWindowRect(hwnd(raw), &mut rect).is_err() {
                return None;
            }
        }
        Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
    }

    pub fn exclude_from_capture(windows: &[isize], exclude: bool) {
        for &raw in windows {
            // SAFETY: changes only how NOVA's own windows appear in captures.
            let _ = unsafe { SetWindowDisplayAffinity(hwnd(raw), if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
        }
    }

    /// Whether one of NOVA's own windows shows in pictures of the screen.
    pub fn in_pictures(raw: isize) -> bool {
        let mut affinity = WDA_NONE.0;
        // SAFETY: valid out pointer.
        unsafe { GetWindowDisplayAffinity(hwnd(raw), &mut affinity).is_err() || affinity == WDA_NONE.0 }
    }

    /// NOVA's own windows that lie over other programs, also those that are hidden for the moment.
    pub fn own_floating_windows() -> Vec<isize> {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the Vec below, alive for the whole EnumWindows call; the rest are plain queries.
            unsafe {
                let mut pid = 0u32;
                GetWindowThreadProcessId(window, Some(&mut pid));
                if pid == std::process::id() && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
                    (*(list.0 as *mut Vec<isize>)).push(window.0 as isize);
                }
            }
            BOOL(1)
        }
        let mut found: Vec<isize> = Vec::new();
        // SAFETY: the callback only pushes into `found`, which outlives the call.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) };
        found
    }

    /// Waits until Windows has drawn the desktop anew (twice: the frame being drawn now may not know yet).
    pub fn next_frame() {
        for _ in 0..2 {
            // SAFETY: only waits for the desktop's next frame.
            let _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() };
        }
    }

    /// Reads a GDI bitmap as top-down BGRA.
    unsafe fn read_bitmap(dc: HDC, bitmap: windows::Win32::Graphics::Gdi::HBITMAP, width: i32, height: i32) -> Result<Vec<u8>, String> {
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        // SAFETY: the buffer holds exactly width × height 32-bit pixels.
        let lines = unsafe { GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) };
        if lines != height {
            return Err("Windows hat kein Bild geliefert".into());
        }
        Ok(pixels)
    }

    /// BGRA (alpha ignored) → opaque RGBA.
    fn to_rgba(mut bgra: Vec<u8>) -> Vec<u8> {
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        bgra
    }

    /// Copies a rectangle of the desktop (physical pixels).
    pub fn capture_rect(x: i32, y: i32, width: i32, height: i32) -> Result<Vec<u8>, String> {
        if width <= 0 || height <= 0 {
            return Err("Dieser Bildschirm hat keine Größe".into());
        }
        // SAFETY: every GDI object created here is released before returning.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap.into());
            let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
            let pixels = copied.map_err(|e| format!("Der Bildschirm ließ sich nicht aufnehmen: {e}")).and_then(|_| read_bitmap(memory, bitmap, width, height));
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            pixels.map(to_rgba)
        }
    }

    /// A rectangle of the desktop, already scaled to `dw` × `dh` by Windows: far fewer pixels
    /// to fetch and pack than the whole screen.
    pub fn capture_scaled(x: i32, y: i32, width: i32, height: i32, dw: i32, dh: i32) -> Result<Vec<u8>, String> {
        scaled(x, y, width, height, dw, dh, SRCCOPY | CAPTUREBLT)
    }

    /// The same for a look many times a second. Without asking for every see-through window (many
    /// menus and hints are such): Windows only promises those when asked, but the mouse pointer
    /// may flicker for it.
    pub fn glance(x: i32, y: i32, width: i32, height: i32, dw: i32, dh: i32) -> Result<Vec<u8>, String> {
        scaled(x, y, width, height, dw, dh, SRCCOPY)
    }

    fn scaled(x: i32, y: i32, width: i32, height: i32, dw: i32, dh: i32, how: ROP_CODE) -> Result<Vec<u8>, String> {
        if (dw, dh) == (width, height) {
            return capture_rect(x, y, width, height);
        }
        if width <= 0 || height <= 0 || dw <= 0 || dh <= 0 {
            return Err("Dieser Bildschirm hat keine Größe".into());
        }
        // SAFETY: every GDI object created here is released before returning.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, dw, dh);
            let previous = SelectObject(memory, bitmap.into());
            SetStretchBltMode(memory, HALFTONE);
            // Asked for by Windows after choosing HALFTONE.
            let _ = SetBrushOrgEx(memory, 0, 0, None);
            let copied = StretchBlt(memory, 0, 0, dw, dh, Some(screen), x, y, width, height, how).as_bool();
            let pixels = if copied { read_bitmap(memory, bitmap, dw, dh) } else { Err("Der Bildschirm ließ sich nicht aufnehmen".into()) };
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            pixels.map(to_rgba)
        }
    }

    /// Renders one window, even if it's partly covered (not when minimized).
    pub fn capture_window(raw: isize) -> Result<(Vec<u8>, u32, u32, i32, i32), String> {
        let window = hwnd(raw);
        // SAFETY: GDI objects are released before returning; out pointers are valid.
        unsafe {
            if !IsWindow(Some(window)).as_bool() {
                return Err("Das Fenster wurde geschlossen".into());
            }
            if IsIconic(window).as_bool() {
                return Err("Das Fenster ist minimiert. Hol es hervor und versuch es noch mal.".into());
            }
            let mut outer = RECT::default();
            GetWindowRect(window, &mut outer).map_err(|e| e.to_string())?;
            // The visible frame, without the invisible resize borders.
            let mut frame = outer;
            let _ = DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut frame as *mut RECT).cast(), size_of::<RECT>() as u32);
            let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
            if width <= 0 || height <= 0 {
                return Err("Das Fenster hat keine Größe".into());
            }
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap.into());
            // PW_RENDERFULLCONTENT: includes DirectComposition content such as browsers.
            let printed = PrintWindow(window, memory, PRINT_WINDOW_FLAGS(2)).as_bool();
            let pixels = if printed { read_bitmap(memory, bitmap, width, height) } else { Err("Windows konnte das Fenster nicht abbilden".into()) };
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            let pixels = to_rgba(pixels?);
            // Crop to the visible frame.
            // (Asked for one after the other: a window on the move may be elsewhere by the second.)
            let (cx, cy) = ((frame.left - outer.left).clamp(0, width - 1), (frame.top - outer.top).clamp(0, height - 1));
            let (cw, ch) = ((frame.right - frame.left).clamp(1, width - cx), (frame.bottom - frame.top).clamp(1, height - cy));
            let mut cropped = Vec::with_capacity((cw * ch * 4) as usize);
            for row in cy..cy + ch {
                let start = ((row * width + cx) * 4) as usize;
                cropped.extend_from_slice(&pixels[start..start + (cw * 4) as usize]);
            }
            Ok((cropped, cw as u32, ch as u32, outer.left + cx, outer.top + cy))
        }
    }
}

/// Window classes of Windows' desktop.
#[cfg_attr(not(windows), allow(dead_code))]
fn desktop_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

/// Window classes of Windows itself that come to the front without anybody working in them: the
/// desktop, the taskbar on each display, the hidden icons (Windows 10, 11), Alt+Tab (11, 10).
#[cfg_attr(not(windows), allow(dead_code))]
fn shell_class(class: &str) -> bool {
    desktop_class(class) || matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging")
}

/// Remembers the last window of another app that had focus, so "this window"
/// means the one the user was in, even after clicking the island. Event-driven
/// (no polling); must be called on a thread with a message loop (setup).
#[cfg(windows)]
pub fn watch_foreground() {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT};

    unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
        if window.0.is_null() {
            return;
        }
        let mut pid = 0u32;
        // SAFETY: queries the owner of a window handle Windows just reported.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        // On the way to NOVA (its icon in the taskbar, the hidden icons) those come to the front
        // for a moment: "this window" is still the one before.
        if pid != std::process::id() && !win::is_shell(window.0 as isize) {
            PREVIOUS_WINDOW.store(window.0 as isize, Ordering::SeqCst);
        }
    }

    if let Some(window) = win::foreign_foreground().filter(|window| !win::is_shell(*window)) {
        PREVIOUS_WINDOW.store(window, Ordering::SeqCst);
    }
    // SAFETY: an out-of-context hook with a plain callback; it lives for the app's lifetime.
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
    }
}

#[cfg(not(windows))]
pub fn watch_foreground() {}

/// The title of any window, NOVA's own included.
pub fn title_of(window: isize) -> Option<String> {
    #[cfg(windows)]
    return win::window_title(window);
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

pub fn previous_window() -> Option<isize> {
    let raw = PREVIOUS_WINDOW.load(Ordering::SeqCst);
    (raw != 0).then_some(raw)
}

#[derive(Clone, Copy)]
struct Display {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    primary: bool,
    /// How much larger Windows draws things there (1.0, 1.5, …).
    scale: f64,
}

impl Display {
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.x + self.width as i32 && y >= self.y && y < self.y + self.height as i32
    }
}

fn displays<R: Runtime>(app: &AppHandle<R>) -> Vec<Display> {
    let primary = app.primary_monitor().ok().flatten().map(|m| *m.position());
    app.available_monitors()
        .map(|monitors| {
            monitors
                .iter()
                .map(|m| Display {
                    x: m.position().x,
                    y: m.position().y,
                    width: m.size().width,
                    height: m.size().height,
                    primary: primary == Some(*m.position()),
                    scale: m.scale_factor(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The display the user works on: the one with the window in front, or with the last one before
/// NOVA's own or the taskbar, else the primary display.
fn current_display(all: &[Display]) -> usize {
    let point: Option<(i32, i32)> = {
        #[cfg(windows)]
        {
            // Asked now: word of a window that just came up may still be on its way.
            let front = win::foreign_foreground();
            let window = match front {
                Some(window) if win::is_desktop(window) || !win::is_shell(window) => front,
                _ => previous_window().filter(|window| win::visible_rect(*window).is_some()).or(front),
            };
            window.and_then(win::display_point)
        }
        #[cfg(not(windows))]
        {
            None
        }
    };
    point
        .and_then(|point| all.iter().position(|d| d.contains(point)))
        .or_else(|| all.iter().position(|d| d.primary))
        .unwrap_or(0)
}

pub fn targets<R: Runtime>(app: &AppHandle<R>) -> Targets {
    let all = displays(app);
    let current = current_display(&all);
    let screens = all
        .iter()
        .enumerate()
        .map(|(index, d)| ScreenInfo {
            index,
            label: if all.len() == 1 { "Dein Bildschirm".into() } else { format!("Bildschirm {}{}", index + 1, if d.primary { " (Haupt)" } else { "" }) },
            primary: d.primary,
            width: d.width,
            height: d.height,
            current: index == current,
        })
        .collect();
    #[cfg(windows)]
    let window = previous_window().and_then(win::window_title);
    #[cfg(not(windows))]
    let window = None;
    Targets { screens, window }
}

/// A display's rectangle in virtual-screen pixels, by its index (0 = first).
pub fn display_rect<R: Runtime>(app: &AppHandle<R>, index: usize) -> Option<(i32, i32, i32, i32)> {
    displays(app).get(index).map(|d| (d.x, d.y, d.width as i32, d.height as i32))
}

/// How many displays are connected.
pub fn display_count<R: Runtime>(app: &AppHandle<R>) -> usize {
    displays(app).len()
}

/// Every display's rectangle in virtual-screen pixels, the main display first, then the
/// others in their order: (x, y, width, height).
pub fn display_rects_main_first<R: Runtime>(app: &AppHandle<R>) -> Vec<(i32, i32, i32, i32)> {
    let mut all = displays(app);
    // Stable: the others keep their order.
    all.sort_by_key(|d| !d.primary);
    all.iter().map(|d| (d.x, d.y, d.width as i32, d.height as i32)).collect()
}

/// The box around every display, in virtual-screen pixels: (x, y, width, height).
fn bounds(all: &[Display]) -> Option<(i32, i32, i32, i32)> {
    let left = all.iter().map(|d| d.x).min()?;
    let top = all.iter().map(|d| d.y).min()?;
    let right = all.iter().map(|d| d.x + d.width as i32).max()?;
    let bottom = all.iter().map(|d| d.y + d.height as i32).max()?;
    Some((left, top, right - left, bottom - top))
}

/// "Bildschirm 1 (Haupt) links, Bildschirm 2 rechts": where each display is in an "all displays" picture.
fn arrangement(all: &[Display]) -> String {
    let Some((left, top, width, height)) = bounds(all) else { return String::new() };
    all.iter()
        .enumerate()
        .map(|(i, d)| {
            let cx = (d.x - left) as f64 + d.width as f64 / 2.0;
            let cy = (d.y - top) as f64 + d.height as f64 / 2.0;
            let column = if cx < width as f64 / 3.0 { "links" } else if cx > width as f64 * 2.0 / 3.0 { "rechts" } else { "Mitte" };
            let row = if all.len() > 1 && height as f64 > d.height as f64 * 1.5 { if cy < height as f64 / 2.0 { " oben" } else { " unten" } } else { "" };
            format!("Bildschirm {}{} {column}{row}", i + 1, if d.primary { " (Haupt)" } else { "" })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The screen the user is looking at.
pub fn current_target<R: Runtime>(app: &AppHandle<R>) -> Target {
    let all = displays(app);
    Target::Screen { index: current_display(&all) }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn own_windows<R: Runtime>(app: &AppHandle<R>, labels: &[&str]) -> Vec<isize> {
    labels
        .iter()
        .filter_map(|label| app.get_webview_window(label))
        .filter_map(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
        .collect()
}

/// Windows of NOVA's that are kept out of every picture of the screen while this is held.
#[must_use]
pub struct LeftOut(Vec<isize>);

/// The windows left out right now, once for each `LeftOut` that holds them: two pictures at the
/// same time (the AI's and the phone's) must not give back what the other still needs gone.
static LEFT_OUT: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Which of `windows` nobody else holds, after they were added to (`out` true) or taken from `held`.
fn only_mine(held: &mut Vec<isize>, windows: &[isize], out: bool) -> Vec<isize> {
    let mut mine = Vec::new();
    for &window in windows {
        if out {
            if !held.contains(&window) {
                mine.push(window);
            }
            held.push(window);
        } else {
            if let Some(at) = held.iter().position(|w| *w == window) {
                held.swap_remove(at);
            }
            if !held.contains(&window) {
                mine.push(window);
            }
        }
    }
    mine
}

impl LeftOut {
    #[cfg_attr(not(windows), allow(unused_mut))]
    fn new(mut windows: Vec<isize>) -> LeftOut {
        let mut held = LEFT_OUT.lock().unwrap_or_else(|e| e.into_inner());
        // One that is never in a picture (NOVA's marks and numbers) has to stay so afterwards.
        #[cfg(windows)]
        windows.retain(|window| held.contains(window) || win::in_pictures(*window));
        let mine = only_mine(&mut held, &windows, true);
        #[cfg(windows)]
        {
            win::exclude_from_capture(&mine, true);
            // They go from the picture with the next frame Windows draws.
            if mine.iter().any(|window| win::visible_rect(*window).is_some()) {
                win::next_frame();
            }
        }
        let _ = mine;
        LeftOut(windows)
    }
}

impl Drop for LeftOut {
    fn drop(&mut self) {
        let mut held = LEFT_OUT.lock().unwrap_or_else(|e| e.into_inner());
        let mine = only_mine(&mut held, &self.0, false);
        #[cfg(windows)]
        win::exclude_from_capture(&mine, false);
        let _ = mine;
    }
}

/// Whether this Windows can leave a window out of pictures. Before Windows 10 2004 it isn't gone but
/// black, all of it: better the small island as it is than a black box many times its size.
fn can_leave_out(build: &str) -> bool {
    build.trim().split('.').next().and_then(|build| build.parse::<u32>().ok()).is_none_or(|build| build >= 19041)
}

fn leaves_out() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| crate::windows_look::windows::windhawk::build().is_none_or(|build| can_leave_out(&build)))
}

/// NOVA's own face, which lies over everything: its island and its panel. The AI has to see what
/// is under them.
pub fn leave_out_nova<R: Runtime>(app: &AppHandle<R>) -> LeftOut {
    let labels: &[&str] = if leaves_out() { &[crate::assistant::PANEL_LABEL, crate::island::ISLAND_LABEL] } else { &[] };
    LeftOut::new(own_windows(app, labels))
}

/// Everything of NOVA's that can lie over another program, the dock and the dot too, for as long as
/// a canvas is compared stroke by stroke: the island hangs right over Paint's colours.
pub fn leave_out_all_of_nova() -> LeftOut {
    #[cfg(windows)]
    let all = if leaves_out() { win::own_floating_windows() } else { Vec::new() };
    #[cfg(not(windows))]
    let all = Vec::new();
    LeftOut::new(all)
}

/// Where NOVA's panel is while it is open (left, top, width, height).
pub fn panel_on_screen<R: Runtime>(app: &AppHandle<R>) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    return own_windows(app, &[crate::assistant::PANEL_LABEL]).into_iter().find_map(win::visible_rect);
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

/// Takes the screenshot. Blocking (a few hundred milliseconds); call off the UI thread.
#[cfg(windows)]
pub fn capture<R: Runtime>(app: &AppHandle<R>, target: &Target) -> CommandResult<Screenshot> {
    match target {
        Target::Screen { index } => {
            let all = displays(app);
            let display = *all.get(*index).ok_or("Dieser Bildschirm ist nicht mehr angeschlossen")?;
            let label = if all.len() == 1 { "Dein Bildschirm".to_string() } else { format!("Bildschirm {}", index + 1) };
            capture_area(app, display.x, display.y, display.width as i32, display.height as i32, &label, model_edge(display.width.max(display.height), display.scale))
        }
        Target::All => {
            let all = displays(app);
            let (x, y, width, height) = bounds(&all).ok_or("Kein Bildschirm angeschlossen")?;
            let label = if all.len() == 1 { "Dein Bildschirm".to_string() } else { format!("Alle {} Bildschirme ({})", all.len(), arrangement(&all)) };
            // Several displays share it, so never the small one.
            capture_area(app, x, y, width, height, &label, MAX_EDGE)
        }
        Target::Window => {
            let raw = previous_window().ok_or("NOVA weiß nicht, welches Fenster du benutzt hast. Klick es an und öffne NOVA AI noch mal.")?;
            let title = win::window_title(raw).unwrap_or_else(|| "Fenster".into());
            let (mut pixels, width, height, x, y) = win::capture_window(raw)?;
            // A game doesn't draw itself for others: then as it is on the screen.
            if all_black(&pixels) {
                let _left_out = leave_out_nova(app);
                pixels = win::capture_rect(x, y, width as i32, height as i32)?;
            }
            let scale = displays(app).iter().find(|d| d.contains((x + width as i32 / 2, y + height as i32 / 2))).map_or(1.0, |d| d.scale);
            let (scaled, w, h) = downscale(&pixels, width, height, seen_edge(width, height, model_edge(width.max(height), scale)));
            for_the_model(&scaled, title, Geometry { x, y, width, height, image_width: w, image_height: h })
        }
    }
}

#[cfg(windows)]
fn pack(rgba: &[u8], width: u32, height: u32) -> CommandResult<Vec<u8>> {
    crate::discord_shot::pack(rgba, width, height, QUALITY, jpeg_encoder::SamplingFactor::F_2_2)
}

/// Packs a picture for the model and remembers where it is on the screen: the model's x and y
/// map back through it.
#[cfg(windows)]
fn for_the_model(rgba: &[u8], label: String, geometry: Geometry) -> CommandResult<Screenshot> {
    let (width, height) = (geometry.image_width, geometry.image_height);
    let jpeg = pack(rgba, width, height)?;
    remember(geometry);
    Ok(Screenshot { label, mime: "image/jpeg", data: base64::engine::general_purpose::STANDARD.encode(jpeg), width, height, geometry })
}

/// A rectangle of the screen as the user sees it (1.13: a game's picture, which
/// `PrintWindow` can't render for OpenGL and DirectX windows). NOVA's own windows are left out.
#[cfg(windows)]
pub fn capture_area<R: Runtime>(app: &AppHandle<R>, x: i32, y: i32, width: i32, height: i32, label: &str, max_edge: u32) -> CommandResult<Screenshot> {
    let (width, height) = (width.max(0) as u32, height.max(0) as u32);
    let (image_width, image_height) = fitted(width, height, seen_edge(width, height, max_edge));
    let left_out = leave_out_nova(app);
    let pixels = win::capture_scaled(x, y, width as i32, height as i32, image_width as i32, image_height as i32);
    drop(left_out);
    for_the_model(&pixels?, label.to_string(), Geometry { x, y, width, height, image_width, image_height })
}

#[cfg(not(windows))]
pub fn capture_area<R: Runtime>(_app: &AppHandle<R>, _x: i32, _y: i32, _width: i32, _height: i32, _label: &str, _max_edge: u32) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// A piece of the screen, scaled down by Windows: to tell whether something changed.
#[cfg(windows)]
pub fn small(x: i32, y: i32, width: i32, height: i32, to_width: i32, to_height: i32) -> CommandResult<Vec<u8>> {
    win::glance(x, y, width, height, to_width, to_height)
}

#[cfg(not(windows))]
pub fn small(_x: i32, _y: i32, _width: i32, _height: i32, _to_width: i32, _to_height: i32) -> CommandResult<Vec<u8>> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// A piece of the screen for the model, exactly `image_width` × `image_height`: a drawing in the
/// coordinates it was drawn in. The last screenshot stays the one that x, y and `area` of the
/// other tools refer to: a button the model saw in it would else be clicked on the canvas.
#[cfg(windows)]
pub fn capture_as(x: i32, y: i32, width: i32, height: i32, image_width: u32, image_height: u32, label: &str) -> CommandResult<Screenshot> {
    let pixels = win::capture_scaled(x, y, width, height, image_width as i32, image_height as i32)?;
    let jpeg = pack(&pixels, image_width, image_height)?;
    let geometry = Geometry { x, y, width: width.max(0) as u32, height: height.max(0) as u32, image_width, image_height };
    Ok(Screenshot { label: label.to_string(), mime: "image/jpeg", data: base64::engine::general_purpose::STANDARD.encode(jpeg), width: image_width, height: image_height, geometry })
}

#[cfg(not(windows))]
pub fn capture_as(_x: i32, _y: i32, _width: i32, _height: i32, _image_width: u32, _image_height: u32, _label: &str) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// A display for the user's eyes (the phone), not the model's: the model's last picture
/// stays the one its x and y refer to. NOVA's own windows are left out.
#[cfg(windows)]
pub fn capture_for_person<R: Runtime>(app: &AppHandle<R>, x: i32, y: i32, width: i32, height: i32, max_edge: u32) -> CommandResult<Screenshot> {
    let left_out = LeftOut::new(own_windows(app, &[crate::assistant::PANEL_LABEL]));
    let pixels = win::capture_rect(x, y, width, height);
    drop(left_out);
    let (width, height) = (width.max(0) as u32, height.max(0) as u32);
    let (scaled, w, h) = downscale(&pixels?, width, height, max_edge);
    let png = crate::shell::encode_png(w, h, &scaled)?;
    let geometry = Geometry { x, y, width, height, image_width: w, image_height: h };
    Ok(Screenshot { label: String::new(), mime: "image/png", data: base64::engine::general_purpose::STANDARD.encode(png), width: w, height: h, geometry })
}

#[cfg(not(windows))]
pub fn capture_for_person<R: Runtime>(_app: &AppHandle<R>, _x: i32, _y: i32, _width: i32, _height: i32, _max_edge: u32) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// Every pixel of what a person wants to send on (discord_shot.rs), not the model's size.
pub struct Pixels {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The window's title, for a window.
    pub title: Option<String>,
}

/// Nothing but black: what `PrintWindow` gives for many games (OpenGL, DirectX).
#[cfg_attr(not(windows), allow(dead_code))]
fn all_black(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4).step_by(61).all(|px| px[0] <= 2 && px[1] <= 2 && px[2] <= 2)
}

/// A picture for the user to look at and then send on. The model's last picture stays the one
/// its x and y refer to. `hide`: NOVA's windows (labels) left out beside the panel.
#[cfg(windows)]
pub fn pixels_for_person<R: Runtime>(app: &AppHandle<R>, target: &Target, hide: &[&str]) -> CommandResult<Pixels> {
    let mut own = own_windows(app, &[crate::assistant::PANEL_LABEL]);
    own.extend(own_windows(app, hide));
    let screen = |x: i32, y: i32, width: i32, height: i32| {
        let _left_out = LeftOut::new(own.clone());
        win::capture_rect(x, y, width, height).map_err(|_| "Windows hat den Bildschirm nicht herausgegeben. Versuch es nochmal.".to_string())
    };
    let all = displays(app);
    match target {
        Target::Screen { index } => {
            let d = *all.get(*index).ok_or("Dieser Bildschirm ist nicht mehr angeschlossen.")?;
            Ok(Pixels { rgba: screen(d.x, d.y, d.width as i32, d.height as i32)?, width: d.width, height: d.height, title: None })
        }
        Target::All => {
            let (x, y, width, height) = bounds(&all).ok_or("Kein Bildschirm angeschlossen.")?;
            Ok(Pixels { rgba: screen(x, y, width, height)?, width: width as u32, height: height as u32, title: None })
        }
        Target::Window => {
            let raw = previous_window().ok_or("NOVA weiß nicht, welches Fenster du meinst. Klick es einmal an und versuch es nochmal.")?;
            let title = win::window_title(raw);
            let (mut rgba, width, height, x, y) = win::capture_window(raw).map_err(|_| "Das Fenster ließ sich nicht aufnehmen. Ist es minimiert oder schon zu?")?;
            if all_black(&rgba) {
                rgba = screen(x, y, width as i32, height as i32)?;
            }
            Ok(Pixels { rgba, width, height, title })
        }
    }
}

#[cfg(not(windows))]
pub fn pixels_for_person<R: Runtime>(_app: &AppHandle<R>, _target: &Target, _hide: &[&str]) -> CommandResult<Pixels> {
    Err("Screenshots brauchen Windows.".into())
}

/// Full-resolution pixels (RGBA) of a small screen area, for the zoomed check of a marker.
#[cfg(windows)]
pub fn grab(x: i32, y: i32, width: i32, height: i32) -> CommandResult<Vec<u8>> {
    win::capture_rect(x, y, width, height)
}

#[cfg(not(windows))]
pub fn grab(_x: i32, _y: i32, _width: i32, _height: i32) -> CommandResult<Vec<u8>> {
    Err("Screenshots gehen nur unter Windows".into())
}

#[cfg(not(windows))]
pub fn capture<R: Runtime>(_app: &AppHandle<R>, _target: &Target) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downscales_to_the_longest_edge_by_averaging() {
        // 4×2 image: left half black, right half white.
        let mut rgba = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 0 } else { 255 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let (out, w, h) = downscale(&rgba, 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(&out[..4], &[0, 0, 0, 255]);
        assert_eq!(&out[4..8], &[255, 255, 255, 255]);
        let (same, w, h) = downscale(&rgba, 4, 2, 10);
        assert_eq!((w, h), (4, 2));
        assert_eq!(same, rgba);
    }

    #[test]
    fn windows_are_only_left_out_where_windows_can() {
        assert!(can_leave_out("19041") && can_leave_out("26200.8000"));
        // There it would be a black field over the program below.
        assert!(!can_leave_out("18363.1556"));
        assert!(can_leave_out(""), "one that doesn't say is a new one");
    }

    /// The island is out of NOVA's pictures while it draws, and back in them afterwards.
    #[test]
    #[cfg(windows)]
    fn novas_windows_come_back_into_pictures() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE};
        // SAFETY: a window of this thread, gone at the end of the test.
        unsafe {
            let Ok(window) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Static"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 40, 40, None, None, None, None) else { return };
            let raw = window.0 as isize;
            assert!(win::own_floating_windows().contains(&raw));
            // Without a desktop there is no telling.
            let takes = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE).is_ok() && !win::in_pictures(raw);
            let _ = SetWindowDisplayAffinity(window, WDA_NONE);
            if takes {
                let drawing = leave_out_all_of_nova();
                let picture = LeftOut::new(vec![raw]);
                assert!(!win::in_pictures(raw));
                drop(picture);
                assert!(!win::in_pictures(raw), "a picture taken meanwhile doesn't bring it back");
                drop(drawing);
                assert!(win::in_pictures(raw));
            }
            let _ = DestroyWindow(window);
        }
    }

    #[test]
    fn a_games_black_window_picture_is_noticed() {
        assert!(all_black(&[0, 0, 0, 255].repeat(5000)));
        let mut lit = [0, 0, 0, 255].repeat(5000);
        lit[0] = 40;
        assert!(!all_black(&lit));
    }

    #[test]
    fn keeps_aspect_ratio_of_wide_screens() {
        let rgba = vec![128u8; 3840 * 2160 * 4];
        let (out, w, h) = downscale(&rgba, 3840, 2160, MAX_EDGE);
        assert_eq!((w, h), (1568, 882));
        assert_eq!(out.len(), (w * h * 4) as usize);
        assert!(out.iter().all(|&v| v == 128));
        assert_eq!((fitted(3840, 2160, 1280), fitted(1280, 720, 1280), fitted(5000, 1, 1280)), ((1280, 720), (1280, 720), (1280, 1)));
    }

    /// How long a picture for the model takes on this PC, and whether both ways show the same:
    /// `cargo test --lib picture_for_the_model -- --ignored --nocapture`. Keeps nothing.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn picture_for_the_model_is_quick() {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        // SAFETY: plain metrics.
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let (dw, dh) = fitted(w as u32, h as u32, LIVE_EDGE);
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let small = win::capture_scaled(0, 0, w, h, dw as i32, dh as i32).unwrap();
            let grabbed = started.elapsed();
            let jpeg = pack(&small, dw, dh).unwrap();
            println!("{w}x{h} -> {dw}x{dh}: grabbed in {:.0} ms, packed in {:.0} ms, {} KB", grabbed.as_secs_f64() * 1000.0, (started.elapsed() - grabbed).as_secs_f64() * 1000.0, jpeg.len() / 1024);
            let started = std::time::Instant::now();
            let whole = win::capture_rect(0, 0, w, h).unwrap();
            let (slow, ..) = downscale(&whole, w as u32, h as u32, LIVE_EDGE);
            let png = crate::shell::encode_png(dw, dh, &slow).unwrap();
            println!("   as before: {:.0} ms, {} KB", started.elapsed().as_secs_f64() * 1000.0, png.len() / 1024);
            let off = small.iter().zip(&slow).filter(|(a, b)| a.abs_diff(**b) > 48).count();
            println!("   pixels that differ clearly: {:.2} %", off as f64 * 100.0 / small.len() as f64);
        }
    }

    #[test]
    fn all_displays_form_one_box_and_say_where_each_is() {
        let d = |x, y, primary| Display { x, y, width: 1920, height: 1080, primary, scale: 1.0 };
        let three = [d(0, 0, true), d(1920, 0, false), d(-1920, 0, false)];
        assert_eq!(bounds(&three), Some((-1920, 0, 5760, 1080)));
        assert_eq!(arrangement(&three), "Bildschirm 1 (Haupt) Mitte, Bildschirm 2 rechts, Bildschirm 3 links");
        let stacked = [d(0, 0, true), d(0, -1080, false)];
        assert_eq!(bounds(&stacked), Some((0, -1080, 1920, 2160)));
        assert!(arrangement(&stacked).contains("Bildschirm 2 Mitte oben"));
        assert_eq!(bounds(&[]), None);
    }

    #[test]
    fn a_picture_is_never_so_large_that_the_model_makes_it_smaller() {
        let size = |w, h, edge| fitted(w, h, seen_edge(w, h, edge));
        // What the provider's own rule makes of a Full HD or 4K screenshot.
        assert_eq!((size(1920, 1080, MAX_EDGE), size(3840, 2160, MAX_EDGE)), ((1456, 819), (1456, 819)));
        assert_eq!(size(1280, 720, LIVE_EDGE), (1280, 720));
        // 4:3 and 5:4 are too much even in NOVA Live's size, an upright screen likewise.
        for (w, h, edge) in [(1600, 1200, LIVE_EDGE), (1280, 1024, LIVE_EDGE), (1200, 1920, MAX_EDGE), (3440, 1440, MAX_EDGE), (7680, 2160, MAX_EDGE), (30, 5000, MAX_EDGE)] {
            let (iw, ih) = size(w, h, edge);
            assert!(iw.div_ceil(PATCH) * ih.div_ceil(PATCH) <= MOST_PATCHES && iw.max(ih) <= edge, "{w}×{h} as {iw}×{ih}");
            assert!(iw.max(ih) + PATCH * 2 > edge || iw * ih > 1_000_000, "{w}×{h} needlessly small: {iw}×{ih}");
        }
    }

    #[test]
    fn wide_and_unscaled_screens_keep_their_words_readable_in_live() {
        assert_eq!((live_edge(1920, 1.0), live_edge(2560, 1.0), live_edge(3840, 1.5), live_edge(2880, 2.0)), (1280, 1280, 1280, 1280));
        assert_eq!((live_edge(3440, 1.0), live_edge(5120, 1.0), live_edge(3840, 1.0), live_edge(3840, 1.25)), (1568, 1568, 1568, 1536));
    }

    #[test]
    fn a_window_left_out_twice_comes_back_with_the_last() {
        let mut held = Vec::new();
        assert_eq!(only_mine(&mut held, &[1, 2], true), [1, 2]);
        assert_eq!(only_mine(&mut held, &[2, 3], true), [3], "2 is out already");
        assert_eq!(only_mine(&mut held, &[1, 2], false), [1], "somebody else still needs 2 gone");
        assert_eq!(only_mine(&mut held, &[2, 3], false), [2, 3]);
        assert!(held.is_empty());
    }

    #[test]
    fn the_taskbar_and_the_desktop_are_nobodys_window() {
        assert!(["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TopLevelWindowForOverflowXamlIsland", "Progman", "WorkerW"].iter().all(|class| shell_class(class)));
        assert!(!shell_class("CabinetWClass") && !shell_class("Chrome_WidgetWin_1") && !desktop_class("Shell_TrayWnd"));
    }

    #[test]
    fn picture_points_map_back_to_the_screen() {
        // A 3840×2160 display left of the main one, shown to the model as 1568×882.
        let g = Geometry { x: -3840, y: 0, width: 3840, height: 2160, image_width: 1568, image_height: 882 };
        assert_eq!(g.to_screen(0.0, 0.0), Some((-3840, 0)));
        assert_eq!(g.to_screen(784.0, 441.0), Some((-1920, 1080)));
        assert_eq!(g.to_screen(1568.0, 882.0), Some((-1, 2159)));
        assert_eq!(g.to_screen(1569.0, 10.0), None);
        assert_eq!(g.to_screen(-1.0, 10.0), None);
        assert_eq!(g.to_screen(f64::NAN, 10.0), None);
        assert!((g.scale() - 3840.0 / 1568.0).abs() < 1e-9);
    }

    #[test]
    fn targets_serialize_with_a_kind_tag() {
        assert_eq!(serde_json::to_value(Target::All).unwrap(), serde_json::json!({ "kind": "all" }));
        assert_eq!(serde_json::to_value(Target::Screen { index: 1 }).unwrap(), serde_json::json!({ "kind": "screen", "index": 1 }));
        assert_eq!(serde_json::from_value::<Target>(serde_json::json!({ "kind": "window" })).unwrap(), Target::Window);
    }
}
