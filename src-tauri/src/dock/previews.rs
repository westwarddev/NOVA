//! Live pictures of an app's windows over its icon on the dock, as Windows' taskbar shows them.
//!
//! The page draws the card (titles, close buttons, empty slots) and says where each picture goes;
//! here DWM thumbnails of the windows are put there. A thumbnail is no window: it takes neither
//! the pointer nor the focus, so every click on the card stays the page's.
//!
//! They are drawn into the dock's own window (`Host::Dock`). Whether DWM puts them over the web
//! page or under it doesn't matter: the card leaves a see-through hole where `dock_preview_show`
//! says a picture is. Should that ever show nothing, `Host::Overlay` (`HOST`, or for one run
//! `NOVA_DOCK_PREVIEW_HOST=overlay`) draws them in a borderless window of NOVA's own over the
//! card, which lets every click through and never takes the focus.
//!
//! Every thumbnail lives in `pictures::SHOWN` and is unregistered when it leaves that list
//! (`Thumbnail`'s Drop): the card closes or shows other windows, its window closes, or the dock
//! hides, slides away or stops.
//!
//! A window's id is its handle as text. Only ids handed out for an app count, and before anything
//! happens the window is looked up again: still there, the same process, still that app's.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use super::{only_dock, CommandResult};
use crate::agent::pc::{window_action, Target, WindowInfo, WindowVerb};

/// At most this many windows of one app on the card (it shows a few at a time).
const MOST_WINDOWS: usize = 30;
/// At most this many pictures at once (the page shows five).
const MOST_SLOTS: usize = 8;
/// At most this many windows are remembered as handed out, over all apps.
const MOST_HANDED: usize = 200;
/// → dock: a picture went by itself (its window closed, or the dock's own was hidden).
const EVENT_LOST: &str = "dock://previews";
const GONE: &str = "Dieses Fenster ist nicht mehr da.";

/// A window of an app, as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewWindow {
    id: String,
    title: String,
    minimized: bool,
    active: bool,
    /// How big it is (or will be once restored), for the picture's shape.
    width: i32,
    height: i32,
}

/// Where a window's picture goes in the dock's window (page px).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewSlot {
    id: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl PreviewSlot {
    fn valid(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite() && v.abs() <= 20_000.0) && self.w >= 1.0 && self.h >= 1.0
    }
}

/// A rectangle in physical px.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    fn size(self) -> (i32, i32) {
        (self.right - self.left, self.bottom - self.top)
    }

    fn moved(self, dx: i32, dy: i32) -> Self {
        Self { left: self.left + dx, top: self.top + dy, right: self.right + dx, bottom: self.bottom + dy }
    }
}

/// A window the page was told about: only these can be shown, brought up or closed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Handed {
    hwnd: isize,
    pid: u32,
    /// The app's id on the dock, and the program its windows ran as then.
    app: String,
    program: String,
}

/// The windows the page was told about last, of every app it asked for: on the pointer's way over
/// another icon that one's windows are looked up while the first card is still open and clicked.
static HANDED: Mutex<Vec<Handed>> = Mutex::new(Vec::new());

fn handed() -> MutexGuard<'static, Vec<Handed>> {
    HANDED.lock().unwrap_or_else(|p| p.into_inner())
}

/// A window's handle from its id on the page: plain digits, nothing else (and a minus: a handle
/// whose highest bit is set counts as negative).
fn handle_of(id: &str) -> Option<isize> {
    let digits = id.strip_prefix('-').unwrap_or(id);
    (digits.len() <= 19 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| id.parse::<isize>().ok()).flatten().filter(|hwnd| *hwnd != 0)
}

/// Remembers an app's windows as handed out, in place of those it had before.
fn hand_out(list: &mut Vec<Handed>, app: &str, windows: &[WindowInfo]) {
    list.retain(|h| h.app != app && !windows.iter().any(|w| w.hwnd == h.hwnd));
    list.extend(windows.iter().map(|w| Handed { hwnd: w.hwnd, pid: w.pid, app: app.to_string(), program: w.process.clone() }));
    let extra = list.len().saturating_sub(MOST_HANDED);
    list.drain(..extra);
}

/// The window the page means: one that was handed out to it.
fn handed_out(list: &[Handed], id: &str) -> Option<Handed> {
    let hwnd = handle_of(id)?;
    list.iter().find(|h| h.hwnd == hwnd).cloned()
}

/// That window among the app's windows as they are now: a handle Windows gave to another
/// program's window since (or an id now standing for another program) is not it anymore.
fn still_there(known: &Handed, now: &[WindowInfo]) -> Option<WindowInfo> {
    now.iter().find(|w| w.hwnd == known.hwnd && w.pid == known.pid && w.process == known.program).cloned()
}

/// The windows in the order they were first seen, so the tiles don't change places with every
/// click (Windows lists them topmost first). `seen` is kept for the next time.
fn in_first_seen_order(mut windows: Vec<WindowInfo>, seen: &mut Vec<isize>) -> Vec<WindowInfo> {
    // Windows lists a new window above the older ones: from the bottom up is nearer to the order
    // in which windows seen for the first time were opened.
    for window in windows.iter().rev() {
        if !seen.contains(&window.hwnd) {
            seen.push(window.hwnd);
        }
    }
    windows.sort_by_key(|w| seen.iter().position(|hwnd| *hwnd == w.hwnd));
    let extra = seen.len().saturating_sub(512);
    seen.drain(..extra);
    windows
}

/// The windows of an app on the dock now (none when it isn't open, or not on the dock anymore).
fn windows_of<R: Runtime>(app: &AppHandle<R>, id: &str) -> Vec<WindowInfo> {
    let program = super::state(app).lock().apps.iter().find(|a| a.id == id && a.running).and_then(|a| a.program.clone());
    let Some(program) = program else { return Vec::new() };
    if super::apps::is_self(super::own_pins(app).as_deref(), id) {
        return own_window(app, program).into_iter().collect();
    }
    crate::agent::pc::open_windows().into_iter().filter(|w| w.process == program).take(MOST_WINDOWS).collect()
}

/// NOVA's own main window, while it isn't only in the tray (Windows' list leaves it out).
fn own_window<R: Runtime>(app: &AppHandle<R>, program: String) -> Option<WindowInfo> {
    let main = app.get_webview_window("main")?;
    let hwnd = main.hwnd_number()?;
    let now = super::own_window(app);
    let pid = std::process::id();
    now.open.then(|| WindowInfo { hwnd, title: "NOVA".into(), process: program, pid, app_pid: pid, hung: false, minimized: main.is_minimized().unwrap_or(false), foreground: now.active })
}

/// A window's handle as a number (None where there is none).
trait HandleNumber {
    fn hwnd_number(&self) -> Option<isize>;
}

impl<R: Runtime> HandleNumber for WebviewWindow<R> {
    fn hwnd_number(&self) -> Option<isize> {
        #[cfg(windows)]
        return self.hwnd().ok().map(|h| h.0 as isize).filter(|h| *h != 0);
        #[cfg(not(windows))]
        None
    }
}

/// The windows the page wants shown, each once, looked up anew: `windows_of` says an app's windows
/// now (asked once per app, however many of them are shown).
fn wanted(list: &[Handed], slots: &[PreviewSlot], scale: f64, windows_of: impl Fn(&str) -> Vec<WindowInfo>) -> Vec<(WindowInfo, Area)> {
    let mut now: HashMap<&str, Vec<WindowInfo>> = HashMap::new();
    let mut wanted: Vec<(WindowInfo, Area)> = Vec::new();
    for slot in slots {
        let Some(known) = handle_of(&slot.id).and_then(|hwnd| list.iter().find(|h| h.hwnd == hwnd)) else { continue };
        let windows = now.entry(&known.app).or_insert_with(|| windows_of(&known.app));
        if let Some(found) = still_there(known, windows).filter(|found| !wanted.iter().any(|(w, _)| w.hwnd == found.hwnd)) {
            wanted.push((found, physical(slot, scale)));
        }
    }
    wanted
}

/// The window behind an id from the page, looked up anew.
fn known_window<R: Runtime>(app: &AppHandle<R>, id: &str) -> CommandResult<WindowInfo> {
    let known = handed_out(&handed(), id).ok_or(GONE)?;
    still_there(&known, &windows_of(app, &known.app)).ok_or_else(|| GONE.to_string())
}

/// The windows of an app on the dock, for its card.
#[tauri::command]
pub async fn dock_windows_of<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, app_id: String) -> CommandResult<Vec<PreviewWindow>> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        static SEEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());
        let windows = in_first_seen_order(windows_of(&app, &app_id), &mut SEEN.lock().unwrap_or_else(|p| p.into_inner()));
        hand_out(&mut handed(), &app_id, &windows);
        windows
            .into_iter()
            .map(|w| {
                let (width, height) = pictures::window_size(&w);
                PreviewWindow { id: w.hwnd.to_string(), title: w.title.chars().take(160).collect(), minimized: w.minimized, active: w.foreground, width, height }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Puts the windows' live pictures where the page drew their slots (page px; `scale` is how many
/// physical px one of them has). All of them at once: a picture not named goes. Answers where
/// each picture is now, in its window's shape inside its slot; one that can't be shown is missing.
#[tauri::command]
pub async fn dock_preview_show<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, slots: Vec<PreviewSlot>, scale: f64) -> CommandResult<Vec<PreviewSlot>> {
    only_dock(&window)?;
    if slots.len() > MOST_SLOTS || !slots.iter().all(PreviewSlot::valid) || !(0.5..=8.0).contains(&scale) {
        return Err("Ungültige Plätze".into());
    }
    let Some(dock) = window.hwnd_number() else { return Ok(Vec::new()) };
    tauri::async_runtime::spawn_blocking(move || {
        let list = handed().clone();
        let wanted = wanted(&list, &slots, scale, |id| windows_of(&app, id));
        // A page that was just closed, or a dock on its way out: no pictures anymore. Asked once
        // the list of pictures is locked, so a `clear` that follows such a change finds them all.
        let there = || {
            let inner = super::state(&app).lock();
            inner.hwnd == dock && inner.pill.is_some() && !inner.tucked
        };
        let lost = {
            let app = app.clone();
            move || drop(app.emit_to(super::DOCK_LABEL, EVENT_LOST, ()))
        };
        pictures::show(dock, wanted, there, lost).into_iter().map(|(hwnd, at)| on_page(hwnd, at, scale)).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The card closed: no picture stays.
#[tauri::command]
pub async fn dock_preview_hide<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<()> {
    only_dock(&window)?;
    clear();
    Ok(())
}

/// A click on a picture: that window comes to the front (a minimized one grows out of it).
#[tauri::command]
pub async fn dock_window_focus<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let from = handle_of(&id).and_then(pictures::place_of);
        clear();
        let found = known_window(&app, &id)?;
        let own = found.pid == std::process::id();
        let to_front = || {
            if own {
                crate::desktop::show_main_window(&app);
                Ok(())
            } else {
                window_action(&target(&found), WindowVerb::Focus)
            }
        };
        if found.minimized && from.is_some_and(|from| grow_from(found.hwnd, from, || drop(to_front()))) {
            return Ok(());
        }
        to_front()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The × on a window's tile, or a middle click on it: the window is asked to close, as by its own
/// close button (it may still ask to save). Never ended.
#[tauri::command]
pub async fn dock_window_close<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let found = known_window(&app, &id)?;
        if found.pid == std::process::id() {
            // As its own close button: into the tray (or NOVA ends, as the user chose).
            return app.get_webview_window("main").map_or(Ok(()), |main| main.close().map_err(|e| e.to_string()));
        }
        window_action(&target(&found), WindowVerb::Close)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn target(window: &WindowInfo) -> Target {
    Target { hwnd: window.hwnd, pid: window.pid, label: window.title.clone() }
}

/// Every picture goes, now: the dock hides, slides away, stops or lost the pointer (dock.rs).
pub fn clear() {
    pictures::clear();
}

/// Restores a minimized window out of its picture (false: windows don't glide, nothing happened).
#[cfg(windows)]
fn grow_from(hwnd: isize, from: Area, focus: impl FnOnce()) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    let from = RECT { left: from.left, top: from.top, right: from.right, bottom: from.bottom };
    super::glide::enabled() && super::glide::restore_from(HWND(hwnd as *mut _), from, focus)
}

#[cfg(not(windows))]
fn grow_from(_hwnd: isize, _from: Area, _focus: impl FnOnce()) -> bool {
    false
}

// ---------------------------------------------------------------------------
// Where a picture goes
// ---------------------------------------------------------------------------

/// A slot of the page in the dock window's own pixels.
fn physical(slot: &PreviewSlot, scale: f64) -> Area {
    let px = |v: f64| (v * scale).round() as i32;
    Area { left: px(slot.x), top: px(slot.y), right: px(slot.x + slot.w), bottom: px(slot.y + slot.h) }
}

/// A picture's place as the page counts.
fn on_page(hwnd: isize, at: Area, scale: f64) -> PreviewSlot {
    let (w, h) = at.size();
    PreviewSlot { id: hwnd.to_string(), x: f64::from(at.left) / scale, y: f64::from(at.top) / scale, w: f64::from(w) / scale, h: f64::from(h) / scale }
}

/// A window of `size` in its own shape in the middle of `slot`, never larger than it is.
fn fit(size: (i32, i32), slot: Area) -> Area {
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let (room_x, room_y) = slot.size();
    let share = (f64::from(room_x) / width).min(f64::from(room_y) / height).min(1.0);
    let (w, h) = (((width * share).round() as i32).max(1), ((height * share).round() as i32).max(1));
    let (left, top) = (slot.left + (room_x - w) / 2, slot.top + (room_y - h) / 2);
    Area { left, top, right: left + w, bottom: top + h }
}

/// The part of a window's picture to show: its visible frame, without the unseen resize borders
/// around it. The whole picture (None) when DWM counts it in other pixels than the window (an app
/// Windows scales itself) or the frame doesn't lie inside the window.
fn visible_part(window: Area, frame: Area, picture: (i32, i32)) -> Option<Area> {
    let part = frame.moved(-window.left, -window.top);
    let inside = part.left >= 0 && part.top >= 0 && part.right <= picture.0 && part.bottom <= picture.1 && part.right > part.left && part.bottom > part.top;
    (window.size() == picture && inside).then_some(part)
}

/// How long a picture takes to appear over the slot's own drawing (ms), and how much of it is
/// there after `ms`.
const FADE_IN: u64 = 120;

fn fade(ms: u128) -> u8 {
    (ms.min(u128::from(FADE_IN)) * 255 / u128::from(FADE_IN)) as u8
}

// ---------------------------------------------------------------------------
// The pictures: DWM thumbnails
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod pictures {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, MutexGuard, OnceLock};
    use std::time::{Duration, Instant};

    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_EXTENDED_FRAME_BOUNDS, DWM_THUMBNAIL_PROPERTIES,
        DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
    };
    use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, GetStockObject, MonitorFromRect, BLACK_BRUSH, HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, RegisterClassW,
        SetLayeredWindowAttributes, SetWindowPos, ShowWindowAsync, TranslateMessage, HWND_TOPMOST, LWA_COLORKEY, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WINDOWPLACEMENT, WNDCLASSW,
        WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    use super::{fade, fit, visible_part, Area, WindowInfo, FADE_IN};

    /// The window the pictures are drawn in.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Host {
        /// The dock's own.
        Dock,
        /// One of NOVA's own over the card: see-through, every click passes.
        Overlay,
    }

    const HOST: Host = Host::Dock;

    fn host() -> Host {
        static CHOSEN: OnceLock<Host> = OnceLock::new();
        *CHOSEN.get_or_init(|| match std::env::var("NOVA_DOCK_PREVIEW_HOST").as_deref() {
            Ok("overlay") => Host::Overlay,
            Ok("dock") => Host::Dock,
            _ => HOST,
        })
    }

    /// How often the pictures' windows are looked at while any is shown, and while one appears.
    const LOOK: Duration = Duration::from_millis(150);
    const FRAME: Duration = Duration::from_millis(15);

    /// A DWM thumbnail: unregistered when it goes, whatever the reason.
    struct Thumbnail(isize);

    impl Drop for Thumbnail {
        fn drop(&mut self) {
            // SAFETY: a thumbnail this process registered, unregistered once. One whose window is
            // gone already only gives an error.
            let _ = unsafe { DwmUnregisterThumbnail(self.0) };
        }
    }

    struct Shown {
        hwnd: isize,
        pid: u32,
        thumbnail: Thumbnail,
        /// Where it is on the screen (physical px).
        screen: Area,
        since: Instant,
        /// Fully there: its opacity needs no more steps.
        settled: bool,
        /// Only a part of the window is shown (its visible frame).
        cut: bool,
    }

    /// Every picture there is, and the dock's window they belong to. Nothing else holds one.
    struct Pictures {
        dock: isize,
        shown: Vec<Shown>,
    }

    static SHOWN: Mutex<Pictures> = Mutex::new(Pictures { dock: 0, shown: Vec::new() });
    static WATCHING: AtomicBool = AtomicBool::new(false);

    fn lock() -> MutexGuard<'static, Pictures> {
        SHOWN.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn window(hwnd: isize) -> HWND {
        HWND(hwnd as *mut _)
    }

    fn area(rect: RECT) -> Area {
        Area { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom }
    }

    fn rect(area: Area) -> RECT {
        RECT { left: area.left, top: area.top, right: area.right, bottom: area.bottom }
    }

    /// A window's whole rectangle and its visible frame.
    fn frame_of(hwnd: isize) -> Option<(Area, Area)> {
        let mut whole = RECT::default();
        let mut frame = RECT::default();
        // SAFETY: queries about a window Windows just listed; each fills the RECT passed.
        unsafe {
            GetWindowRect(window(hwnd), &mut whole).ok()?;
            if DwmGetWindowAttribute(window(hwnd), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size_of::<RECT>() as u32).is_err() {
                frame = whole;
            }
        }
        Some((area(whole), area(frame)))
    }

    /// How big a minimized window will be once restored.
    fn restored_size(hwnd: isize) -> Option<(i32, i32)> {
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // SAFETY: the struct is sized for the call.
        unsafe { GetWindowPlacement(window(hwnd), &mut placement) }.ok()?;
        let normal = placement.rcNormalPosition;
        if placement.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            // SAFETY: queries about the window's display; the struct is sized for the call.
            if unsafe { GetMonitorInfoW(MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool() {
                return Some(area(info.rcWork).size());
            }
        }
        Some(area(normal).size())
    }

    /// A window's size as its picture shows it (a plain 16:10 when Windows doesn't say).
    pub fn window_size(of: &WindowInfo) -> (i32, i32) {
        let size = if of.minimized { restored_size(of.hwnd) } else { frame_of(of.hwnd).map(|(_, frame)| frame.size()) };
        size.filter(|(w, h)| *w > 0 && *h > 0).unwrap_or((1600, 1000))
    }

    /// What of a window's picture is shown, and the size of that: its visible frame where DWM
    /// counts in the window's own pixels.
    fn part_of(of: &WindowInfo, thumbnail: &Thumbnail) -> (Option<Area>, (i32, i32)) {
        if of.minimized {
            return (None, window_size(of));
        }
        // SAFETY: asks about a thumbnail this process registered.
        let picture = unsafe { DwmQueryThumbnailSourceSize(thumbnail.0) }.map(|s| (s.cx, s.cy)).ok().filter(|(w, h)| *w > 0 && *h > 0);
        let Some(picture) = picture else { return (None, window_size(of)) };
        let part = frame_of(of.hwnd).and_then(|(whole, frame)| visible_part(whole, frame, picture));
        (part, part.map_or(picture, Area::size))
    }

    /// The dock window's corner on the screen; None once it is gone or hidden.
    fn corner(dock: isize) -> Option<(i32, i32)> {
        let mut corner = POINT::default();
        // SAFETY: queries about NOVA's own window.
        unsafe { IsWindow(Some(window(dock))).as_bool() && IsWindowVisible(window(dock)).as_bool() && ClientToScreen(window(dock), &mut corner).as_bool() }.then_some((corner.x, corner.y))
    }

    /// Shows these windows, each in its shape in its slot (the dock window's own pixels), and
    /// nothing else. `there` is asked once the list is locked: whether the dock still wants any.
    /// `lost` is told when one goes later without being asked to (see `watch`).
    pub fn show(dock: isize, wanted: Vec<(WindowInfo, Area)>, there: impl Fn() -> bool, lost: impl Fn() + Send + 'static) -> Vec<(isize, Area)> {
        let mut now = lock();
        if now.dock != dock {
            now.shown.clear();
            now.dock = dock;
        }
        let corner = corner(dock).filter(|_| !wanted.is_empty() && there());
        let host_window = match host() {
            Host::Dock => Some(dock),
            Host::Overlay => overlay(),
        };
        let (Some((x, y)), Some(host_window)) = (corner, host_window) else {
            now.shown.clear();
            cover(None);
            return Vec::new();
        };
        // What is shown already moves; what isn't named again goes with the old list.
        let mut before = std::mem::take(&mut now.shown);
        let mut placed: Vec<(Area, Option<Area>)> = Vec::new();
        for (of, slot) in wanted {
            // SAFETY: both windows were just looked up; the thumbnail is unregistered in its Drop.
            let register = || unsafe { DwmRegisterThumbnail(window(host_window), window(of.hwnd)) }.ok().map(Thumbnail);
            let kept = before.iter().position(|s| s.hwnd == of.hwnd && s.pid == of.pid).map(|i| before.swap_remove(i));
            let (thumbnail, since, cut) = match kept {
                Some(kept) => (kept.thumbnail, kept.since, kept.cut),
                None => match register() {
                    Some(new) => (new, Instant::now(), false),
                    None => continue,
                },
            };
            let (part, size) = part_of(&of, &thumbnail);
            // It showed only a part, now all of it is wanted (the window was minimized meanwhile):
            // DWM keeps the last part for as long as a thumbnail lives, so a new one takes over.
            let thumbnail = match (cut && part.is_none()).then(&register) {
                Some(Some(new)) => new,
                Some(None) => continue,
                None => thumbnail,
            };
            let at = fit(size, slot);
            placed.push((at, part));
            now.shown.push(Shown { hwnd: of.hwnd, pid: of.pid, thumbnail, screen: at.moved(x, y), since, settled: false, cut: part.is_some() });
        }
        drop(before);
        // Where the pictures' own window starts: the dock's corner, or the overlay's.
        let around = placed.iter().map(|(at, _)| *at).reduce(|a, b| Area { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) });
        let (dx, dy) = match (host(), around) {
            (Host::Overlay, Some(around)) => {
                cover(Some(around.moved(x, y)));
                (-around.left, -around.top)
            }
            _ => (0, 0),
        };
        for (shown, (at, part)) in now.shown.iter().zip(&placed) {
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | if part.is_some() { DWM_TNP_RECTSOURCE } else { 0 },
                rcDestination: rect(at.moved(dx, dy)),
                rcSource: part.map(rect).unwrap_or_default(),
                opacity: fade(shown.since.elapsed().as_millis()),
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            // SAFETY: a thumbnail of this list; the struct lives for the call.
            let _ = unsafe { DwmUpdateThumbnailProperties(shown.thumbnail.0, &properties) };
        }
        let answer = now.shown.iter().zip(&placed).map(|(shown, (at, _))| (shown.hwnd, *at)).collect();
        let any = !now.shown.is_empty();
        drop(now);
        if any {
            watch(lost);
        }
        answer
    }

    /// Every picture goes.
    pub fn clear() {
        let mut now = lock();
        if !now.shown.is_empty() {
            now.shown.clear();
            cover(None);
        }
    }

    /// Where a window's picture is on the screen, while it is shown.
    pub fn place_of(hwnd: isize) -> Option<Area> {
        lock().shown.iter().find(|s| s.hwnd == hwnd).map(|s| s.screen)
    }

    /// While there are pictures: they appear, one goes when its window closes, and all go when the
    /// dock's window is hidden or gone, however that came. Then `lost` is told (without the list
    /// locked): the page has a see-through hole where the picture was.
    fn watch(lost: impl Fn() + Send + 'static) {
        if WATCHING.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || loop {
            let (appearing, fewer, over) = {
                let mut now = lock();
                let before = now.shown.len();
                if corner(now.dock).is_none() && !now.shown.is_empty() {
                    now.shown.clear();
                    cover(None);
                }
                now.shown.retain(|s| alive(s.hwnd, s.pid));
                for shown in now.shown.iter_mut().filter(|s| !s.settled) {
                    let ms = shown.since.elapsed().as_millis();
                    let properties = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_OPACITY, opacity: fade(ms), ..Default::default() };
                    // SAFETY: a thumbnail of this list; the struct lives for the call.
                    let _ = unsafe { DwmUpdateThumbnailProperties(shown.thumbnail.0, &properties) };
                    shown.settled = ms >= u128::from(FADE_IN);
                }
                let over = now.shown.is_empty();
                if over {
                    // Said with the list still locked: pictures shown from now on start a new watch.
                    WATCHING.store(false, Ordering::SeqCst);
                }
                (now.shown.iter().any(|s| !s.settled), now.shown.len() < before, over)
            };
            if fewer {
                lost();
            }
            if over {
                return;
            }
            std::thread::sleep(if appearing { FRAME } else { LOOK });
        });
    }

    /// Whether the window is still there to see (a minimized one is, one that went into the tray
    /// isn't) and still that process's.
    fn alive(hwnd: isize, pid: u32) -> bool {
        let mut now = 0u32;
        // SAFETY: queries about a handle that may have gone away.
        unsafe {
            GetWindowThreadProcessId(window(hwnd), Some(&mut now));
            IsWindow(Some(window(hwnd))).as_bool() && IsWindowVisible(window(hwnd)).as_bool() && now == pid
        }
    }

    // ---- Host::Overlay

    unsafe extern "system" fn overlay_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows' default handling for NOVA's own window.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    static OVERLAY: OnceLock<isize> = OnceLock::new();

    /// The overlay's window: made the first time it is needed, on a thread of its own that answers
    /// Windows for it, and kept (hidden) for the rest of the run.
    fn overlay() -> Option<isize> {
        let made = *OVERLAY.get_or_init(|| {
            let (tell, told) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                // SAFETY: the window, its class and its message loop all belong to this thread.
                unsafe {
                    let made = make_overlay();
                    let _ = tell.send(made.map_or(0, |w| w.0 as isize));
                    let mut message = MSG::default();
                    while made.is_some() && GetMessageW(&mut message, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            });
            told.recv().unwrap_or(0)
        });
        (made != 0).then_some(made)
    }

    unsafe fn make_overlay() -> Option<HWND> {
        // SAFETY (whole function): plain Win32 calls with this thread's own window. Layered and
        // transparent: every click goes to what lies under it; its black ground is see-through.
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let class = w!("NovaDockPreviews");
            let description = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: module.into(), lpszClassName: class, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            RegisterClassW(&description);
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let made = CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).ok()?;
            let _ = SetLayeredWindowAttributes(made, COLORREF(0), 255, LWA_COLORKEY);
            Some(made)
        }
    }

    /// Puts the overlay over this part of the screen, or away (nothing to do without one).
    fn cover(screen: Option<Area>) {
        let Some(overlay) = OVERLAY.get().copied().filter(|w| *w != 0) else { return };
        // SAFETY: moves, shows or hides NOVA's own window, never activating it.
        unsafe {
            match screen {
                Some(at) => {
                    let (width, height) = at.size();
                    let _ = SetWindowPos(window(overlay), Some(HWND_TOPMOST), at.left, at.top, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                None => {
                    let _ = ShowWindowAsync(window(overlay), SW_HIDE);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod pictures {
    use super::{Area, WindowInfo};

    pub fn window_size(_of: &WindowInfo) -> (i32, i32) {
        (1600, 1000)
    }
    pub fn show(_dock: isize, _wanted: Vec<(WindowInfo, Area)>, _there: impl Fn() -> bool, _lost: impl Fn() + Send + 'static) -> Vec<(isize, Area)> {
        Vec::new()
    }
    pub fn clear() {}
    pub fn place_of(_hwnd: isize) -> Option<Area> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(x: f64, y: f64, w: f64, h: f64) -> PreviewSlot {
        PreviewSlot { id: "1".into(), x, y, w, h }
    }

    fn window(hwnd: isize, pid: u32, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: "Fenster".into(), process: process.into(), pid, app_pid: pid, hung: false, minimized: false, foreground: false }
    }

    #[test]
    fn takes_only_ids_it_handed_out() {
        let list = [Handed { hwnd: 4242, pid: 7, app: "pin-1".into(), program: "chrome".into() }];
        assert_eq!(handed_out(&list, "4242").map(|h| h.pid), Some(7));
        for wrong in ["4243", "", "0", "-4242", "+4242", " 4242", "0x1092", "4242.0", "99999999999999999999999"] {
            assert_eq!(handed_out(&list, wrong), None, "{wrong:?}");
        }
        // What isn't a handle at all never gets that far.
        assert_eq!(handle_of("9223372036854775807"), Some(isize::MAX));
        assert_eq!(handle_of("9223372036854775808"), None);
        for wrong in ["-", "--4242", "-0", "4242-", "- 4242"] {
            assert_eq!(handle_of(wrong), None, "{wrong:?}");
        }
        // Windows' handles have 32 bits that count; with the highest one set they are negative here.
        let high = 0x9ABC_1234_u32 as i32 as isize;
        let mut list = Vec::new();
        hand_out(&mut list, "pin-1", &[window(high, 7, "chrome")]);
        assert_eq!(handed_out(&list, &high.to_string()).map(|h| h.hwnd), Some(high));
    }

    #[test]
    fn keeps_an_apps_windows_when_another_ones_are_looked_up() {
        let mut list = Vec::new();
        hand_out(&mut list, "pin-1", &[window(1, 7, "chrome"), window(2, 7, "chrome")]);
        // The pointer passed another icon while the first card is still open: a click on it counts.
        hand_out(&mut list, "pin-2", &[window(3, 8, "spotify")]);
        assert_eq!(handed_out(&list, "2").map(|h| h.app).as_deref(), Some("pin-1"));
        assert_eq!(handed_out(&list, "3").map(|h| h.app).as_deref(), Some("pin-2"));
        // Looked up again, an app's own list is replaced; a window is only ever one app's.
        hand_out(&mut list, "pin-1", &[window(2, 7, "chrome")]);
        assert!(handed_out(&list, "1").is_none());
        hand_out(&mut list, "open-9", &[window(2, 7, "chrome")]);
        assert_eq!(list.iter().filter(|h| h.hwnd == 2).map(|h| h.app.as_str()).collect::<Vec<_>>(), ["open-9"]);
        // It doesn't grow for good: the oldest go.
        for app in 0..50 {
            hand_out(&mut list, &format!("app-{app}"), &(1..=10).map(|n| window(1000 + app * 10 + n, 9, "a")).collect::<Vec<_>>());
        }
        assert_eq!(list.len(), MOST_HANDED);
        assert!(handed_out(&list, "3").is_none() && handed_out(&list, "1500").is_some());
    }

    #[test]
    fn looks_up_an_apps_windows_once_for_all_its_pictures() {
        let mut list = Vec::new();
        hand_out(&mut list, "pin-1", &[window(1, 7, "chrome"), window(2, 7, "chrome"), window(3, 7, "chrome")]);
        let asked = std::cell::Cell::new(0);
        let at = |id: &str| PreviewSlot { id: id.into(), ..slot(10.0, 20.0, 200.0, 100.0) };
        let found = wanted(&list, &[at("1"), at("2"), at("2"), at("3"), at("4")], 2.0, |app| {
            asked.set(asked.get() + 1);
            assert_eq!(app, "pin-1");
            // The third one closed meanwhile.
            vec![window(2, 7, "chrome"), window(1, 7, "chrome")]
        });
        assert_eq!(found.iter().map(|(w, _)| w.hwnd).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(found[0].1, Area { left: 20, top: 40, right: 420, bottom: 240 });
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn knows_when_a_handle_belongs_to_another_window_now() {
        let known = Handed { hwnd: 4242, pid: 7, app: "pin-1".into(), program: "chrome".into() };
        assert!(still_there(&known, &[window(1, 7, "chrome"), window(4242, 7, "chrome")]).is_some());
        assert!(still_there(&known, &[window(1, 7, "chrome")]).is_none(), "closed");
        assert!(still_there(&known, &[window(4242, 8, "chrome")]).is_none(), "the handle of another process now");
        assert!(still_there(&known, &[window(4242, 7, "opera")]).is_none(), "the app's id stands for another program now");
    }

    #[test]
    fn keeps_the_windows_in_the_order_it_first_saw_them() {
        let order = |windows: &[WindowInfo]| windows.iter().map(|w| w.hwnd).collect::<Vec<_>>();
        let mut seen = Vec::new();
        // Topmost first, as Windows lists them: the lowest was there first.
        let first = in_first_seen_order(vec![window(3, 1, "a"), window(2, 1, "a"), window(1, 1, "a")], &mut seen);
        assert_eq!(order(&first), [1, 2, 3]);
        // Another one in front, and a new one: nothing changes places, the new one comes last.
        let again = in_first_seen_order(vec![window(4, 1, "a"), window(1, 1, "a"), window(3, 1, "a"), window(2, 1, "a")], &mut seen);
        assert_eq!(order(&again), [1, 2, 3, 4]);
        // What it remembers doesn't grow for good.
        let many = (100..1000).map(|n| window(n, 1, "a")).collect();
        in_first_seen_order(many, &mut seen);
        assert_eq!(seen.len(), 512);
    }

    #[test]
    fn puts_a_picture_in_its_windows_shape_in_the_middle_of_its_slot() {
        let wide = Area { left: 100, top: 50, right: 300, bottom: 170 };
        // 16:9 in 200 x 120: the whole width, a little room above and below.
        assert_eq!(fit((1920, 1080), wide), Area { left: 100, top: 53, right: 300, bottom: 166 });
        // A tall window: the whole height, in the middle.
        let tall = fit((600, 1200), wide);
        assert_eq!(tall, Area { left: 170, top: 50, right: 230, bottom: 170 });
        // A small one isn't blown up; nonsense sizes still give a picture inside the slot.
        assert_eq!(fit((80, 40), wide).size(), (80, 40));
        for size in [(0, 0), (-5, 10), (100_000, 1), (1, 100_000)] {
            let at = fit(size, wide);
            assert!(at.left >= wide.left && at.top >= wide.top && at.right <= wide.right && at.bottom <= wide.bottom, "{size:?}: {at:?}");
            assert!(at.size().0 >= 1 && at.size().1 >= 1);
        }
    }

    #[test]
    fn counts_in_the_screens_pixels_and_back() {
        // At 150 %.
        let at = physical(&slot(10.5, 20.0, 200.0, 118.0), 1.5);
        assert_eq!(at, Area { left: 16, top: 30, right: 316, bottom: 207 });
        let back = on_page(4242, at, 1.5);
        assert_eq!(back.id, "4242");
        assert!((back.x - 10.5).abs() < 0.7 && (back.y - 20.0).abs() < 0.7 && (back.w - 200.0).abs() < 0.7 && (back.h - 118.0).abs() < 0.7);
        // Only rectangles a page can mean.
        assert!(slot(0.0, 0.0, 200.0, 118.0).valid());
        for wrong in [slot(f64::NAN, 0.0, 10.0, 10.0), slot(0.0, f64::INFINITY, 10.0, 10.0), slot(0.0, 0.0, 0.0, 10.0), slot(0.0, 0.0, 10.0, -4.0), slot(1e9, 0.0, 10.0, 10.0)] {
            assert!(!wrong.valid(), "{wrong:?}");
        }
    }

    #[test]
    fn leaves_out_the_unseen_borders_of_a_window() {
        let whole = Area { left: 93, top: 100, right: 907, bottom: 707 };
        let frame = Area { left: 100, top: 100, right: 900, bottom: 700 };
        assert_eq!(visible_part(whole, frame, (814, 607)), Some(Area { left: 7, top: 0, right: 807, bottom: 600 }));
        assert_eq!(visible_part(whole, frame, (543, 405)), None, "DWM counts in an app's own, unscaled pixels");
        assert_eq!(visible_part(frame, whole, frame.size()), None, "a frame outside its window");
    }

    #[test]
    fn appears_softly() {
        assert_eq!((fade(0), fade(60), fade(120), fade(90_000)), (0, 127, 255, 255));
    }
}
