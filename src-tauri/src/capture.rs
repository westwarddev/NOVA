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

/// The size of the pictures the model gets right now.
pub fn model_edge() -> u32 {
    if crate::nova_live::on() { LIVE_EDGE } else { MAX_EDGE }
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
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HALFTONE, HDC, SRCCOPY,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
        SetWindowDisplayAffinity, GWL_EXSTYLE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_TOPMOST,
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

    pub fn window_center(raw: isize) -> Option<(i32, i32)> {
        let mut rect = RECT::default();
        // SAFETY: valid out pointer.
        unsafe { GetWindowRect(hwnd(raw), &mut rect).ok()? };
        Some(((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2))
    }

    pub fn own_window_rect(title: &str) -> Option<(i32, i32, i32, i32)> {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
        let title = HSTRING::from(title);
        let mut after = None;
        // SAFETY: plain queries; the title outlives them.
        unsafe {
            for _ in 0..8 {
                let window = FindWindowExW(None, after, PCWSTR::null(), &title).ok()?;
                let mut pid = 0u32;
                GetWindowThreadProcessId(window, Some(&mut pid));
                if pid == std::process::id() && IsWindowVisible(window).as_bool() {
                    let mut rect = RECT::default();
                    GetWindowRect(window, &mut rect).ok()?;
                    return Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top));
                }
                after = Some(window);
            }
        }
        None
    }

    pub fn exclude_from_capture(windows: &[isize], exclude: bool) {
        for &raw in windows {
            // SAFETY: changes only how NOVA's own windows appear in captures.
            let _ = unsafe { SetWindowDisplayAffinity(hwnd(raw), if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
        }
    }

    /// NOVA's own windows that float over other programs and that pictures of the screen show.
    pub fn own_floating_windows() -> Vec<isize> {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the Vec below, alive for the whole EnumWindows call; the rest are plain queries.
            unsafe {
                let (mut pid, mut hidden) = (0u32, 0u32);
                GetWindowThreadProcessId(window, Some(&mut pid));
                let floats = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                if pid == std::process::id() && floats && IsWindowVisible(window).as_bool() && GetWindowDisplayAffinity(window, &mut hidden).is_ok() && hidden == WDA_NONE.0 {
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
            let copied = StretchBlt(memory, 0, 0, dw, dh, Some(screen), x, y, width, height, SRCCOPY).as_bool();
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
            let (cx, cy) = ((frame.left - outer.left).max(0), (frame.top - outer.top).max(0));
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
        if pid != std::process::id() {
            PREVIOUS_WINDOW.store(window.0 as isize, Ordering::SeqCst);
        }
    }

    if let Some(window) = win::foreign_foreground() {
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
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The display showing the user's previous window, else the primary display.
fn current_display(all: &[Display]) -> usize {
    let point: Option<(i32, i32)> = {
        #[cfg(windows)]
        {
            previous_window().and_then(win::window_center)
        }
        #[cfg(not(windows))]
        {
            None
        }
    };
    point
        .and_then(|(x, y)| all.iter().position(|d| x >= d.x && x < d.x + d.width as i32 && y >= d.y && y < d.y + d.height as i32))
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

fn own_windows<R: Runtime>(app: &AppHandle<R>) -> Vec<isize> {
    [crate::assistant::PANEL_LABEL]
        .iter()
        .filter_map(|label| app.get_webview_window(label))
        .filter_map(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
        .collect()
}

/// Takes the screenshot. Blocking (a few hundred milliseconds); call off the UI thread.
#[cfg(windows)]
pub fn capture<R: Runtime>(app: &AppHandle<R>, target: &Target) -> CommandResult<Screenshot> {
    match target {
        Target::Screen { index } => {
            let all = displays(app);
            let display = *all.get(*index).ok_or("Dieser Bildschirm ist nicht mehr angeschlossen")?;
            let label = if all.len() == 1 { "Dein Bildschirm".to_string() } else { format!("Bildschirm {}", index + 1) };
            capture_area(app, display.x, display.y, display.width as i32, display.height as i32, &label, model_edge())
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
            let (pixels, width, height, x, y) = win::capture_window(raw)?;
            let (scaled, w, h) = downscale(&pixels, width, height, model_edge());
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
    let own = own_windows(app);
    let (width, height) = (width.max(0) as u32, height.max(0) as u32);
    let (image_width, image_height) = fitted(width, height, max_edge);
    win::exclude_from_capture(&own, true);
    let pixels = win::capture_scaled(x, y, width as i32, height as i32, image_width as i32, image_height as i32);
    win::exclude_from_capture(&own, false);
    for_the_model(&pixels?, label.to_string(), Geometry { x, y, width, height, image_width, image_height })
}

#[cfg(not(windows))]
pub fn capture_area<R: Runtime>(_app: &AppHandle<R>, _x: i32, _y: i32, _width: i32, _height: i32, _label: &str, _max_edge: u32) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// A piece of the screen, scaled down by Windows: to tell whether something changed.
#[cfg(windows)]
pub fn small(x: i32, y: i32, width: i32, height: i32, to_width: i32, to_height: i32) -> CommandResult<Vec<u8>> {
    win::capture_scaled(x, y, width, height, to_width, to_height)
}

#[cfg(not(windows))]
pub fn small(_x: i32, _y: i32, _width: i32, _height: i32, _to_width: i32, _to_height: i32) -> CommandResult<Vec<u8>> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// Where one of NOVA's own windows is, by its title: left, top, width, height. None: not on view.
pub fn own_window_rect(title: &str) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    return win::own_window_rect(title);
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

/// A piece of the screen for the model, exactly `image_width` × `image_height`: a drawing in the
/// coordinates it was drawn in.
#[cfg(windows)]
pub fn capture_as(x: i32, y: i32, width: i32, height: i32, image_width: u32, image_height: u32, label: &str) -> CommandResult<Screenshot> {
    let pixels = win::capture_scaled(x, y, width, height, image_width as i32, image_height as i32)?;
    for_the_model(&pixels, label.to_string(), Geometry { x, y, width: width.max(0) as u32, height: height.max(0) as u32, image_width, image_height })
}

#[cfg(not(windows))]
pub fn capture_as(_x: i32, _y: i32, _width: i32, _height: i32, _image_width: u32, _image_height: u32, _label: &str) -> CommandResult<Screenshot> {
    Err("Screenshots gehen nur unter Windows".into())
}

/// A display for the user's eyes (the phone), not the model's: the model's last picture
/// stays the one its x and y refer to. NOVA's own windows are left out.
#[cfg(windows)]
pub fn capture_for_person<R: Runtime>(app: &AppHandle<R>, x: i32, y: i32, width: i32, height: i32, max_edge: u32) -> CommandResult<Screenshot> {
    let own = own_windows(app);
    win::exclude_from_capture(&own, true);
    let pixels = win::capture_rect(x, y, width, height);
    win::exclude_from_capture(&own, false);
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
    let mut own = own_windows(app);
    own.extend(hide.iter().filter_map(|label| app.get_webview_window(label)).filter_map(|w| w.hwnd().ok()).map(|h| h.0 as isize));
    let screen = |x: i32, y: i32, width: i32, height: i32| {
        win::exclude_from_capture(&own, true);
        // The windows go from the picture with the next frame Windows draws.
        win::next_frame();
        let pixels = win::capture_rect(x, y, width, height);
        win::exclude_from_capture(&own, false);
        pixels.map_err(|_| "Windows hat den Bildschirm nicht herausgegeben. Versuch es nochmal.".to_string())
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

/// For as long as this lives, NOVA's own windows are in none of its pictures.
pub struct Unseen(Vec<isize>);

/// Whether this Windows can leave a window out of pictures. Before version 2004 of Windows 10 it
/// makes it a black field instead, as big as the whole window: worse than the window itself.
fn can_leave_out(build: &str) -> bool {
    build.trim().parse::<u32>().is_ok_and(|build| build >= 19041)
}

/// Keeps NOVA's own windows out of pictures until the result is dropped: its island hangs over
/// whatever is at the top of the screen, Paint's colours for example.
pub fn without_nova() -> Unseen {
    #[cfg(windows)]
    {
        let own = if sysinfo::System::kernel_version().is_ok_and(|build| can_leave_out(&build)) { win::own_floating_windows() } else { Vec::new() };
        if !own.is_empty() {
            win::exclude_from_capture(&own, true);
            win::next_frame();
        }
        Unseen(own)
    }
    #[cfg(not(windows))]
    Unseen(Vec::new())
}

impl Drop for Unseen {
    fn drop(&mut self) {
        #[cfg(windows)]
        win::exclude_from_capture(&self.0, false);
        self.0.clear();
    }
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
        assert!(can_leave_out("19041") && can_leave_out("26200\r"));
        // There it would be a black field over the program below.
        assert!(!can_leave_out("18363") && !can_leave_out(""));
    }

    /// The island is out of NOVA's pictures while it draws, and back in them afterwards.
    #[test]
    #[cfg(windows)]
    fn novas_windows_come_back_into_pictures() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE};
        // SAFETY: a window of this thread, gone at the end of the test.
        unsafe {
            let Ok(window) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Static"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 40, 40, None, None, None, None) else { return };
            let raw = window.0 as isize;
            let hidden = || {
                let mut how = 0u32;
                GetWindowDisplayAffinity(window, &mut how).map(|_| how)
            };
            // Without a desktop there is no telling.
            if hidden().is_ok() && win::own_floating_windows().contains(&raw) {
                win::exclude_from_capture(&[raw], true);
                let takes = hidden() == Ok(17);
                win::exclude_from_capture(&[raw], false);
                if takes {
                    let unseen = Unseen(vec![raw]);
                    win::exclude_from_capture(&unseen.0, true);
                    assert!(!win::own_floating_windows().contains(&raw), "asked twice, it is left alone");
                    drop(unseen);
                    assert_eq!(hidden(), Ok(0));
                }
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
        let d = |x, y, primary| Display { x, y, width: 1920, height: 1080, primary };
        let three = [d(0, 0, true), d(1920, 0, false), d(-1920, 0, false)];
        assert_eq!(bounds(&three), Some((-1920, 0, 5760, 1080)));
        assert_eq!(arrangement(&three), "Bildschirm 1 (Haupt) Mitte, Bildschirm 2 rechts, Bildschirm 3 links");
        let stacked = [d(0, 0, true), d(0, -1080, false)];
        assert_eq!(bounds(&stacked), Some((0, -1080, 1920, 2160)));
        assert!(arrangement(&stacked).contains("Bildschirm 2 Mitte oben"));
        assert_eq!(bounds(&[]), None);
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
