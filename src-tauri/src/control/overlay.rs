//! Visual guidance (1.13): a transparent, click-through window over one display that
//! draws where to click (a red circle, an arrow and a label) and, while NOVA has the
//! mouse and keyboard, a banner that says so and how to stop it.
//!
//! The window never takes focus or clicks, is left out of every screenshot (so NOVA
//! doesn't see its own markers) and follows the window a marker belongs to: moved, it
//! moves along; minimized or closed, the marker hides.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const GUIDE_LABEL: &str = "guide";
const EVENT_VIEW: &str = "guide://view";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    /// "Click here": the user does it.
    Guide,
    /// Where NOVA is about to click.
    Click,
    /// A number to say (NOVA Live), at the corner of what it stands for.
    Number,
}

/// A marker in screen pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub x: i32,
    pub y: i32,
    pub radius: i32,
    pub label: Option<String>,
    pub step: Option<String>,
    pub kind: MarkKind,
    /// The window it belongs to, and that window's rectangle when it was placed.
    pub anchor: Option<(isize, (i32, i32, i32, i32))>,
}

/// What the page draws, in CSS pixels of the overlay window.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GuideView {
    pub marks: Vec<ViewMark>,
    pub banner: Option<String>,
    /// In a game: what NOVA does or asks right now (a small pill, 1.13.1).
    pub status: Option<String>,
    /// How wide the display is in these pixels. The page goes by its own width: Windows' setting
    /// for larger text makes its pixels larger than the display's scale alone says.
    pub width: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ViewMark {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub label: Option<String>,
    pub step: Option<String>,
    pub kind: MarkKind,
}

#[derive(Default)]
struct Guide {
    marks: Vec<Mark>,
    banner: Option<String>,
    status: Option<String>,
    /// The display the window covers: x, y, width, height (physical) and its scale.
    display: Option<(i32, i32, i32, i32, f64)>,
    /// Marks of a window that is minimized right now.
    hidden: bool,
}

static GUIDE: Mutex<Option<Guide>> = Mutex::new(None);
static CREATING: AtomicBool = AtomicBool::new(false);
static FOLLOWING: AtomicBool = AtomicBool::new(false);

fn with<T>(f: impl FnOnce(&mut Guide) -> T) -> T {
    let mut guard = GUIDE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Guide::default))
}

/// The display a screen point is on: (x, y, width, height, scale).
fn display_at<R: Runtime>(app: &AppHandle<R>, x: i32, y: i32) -> Option<(i32, i32, i32, i32, f64)> {
    let monitors = app.available_monitors().ok()?;
    let inside = |m: &&tauri::Monitor| {
        let (p, s) = (m.position(), m.size());
        x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
    };
    let monitor = monitors.iter().find(inside).or_else(|| monitors.first())?;
    Some((monitor.position().x, monitor.position().y, monitor.size().width as i32, monitor.size().height as i32, monitor.scale_factor()))
}

/// How much larger Windows draws things on the display at this point (1.0, 1.5, …).
pub fn scale_at<R: Runtime>(app: &AppHandle<R>, x: i32, y: i32) -> f64 {
    display_at(app, x, y).map_or(1.0, |(.., scale)| scale)
}

/// Screen pixels → CSS pixels of the window over `display`.
pub fn to_view(display: (i32, i32, i32, i32, f64), marks: &[Mark], banner: Option<String>) -> GuideView {
    let (dx, dy, width, _, scale) = display;
    let scale = if scale > 0.0 { scale } else { 1.0 };
    GuideView {
        marks: marks
            .iter()
            .map(|m| ViewMark { x: (m.x - dx) as f64 / scale, y: (m.y - dy) as f64 / scale, radius: m.radius as f64 / scale, label: m.label.clone(), step: m.step.clone(), kind: m.kind })
            .collect(),
        banner,
        status: None,
        width: Some(f64::from(width) / scale),
    }
}

fn current_view() -> GuideView {
    with(|g| {
        let mut view = match g.display {
            Some(display) => to_view(display, if g.hidden { &[] } else { &g.marks }, g.banner.clone()),
            None => GuideView { banner: g.banner.clone(), ..GuideView::default() },
        };
        view.status = g.status.clone();
        view
    })
}

/// NOVA's state for a player in a fullscreen game ("hört zu", "fällt Bäume", a question);
/// `None` hides it.
pub fn status<R: Runtime>(app: &AppHandle<R>, text: Option<String>) {
    let display = text.as_ref().and_then(|_| crate::control::input::foreground()).and_then(crate::control::input::client_rect).and_then(|(x, y, w, h)| display_at(app, x + w / 2, y + h / 2));
    let changed = with(|g| {
        let changed = g.status != text;
        g.status = text;
        if g.marks.is_empty() {
            if let Some(display) = display {
                g.display = Some(display);
            }
        }
        changed
    });
    if changed {
        refresh(app);
    }
}

/// Shows a marker (replacing the others unless `keep` is set) on the display it is on.
pub fn show_mark<R: Runtime>(app: &AppHandle<R>, mark: Mark, keep: bool) {
    let display = display_at(app, mark.x, mark.y);
    with(|g| {
        // Markers on another display than the window covers would be cut off.
        if !keep || g.display != display {
            g.marks.clear();
        }
        g.marks.push(mark);
        g.display = display;
        g.hidden = false;
    });
    refresh(app);
    follow(app);
}

/// A number on each of these spots of a window, counted from one, on the display that is around
/// `on`. They replace the other marks.
pub fn show_numbers<R: Runtime>(app: &AppHandle<R>, spots: &[(i32, i32)], anchor: (isize, (i32, i32, i32, i32)), on: (i32, i32)) {
    let display = display_at(app, on.0, on.1);
    with(|g| {
        g.marks = spots
            .iter()
            .enumerate()
            .map(|(i, (x, y))| Mark { x: *x, y: *y, radius: 0, label: Some((i + 1).to_string()), step: None, kind: MarkKind::Number, anchor: Some(anchor) })
            .collect();
        g.display = display;
        g.hidden = false;
    });
    refresh(app);
    follow(app);
}

pub fn numbers_shown() -> bool {
    with(|g| g.marks.iter().any(|mark| mark.kind == MarkKind::Number))
}

pub fn hide_numbers<R: Runtime>(app: &AppHandle<R>) {
    with(|g| g.marks.retain(|mark| mark.kind != MarkKind::Number));
    refresh(app);
}

/// The banner shown now, if any.
#[cfg_attr(test, allow(dead_code))]
pub fn banner_text() -> Option<String> {
    with(|g| g.banner.clone())
}

/// The banner while NOVA controls mouse and keyboard; `None` removes it.
pub fn banner<R: Runtime>(app: &AppHandle<R>, text: Option<String>) {
    let display = text.as_ref().and_then(|_| crate::control::input::cursor()).and_then(|(x, y)| display_at(app, x, y));
    with(|g| {
        g.banner = text;
        if g.marks.is_empty() {
            if let Some(display) = display {
                g.display = Some(display);
            }
        }
    });
    refresh(app);
}

pub fn clear_marks<R: Runtime>(app: &AppHandle<R>) {
    with(|g| g.marks.clear());
    refresh(app);
}

pub fn clear<R: Runtime>(app: &AppHandle<R>) {
    with(|g| {
        g.marks.clear();
        g.banner = None;
        g.status = None;
    });
    refresh(app);
}

pub fn has_marks() -> bool {
    with(|g| !g.marks.is_empty())
}

/// Counts what `refresh` was asked for.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// Brings the window in line with what is to be seen. Asked for by several threads: the one that
/// is overtaken in the middle draws once more, or old marks would come back over the newer
/// nothing and stay.
fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let mut asked = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    loop {
        draw_now(app);
        let newest = ASKED.load(Ordering::SeqCst);
        if newest == asked {
            return;
        }
        asked = newest;
    }
}

/// Puts the window over the right display and shows or hides it.
fn draw_now<R: Runtime>(app: &AppHandle<R>) {
    let view = current_view();
    let empty = view.marks.is_empty() && view.banner.is_none() && view.status.is_none();
    let Some(window) = app.get_webview_window(GUIDE_LABEL) else {
        if !empty {
            let app = app.clone();
            // WebView2 deadlocks when a window is built on the main thread's event handlers.
            std::thread::spawn(move || create(&app));
        }
        return;
    };
    if empty {
        let _ = window.emit(EVENT_VIEW, &view);
        let _ = window.hide();
        return;
    }
    if let Some((x, y, w, h, _)) = with(|g| g.display) {
        let _ = window.set_position(PhysicalPosition::new(x, y));
        // One pixel short of the display: a window covering a whole display counts as a
        // fullscreen app to Windows, and NOVA would hide its island and dot because of it.
        let _ = window.set_size(PhysicalSize::new(w as u32, (h - 1).max(1) as u32));
        // Once more: the size can change the scale when the window moved displays.
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    let _ = window.emit(EVENT_VIEW, &view);
    show_without_focus(&window);
}

fn create<R: Runtime>(app: &AppHandle<R>) {
    if app.get_webview_window(GUIDE_LABEL).is_some() || CREATING.swap(true, Ordering::SeqCst) {
        return;
    }
    let built = WebviewWindowBuilder::new(app, GUIDE_LABEL, WebviewUrl::App("guide.html".into()))
        .title("NOVA Guide")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    CREATING.store(false, Ordering::SeqCst);
    match built {
        Ok(window) => {
            crate::assistant::disable_animations(&window);
            let _ = window.set_ignore_cursor_events(true);
            exclude_from_capture(&window);
            // The page asks for the view with guide_ready once it is loaded.
        }
        Err(error) => eprintln!("[NOVA] Guide overlay unavailable: {error}"),
    }
}

/// The page is loaded: it gets what to draw, and the window goes where it belongs.
#[tauri::command]
pub async fn guide_ready<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> Result<GuideView, String> {
    if window.label() != GUIDE_LABEL {
        return Err("Only NOVA's guide overlay can call this".into());
    }
    let view = current_view();
    refresh(&app);
    Ok(view)
}

fn is_on((left, top, width, height, _): (i32, i32, i32, i32, f64), x: i32, y: i32) -> bool {
    x >= left && y >= top && x < left + width && y < top + height
}

/// Where the marks went, once most of them are no longer on the display.
fn gone_from(display: (i32, i32, i32, i32, f64), marks: &[Mark]) -> Option<(i32, i32)> {
    let gone: Vec<&Mark> = marks.iter().filter(|mark| !is_on(display, mark.x, mark.y)).collect();
    gone.get(gone.len() / 2).filter(|_| gone.len() * 2 > marks.len()).map(|mark| (mark.x, mark.y))
}

/// Marks of a window move with it and hide while it is minimized or gone.
fn follow<R: Runtime>(app: &AppHandle<R>) {
    if FOLLOWING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        while has_marks() {
            std::thread::sleep(Duration::from_millis(200));
            let changed = with(|g| {
                let mut changed = false;
                let mut hidden = false;
                for mark in g.marks.iter_mut() {
                    let Some((hwnd, before)) = mark.anchor else { continue };
                    match win::window_rect(hwnd) {
                        Some(now) if now != before => {
                            mark.x += now.0 - before.0;
                            mark.y += now.1 - before.1;
                            mark.anchor = Some((hwnd, now));
                            changed = true;
                        }
                        Some(_) => {}
                        None => hidden = true,
                    }
                }
                if g.hidden != hidden {
                    g.hidden = hidden;
                    changed = true;
                }
                changed
            });
            if changed {
                // Moved to another display, the marks go there too. (Asked outside `with`: the main
                // thread answers, and it may be waiting for the same lock.)
                let left = with(|g| g.display.and_then(|display| gone_from(display, &g.marks)));
                if let Some(display) = left.and_then(|(x, y)| display_at(&app, x, y).filter(|display| is_on(*display, x, y))) {
                    with(|g| g.display = Some(display));
                }
                refresh(&app);
            }
        }
        FOLLOWING.store(false, Ordering::SeqCst);
        // New ones came while this one was on its way out.
        if has_marks() {
            follow(&app);
        }
    });
}

/// Where a window is on the screen: left, top, width, height. None while it can't be seen.
pub fn rect_of(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    win::window_rect(hwnd)
}

/// The rectangle of the window under a point, to anchor a marker to it.
pub fn anchor_at(x: i32, y: i32) -> Option<(isize, (i32, i32, i32, i32))> {
    let (hwnd, pid) = crate::control::input::window_at(x, y)?;
    // NOVA's own windows aren't an anchor.
    if pid == std::process::id() {
        return None;
    }
    Some((hwnd, win::window_rect(hwnd)?))
}

#[cfg(windows)]
fn show_without_focus<R: Runtime>(window: &WebviewWindow<R>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE};
    let Ok(handle) = window.hwnd() else { return };
    let hwnd = HWND(handle.0);
    // SAFETY: shows NOVA's own window without activating it, so the app in front keeps the keyboard.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

#[cfg(not(windows))]
fn show_without_focus<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.show();
}

#[cfg(windows)]
fn exclude_from_capture<R: Runtime>(window: &WebviewWindow<R>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};
    if let Ok(handle) = window.hwnd() {
        // SAFETY: only changes how NOVA's own window appears in screenshots.
        let _ = unsafe { SetWindowDisplayAffinity(HWND(handle.0), WDA_EXCLUDEFROMCAPTURE) };
    }
}

#[cfg(not(windows))]
fn exclude_from_capture<R: Runtime>(_window: &WebviewWindow<R>) {}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindow, IsWindowVisible};

    /// The window's rectangle, `None` when it is gone, hidden or minimized.
    pub fn window_rect(raw: isize) -> Option<(i32, i32, i32, i32)> {
        let window = HWND(raw as *mut core::ffi::c_void);
        let mut rect = RECT::default();
        // SAFETY: plain queries on a handle that may have gone away.
        unsafe {
            if !IsWindow(Some(window)).as_bool() || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
                return None;
            }
            GetWindowRect(window, &mut rect).ok()?;
        }
        Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
    }
}

#[cfg(not(windows))]
mod win {
    pub fn window_rect(_: isize) -> Option<(i32, i32, i32, i32)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_drawn_in_the_windows_css_pixels() {
        let mark = Mark { x: 2880, y: 600, radius: 48, label: Some("Hier klicken".into()), step: None, kind: MarkKind::Guide, anchor: None };
        // A 4K display at 150 % right of a 1920 px one.
        let view = to_view((1920, 0, 3840, 2160, 1.5), &[mark], Some("NOVA steuert".into()));
        assert_eq!(view.marks.len(), 1);
        assert!((view.marks[0].x - 640.0).abs() < 1e-9);
        assert!((view.marks[0].y - 400.0).abs() < 1e-9);
        assert!((view.marks[0].radius - 32.0).abs() < 1e-9);
        assert_eq!(view.banner.as_deref(), Some("NOVA steuert"));
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["marks"][0]["kind"], "guide");
        assert_eq!(json["width"], 2560.0);
    }

    #[test]
    fn marks_leave_a_display_when_most_of_them_have() {
        let display = (0, 0, 1920, 1080, 1.0);
        let marks = |xs: &[i32]| xs.iter().map(|x| Mark { x: *x, y: 100, radius: 0, label: None, step: None, kind: MarkKind::Number, anchor: None }).collect::<Vec<_>>();
        assert_eq!(gone_from(display, &marks(&[100, 1900])), None);
        assert_eq!(gone_from(display, &marks(&[100, 1900, 2000])), None);
        assert_eq!(gone_from(display, &marks(&[1900, 1950, 2000])), Some((2000, 100)));
        assert_eq!(gone_from(display, &[]), None);
    }
}
