//! NOVA's desktop layer: clocks and widgets on the Windows desktop, behind every window.
//!
//! One window per display that has widgets (`desktop.html`), as large as what the taskbar and
//! NOVA's dock leave free there. It lies above the wallpaper and the desktop's icons and below
//! every app, never in Alt+Tab, without the focus, and lets clicks through everywhere but over
//! a widget. (Below the icons would mean moving into Explorer's own window: it goes with every
//! restart of Explorer, and Windows updates change how it is built.)
//!
//! - Nobody can see them (a window or a game covers them, the PC is locked): they sleep. The
//!   page takes its widgets down, the window hides, WebView2 stops and gives its memory back.
//! - "Show the desktop" (Win+D) lifts the desktop's icons above every window; the widgets are
//!   lifted with it (shell.rs) and go back to the bottom with it.
//! - Displays that come, go or change: the windows are placed anew.
//! - Nothing runs while there are no widgets: no window, no thread.
//!
//! What is where is kept in prefs.rs, whether it can be seen is decided in cover.rs, the
//! windows are in panes.rs, the wallpaper for the glass comes from wall.rs. Nothing here
//! changes Windows.

pub(crate) mod cover;
mod panes;
pub(crate) mod prefs;
#[cfg(windows)]
mod shell;
mod wall;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use crate::dock::DockPosition;
use crate::storage::Database;
use cover::Span;
use panes::{end_editing_and_previews, refresh, set_editing, show_if_drawn, start_preview, Pane};
use prefs::{DesktopPrefs, Displays, Layout, Steps, MAIN};

type CommandResult<T> = Result<T, String>;

/// The window on the main display; the others are "desktop-" and their display's digits.
pub const LABEL: &str = "desktop";
const PREFS_KEY: &str = "nova.desktop-layer";
/// What the desktop looks like now, for every window (`DesktopStatus`).
const EVENT_STATE: &str = "desktop://state";
const MOST_PREVIEW_SECONDS: u64 = 30;
/// More widgets than this on one display are none of ours.
const MOST_BOUNDS: usize = 64;

pub fn is_label(label: &str) -> bool {
    label == LABEL || label.starts_with("desktop-")
}

/// The window's name for a display's key, and back.
fn label_of(key: &str) -> String {
    key.strip_prefix("mon-").map_or_else(|| LABEL.to_string(), |digits| format!("{LABEL}-{digits}"))
}

fn key_of_label(label: &str) -> Option<String> {
    if label == LABEL {
        return Some(MAIN.to_string());
    }
    let key = format!("mon-{}", label.strip_prefix("desktop-")?);
    prefs::is_display(&key).then_some(key)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Off,
    On,
    /// Shown for a few seconds (or arranged) although it is off.
    Preview,
}

/// A connected display (physical px).
#[derive(Debug, Clone, PartialEq)]
struct Display {
    key: String,
    name: String,
    /// Windows' own name for it (the wallpaper is asked by it).
    device: String,
    primary: bool,
    screen: Span,
    /// What the taskbar and NOVA's dock leave free.
    free: Span,
    scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct Room {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// A display as the pages see it: in logical px, `free` seen from the display's corner.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayView {
    key: String,
    name: String,
    primary: bool,
    width: f64,
    height: f64,
    free: Room,
}

impl Display {
    fn view(&self) -> DisplayView {
        let long = |from: i32, to: i32| f64::from(to - from) / self.scale;
        DisplayView {
            key: self.key.clone(),
            name: self.name.clone(),
            primary: self.primary,
            width: long(self.screen.0, self.screen.2),
            height: long(self.screen.1, self.screen.3),
            free: Room { x: long(self.screen.0, self.free.0), y: long(self.screen.1, self.free.1), w: long(self.free.0, self.free.2), h: long(self.free.1, self.free.3) },
        }
    }
}

/// What is free of a display: its work area, without the dock's bar where that makes way (it
/// comes back over whatever is there). `dock`: its edge and how thick it is (physical px).
fn free_of(screen: Span, work: Span, dock: Option<(DockPosition, i32)>) -> Span {
    let mut free = (work.0.max(screen.0), work.1.max(screen.1), work.2.min(screen.2), work.3.min(screen.3));
    match dock {
        Some((DockPosition::Bottom, thick)) => free.3 = free.3.min(screen.3 - thick),
        Some((DockPosition::Left, thick)) => free.0 = free.0.max(screen.0 + thick),
        Some((DockPosition::Right, thick)) => free.2 = free.2.min(screen.2 - thick),
        None => {}
    }
    free
}

/// What every page knows about the desktop.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopStatus {
    prefs: DesktopPrefs,
    displays: Vec<DisplayView>,
    mode: Mode,
    /// The display being arranged on the desktop itself.
    editing: Option<String>,
    can_undo: bool,
    can_redo: bool,
    /// Under which widget's id each kind keeps its data (shared with the dock).
    data: BTreeMap<String, String>,
    /// Where each kind rings and counts: "dock", or a display's key. Once only, wherever it shows.
    runs: BTreeMap<String, String>,
    /// The design's material, as the dock wears it.
    material: crate::dock::DockMaterial,
}

#[derive(Default)]
struct Inner {
    prefs: DesktopPrefs,
    steps: Steps,
    preview_until: Option<Instant>,
    editing: Option<String>,
    /// NOVA called the desktop up itself (to arrange it, or to show it): it puts it back after.
    raised_by_us: bool,
    displays: Vec<Display>,
    panes: BTreeMap<String, Pane>,
    /// The window that had the keyboard before a widget asked for it.
    keyboard_from: isize,
}

#[derive(Default)]
pub struct DesktopLayer {
    inner: Mutex<Inner>,
    /// One change of the windows at a time (they are built and go on other threads).
    life: Mutex<()>,
    /// One start or end of arranging and previews at a time.
    turn: Mutex<()>,
    watching: AtomicBool,
    closing: AtomicBool,
}

impl DesktopLayer {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn life(&self) -> MutexGuard<'_, ()> {
        self.life.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn state<R: Runtime>(app: &AppHandle<R>) -> &DesktopLayer {
    app.state::<DesktopLayer>().inner()
}

impl Inner {
    fn mode(&self) -> Mode {
        if self.prefs.enabled {
            Mode::On
        } else if self.preview_until.is_some() || self.editing.is_some() {
            Mode::Preview
        } else {
            Mode::Off
        }
    }

    /// The displays that need a window now.
    fn wanted(&self) -> Vec<Display> {
        let showing = self.mode() != Mode::Off;
        let has_widgets = |key: &str| self.prefs.displays.get(key).is_some_and(|layout| !layout.widgets.is_empty());
        self.displays.iter().filter(|d| self.editing.as_deref() == Some(&d.key) || (showing && has_widgets(&d.key))).cloned().collect()
    }
}

// ---------------------------------------------------------------------------
// What is kept
// ---------------------------------------------------------------------------

pub fn load_prefs(db: &Database) -> DesktopPrefs {
    db.with(|conn| crate::storage::kv_get(conn, PREFS_KEY)).ok().flatten().and_then(|raw| serde_json::from_str::<DesktopPrefs>(&raw).ok()).unwrap_or_default().sanitized()
}

fn save_prefs<R: Runtime>(app: &AppHandle<R>, prefs: &DesktopPrefs) -> CommandResult<()> {
    let json = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|conn| crate::storage::kv_set(conn, PREFS_KEY, &json))
}

fn data_ids(dock: &[(String, String)], prefs: &DesktopPrefs) -> BTreeMap<String, String> {
    prefs::data_ids(dock.iter().map(|(kind, id)| (kind.as_str(), id.as_str())), prefs)
}

/// The dock's widgets (kind, id) changed: the desktop's widgets of the same kind take over what
/// its removed ones kept (and the other way round for new ones).
pub fn dock_widgets_changed<R: Runtime>(app: &AppHandle<R>, before: &[(String, String)], after: &[(String, String)]) {
    let (before, after) = {
        let inner = state(app).lock();
        (data_ids(before, &inner.prefs), data_ids(after, &inner.prefs))
    };
    crate::dock::content_follows(app, &before, &after);
}

/// Every window hears what the desktop is like now (after the dock's change too: which widget
/// keeps and runs what may be another).
pub fn tell<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(EVENT_STATE, status_of(app));
}

/// Widgets are on the desktop: NOVA has to run for them.
pub fn in_use<R: Runtime>(app: &AppHandle<R>) -> bool {
    state(app).lock().prefs.in_use()
}

/// Startup: what was on the desktop comes back (on a thread of its own: windows take a moment).
pub fn init<R: Runtime>(app: &AppHandle<R>, prefs: DesktopPrefs) {
    let wanted = prefs.in_use();
    state(app).lock().prefs = prefs;
    if wanted {
        let app = app.clone();
        std::thread::spawn(move || refresh(&app));
    }
}

/// NOVA ends: no window is built or moved anymore. If it had called the desktop up, the
/// windows come back.
pub fn shutdown<R: Runtime>(app: &AppHandle<R>) {
    state(app).closing.store(true, Ordering::SeqCst);
    panes::release_desktop(app);
}

/// The installer didn't start after all and NOVA stays: the widgets are looked after again.
pub fn resume<R: Runtime>(app: &AppHandle<R>) {
    let layer = state(app);
    // The old watch notices the end within a quarter of a second; two would be one too many.
    for _ in 0..100 {
        if !layer.watching.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    layer.closing.store(false, Ordering::SeqCst);
    refresh(app);
}

fn status_of<R: Runtime>(app: &AppHandle<R>) -> DesktopStatus {
    let dock = crate::dock::for_desktop(app);
    let inner = state(app).lock();
    let (can_undo, can_redo) = inner.steps.can();
    let kinds = |key: &String| inner.prefs.displays.get(key).map(|l| l.widgets.iter().map(|w| w.kind.clone()).collect::<Vec<_>>()).unwrap_or_default();
    DesktopStatus {
        displays: inner.displays.iter().map(Display::view).collect(),
        mode: inner.mode(),
        editing: inner.editing.clone(),
        can_undo,
        can_redo,
        data: data_ids(&dock.widgets, &inner.prefs),
        runs: runs(dock.widgets.iter().filter(|_| dock.runs).map(|(kind, _)| kind.clone()), inner.panes.keys().map(|key| (key.clone(), kinds(key)))),
        material: dock.material,
        prefs: inner.prefs.clone(),
    }
}

/// Which page runs each kind's engine: the dock's where it has one, else one display's.
fn runs(dock: impl Iterator<Item = String>, displays: impl Iterator<Item = (String, Vec<String>)>) -> BTreeMap<String, String> {
    let mut runs: BTreeMap<String, String> = dock.map(|kind| (kind, "dock".to_string())).collect();
    for (key, kinds) in displays {
        for kind in kinds {
            runs.entry(kind).or_insert_with(|| key.clone());
        }
    }
    runs
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// The main window (the studio) or one of the desktop's own.
fn only_ours<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == "main" || is_label(window.label()) { Ok(()) } else { Err("Das geht nur auf NOVAs Desktop".into()) }
}

fn own_key<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<String> {
    key_of_label(window.label()).ok_or_else(|| "Das geht nur auf NOVAs Desktop".into())
}

/// On a thread that may wait (windows, Explorer, COM).
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())
}

/// The widgets, the displays, and what can be taken back.
#[tauri::command]
pub async fn desktop_layer_status<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    aside(move || {
        // With nothing on the desktop nobody keeps the displays up to date.
        if state(&app).lock().panes.is_empty() {
            let displays = panes::read_displays(&app);
            state(&app).lock().displays = displays;
        }
        status_of(&app)
    })
    .await
}

/// Widgets on the desktop at all, or not (what was arranged is kept).
#[tauri::command]
pub async fn desktop_layer_switch<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, enabled: bool) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    aside(move || {
        let prefs = {
            let mut inner = state(&app).lock();
            inner.prefs.enabled = enabled;
            inner.prefs.clone()
        };
        save_prefs(&app, &prefs)?;
        if !enabled {
            end_editing_and_previews(&app);
        }
        refresh(&app);
        Ok(status_of(&app))
    })
    .await?
}

/// Puts other widgets there: saved, shown, and told to every window.
fn replace<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut Inner) -> Option<Displays>) -> CommandResult<DesktopStatus> {
    let dock = crate::dock::for_desktop(app).widgets;
    let changed = {
        let mut inner = state(app).lock();
        let before = data_ids(&dock, &inner.prefs);
        change(&mut inner).map(|displays| {
            inner.prefs.displays = displays;
            (inner.prefs.clone(), before, data_ids(&dock, &inner.prefs))
        })
    };
    let Some((prefs, before, after)) = changed else { return Ok(status_of(app)) };
    save_prefs(app, &prefs)?;
    // What a removed widget kept stays: the next step back brings it again.
    crate::dock::content_follows(app, &before, &after);
    refresh(app);
    Ok(status_of(app))
}

/// One display's widgets as the user arranged them. `tag`: what the change is about, so that
/// many small ones in a row (a held arrow key, a slider) are taken back as one.
#[tauri::command]
pub async fn desktop_layer_arrange<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, display: String, layout: Layout, tag: Option<String>) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    if !prefs::is_display(&display) {
        return Err("Diesen Bildschirm kenne ich nicht.".into());
    }
    let tag = tag.filter(|tag| tag.len() <= 80);
    aside(move || {
        replace(&app, |inner| {
            let mut displays = inner.prefs.displays.clone();
            displays.insert(display, layout);
            let displays = prefs::sanitized(displays);
            if displays == inner.prefs.displays {
                return None;
            }
            let before = inner.prefs.displays.clone();
            inner.steps.take(&before, tag.as_deref(), Instant::now());
            Some(displays)
        })
    })
    .await?
}

/// Takes the last change back, or does it again.
#[tauri::command]
pub async fn desktop_layer_step<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, back: bool) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    aside(move || {
        replace(&app, |inner| {
            let now = inner.prefs.displays.clone();
            inner.steps.step(&now, back)
        })
    })
    .await?
}

/// Arranging on the desktop itself, on this display; `None` ends it and the windows come back.
#[tauri::command]
pub async fn desktop_layer_edit<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, display: Option<String>) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    if display.as_deref().is_some_and(|key| !prefs::is_display(key)) {
        return Err("Diesen Bildschirm kenne ich nicht.".into());
    }
    aside(move || {
        set_editing(&app, display);
        status_of(&app)
    })
    .await
}

/// Shows the desktop with its widgets for some seconds, then everything is as before.
#[tauri::command]
pub async fn desktop_layer_preview<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, seconds: u64) -> CommandResult<DesktopStatus> {
    only_ours(&window)?;
    aside(move || {
        if state(&app).lock().prefs.widgets().next().is_none() {
            return Err("Noch liegt nichts auf deinem Desktop.".to_string());
        }
        start_preview(&app, Duration::from_secs(seconds.clamp(2, MOST_PREVIEW_SECONDS)));
        Ok(status_of(&app))
    })
    .await?
}

/// Where a widget is in the window (page px).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Bounds {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The page has drawn: where its widgets are (clicks are taken only there), and whether
/// something in it must go on while nobody looks.
#[tauri::command]
pub async fn desktop_layer_bounds<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, widgets: Vec<Bounds>, rings: bool) -> CommandResult<()> {
    let key = own_key(&window)?;
    {
        let mut inner = state(&app).lock();
        let Some(pane) = inner.panes.get_mut(&key) else { return Ok(()) };
        pane.bounds = widgets.into_iter().filter(|b| [b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite() && v.abs() < 100_000.0) && b.w > 0.0 && b.h > 0.0).take(MOST_BOUNDS).collect();
        pane.widgets = spans(&pane.bounds, &pane.display);
        pane.rings = rings;
        pane.drawn = true;
    }
    aside(move || {
        show_if_drawn(&app, &key);
        panes::rest(&app, &key);
        // Drawn: at NOVA's start, the surfaces appear together now if this was the last.
        crate::reveal::ready(crate::reveal::DESKTOP);
    })
    .await
}

/// From the page's pixels to the screen's.
fn spans(bounds: &[Bounds], display: &Display) -> Vec<Span> {
    let at = |from: i32, value: f64| from + (value * display.scale).round() as i32;
    let (x, y) = (display.free.0, display.free.1);
    bounds.iter().map(|b| (at(x, b.x), at(y, b.y), at(x, b.x + b.w), at(y, b.y + b.h))).collect()
}

/// Typing in a widget (a note): its window takes the keyboard while asked, and gives it back to
/// the window that had it. It stays at the bottom all the while.
#[tauri::command]
pub async fn desktop_layer_keyboard<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, on: bool) -> CommandResult<()> {
    let key = own_key(&window)?;
    if state(&app).lock().editing.as_ref() == Some(&key) {
        return Ok(());
    }
    aside(move || panes::keyboard(&app, &window, on)).await
}

/// What a display's wallpaper is like, for the glass on it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WallInfo {
    stamp: String,
    has_picture: bool,
    fit: wall::WallFit,
    color: String,
    display: WallSize,
    /// All displays together, seen from this one's corner (a picture that spans them).
    all: Room,
}

#[derive(Debug, Clone, Serialize)]
struct WallSize {
    w: i32,
    h: i32,
}

/// The connected display of this key, and all of them together.
fn display_of<R: Runtime>(app: &AppHandle<R>, key: &str) -> CommandResult<(Display, Span)> {
    let inner = state(app).lock();
    let display = inner.displays.iter().find(|d| d.key == key).cloned().ok_or("Diesen Bildschirm kenne ich nicht.")?;
    let all = inner.displays.iter().fold(display.screen, |all, d| (all.0.min(d.screen.0), all.1.min(d.screen.1), all.2.max(d.screen.2), all.3.max(d.screen.3)));
    Ok((display, all))
}

#[tauri::command]
pub async fn desktop_layer_wall<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, display: String) -> CommandResult<WallInfo> {
    only_ours(&window)?;
    let (display, all) = display_of(&app, &display)?;
    aside(move || {
        let wallpaper = wall::read(&display.device);
        let screen = display.screen;
        WallInfo {
            stamp: wallpaper.stamp(),
            has_picture: wallpaper.picture.is_some(),
            fit: wallpaper.fit,
            color: wallpaper.color,
            display: WallSize { w: screen.2 - screen.0, h: screen.3 - screen.1 },
            all: Room { x: f64::from(all.0 - screen.0), y: f64::from(all.1 - screen.1), w: f64::from(all.2 - all.0), h: f64::from(all.3 - all.1) },
        }
    })
    .await
}

/// The picture itself (raw bytes).
#[tauri::command]
pub async fn desktop_layer_wall_image<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, display: String) -> CommandResult<tauri::ipc::Response> {
    only_ours(&window)?;
    let (display, _) = display_of(&app, &display)?;
    let bytes = aside(move || wall::read(&display.device).bytes()).await??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The PC's corner (network, volume, battery) and the open apps, for the dock's widgets that
/// show them. Asked for only while such a widget is on the desktop.
#[tauri::command]
pub async fn desktop_layer_pc<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, apps: bool) -> CommandResult<crate::dock::PcView> {
    own_key(&window)?;
    aside(move || crate::dock::pc_view(&app, apps)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: Span = (0, 0, 1920, 1080);

    fn display(key: &str, screen: Span, free: Span, scale: f64) -> Display {
        Display { key: key.into(), name: String::new(), device: String::new(), primary: key == MAIN, screen, free, scale }
    }

    #[test]
    fn every_display_has_a_window_of_its_own() {
        assert_eq!(label_of(MAIN), "desktop");
        let key = prefs::key_of("second");
        assert_eq!(key_of_label(&label_of(&key)), Some(key));
        assert_eq!(key_of_label("desktop"), Some(MAIN.to_string()));
        for other in ["main", "dock", "desktop-", "desktop-../x", "desktops"] {
            assert_eq!(key_of_label(other), None, "{other}");
        }
        assert!(!is_label("dock") && is_label("desktop-0123456789abcdef"));
    }

    #[test]
    fn nothing_lies_under_the_taskbar_or_the_dock() {
        let work = (0, 0, 1920, 1032);
        assert_eq!(free_of(FULL_HD, work, None), work);
        // The dock keeps its strip already: nothing more goes.
        assert_eq!(free_of(FULL_HD, (0, 0, 1920, 1012), Some((DockPosition::Bottom, 68))), (0, 0, 1920, 1012));
        // It makes way for windows: the widgets stay out of where it comes back.
        assert_eq!(free_of(FULL_HD, FULL_HD, Some((DockPosition::Bottom, 68))), (0, 0, 1920, 1012));
        assert_eq!(free_of(FULL_HD, FULL_HD, Some((DockPosition::Left, 68))), (68, 0, 1920, 1080));
        assert_eq!(free_of((1920, 0, 3840, 1080), (1920, 0, 3840, 1080), Some((DockPosition::Right, 68))), (1920, 0, 3772, 1080));
    }

    #[test]
    fn pages_count_in_their_own_pixels() {
        let view = display(MAIN, (0, 0, 2560, 1440), (0, 0, 2560, 1380), 1.25).view();
        assert_eq!((view.width, view.height, view.free), (2048.0, 1152.0, Room { x: 0.0, y: 0.0, w: 2048.0, h: 1104.0 }));
        let second = display("mon-0123456789abcdef", (2560, 100, 4480, 1180), (2560, 100, 4480, 1180), 1.5);
        assert_eq!(spans(&[Bounds { x: 24.0, y: 10.0, w: 100.0, h: 50.0 }], &second), [(2596, 115, 2746, 190)]);
    }

    #[test]
    fn each_kind_rings_in_one_place() {
        let main = (MAIN.to_string(), vec!["timer".to_string(), "note".into()]);
        let second = ("mon-1".to_string(), vec!["timer".to_string(), "alarm".into()]);
        let all = runs(["note".to_string()].into_iter(), [main, second].into_iter());
        assert_eq!(all["note"], "dock");
        assert_eq!(all["timer"], MAIN);
        assert_eq!(all["alarm"], "mon-1");
    }

    #[test]
    fn windows_only_where_widgets_are_and_only_when_wanted() {
        let second = "mon-0123456789abcdef";
        let mut inner = Inner { displays: vec![display(MAIN, FULL_HD, FULL_HD, 1.0), display(second, FULL_HD, FULL_HD, 1.0)], ..Inner::default() };
        let keys = |inner: &Inner| inner.wanted().into_iter().map(|d| d.key).collect::<Vec<_>>();
        let widget = prefs::Widget { id: "d-1".into(), kind: "wall-clock".into(), style: Default::default(), size: Default::default(), x: 0.0, y: 0.0, w: 100.0, h: 100.0, config: serde_json::json!({}) };
        inner.prefs.displays.insert(MAIN.into(), Layout { area: prefs::Area { w: 1920.0, h: 1032.0 }, widgets: vec![widget] });
        assert!(keys(&inner).is_empty() && inner.mode() == Mode::Off);
        inner.prefs.enabled = true;
        assert_eq!(keys(&inner), [MAIN]);
        // Arranging an empty display needs one too.
        inner.editing = Some(second.into());
        assert_eq!(keys(&inner).len(), 2);
        inner.prefs.enabled = false;
        inner.editing = None;
        inner.preview_until = Some(Instant::now());
        assert_eq!((inner.mode(), keys(&inner)), (Mode::Preview, vec![MAIN.to_string()]));
    }
}
