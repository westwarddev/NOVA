//! NOVA 2.0's dock: its look, the apps on it, and its own window on the desktop.
//!
//! Switched on, it takes the taskbar's place (see `taskbar`, proved in lab/m0); the Design
//! Studio can also show it for a few seconds above the taskbar, without touching it. Its
//! window spans the bottom of the main display and lets clicks through everywhere but the
//! bar; it steps aside for a fullscreen game or video and never takes the focus.
//!
//! The defaults live in src/features/dock/default-prefs.json, read by both sides.

mod apps;
pub mod claude_usage;
pub mod extras;
mod clipboard;
pub mod find;
mod kept;
pub mod nova_link;
pub mod ping;
pub mod previews;
pub mod procs;
pub mod steam;
pub mod tray;
#[cfg(windows)]
pub(crate) mod away;
#[cfg(windows)]
mod glide;
#[cfg(windows)]
pub(crate) mod guard;
#[cfg(windows)]
mod shellhook;
pub(crate) mod shelf;
mod system;
#[cfg(windows)]
pub(crate) mod taskbar;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

const PREFS_KEY: &str = "nova.dock";
/// → every window: the dock's preferences changed.
const EVENT_PREFS: &str = "dock://prefs";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockForm {
    #[default]
    Floating,
    Edge,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockMaterial {
    #[default]
    Glass,
    Frost,
    Black,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockIndicator {
    #[default]
    Dot,
    Line,
    Glow,
    None,
}

/// What the Start button shows (it opens Windows' Start menu either way).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartIcon {
    #[default]
    Nova,
    Windows,
}

/// Which edge of the main display the dock sits at (the top is Nova Island's).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockPosition {
    #[default]
    Bottom,
    Left,
    Right,
}

/// Along its edge: in the middle, or at the start (left, or the top).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockAlign {
    #[default]
    Center,
    Start,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockShadow {
    None,
    #[default]
    Soft,
    Strong,
}

/// The date under the time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockDate {
    #[default]
    Full,
    Short,
    None,
}

/// How windows glide out of their icon and back (off: Windows' own way).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockGlide {
    Off,
    Fast,
    #[default]
    Normal,
    Slow,
}

/// The dock's look: everything the Design Studio's dock workshop sets. The same fields and
/// limits as `DockLook` in src/features/dock/types.ts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DockLook {
    pub form: DockForm,
    pub material: DockMaterial,
    pub icon_size: u32,
    pub magnify: u32,
    pub radius: u32,
    pub spacing: u32,
    pub indicator: DockIndicator,
    pub search: bool,
    pub clock: bool,
    /// Network, volume and battery beside the clock.
    pub status: bool,
    pub start_icon: StartIcon,
    /// "" none, "accent", or "#rrggbb".
    pub tint: String,
    pub tint_strength: u32,
    pub opacity: u32,
    pub rim: bool,
    pub shadow: DockShadow,
    pub position: DockPosition,
    pub align: DockAlign,
    pub gap: u32,
    pub padding: u32,
    pub labels: bool,
    pub icon_shadow: bool,
    pub reflection: bool,
    pub monochrome: bool,
    pub seconds: bool,
    pub hour12: bool,
    pub date: DockDate,
    pub reach: u32,
    pub hop: bool,
    pub glide: DockGlide,
    pub music: bool,
    pub weather: bool,
    pub downloads: bool,
    pub trash: bool,
}

impl Default for DockLook {
    fn default() -> Self {
        Self {
            form: DockForm::Floating,
            material: DockMaterial::Glass,
            icon_size: 40,
            magnify: 34,
            radius: 20,
            spacing: 6,
            indicator: DockIndicator::Dot,
            search: true,
            clock: true,
            status: true,
            start_icon: StartIcon::Nova,
            tint: String::new(),
            tint_strength: 25,
            opacity: 100,
            rim: false,
            shadow: DockShadow::Soft,
            position: DockPosition::Bottom,
            align: DockAlign::Center,
            gap: 8,
            padding: 8,
            labels: false,
            icon_shadow: true,
            reflection: false,
            monochrome: false,
            seconds: false,
            hour12: false,
            date: DockDate::Full,
            reach: 26,
            hop: true,
            glide: DockGlide::Normal,
            music: false,
            weather: false,
            downloads: false,
            trash: false,
        }
    }
}

impl DockLook {
    /// The same limits as `DOCK_LIMITS` in src/features/dock/types.ts.
    fn sanitized(mut self) -> Self {
        self.icon_size = self.icon_size.clamp(30, 56);
        self.magnify = self.magnify.min(80);
        self.radius = self.radius.clamp(6, 44);
        self.spacing = self.spacing.clamp(2, 14);
        self.tint_strength = self.tint_strength.clamp(5, 60);
        self.opacity = self.opacity.clamp(40, 100);
        self.gap = self.gap.min(32);
        self.padding = self.padding.clamp(4, 16);
        self.reach = self.reach.clamp(15, 40);
        let hex = self.tint.len() == 7 && self.tint.starts_with('#') && self.tint[1..].chars().all(|c| c.is_ascii_hexdigit());
        if self.tint != "accent" && !hex {
            self.tint = String::new();
        }
        self
    }

    /// How thick the bar is with its room to the edge (logical px): what the dock keeps of the
    /// screen. 68 for the default look keeps the desktop's icon rows where they were (lab/m0).
    fn thickness(&self) -> f64 {
        // Names under the icons add to a row's thickness; in a column they don't (they sit under
        // each icon, inside the column's width).
        let labels = if self.labels && self.position == DockPosition::Bottom { 14 } else { 0 };
        let gap = if self.form == DockForm::Floating { self.gap } else { 0 };
        f64::from((self.icon_size + 2 * self.padding + labels + gap + 4).clamp(48, THICKEST as u32))
    }
}

/// "Desktop anzeigen" at the bar's end, as at the corner of Windows' taskbar: every window steps
/// aside, the next click brings them back (Windows' own toggle).
#[tauri::command]
pub async fn dock_show_desktop<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    only_dock(&window)?;
    #[cfg(windows)]
    {
        // Not on the main thread (a command without async runs there): it draws every NOVA window
        // and must not wait for Explorer. COM on a thread of its own: a pool thread may be set up
        // for COM otherwise.
        tauri::async_runtime::spawn_blocking(|| std::thread::spawn(toggle_desktop).join())
            .await
            .map_err(|error| error.to_string())?
            .map_err(|_| "Desktop anzeigen ging nicht.".to_string())?
    }
    #[cfg(not(windows))]
    Err("Nur unter Windows.".into())
}

/// Windows' own "show the desktop" toggle (Windows+D), on the calling thread's own COM.
#[cfg(windows)]
pub(crate) fn toggle_desktop() -> Result<(), String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellDispatch4, Shell};
    // SAFETY: COM is set up and torn down on this thread; the Shell object lives and goes inside.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let toggled = CoCreateInstance::<_, IShellDispatch4>(&Shell, None, CLSCTX_INPROC_SERVER).and_then(|shell| shell.ToggleDesktop());
        if init.is_ok() {
            CoUninitialize();
        }
        toggled.map_err(|error| error.to_string())
    }
}

/// When the dock makes way (in the taskbar's place only).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockHide {
    /// Always there; windows end above it (it keeps the taskbar's strip).
    #[default]
    Never,
    /// Windows get the whole screen; the dock slides down when the window in front lies
    /// where it is, and comes back at the bottom edge.
    Smart,
    /// Only when the pointer comes to the bottom edge.
    Always,
}

/// How wide a widget is in the bar: an icon's width, about two, or about three and a half.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockWidgetSize {
    #[default]
    S,
    M,
    L,
}

/// Where in the bar a widget is: before the apps, among them, or after them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockWidgetZone {
    Lead,
    Apps,
    #[default]
    Tail,
}

/// A widget the user put in the dock. What it shows and how it works is the page's (its
/// `kind`); Rust keeps it and where it is. `index` is, among the apps, how many pinned apps
/// come before it; elsewhere it is unused (the list's order counts there).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DockWidget {
    pub id: String,
    pub kind: String,
    pub size: DockWidgetSize,
    pub zone: DockWidgetZone,
    pub index: u32,
    /// Its own settings (cities, minutes, a colour), small.
    pub config: serde_json::Value,
}

/// At most this many widgets in the dock.
const MOST_WIDGETS: usize = 24;
/// A widget's settings beyond this (as JSON) are dropped.
const MOST_WIDGET_CONFIG: usize = 4096;
/// What a widget keeps (a note's text, a stopwatch's laps), at most.
const MOST_WIDGET_DATA: usize = 64 * 1024;

impl DockWidget {
    fn valid(&self) -> bool {
        crate::storage::is_identifier(&self.id, 40) && !self.kind.is_empty() && self.kind.len() <= 40 && self.kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }

    fn sanitized(mut self) -> Self {
        self.index = self.index.min(64);
        let small = serde_json::to_string(&self.config).map_or(false, |json| json.len() <= MOST_WIDGET_CONFIG);
        if !self.config.is_object() || !small {
            self.config = serde_json::Value::Object(serde_json::Map::new());
        }
        self
    }
}

/// The widgets as they can be kept: valid ones, each once, not too many.
fn sanitized_widgets(widgets: Vec<DockWidget>) -> Vec<DockWidget> {
    let mut ids = std::collections::HashSet::new();
    // Each widget at most once: a bar full of the same clock helps nobody.
    let mut kinds = std::collections::HashSet::new();
    widgets.into_iter().filter(|w| w.valid() && ids.insert(w.id.clone()) && kinds.insert(w.kind.clone())).take(MOST_WIDGETS).map(DockWidget::sanitized).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DockPrefs {
    /// The dock replaces the taskbar. Off until the user turns it on.
    pub enabled: bool,
    pub look: DockLook,
    pub hide: DockHide,
    /// The widgets in the bar (changed only through `dock_widgets_set`).
    pub widgets: Vec<DockWidget>,
}

impl DockPrefs {
    pub fn sanitized(mut self) -> Self {
        self.look = self.look.sanitized();
        self.widgets = sanitized_widgets(self.widgets);
        self
    }
}

pub fn load_prefs(db: &Database) -> DockPrefs {
    db.with(|conn| crate::storage::kv_get(conn, PREFS_KEY))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<DockPrefs>(&raw).ok())
        .unwrap_or_default()
        .sanitized()
}

fn save_prefs<R: Runtime>(app: &AppHandle<R>, prefs: &DockPrefs) -> CommandResult<()> {
    let json = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|conn| crate::storage::kv_set(conn, PREFS_KEY, &json))
}

/// The dock's preferences.
#[tauri::command]
pub async fn dock_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<DockPrefs> {
    Ok(load_prefs(&app.state::<Database>()))
}

/// Saves the dock's preferences and tells every window; switched on or off, the dock
/// takes the taskbar's place or gives it back.
#[tauri::command]
pub async fn dock_configure<R: Runtime>(app: AppHandle<R>, prefs: DockPrefs) -> CommandResult<DockPrefs> {
    let mut prefs = prefs.sanitized();
    {
        let _write = state(&app).prefs_write.lock().unwrap_or_else(|p| p.into_inner());
        // The widgets change only through dock_widgets_set: a page with an older copy of them (the
        // studio while the dock's own edit mode moved one) can't undo that here.
        prefs.widgets = load_prefs(&app.state::<Database>()).widgets;
        save_prefs(&app, &prefs)?;
    }
    state(&app).lock().prefs = prefs.clone();
    let _ = app.emit(EVENT_PREFS, &prefs);
    let handle = app.clone();
    // Windows are made off the async runtime's worker, like the island's.
    tauri::async_runtime::spawn_blocking(move || apply(&handle)).await.map_err(|e| e.to_string())?;
    Ok(prefs)
}

// ---------------------------------------------------------------------------
// The apps on the dock (see apps.rs)
// ---------------------------------------------------------------------------

pub use apps::DockAppView;

fn own_pins<R: Runtime>(app: &AppHandle<R>) -> Option<Vec<String>> {
    apps::load_pins(&app.state::<Database>())
}

/// NOVA's own main window: open (shown or minimized, not only in the tray) and in front.
fn own_window<R: Runtime>(app: &AppHandle<R>) -> apps::OwnWindow {
    let Some(main) = app.get_webview_window("main") else { return apps::OwnWindow::default() };
    let open = main.is_visible().unwrap_or(false);
    apps::OwnWindow { open, active: open && main.is_focused().unwrap_or(false) && !main.is_minimized().unwrap_or(false) }
}

/// Everything on the dock now (blocking: Windows' window list and, once, the icons).
fn apps_now<R: Runtime>(app: &AppHandle<R>) -> Vec<DockAppView> {
    apps::list(own_pins(app).as_deref(), own_window(app))
}

/// A click on NOVA itself: its window comes to the front (out of the icon when it was down),
/// or goes down into the icon when it is in front.
fn launch_self<R: Runtime>(app: &AppHandle<R>) {
    let me = own_window(app);
    let main = app.get_webview_window("main");
    #[cfg(windows)]
    if let (Some(main), Some(icon)) = (&main, shellhook::icon_of("nova").filter(|_| glide::enabled())) {
        if let Ok(hwnd) = main.hwnd() {
            let hwnd = windows::Win32::Foundation::HWND(hwnd.0);
            if me.active {
                if glide::minimize_into(hwnd, icon) {
                    return;
                }
            } else if main.is_minimized().unwrap_or(false) && glide::restore_from(hwnd, icon, || crate::desktop::show_main_window(app)) {
                return;
            }
        }
    }
    match main {
        Some(main) if me.active => {
            let _ = main.minimize();
        }
        _ => crate::desktop::show_main_window(app),
    }
}

/// The dock's apps: pinned ones, then open ones, with their icons.
#[tauri::command]
pub async fn dock_apps<R: Runtime>(app: AppHandle<R>) -> CommandResult<Vec<DockAppView>> {
    tauri::async_runtime::spawn_blocking(move || apps_now(&app)).await.map_err(|e| e.to_string())
}

/// After the list changed: saved, and every window sees the new apps at once.
fn arranged<R: Runtime>(app: &AppHandle<R>, pins: Option<&[String]>) -> CommandResult<()> {
    apps::save_pins(&app.state::<Database>(), pins)?;
    let list = apps::list(pins, own_window(app));
    state(app).lock().apps = list.clone();
    update_targets(app);
    let _ = app.emit(EVENT_APPS, list);
    Ok(())
}

/// The pins as they are now, as NOVA's own list (the taskbar's at first).
fn pins_now<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    apps::pin_paths(own_pins(app).as_deref())
}

/// The user dragged pinned apps into a new order.
#[tauri::command]
pub async fn dock_reorder<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ids: Vec<String>) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let next = apps::reordered(&pins_now(&app), &ids);
        arranged(&app, Some(&next))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "Im Dock behalten" / "Vom Dock lösen".
#[tauri::command]
pub async fn dock_pin<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, pinned: bool) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let pins = pins_now(&app);
        let next = if pinned { apps::with(&pins, apps::path_to_pin(own_pins(&app).as_deref(), &id)?) } else { apps::without(&pins, &id) };
        arranged(&app, Some(&next))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether the user arranged the dock (Design Studio offers to follow the taskbar again).
#[tauri::command]
pub async fn dock_arranged<R: Runtime>(app: AppHandle<R>) -> CommandResult<bool> {
    Ok(own_pins(&app).is_some())
}

/// Design Studio's "Wie die Taskleiste": NOVA's own list goes, the taskbar's pins count again.
#[tauri::command]
pub async fn dock_pins_reset<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    tauri::async_runtime::spawn_blocking(move || arranged(&app, None)).await.map_err(|e| e.to_string())?
}

/// "Neues Fenster".
#[tauri::command]
pub async fn dock_new_window<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let own = own_pins(&app);
        if apps::is_self(own.as_deref(), &id) {
            crate::desktop::show_main_window(&app);
            return Ok(());
        }
        apps::start_again(own.as_deref(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "Schließen": every window of the app is asked to close.
#[tauri::command]
pub async fn dock_close_app<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let own = own_pins(&app);
        if apps::is_self(own.as_deref(), &id) {
            // As its own close button: into the tray (or NOVA ends, as the user chose).
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.close();
            }
            return Ok(());
        }
        apps::close(own.as_deref(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The shelf: the newest downloads and the recycle bin (when those modules are on).
#[tauri::command]
pub async fn dock_shelf<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<shelf::Shelf> {
    only_dock(&window)?;
    let (downloads, trash) = {
        let look = &state(&app).lock().prefs.look;
        (look.downloads, look.trash)
    };
    tauri::async_runtime::spawn_blocking(move || shelf::read(downloads, trash)).await.map_err(|e| e.to_string())
}

/// A click on the shelf: a download (by its id), the Downloads folder, the recycle bin, or
/// emptying it (Windows asks first).
#[tauri::command]
pub async fn dock_shelf_open<R: Runtime>(window: WebviewWindow<R>, what: String, id: Option<String>) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || match what.as_str() {
        "download" => shelf::open_download(id.as_deref().unwrap_or_default()),
        "downloads" => shelf::open_downloads(),
        "trash" => shelf::open_trash(),
        "emptyTrash" => shelf::empty_trash(),
        _ => Err("unknown".into()),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// NOVA's window at a page of its own: "dock" (a right-click on the bar: "Dock gestalten", the
/// Design Studio at the dock) or "live" (the weather module: NOVA's Live page).
#[tauri::command]
pub async fn dock_customize<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, target: Option<String>) -> CommandResult<()> {
    only_dock(&window)?;
    let target = match target.as_deref() {
        None | Some("dock") => "dock",
        Some("live") => "live",
        Some(_) => return Err("Diese Seite gibt es nicht".into()),
    };
    // open_main_at also works while NOVA's window isn't open yet (an event alone would be lost
    // then); the event picks the dock's tab once the page listens.
    // The studio opens on its style: the part is named too, for a page that is only being built.
    let (page, part) = if target == "live" { ("live", "") } else { ("design", "dock") };
    crate::desktop::open_main_at(&app, page, part);
    let _ = app.emit_to("main", "nova://open", target);
    Ok(())
}

/// Windows' own page for the network, the sound or the battery.
#[tauri::command]
pub async fn dock_system_open<R: Runtime>(window: WebviewWindow<R>, part: String) -> CommandResult<()> {
    only_dock(&window)?;
    system::open(&part)
}


// ---------------------------------------------------------------------------
// The dock on the desktop
// ---------------------------------------------------------------------------

pub const DOCK_LABEL: &str = "dock";
/// The window's title; `control::may_click` knows the dock by it.
pub const TITLE: &str = "NOVA Dock";
/// `nova.exe --dock-guard <pid> <n>`: see guard.rs.
pub const GUARD_FLAG: &str = "--dock-guard";
/// The thickest bar there can be, with its room to the edge (logical px; see `DockLook::thickness`).
const THICKEST: f64 = 140.0;
/// Room beside the bar (away from the edge) for magnified icons, names, menus and the downloads
/// popover; clicks pass through it.
const HEADROOM: f64 = 420.0;
const EVENT_APPS: &str = "dock://apps";
const EVENT_HOVER: &str = "dock://hover";
const EVENT_MODE: &str = "dock://mode";
/// → dock: network, volume, battery (see system.rs).
const EVENT_SYSTEM: &str = "dock://system";
/// → dock: it slid down out of the way (true) or came back.
const EVENT_TUCKED: &str = "dock://tucked";
/// Into or out of the edit mode (widgets), from the studio.
const EVENT_EDIT: &str = "dock://edit";
/// The clipboard history changed (the "Zwischenablage" widget).
const EVENT_CLIPBOARD: &str = "dock://clipboard";
/// What a widget keeps was written by one window (`WidgetDataChanged`).
const EVENT_WIDGET_DATA: &str = "dock://widget-data";
/// How long the dock shows for its edit mode when it was off.
const EDIT_PREVIEW: Duration = Duration::from_secs(180);
/// How long the dock stays after the pointer left it or the bottom edge, before it makes way again.
const REVEAL: Duration = Duration::from_millis(900);
/// Where another display lies beyond the edge: how near the edge (physical px) and how long the
/// pointer stays there before the dock comes back.
const EDGE_BAND: i32 = 6;
const EDGE_REST: Duration = Duration::from_millis(250);
/// How long a change of the bar's thickness rests before the strip follows.
const STRIP_SETTLES: Duration = Duration::from_millis(500);
/// The pointer, a fullscreen app, the window in front: looked at this often.
const TICK: Duration = Duration::from_millis(40);
/// The open apps, the network, the volume and the battery: looked at every `POLL_EVERY` polls
/// (two seconds), and at once when the shell says a window came, went or came to the front.
const POLL: Duration = Duration::from_millis(50);
const POLL_EVERY: u32 = 40;
/// "Auf dem Desktop zeigen" shows the dock at most this long.
const MOST_PREVIEW_SECONDS: u64 = 30;
/// The way back to the tray icons: the real taskbar returns for this long.
const PEEK: Duration = Duration::from_secs(6);
/// Room above the bar a magnified icon keeps the pointer in, until the page says how much (px).
const REACH: f64 = 30.0;

/// Where the dock is: not there, shown for a moment above the taskbar, or in its place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DockMode {
    #[default]
    Off,
    Preview,
    Replace,
}

#[derive(Default)]
pub struct DockState {
    inner: Mutex<DockInner>,
    /// One change of the dock's place at a time: starting, stopping, taking the taskbar's place,
    /// the peek. Held across the waits in between, so none of them can interleave.
    life: Mutex<()>,
    /// Counts every start and stop: a step that waited checks it is still the current one.
    generation: AtomicU64,
    /// NOVA is ending: nothing may hide the taskbar anymore.
    closing: AtomicBool,
    peeking: AtomicBool,
    /// The generation the peek started in: a dock started anew since isn't peeking.
    peek_generation: AtomicU64,
    watching: AtomicBool,
    polling: AtomicBool,
    /// Counts the strip changes asked for: only the last one (once things rest) is carried out.
    strip_ticket: AtomicU64,
    /// One read-change-save of the saved prefs at a time (look and widgets are saved together).
    prefs_write: Mutex<()>,
    /// Counts the keyboard requests: a late check acts only if no newer one came.
    keyboard_turn: AtomicU64,
}

#[derive(Default)]
struct DockInner {
    prefs: DockPrefs,
    mode: DockMode,
    preview_until: Option<Instant>,
    hwnd: isize,
    /// The bar inside the window, in the page's pixels: x, y, width, height.
    pill: Option<(f64, f64, f64, f64)>,
    /// How far above the bar a magnified icon reaches (page px).
    reach: f64,
    /// Each app's icon in the window (page px), as the page last drew them.
    icons: Vec<IconBox>,
    place: Option<Place>,
    taskbar_hidden: bool,
    /// The strip the dock keeps (physical px); 0 when it makes way for windows instead.
    strip: i32,
    /// When the running dock makes way, as it was started.
    running_hide: DockHide,
    apps: Vec<DockAppView>,
    system: system::DockSystem,
    /// Slid down out of the way (DockHide::Smart or Always).
    tucked: bool,
    /// Out of sight behind a game: the page rests too (see `rest_page`).
    asleep: bool,
    /// Something on the dock must go on while nobody sees it (a timer that will ring).
    rings: bool,
    /// The window that had the keyboard before a widget asked for it (it gets it back).
    keyboard_from: isize,
    /// A dock started for its edit mode opens in it.
    edit_pending: bool,
    /// The page gave up (see `step_back`): what it draws is its line about that, not the bar.
    broken: bool,
}

impl DockState {
    fn lock(&self) -> MutexGuard<'_, DockInner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn life(&self) -> MutexGuard<'_, ()> {
        self.life.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn state<R: Runtime>(app: &AppHandle<R>) -> &DockState {
    app.state::<DockState>().inner()
}

/// The dock window's rectangle (physical px), its display's scale and size, and its edge.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
    screen: (i32, i32),
    edge: DockPosition,
}

/// The window for a display at `(x, y, width, height)` (physical) with its work area
/// `(left, top, right, bottom)`: along the chosen edge, the whole edge long. In the taskbar's
/// place it reaches the display's edge; shown for a moment (the taskbar stays), it keeps to the
/// work area.
fn place_for((x, y, width, height): (i32, i32, i32, i32), work: (i32, i32, i32, i32), scale: f64, replace: bool, edge: DockPosition) -> Place {
    let thick = ((THICKEST + HEADROOM) * scale).round() as i32;
    let (top, bottom) = if replace { (y, y + height) } else { (work.1.max(y), work.3.min(y + height)) };
    let screen = (width, height);
    match edge {
        DockPosition::Bottom => Place { x, y: bottom - thick, width, height: thick, scale, screen, edge },
        DockPosition::Left => {
            let left = if replace { x } else { work.0.max(x) };
            Place { x: left, y: top, width: thick, height: bottom - top, scale, screen, edge }
        }
        DockPosition::Right => {
            let right = if replace { x + width } else { work.2.min(x + width) };
            Place { x: right - thick, y: top, width: thick, height: bottom - top, scale, screen, edge }
        }
    }
}

/// Whether the pointer at `(px, py)` (physical) is on the bar. Once on it, the area grows away
/// from the edge by `reach` (page px), so a magnified icon keeps the pointer; towards the edge
/// it reaches a little past the bar, where the pointer rests against it.
fn over_bar((bx, by, bw, bh): (f64, f64, f64, f64), reach: f64, place: Place, inside: bool, (px, py): (i32, i32)) -> bool {
    let s = place.scale;
    let lift = if inside { reach.max(REACH) } else { 0.0 };
    let (x, y) = (f64::from(px - place.x) / s, f64::from(py - place.y) / s);
    // Towards the edge only up to the window's own end: beyond lies another display, maybe.
    let (end_x, end_y) = (f64::from(place.width) / s, f64::from(place.height) / s);
    match place.edge {
        DockPosition::Bottom => x >= bx - 4.0 && x <= bx + bw + 4.0 && y >= by - lift && y <= (by + bh + 12.0).min(end_y),
        DockPosition::Left => y >= by - 4.0 && y <= by + bh + 4.0 && x >= (bx - 12.0).max(0.0) && x <= bx + bw + lift,
        DockPosition::Right => y >= by - 4.0 && y <= by + bh + 4.0 && x >= bx - lift && x <= (bx + bw + 12.0).min(end_x),
    }
}

/// Whether the pointer is within `band` px of the edge the dock sits at, on this display (it
/// comes back when it made way). Not on a display beyond that edge.
fn at_edge(place: Place, (px, py): (i32, i32), band: i32) -> bool {
    let (right, bottom) = (place.x + place.width, place.y + place.height);
    let along_x = px >= place.x && px < right;
    let along_y = py >= place.y && py < bottom;
    match place.edge {
        DockPosition::Bottom => along_x && py >= bottom - band && py < bottom,
        DockPosition::Left => along_y && px >= place.x && px < place.x + band,
        DockPosition::Right => along_y && px >= right - band && px < right,
    }
}

/// Whether another display lies beyond the dock's edge: the pointer then passes the edge on its
/// way there instead of resting against it.
#[cfg(windows)]
fn display_beyond(place: Place) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    let probes: Vec<POINT> = [1, 2, 3]
        .iter()
        .map(|quarter| match place.edge {
            DockPosition::Bottom => POINT { x: place.x + place.width * quarter / 4, y: place.y + place.height },
            DockPosition::Left => POINT { x: place.x - 1, y: place.y + place.height * quarter / 4 },
            DockPosition::Right => POINT { x: place.x + place.width, y: place.y + place.height * quarter / 4 },
        })
        .collect();
    // SAFETY: only asks which display a point is on (none: null).
    probes.into_iter().any(|probe| !unsafe { MonitorFromPoint(probe, MONITOR_DEFAULTTONULL) }.is_invalid())
}

#[cfg(not(windows))]
fn display_beyond(_place: Place) -> bool {
    false
}

#[cfg(windows)]
fn work_area() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut work = RECT::default();
    // SAFETY: SPI_GETWORKAREA fills the RECT passed.
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut work).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    Some((work.left, work.top, work.right, work.bottom))
}

#[cfg(not(windows))]
fn work_area() -> Option<(i32, i32, i32, i32)> {
    None
}

fn primary_place<R: Runtime>(app: &AppHandle<R>, replace: bool) -> Option<Place> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let (position, size) = (monitor.position(), monitor.size());
    let screen = (position.x, position.y, size.width as i32, size.height as i32);
    let work = work_area().unwrap_or((screen.0, screen.1, screen.0 + screen.2, screen.1 + screen.3));
    let edge = state(app).lock().prefs.look.position;
    Some(place_for(screen, work, monitor.scale_factor(), replace, edge))
}

/// A game or video fills the main display (where the dock is); one on another display doesn't
/// send the dock away.
#[cfg(windows)]
fn fullscreen_on_main_display() -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if !crate::assistant::fullscreen_in_front() {
        return false;
    }
    // SAFETY: queries about the window in front and the displays.
    unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST) == MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

#[cfg(not(windows))]
fn fullscreen_on_main_display() -> bool {
    false
}

/// Startup: the dock's preferences; a taskbar an earlier NOVA left hidden comes back first.
pub fn init<R: Runtime>(app: &AppHandle<R>, prefs: DockPrefs) {
    #[cfg(windows)]
    {
        if !taskbar::recover() {
            // NOVA starts before the taskbar does (right after logging in).
            give_taskbar_back_soon(app, taskbar::recover);
        }
        glide::set_speed(prefs.look.glide);
    }
    state(app).lock().prefs = prefs;
    let _ = app.state::<Database>().with(|conn| kept::tidy(conn, crate::storage::now_millis()));
    apply(app);
}

/// The dock stands in for the taskbar: NOVA has to run for it.
pub fn enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    state(app).lock().prefs.enabled
}

/// The dock as the saved preferences want it, whatever happened before: calls may overlap and
/// end in any order, and this always ends in the latest wish.
fn apply<R: Runtime>(app: &AppHandle<R>) {
    let _life = state(app).life();
    if state(app).closing.load(Ordering::SeqCst) {
        return;
    }
    let (enabled, hide, mode, running_hide, position, running_position, glide) = {
        let inner = state(app).lock();
        (inner.prefs.enabled, inner.prefs.hide, inner.mode, inner.running_hide, inner.prefs.look.position, inner.place.map(|p| p.edge), inner.prefs.look.glide)
    };
    #[cfg(windows)]
    glide::set_speed(glide);
    let _ = glide;
    let keeps_strip = |hide: DockHide| hide == DockHide::Never;
    let moved = running_position.is_some_and(|edge| edge != position);
    if enabled && (mode != DockMode::Replace || keeps_strip(hide) != keeps_strip(running_hide) || moved) {
        // Already in the taskbar's place and only moving (another edge, another way of making
        // way): the taskbar stays away meanwhile, so the desktop doesn't get its place back for
        // a moment. If the new dock can't start after all, the taskbar comes back.
        let kept = stop_locked(app, mode == DockMode::Replace);
        start_locked(app, DockMode::Replace);
        #[cfg(windows)]
        if kept && state(app).lock().mode != DockMode::Replace {
            give_taskbar_back(app, 0);
        }
        let _ = kept;
    } else if !enabled && mode == DockMode::Replace {
        stop_locked(app, false);
    } else if mode == DockMode::Preview && moved {
        // Shown for a moment at one edge, now wanted at another: shown there.
        let until = state(app).lock().preview_until;
        stop_locked(app, false);
        start_locked(app, DockMode::Preview);
        state(app).lock().preview_until = until;
    } else if enabled && mode == DockMode::Replace {
        schedule_strip(app);
    }
}

/// The look may have changed how thick the bar is: the strip follows once the change rests (a
/// slider sends every step; each would move the windows and the desktop's icons otherwise).
fn schedule_strip<R: Runtime>(app: &AppHandle<R>) {
    let ticket = state(app).strip_ticket.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(STRIP_SETTLES);
        let dock = state(&app);
        if dock.strip_ticket.load(Ordering::SeqCst) != ticket {
            return;
        }
        let _life = dock.life();
        if dock.closing.load(Ordering::SeqCst) || dock.lock().mode != DockMode::Replace {
            return;
        }
        resize_strip_locked(&app);
    });
}

/// The look changed how thick the bar is: the strip the dock keeps follows (no new window).
fn resize_strip_locked<R: Runtime>(app: &AppHandle<R>) {
    let (hwnd, place, hidden, running) = {
        let inner = state(app).lock();
        (inner.hwnd, inner.place, inner.taskbar_hidden, inner.strip)
    };
    let Some(place) = place else { return };
    if !hidden || hwnd == 0 {
        return;
    }
    let strip = strip(app, place);
    if strip == running || running == 0 || strip == 0 {
        return;
    }
    state(app).lock().strip = strip;
    #[cfg(windows)]
    taskbar::reserve(hwnd, strip, place.screen, place.edge);
    // Windows pushes windows out of a strip that changes, the dock included: back where it belongs.
    if let Some(window) = app.get_webview_window(DOCK_LABEL) {
        let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
    }
}

/// Explorer started again, or the displays changed: the dock takes its place anew.
fn restart<R: Runtime>(app: &AppHandle<R>) {
    let _life = state(app).life();
    if state(app).lock().mode == DockMode::Replace && !state(app).closing.load(Ordering::SeqCst) {
        stop_locked(app, false);
        start_locked(app, DockMode::Replace);
    }
}

/// NOVA ends: the taskbar comes back before anything else.
pub fn shutdown<R: Runtime>(app: &AppHandle<R>) {
    let dock = state(app);
    dock.closing.store(true, Ordering::SeqCst);
    // A step under way finishes first (a moment at most), but NOVA doesn't wait for good.
    let started = Instant::now();
    let life = loop {
        match dock.life.try_lock() {
            Ok(guard) => break Some(guard),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => break Some(poisoned.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if started.elapsed() < Duration::from_millis(1500) => std::thread::sleep(Duration::from_millis(20)),
            Err(std::sync::TryLockError::WouldBlock) => break None,
        }
    };
    let hwnd = dock.lock().hwnd;
    previews::clear();
    #[cfg(windows)]
    {
        shellhook::stop();
        if life.is_none() {
            // That step may still change the taskbar: the guard looks after NOVA is gone.
            taskbar::restore_for_now(Some(hwnd));
        } else if taskbar::is_owed() && !taskbar::restore(Some(hwnd)) {
            eprintln!("[NOVA] the taskbar isn't back yet; the guard gives it back");
        }
    }
    let _ = (hwnd, life);
}

/// The installer didn't start after all and NOVA stays: the dock comes back as it was.
pub fn resume<R: Runtime>(app: &AppHandle<R>) {
    {
        let _life = state(app).life();
        state(app).closing.store(false, Ordering::SeqCst);
        // The window `shutdown` left has no place any more: it is built anew.
        if state(app).lock().mode != DockMode::Off {
            stop_locked(app, false);
        }
    }
    apply(app);
}

/// The taskbar comes back; when it can't right now (Explorer is just starting anew), as soon as
/// it can. Only with the life lock held.
#[cfg(windows)]
fn give_taskbar_back<R: Runtime>(app: &AppHandle<R>, hwnd: isize) {
    if !taskbar::restore(Some(hwnd)) {
        give_taskbar_back_soon(app, || taskbar::restore(None));
    }
}

#[cfg(windows)]
fn give_taskbar_back_soon<R: Runtime>(app: &AppHandle<R>, give_back: fn() -> bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        for _ in 0..120 {
            std::thread::sleep(Duration::from_millis(500));
            let dock = state(&app);
            let _life = dock.life();
            // With the dock back in its place, or NOVA ending, it is their business.
            if dock.closing.load(Ordering::SeqCst) || dock.lock().mode == DockMode::Replace || give_back() {
                return;
            }
        }
    });
}

/// Waits (up to a second) until a destroyed dock window is really gone. Not on the main thread.
fn wait_until_gone<R: Runtime>(app: &AppHandle<R>) {
    for _ in 0..50 {
        if app.get_webview_window(DOCK_LABEL).is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Builds the dock's window (hidden; the page shows it once it has drawn the bar). Only with
/// the life lock held.
fn start_locked<R: Runtime>(app: &AppHandle<R>, mode: DockMode) {
    // Started right after `stop` (another place, another mode): the old window is still on its
    // way out for a moment.
    wait_until_gone(app);
    if mode == DockMode::Off || app.get_webview_window(DOCK_LABEL).is_some() || state(app).closing.load(Ordering::SeqCst) {
        return;
    }
    let Some(place) = primary_place(app, mode == DockMode::Replace) else { return };
    let s = place.scale;
    let built = WebviewWindowBuilder::new(app, DOCK_LABEL, WebviewUrl::App("dock.html".into()))
        .title(TITLE)
        .inner_size(f64::from(place.width) / s, f64::from(place.height) / s)
        .position(f64::from(place.x) / s, f64::from(place.y) / s)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        // A click on the dock leaves the keyboard where it was: with the app in front.
        .focusable(false)
        .visible(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(error) => {
            eprintln!("[NOVA] The dock is unavailable: {error}");
            return;
        }
    };
    crate::assistant::disable_animations(&window);
    // Exactly where it belongs, whatever a plugin or Windows thought of it on the way.
    let _ = window.set_size(tauri::PhysicalSize::new(place.width.max(1) as u32, place.height.max(1) as u32));
    let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
    let _ = window.set_ignore_cursor_events(true);
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let generation = state(app).generation.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut inner = state(app).lock();
        inner.mode = mode;
        inner.hwnd = hwnd;
        inner.place = Some(place);
        inner.pill = None;
        inner.reach = REACH;
        inner.icons.clear();
        inner.tucked = false;
        inner.strip = 0;
        inner.running_hide = inner.prefs.hide;
        inner.broken = false;
        inner.asleep = false;
        inner.rings = false;
    }
    tool_window(hwnd);
    let _ = app.emit(EVENT_MODE, mode);
    if mode == DockMode::Replace {
        // The taskbar steps aside a moment after asking (see taskbar::hide): not on this thread,
        // and only once this step (which holds the life lock) is done.
        expect_bar(app, generation);
        let app = app.clone();
        let at_start = crate::reveal::holding();
        std::thread::spawn(move || {
            // At NOVA's start the taskbar goes only as the dock appears (see reveal.rs), not
            // before; while NOVA runs, at once as before.
            crate::reveal::wait();
            if at_start {
                wait_for_bar(&app, generation);
            }
            take_taskbar_place(&app, generation);
        });
    }
    watch(app);
    poll(app);
}

/// Until this dock has drawn its bar (it is shown then), it is stopped, or NOVA ends; at most
/// as long as the bar has for it (`expect_bar` gives the taskbar back after that anyway).
fn wait_for_bar<R: Runtime>(app: &AppHandle<R>, generation: u64) {
    let dock = state(app);
    let started = Instant::now();
    while started.elapsed() < DRAWN_WITHIN {
        if dock.generation.load(Ordering::SeqCst) != generation || dock.closing.load(Ordering::SeqCst) || dock.lock().pill.is_some() {
            return;
        }
        std::thread::sleep(TICK);
    }
}

#[cfg(windows)]
fn take_taskbar_place<R: Runtime>(app: &AppHandle<R>, generation: u64) {
    let dock = state(app);
    let _life = dock.life();
    // Stopped or started anew while this waited: nothing to do (that start has its own).
    if dock.generation.load(Ordering::SeqCst) != generation || dock.closing.load(Ordering::SeqCst) {
        return;
    }
    let (hwnd, place, mode, hidden) = {
        let inner = dock.lock();
        (inner.hwnd, inner.place, inner.mode, inner.taskbar_hidden)
    };
    let Some(place) = place else { return };
    if hwnd == 0 || mode != DockMode::Replace || hidden {
        return;
    }
    // Started before: it hears when Explorer brings a taskbar that wasn't there yet.
    shellhook::start();
    if !hide_taskbar_locked(app, hwnd, place) {
        return;
    }
    update_targets(app);
    // Windows pushes windows out of a strip that gets reserved, the dock included.
    if let Some(window) = app.get_webview_window(DOCK_LABEL) {
        let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
    }
}

#[cfg(not(windows))]
fn take_taskbar_place<R: Runtime>(_app: &AppHandle<R>, _generation: u64) {}

/// The taskbar goes and the dock (window `hwnd`) has its place, unless NOVA ends meanwhile or
/// there is no taskbar right now. Only with the life lock held.
#[cfg(windows)]
fn hide_taskbar_locked<R: Runtime>(app: &AppHandle<R>, hwnd: isize, place: Place) -> bool {
    let dock = state(app);
    let strip = strip(app, place);
    let hidden = taskbar::hide(hwnd, strip, place.screen, place.edge, || !dock.closing.load(Ordering::SeqCst));
    let mut inner = dock.lock();
    inner.taskbar_hidden = hidden;
    inner.strip = if hidden { strip } else { 0 };
    hidden
}

/// The strip the dock keeps for itself (physical px): none when it makes way for windows, nor
/// when the taskbar hid itself before (windows had the whole screen then, and keep it).
fn strip<R: Runtime>(app: &AppHandle<R>, place: Place) -> i32 {
    let (keeps, thickness) = {
        let inner = state(app).lock();
        (inner.prefs.hide == DockHide::Never, inner.prefs.look.thickness())
    };
    #[cfg(windows)]
    let keeps = keeps && !taskbar::was_auto_hide();
    if keeps { (thickness * place.scale).round() as i32 } else { 0 }
}

/// The dock goes; the taskbar comes back if the dock had its place, unless `keep_taskbar` (the
/// dock only moves; a new one takes the place at once). Says whether the taskbar was kept away.
/// Only with the life lock held.
fn stop_locked<R: Runtime>(app: &AppHandle<R>, keep_taskbar: bool) -> bool {
    state(app).generation.fetch_add(1, Ordering::SeqCst);
    let (hidden, hwnd) = {
        let mut inner = state(app).lock();
        let was = (inner.taskbar_hidden, inner.hwnd);
        inner.mode = DockMode::Off;
        inner.taskbar_hidden = false;
        inner.strip = 0;
        inner.hwnd = 0;
        inner.pill = None;
        inner.icons.clear();
        inner.place = None;
        inner.preview_until = None;
        inner.tucked = false;
        was
    };
    previews::clear();
    #[cfg(windows)]
    {
        give_keyboard_back(app);
        shellhook::stop();
        if hidden && keep_taskbar {
            taskbar::release(hwnd);
        } else if hidden || taskbar::is_owed() {
            give_taskbar_back(app, hwnd);
        }
    }
    let _ = (hidden, hwnd, keep_taskbar);
    if let Some(window) = app.get_webview_window(DOCK_LABEL) {
        let _ = window.destroy();
    }
    let _ = app.emit(EVENT_MODE, DockMode::Off);
    hidden && keep_taskbar
}

/// The dock can't stand in for the taskbar after all: its page gave up (`broken`), or hasn't
/// drawn the bar for a long time. The taskbar comes back. The window stays above it, for the
/// page's line about it, or for the bar should it still come (see `dock_bounds`).
fn step_back<R: Runtime>(app: &AppHandle<R>, hwnd: isize, broken: bool) {
    let dock = state(app);
    let _life = dock.life();
    let hidden = {
        let mut inner = dock.lock();
        if inner.hwnd != hwnd || inner.mode == DockMode::Off || dock.closing.load(Ordering::SeqCst) {
            return;
        }
        inner.broken = broken;
        if inner.mode == DockMode::Preview {
            return;
        }
        inner.mode = DockMode::Preview;
        inner.preview_until = None;
        inner.strip = 0;
        inner.tucked = false;
        std::mem::take(&mut inner.taskbar_hidden)
    };
    // What still waits to hide the taskbar for this dock (its start, a peek) lets it be.
    dock.generation.fetch_add(1, Ordering::SeqCst);
    previews::clear();
    #[cfg(windows)]
    {
        shellhook::stop();
        if hidden || taskbar::is_owed() {
            give_taskbar_back(app, hwnd);
        }
    }
    let _ = hidden;
    let _ = app.emit(EVENT_MODE, DockMode::Preview);
    // Windows takes a moment to give the taskbar its room back: above it after that.
    std::thread::sleep(Duration::from_millis(400));
    if let (Some(place), Some(window)) = (primary_place(app, false), app.get_webview_window(DOCK_LABEL)) {
        dock.lock().place = Some(place);
        let _ = window.set_size(tauri::PhysicalSize::new(place.width.max(1) as u32, place.height.max(1) as u32));
        let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
        // Out of sight for a peek just then: nobody else brings it back.
        if dock.lock().pill.is_some() && !fullscreen_on_main_display() {
            show_quietly(&window);
        }
    }
}

/// How long the dock's page has for drawing the bar (a slow PC right after the start needs a
/// while). Without a bar nobody has anything to click, with the taskbar gone.
const DRAWN_WITHIN: Duration = Duration::from_secs(25);

/// Gives the taskbar back if this dock never draws its bar.
fn expect_bar<R: Runtime>(app: &AppHandle<R>, generation: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(DRAWN_WITHIN);
        let dock = state(&app);
        let (drawn, hwnd) = {
            let inner = dock.lock();
            (inner.pill.is_some(), inner.hwnd)
        };
        if !drawn && dock.generation.load(Ordering::SeqCst) == generation {
            eprintln!("[NOVA] The dock hasn't drawn itself: the taskbar comes back.");
            step_back(&app, hwnd, false);
        }
    });
}

/// The dock's page failed and loading it again didn't help: the taskbar comes back while the
/// page says so. `restart` (its "Neu laden"): the dock starts anew, as the preferences want it.
#[tauri::command]
pub async fn dock_recover<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, restart: bool) -> CommandResult<()> {
    only_dock(&window)?;
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    tauri::async_runtime::spawn_blocking(move || {
        if !restart {
            step_back(&app, hwnd, true);
        } else if enabled(&app) {
            apply(&app);
        } else {
            // It was only shown for a moment.
            stop(&app);
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Stops the dock from anywhere but a step that holds the life lock.
fn stop<R: Runtime>(app: &AppHandle<R>) {
    let _life = state(app).life();
    stop_locked(app, false);
}

/// Shows the dock without giving it the focus: it must not take the keyboard away. Built with
/// `focused(false)`, the window library shows it without activating it, and it must be the
/// library that shows it: it keeps its own record of whether the window is visible, and the next
/// change of a window flag (letting clicks through, as the pointer comes and goes) would hide a
/// window it didn't show itself.
fn show_quietly<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.show();
}

/// Shows the dock quietly, at NOVA's start together with the other surfaces (see reveal.rs):
/// held until then, it shows only if it is still this dock and no fullscreen app came meanwhile.
fn show_when_revealed<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let (app, window) = (app.clone(), window.clone());
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    crate::reveal::show(move || {
        let wanted = {
            let inner = state(&app).lock();
            inner.hwnd == hwnd && inner.pill.is_some() && !inner.asleep
        };
        if wanted {
            show_quietly(&window);
        }
    });
}

/// Keeps the dock out of Alt+Tab: a tool window. The window library writes its own styles
/// again whenever a flag changes, so this is asked for again and again.
#[cfg(windows)]
fn tool_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
    if hwnd == 0 {
        return;
    }
    // SAFETY: reads and writes the extended style of NOVA's own window.
    unsafe {
        let window = HWND(hwnd as *mut _);
        let now = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let wanted = (now | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if wanted != now {
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
        }
    }
}

#[cfg(not(windows))]
fn tool_window(_hwnd: isize) {}

#[cfg(windows)]
fn cursor() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    // SAFETY: fills a POINT.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[cfg(not(windows))]
fn cursor() -> Option<(i32, i32)> {
    None
}

/// Out of sight, the page rests as well: its looks at the downloads, the tray icons, the graphics
/// card and the volumes, and everything that moves on it, would cost the game time. Unless
/// something on it must go on. It says so whenever that changes (`dock_bounds`).
fn rest_page<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let asleep = || {
        let inner = state(app).lock();
        inner.asleep.then_some(inner.rings)
    };
    let mut done = None;
    // Once more if it changed while WebView2 was told.
    while let Some(rings) = asleep().filter(|rings| done != Some(*rings)) {
        crate::desktop::set_page_visible(window, rings);
        done = Some(rings);
    }
    // The game ended just then: the dock shows again, and its page with it.
    if done == Some(false) && asleep().is_none() {
        crate::desktop::set_page_visible(window, true);
    }
}

#[cfg(windows)]
use away::Rest;

#[cfg(not(windows))]
#[derive(Default)]
struct Rest;

#[cfg(not(windows))]
impl Rest {
    fn take(&mut self, usual: Duration) {
        std::thread::sleep(usual);
    }
}

// NOVA works with the mouse in other programs, and the dock lies over all of them. Its window
// reaches far up the display, and takes the mouse everywhere there while the pointer is on the bar:
// after Paint was started from the dock, the whole lower half of its canvas.

/// How many of NOVA's errands with the mouse want the dock out of their way right now.
static ERRANDS: AtomicU32 = AtomicU32::new(0);
/// The dock's window takes the mouse, or is about to.
static AWAKE: AtomicBool = AtomicBool::new(false);
/// The bar as it is on the screen, and its window. None: there is none, or it made way.
static ON_SCREEN: Mutex<Option<OnScreen>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct OnScreen {
    hwnd: isize,
    pill: (f64, f64, f64, f64),
    reach: f64,
    place: Place,
}

fn on_screen_now() -> Option<OnScreen> {
    *ON_SCREEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_on_screen(bar: Option<OnScreen>) {
    *ON_SCREEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = bar;
}

/// Whether the bar is what one sees at this point of the screen (physical px). Around it, its
/// window shows what is behind.
pub(crate) fn shows_at(point: (i32, i32)) -> bool {
    on_screen_now().is_some_and(|bar| over_bar(bar.pill, bar.reach, bar.place, AWAKE.load(Ordering::SeqCst), point))
}

/// One of NOVA's errands with the mouse, for which the dock lets the mouse through (`step_aside`).
/// It takes it again when this is dropped, however the errand ended.
pub(crate) struct Aside(());

impl Drop for Aside {
    fn drop(&mut self) {
        ERRANDS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// NOVA is about to click or draw in a program: whatever lies under the dock gets it, and the
/// pointer doesn't bring a dock back that made way.
pub(crate) fn step_aside() -> Aside {
    ERRANDS.fetch_add(1, Ordering::SeqCst);
    Aside(())
}

/// The dock lets the mouse through for NOVA, or will before NOVA clicks.
pub(crate) fn gives_way() -> bool {
    ERRANDS.load(Ordering::SeqCst) > 0
}

impl Aside {
    /// Waits until the mouse really goes through. Not for long: a dock that hangs is no reason not
    /// to try, and whoever clicks looks at what is there anyway.
    pub(crate) fn wait(&self) {
        const PATIENCE: Duration = Duration::from_millis(400);
        let asked = Instant::now();
        while !crate::control::input::stopped() && asked.elapsed() < PATIENCE && (AWAKE.load(Ordering::SeqCst) || on_screen_now().is_some_and(|bar| !lets_through(bar.hwnd))) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The pointer came onto the bar: whether the dock may take the mouse. Said before it is looked at
/// once more, so an errand that begins right now is either seen here, or sees this and waits.
fn may_wake(stopped: bool) -> bool {
    AWAKE.store(true, Ordering::SeqCst);
    let may = stopped || !gives_way();
    if !may {
        AWAKE.store(false, Ordering::SeqCst);
    }
    may
}

#[cfg(windows)]
fn lets_through(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TRANSPARENT};
    // SAFETY: reads the extended style of NOVA's own window; one that is gone has none.
    let style = unsafe { GetWindowLongPtrW(HWND(hwnd as *mut _), GWL_EXSTYLE) };
    style == 0 || style & WS_EX_TRANSPARENT.0 as isize != 0
}

#[cfg(not(windows))]
fn lets_through(_hwnd: isize) -> bool {
    true
}

/// While the dock exists, every 40 ms (and rarely while the screen is locked or dark, see
/// away.rs): clicks only over the bar, out of the way of a fullscreen
/// app (and, when asked, of the window in front), the taskbar kept away, and the preview ended
/// on time. Nothing slow happens here (see `poll`): the pointer must never wait.
fn watch<R: Runtime>(app: &AppHandle<R>) {
    if state(app).watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut seen: isize = 0;
        let mut inside = false;
        let mut hidden_for_fullscreen: Option<bool> = None;
        let mut covered = false;
        let mut revealed_until: Option<Instant> = None;
        let mut beyond = false;
        let mut resting_since: Option<Instant> = None;
        let mut tick = 0u32;
        let mut rest = Rest::default();
        loop {
            rest.take(TICK);
            let dock = state(&app);
            let Some(window) = app.get_webview_window(DOCK_LABEL) else { break };
            if dock.closing.load(Ordering::SeqCst) {
                break;
            }
            tick = tick.wrapping_add(1);
            let (mode, hwnd, place, pill, reach, until, hide, strip, hidden, was_tucked) = {
                let inner = dock.lock();
                (inner.mode, inner.hwnd, inner.place, inner.pill, inner.reach, inner.preview_until, inner.prefs.hide, inner.strip, inner.taskbar_hidden, inner.tucked)
            };
            // A new dock window (started anew): nothing carries over from the last one.
            if hwnd != seen {
                seen = hwnd;
                inside = false;
                AWAKE.store(false, Ordering::SeqCst);
                now_on_screen(None);
                hidden_for_fullscreen = None;
                covered = false;
                revealed_until = None;
                resting_since = None;
                beyond = place.is_some_and(display_beyond);
            }
            let shown = pill.is_some();
            let peeking = dock.peeking.load(Ordering::SeqCst) && dock.peek_generation.load(Ordering::SeqCst) == dock.generation.load(Ordering::SeqCst);
            tool_window(hwnd);
            if mode == DockMode::Preview && until.is_some_and(|until| Instant::now() >= until) && dock.lock().keyboard_from == 0 {
                stop(&app);
                break;
            }
            // Twice a second: step aside for a fullscreen game or video, come back after it.
            if shown && !peeking && (tick == 1 || tick % 12 == 0) {
                let full = fullscreen_on_main_display();
                if hidden_for_fullscreen != Some(full) {
                    hidden_for_fullscreen = Some(full);
                    dock.lock().asleep = full;
                    if full {
                        let _ = window.hide();
                        previews::clear();
                        rest_page(&app, &window);
                    } else {
                        crate::desktop::set_page_visible(&window, true);
                        show_when_revealed(&app, &window);
                    }
                }
            }
            // Every tick: Windows shows the hidden taskbar again for Start and its search (with its
            // own search box over the dock's); it goes again before it is really seen. A cheap check.
            #[cfg(windows)]
            if mode == DockMode::Replace && !peeking && hidden {
                taskbar::keep_hidden();
            }
            #[cfg(windows)]
            if mode == DockMode::Replace && !peeking && tick % 12 == 0 && hidden {
                if let (Some(place), Ok(at)) = (place, window.outer_position()) {
                    if at.x != place.x || at.y != place.y {
                        let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
                    }
                }
            }
            let (Some(pill), Some(place), Some(point)) = (pill, place, cursor()) else { continue };
            // The user's own hand on the mouse ends NOVA's errand, whether it knows yet or not.
            let stopped = crate::control::input::stopped();
            let aside = gives_way() && !stopped;
            // Making way: the window in front lies where the bar is (or always, when asked);
            // the pointer at the bottom edge or on the bar brings it back for a while. Without a
            // strip of its own (the taskbar hid itself before) it makes way too.
            let makes_way = mode == DockMode::Replace && hidden && (hide != DockHide::Never || strip == 0) && !peeking;
            if makes_way {
                if tick % 6 == 0 {
                    covered = hide == DockHide::Always || window_in_front_over(bar_on_screen(pill, place), hwnd);
                }
                // Against an outer edge the pointer rests at once; where another display lies
                // beyond, it only passes on its way there, so it must stay near the edge a moment.
                let resting = at_edge(place, point, if beyond { EDGE_BAND } else { 2 });
                resting_since = if resting { resting_since.or_else(|| Some(Instant::now())) } else { None };
                let long_enough = !beyond || resting_since.is_some_and(|since| since.elapsed() >= EDGE_REST);
                if aside {
                    revealed_until = None;
                } else if (resting && long_enough) || inside {
                    revealed_until = Some(Instant::now() + REVEAL);
                }
            }
            let tucked = makes_way && covered && revealed_until.is_none_or(|until| Instant::now() >= until);
            if tucked != was_tucked {
                dock.lock().tucked = tucked;
                if tucked {
                    previews::clear();
                }
                let _ = app.emit_to(DOCK_LABEL, EVENT_TUCKED, tucked);
            }
            // Hidden for a fullscreen game, it has no pointer either: with something open on the dock
            // the whole strip counts as the bar, and a game's pointer often rests in it. What was
            // open closes (and asks nothing more) instead of staying open unseen under the game.
            let there = !peeking && !tucked && hidden_for_fullscreen != Some(true);
            now_on_screen(there.then_some(OnScreen { hwnd, pill, reach, place }));
            let now = there && !aside && over_bar(pill, reach, place, inside, point);
            if now != inside && (!now || may_wake(stopped)) {
                inside = now;
                if !inside {
                    previews::clear();
                }
                let _ = window.set_ignore_cursor_events(!inside);
                AWAKE.store(inside, Ordering::SeqCst);
                let _ = app.emit_to(DOCK_LABEL, EVENT_HOVER, inside);
            }
        }
        AWAKE.store(false, Ordering::SeqCst);
        now_on_screen(None);
        state(&app).watching.store(false, Ordering::SeqCst);
        // A new dock may have started just as this one ended (and found this watcher still on).
        if app.get_webview_window(DOCK_LABEL).is_some() && !state(&app).closing.load(Ordering::SeqCst) {
            watch(&app);
        }
    });
}

/// While the dock exists: the open apps (their light under the icon), the network, the volume
/// and the battery, every two seconds and at once when a window came, went or came to the front
/// (once more a moment later, when it is really there). And a new place after Explorer started
/// again or the displays changed.
fn poll<R: Runtime>(app: &AppHandle<R>) {
    if state(app).polling.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut tick = 0u32;
        let mut look_again: Vec<u32> = Vec::new();
        let mut rest = Rest::default();
        loop {
            rest.take(POLL);
            let dock = state(&app);
            if app.get_webview_window(DOCK_LABEL).is_none() || dock.closing.load(Ordering::SeqCst) {
                break;
            }
            tick = tick.wrapping_add(1);
            #[cfg(windows)]
            {
                if shellhook::place_changed() {
                    restart(&app);
                    continue;
                }
                if shellhook::changed() {
                    look_again = vec![tick.wrapping_add(2), tick.wrapping_add(8)];
                }
            }
            // There was no taskbar yet when the dock came, or nothing could be noted: once more.
            #[cfg(windows)]
            if tick % POLL_EVERY == 0 {
                let waits = {
                    let inner = dock.lock();
                    inner.mode == DockMode::Replace && !inner.taskbar_hidden
                };
                if waits && !dock.peeking.load(Ordering::SeqCst) && taskbar::tray().is_some() {
                    take_taskbar_place(&app, dock.generation.load(Ordering::SeqCst));
                }
            }
            let soon = look_again.first() == Some(&tick);
            if soon {
                look_again.remove(0);
            }
            // The clipboard widget: what was copied, a text or a picture (a counter tells whether
            // anything was); pinned texts kept from before come back once. Without the widget,
            // what it kept goes.
            #[cfg(windows)]
            if dock.lock().prefs.widgets.iter().any(|w| w.kind == "clipboard") {
                clipboard::restore(&app);
                if clipboard::changed() {
                    let now = crate::storage::now_millis() as u64;
                    match clipboard::read() {
                        Some(clipboard::Content::Text(text)) => {
                            if clipboard::add(&text, now) {
                                let _ = app.emit_to(DOCK_LABEL, EVENT_CLIPBOARD, clipboard::state());
                            }
                        }
                        // A picture is made small away from the poll (a big one takes a moment).
                        Some(clipboard::Content::Picture { format, bytes }) => {
                            let app = app.clone();
                            std::thread::spawn(move || {
                                if clipboard::add_picture(format, bytes, now) {
                                    let _ = app.emit_to(DOCK_LABEL, EVENT_CLIPBOARD, clipboard::state());
                                }
                            });
                        }
                        None => {}
                    }
                }
            } else {
                clipboard::drop_kept(&app);
            }
            if tick % POLL_EVERY != 1 && !soon {
                continue;
            }
            let apps = apps_now(&app);
            let system = system::read();
            let mut inner = dock.lock();
            let apps_changed = inner.apps != apps;
            let system_changed = inner.system != system;
            inner.apps = apps.clone();
            inner.system = system.clone();
            drop(inner);
            if apps_changed {
                update_targets(&app);
                let _ = app.emit(EVENT_APPS, apps);
            }
            if system_changed {
                let _ = app.emit_to(DOCK_LABEL, EVENT_SYSTEM, system);
            }
        }
        state(&app).polling.store(false, Ordering::SeqCst);
        if app.get_webview_window(DOCK_LABEL).is_some() && !state(&app).closing.load(Ordering::SeqCst) {
            poll(&app);
        }
    });
}

/// The bar on the screen (physical px): x, y, width, height.
fn bar_on_screen((bx, by, bw, bh): (f64, f64, f64, f64), place: Place) -> (i32, i32, i32, i32) {
    let s = place.scale;
    (place.x + (bx * s).round() as i32, place.y + (by * s).round() as i32, (bw * s).round() as i32, (bh * s).round() as i32)
}

/// Where the dock's bar is on the screen right now (physical px), not its window, which reaches far
/// up the display for menus and names. None: it isn't there, or it made way.
pub fn on_screen<R: Runtime>(app: &AppHandle<R>) -> Option<(i32, i32, i32, i32)> {
    let inner = state(app).lock();
    if inner.mode == DockMode::Off || inner.tucked || inner.asleep {
        return None;
    }
    Some(bar_on_screen(inner.pill?, inner.place?))
}

/// Whether two rectangles (x, y, width, height) share any pixel.
fn overlaps(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Whether the window in front lies where the bar is: an app, a browser, NOVA's own window.
/// Not the desktop, a minimized window or the dock itself.
#[cfg(windows)]
fn window_in_front_over(bar: (i32, i32, i32, i32), dock: isize) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, IsIconic, IsWindowVisible};
    // SAFETY: queries about the window in front; every buffer is passed with its size.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || front.0 as isize == dock || !IsWindowVisible(front).as_bool() || IsIconic(front).as_bool() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(front, &mut class);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if shell_surface(&class) {
            return false;
        }
        // The visible frame, without the invisible resize borders around it.
        let mut frame = RECT::default();
        if DwmGetWindowAttribute(HWND(front.0), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), std::mem::size_of::<RECT>() as u32).is_err() {
            return false;
        }
        overlaps(bar, (frame.left, frame.top, frame.right - frame.left, frame.bottom - frame.top))
    }
}

/// Windows' own surfaces: the desktop, the taskbar, Start and its search, Alt+Tab, the tray's
/// overflow, menus and tooltips. None of them is a window the dock should make way for.
fn shell_surface(class: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Shell_InputSwitchTopLevelWindow"
            | "#32768"
            | "tooltips_class32"
    )
}

#[cfg(not(windows))]
fn window_in_front_over(_bar: (i32, i32, i32, i32), _dock: isize) -> bool {
    false
}

/// The dock's page, or the desktop's: the same widgets run there (its capability file says which
/// of the dock's commands it may call).
pub(crate) fn only_dock<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == DOCK_LABEL || crate::desktop_layer::is_label(window.label()) { Ok(()) } else { Err("Das geht nur im Dock".into()) }
}

/// What the dock's page needs to draw itself.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockBoot {
    prefs: DockPrefs,
    apps: Vec<DockAppView>,
    mode: DockMode,
    system: system::DockSystem,
    tucked: bool,
    /// Started for its edit mode (the studio's "Am Dock bearbeiten").
    editing: bool,
}

/// The dock's page is up: what it needs; it shows itself once the bar is drawn (`dock_bounds`).
#[tauri::command]
pub async fn dock_ready<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<DockBoot> {
    only_dock(&window)?;
    let handle = app.clone();
    let (apps, system) = tauri::async_runtime::spawn_blocking(move || (apps_now(&handle), system::read())).await.map_err(|e| e.to_string())?;
    let mut inner = state(&app).lock();
    inner.apps = apps.clone();
    inner.system = system.clone();
    let editing = std::mem::take(&mut inner.edit_pending);
    Ok(DockBoot { prefs: inner.prefs.clone(), apps, mode: inner.mode, system, tucked: inner.tucked, editing })
}

/// An app's icon in the dock's window (page px).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct IconBox {
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Tells the shell hook where each app's icon is on the screen, so its windows minimize into
/// it and come out of it again.
fn update_targets<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(windows)]
    {
        let inner = state(app).lock();
        let Some(place) = inner.place.filter(|_| inner.mode == DockMode::Replace) else { return };
        let s = place.scale;
        let targets = inner
            .icons
            .iter()
            .filter_map(|icon| {
                let program = inner.apps.iter().find(|a| a.id == icon.id)?.program.clone()?;
                let (left, top) = (place.x + (icon.x * s).round() as i32, place.y + (icon.y * s).round() as i32);
                Some((program, windows::Win32::Foundation::RECT { left, top, right: left + (icon.width * s).round() as i32, bottom: top + (icon.height * s).round() as i32 }))
            })
            .collect();
        drop(inner);
        shellhook::set_targets(targets);
    }
    let _ = app;
}

/// Where the bar is in the dock's window (page px), each app's icon, and whether something on it
/// must go on unseen (`rings`); the first time, the dock appears.
#[tauri::command]
pub async fn dock_bounds<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, x: f64, y: f64, width: f64, height: f64, icons: Option<Vec<IconBox>>, reach: Option<f64>, rings: Option<bool>) -> CommandResult<()> {
    only_dock(&window)?;
    // A page that was just closed may still say where its bar was: only the dock there now counts.
    let caller = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    if caller != state(&app).lock().hwnd {
        return Ok(());
    }
    let icons = icons.unwrap_or_default();
    let reach = reach.filter(|r| r.is_finite()).unwrap_or(REACH).clamp(0.0, HEADROOM);
    if ![x, y, width, height].iter().chain(icons.iter().flat_map(|i| [&i.x, &i.y, &i.width, &i.height])).all(|v| v.is_finite()) {
        return Err("Ungültige Größe".into());
    }
    let rings = rings.unwrap_or(false);
    let (first, late, turned) = {
        let mut inner = state(&app).lock();
        let first = inner.pill.is_none();
        inner.pill = Some((x, y, width, height));
        inner.icons = icons;
        inner.reach = reach;
        let turned = std::mem::replace(&mut inner.rings, rings) != rings;
        (first, first && !inner.broken && inner.mode == DockMode::Preview && inner.prefs.enabled && inner.preview_until.is_none(), turned)
    };
    if turned {
        rest_page(&app, &window);
    }
    if late {
        // The bar did come, after the taskbar had been given back for it (`expect_bar`): once more.
        std::thread::spawn(move || apply(&app));
        return Ok(());
    }
    update_targets(&app);
    if first && !fullscreen_on_main_display() {
        show_when_revealed(&app, &window);
    }
    if first {
        crate::reveal::ready(crate::reveal::DOCK);
    }
    Ok(())
}

/// A click on an app: an open one comes to the front (or goes down when it is in front),
/// one that isn't open starts.
#[tauri::command]
pub async fn dock_launch<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let own = own_pins(&app);
        if apps::is_self(own.as_deref(), &id) {
            launch_self(&app);
            return Ok(());
        }
        apps::launch(own.as_deref(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Start: Windows' Start menu, as the taskbar's own button opens it.
#[tauri::command]
pub async fn dock_start<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<()> {
    only_dock(&window)?;
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SC_TASKLIST, WM_SYSCOMMAND};
        if let Some(tray) = taskbar::tray() {
            // SAFETY: a system command to the shell's taskbar window.
            let _ = unsafe { PostMessageW(Some(tray), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0)) };
        }
    }
    Ok(())
}

/// "Suchen": Windows' own search (apps, files, settings, the web), as Windows+S opens it.
#[tauri::command]
pub async fn dock_search<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<()> {
    only_dock(&window)?;
    #[cfg(windows)]
    {
        /// The Windows key and S.
        const WINDOWS_KEY: u16 = 0x5B;
        const S: u16 = 0x53;
        crate::agent::pc::press_combo(&crate::agent::pc::Combo { modifiers: vec![WINDOWS_KEY], key: S, extended: false })?;
    }
    Ok(())
}

/// The widgets in the dock, as the studio or the dock's own edit mode arranged them. What a
/// removed widget kept waits for it, or for the next one of its kind (see kept.rs).
#[tauri::command]
pub async fn dock_widgets_set<R: Runtime>(app: AppHandle<R>, widgets: Vec<DockWidget>) -> CommandResult<DockPrefs> {
    let db = app.state::<Database>();
    let _write = state(&app).prefs_write.lock().unwrap_or_else(|p| p.into_inner());
    let mut prefs = load_prefs(&db);
    let widgets = sanitized_widgets(widgets);
    let before = kinds_of(&prefs.widgets);
    prefs.widgets = widgets;
    save_prefs(&app, &prefs)?;
    crate::desktop_layer::dock_widgets_changed(&app, &before, &kinds_of(&prefs.widgets));
    // The poll loop reads these: no clipboard widget in them, it no longer restores anything.
    state(&app).lock().prefs = prefs.clone();
    // No clipboard widget: nothing copied is kept anymore, in memory or in the database (now,
    // not only by the poll loop: the dock may be off).
    if !prefs.widgets.iter().any(|w| w.kind == "clipboard") {
        clipboard::forget();
        clipboard::drop_kept(&app);
    }
    let _ = app.emit(EVENT_PREFS, &prefs);
    crate::desktop_layer::tell(&app);
    Ok(prefs)
}

/// Each widget's kind and id.
fn kinds_of(widgets: &[DockWidget]) -> Vec<(String, String)> {
    widgets.iter().map(|w| (w.kind.clone(), w.id.clone())).collect()
}

/// What the desktop layer asks of the dock: its widgets (kind, id), whether it is there to run
/// them, and the edge its bar is at with its thickness (logical px) while it stands in for the
/// taskbar.
pub(crate) struct ForDesktop {
    pub widgets: Vec<(String, String)>,
    pub runs: bool,
    pub bar: Option<(DockPosition, f64)>,
    pub material: DockMaterial,
}

pub(crate) fn for_desktop<R: Runtime>(app: &AppHandle<R>) -> ForDesktop {
    let inner = state(app).lock();
    ForDesktop {
        widgets: kinds_of(&inner.prefs.widgets),
        runs: inner.mode != DockMode::Off,
        bar: (inner.mode == DockMode::Replace).then(|| (inner.prefs.look.position, inner.prefs.look.thickness())),
        material: inner.prefs.look.material,
    }
}

/// The PC's corner and the open apps as the dock's widgets know them, for the same widgets on
/// the desktop while the dock itself may be off (blocking).
#[derive(Debug, Clone, Serialize)]
pub struct PcView {
    system: system::DockSystem,
    apps: Vec<DockAppView>,
}

pub(crate) fn pc_view<R: Runtime>(app: &AppHandle<R>, apps: bool) -> PcView {
    PcView { system: system::read(), apps: if apps { apps_now(app) } else { Vec::new() } }
}

pub(crate) fn widget_data_key(id: &str) -> String {
    format!("nova.dock.widget.{id}")
}

/// What a widget keeps, as the window `from` just wrote it.
#[derive(Debug, Clone, Serialize)]
struct WidgetDataChanged {
    id: String,
    value: String,
    from: String,
}

/// The widgets changed, in the dock or on the desktop: under which id each kind keeps its content
/// (see kept.rs), before and after. What turned up under another id, every window hears.
pub(crate) fn content_follows<R: Runtime>(app: &AppHandle<R>, before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) {
    match app.state::<Database>().with(|conn| kept::changed(conn, before, after, crate::storage::now_millis())) {
        Ok(moved) => {
            for (id, value) in moved {
                let _ = app.emit(EVENT_WIDGET_DATA, WidgetDataChanged { id, value, from: String::new() });
            }
        }
        // Nothing was moved or deleted then.
        Err(error) => eprintln!("[NOVA] What the widgets keep didn't move along: {error}"),
    }
}

/// What a widget keeps (a note's text, a timer's state): read with `value` None, else written.
/// The same widget may be in the dock and on the desktop: what one writes, the others hear.
#[tauri::command]
pub async fn dock_widget_data<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, value: Option<String>) -> CommandResult<Option<String>> {
    if !crate::storage::is_identifier(&id, 40) {
        return Err("Dieses Widget gibt es nicht".into());
    }
    let db = app.state::<Database>();
    match value {
        Some(value) if value.len() > MOST_WIDGET_DATA => Err("Zu viel für ein Widget".into()),
        Some(value) => {
            db.with(|conn| crate::storage::kv_set(conn, &widget_data_key(&id), &value))?;
            let _ = app.emit(EVENT_WIDGET_DATA, WidgetDataChanged { id, value, from: window.label().to_string() });
            Ok(None)
        }
        None => db.with(|conn| crate::storage::kv_get(conn, &widget_data_key(&id))),
    }
}

/// Typing in a widget (a note, the calculator): the dock takes the keyboard while asked, and
/// gives it back to the window that had it. Otherwise it never takes the keyboard.
#[tauri::command]
pub async fn dock_keyboard<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, on: bool, back: Option<bool>) -> CommandResult<()> {
    only_dock(&window)?;
    // "back" false: the dock just started an app or opened a file; that one gets the keyboard.
    let back = back.unwrap_or(true);
    #[cfg(windows)]
    keyboard(&app, &window, on, back);
    let _ = (&app, on, back);
    Ok(())
}

/// The dock's own search: apps, files, settings (see find.rs).
#[tauri::command]
pub async fn dock_find<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, query: String) -> CommandResult<find::Findings> {
    only_dock(&window)?;
    if query.chars().count() > 200 {
        return Err("Das ist zu lang für die Suche.".into());
    }
    tauri::async_runtime::spawn_blocking(move || find::find(&app, &query)).await.map_err(|e| e.to_string())
}

/// Opens what the dock's search found, by the id it gave.
#[tauri::command]
pub async fn dock_find_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, kind: String, id: String) -> CommandResult<()> {
    only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || find::open(&app, &kind, &id)).await.map_err(|e| e.to_string())?
}

/// Whether someone is at the PC (the screen time widget counts only then): input within five
/// minutes and not locked, or a game or video fullscreen in front (watched without touching).
#[tauri::command]
pub async fn dock_present<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<bool> {
    only_dock(&window)?;
    #[cfg(windows)]
    return Ok(!crate::wake::mic::session_locked() && (crate::wake::mic::input_idle_ms() < 5 * 60_000 || crate::assistant::fullscreen_in_front()));
    #[cfg(not(windows))]
    Ok(true)
}

/// A widget has something to say (a timer is done, a birthday today): on the Island when it is
/// on, else as a Windows notification. Short texts only.
#[tauri::command]
pub async fn dock_alert<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, title: String, text: String) -> CommandResult<()> {
    only_dock(&window)?;
    let title: String = title.chars().take(60).collect();
    let text: String = text.chars().take(160).collect();
    if !crate::island::dock_notice(&app, &title, &text) {
        crate::assistant::notify(&app, &title, &text);
    }
    Ok(())
}

/// The clipboard history (only while its widget is in the dock; in memory only, but pinned texts
/// when the user keeps them) and whether pinned texts are kept over a restart.
#[tauri::command]
pub async fn dock_clipboard<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<clipboard::Clips> {
    only_dock(&window)?;
    clipboard::restore(&app);
    Ok(clipboard::state())
}

/// Something done with the history: a text or picture back onto the clipboard, pinned, removed,
/// all cleared, or pinned texts kept over a restart ("keep-on") or not ("keep-off").
#[tauri::command]
pub async fn dock_clipboard_act<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, action: String, id: Option<u64>) -> CommandResult<clipboard::Clips> {
    only_dock(&window)?;
    clipboard::restore(&app);
    match (action.as_str(), id) {
        ("use", Some(id)) => {
            if clipboard::is_picture(id) {
                let (format, bytes) = clipboard::picture_of(id).ok_or("Von diesem Bild ist nur die Vorschau geblieben.")?;
                tauri::async_runtime::spawn_blocking(move || clipboard::write_picture(format, &bytes)).await.map_err(|e| e.to_string())??;
            } else {
                let text = clipboard::text_of(id).ok_or("Das ist nicht mehr da.")?;
                tauri::async_runtime::spawn_blocking(move || crate::agent::everyday::write_clipboard(&text)).await.map_err(|e| e.to_string())??;
            }
            // Put there by the dock itself: not new, but to the top.
            clipboard::mark_seen();
            clipboard::to_top(id, crate::storage::now_millis() as u64);
        }
        ("pin", Some(id)) => clipboard::pin(id, true),
        ("unpin", Some(id)) => clipboard::pin(id, false),
        ("remove", Some(id)) => clipboard::remove(id),
        ("clear", _) => clipboard::clear(),
        ("keep-on", _) => clipboard::set_keep(true),
        ("keep-off", _) => clipboard::set_keep(false),
        _ => return Err("Unbekannt".into()),
    }
    if action != "use" {
        clipboard::save(&app);
    }
    let all = clipboard::state();
    let _ = app.emit_to(DOCK_LABEL, EVENT_CLIPBOARD, all.clone());
    Ok(all)
}

/// One of Windows' own tools (the "Werkzeuge" widget): a fixed list, nothing else.
#[tauri::command]
pub async fn dock_tool<R: Runtime>(window: WebviewWindow<R>, tool: String) -> CommandResult<()> {
    only_dock(&window)?;
    let program = match tool.as_str() {
        "screenshot" => "ms-screenclip:",
        "taskmgr" => "taskmgr.exe",
        "explorer" => "explorer.exe",
        "settings" => "ms-settings:",
        "notepad" => "notepad.exe",
        "terminal" => "wt.exe",
        "calculator" => "calc.exe",
        "snipping" => "ms-screensketch:",
        _ => return Err("Unbekanntes Werkzeug".into()),
    };
    tauri::async_runtime::spawn_blocking(move || crate::shell::run_program(program, "")).await.map_err(|e| e.to_string())?
}

#[cfg(windows)]
fn keyboard<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>, on: bool, back: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};
    let own = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    // SAFETY: only asks which window is in front, and puts a window that still exists there.
    let turn = state(app).keyboard_turn.fetch_add(1, Ordering::SeqCst) + 1;
    unsafe {
        if on {
            let front = GetForegroundWindow().0 as isize;
            if front != own && front != 0 {
                state(app).lock().keyboard_from = front;
            }
            let _ = window.set_focusable(true);
            let _ = window.set_focus();
        } else {
            let _ = window.set_focusable(false);
            let from = std::mem::take(&mut state(app).lock().keyboard_from);
            let from = if back { from } else { 0 };
            if from != 0 && GetForegroundWindow().0 as isize == own && IsWindow(Some(HWND(from as *mut _))).as_bool() {
                let _ = SetForegroundWindow(HWND(from as *mut _));
            }
            // The focus asked for just before may arrive only now: looked at once more, a moment
            // later, unless the keyboard was asked for again meanwhile.
            if from != 0 {
                let app = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    if state(&app).keyboard_turn.load(Ordering::SeqCst) != turn {
                        return;
                    }
                    // (Inside the unsafe block above: only asks which window is in front, and puts one that still exists there.)
                    if GetForegroundWindow().0 as isize == own && IsWindow(Some(HWND(from as *mut _))).as_bool() {
                        let _ = SetForegroundWindow(HWND(from as *mut _));
                    }
                });
            }
        }
    }
}

/// The dock goes while a widget had the keyboard: the window that had it before gets it back.
#[cfg(windows)]
fn give_keyboard_back<R: Runtime>(app: &AppHandle<R>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
    let from = std::mem::take(&mut state(app).lock().keyboard_from);
    state(app).keyboard_turn.fetch_add(1, Ordering::SeqCst);
    // SAFETY: puts a window that still exists in front.
    unsafe {
        if from != 0 && IsWindow(Some(HWND(from as *mut _))).as_bool() {
            let _ = SetForegroundWindow(HWND(from as *mut _));
        }
    }
}

/// The way to the tray icons: the real taskbar returns for a few seconds, then the dock.
#[tauri::command]
pub async fn dock_peek<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<()> {
    only_dock(&window)?;
    if state(&app).lock().mode != DockMode::Replace || state(&app).peeking.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    state(&app).peek_generation.store(state(&app).generation.load(Ordering::SeqCst), Ordering::SeqCst);
    std::thread::spawn(move || {
        peek(&app);
        state(&app).peeking.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[cfg(windows)]
fn peek<R: Runtime>(app: &AppHandle<R>) {
    let dock = state(app);
    let generation = {
        let _life = dock.life();
        let (hwnd, mode, hidden) = {
            let inner = dock.lock();
            (inner.hwnd, inner.mode, inner.taskbar_hidden)
        };
        if mode != DockMode::Replace || !hidden || dock.closing.load(Ordering::SeqCst) {
            return;
        }
        if let Some(window) = app.get_webview_window(DOCK_LABEL) {
            let _ = window.hide();
        }
        previews::clear();
        dock.lock().taskbar_hidden = false;
        give_taskbar_back(app, hwnd);
        dock.generation.load(Ordering::SeqCst)
    };
    std::thread::sleep(PEEK);
    let _life = dock.life();
    // Switched off, started anew or NOVA ending meanwhile: the taskbar stays as it is now.
    if dock.generation.load(Ordering::SeqCst) != generation || dock.closing.load(Ordering::SeqCst) {
        return;
    }
    let (hwnd, place, mode) = {
        let inner = dock.lock();
        (inner.hwnd, inner.place, inner.mode)
    };
    let Some(place) = place else { return };
    if mode != DockMode::Replace || hwnd == 0 {
        return;
    }
    hide_taskbar_locked(app, hwnd, place);
    if let Some(window) = app.get_webview_window(DOCK_LABEL) {
        let _ = window.set_position(tauri::PhysicalPosition::new(place.x, place.y));
        if !fullscreen_on_main_display() {
            show_quietly(&window);
        }
    }
}

#[cfg(not(windows))]
fn peek<R: Runtime>(_app: &AppHandle<R>) {}

/// Design Studio's "Auf dem Desktop zeigen": the dock for a few seconds above the taskbar,
/// which stays as it is. Nothing to do while the dock has the taskbar's place anyway.
#[tauri::command]
pub async fn dock_preview<R: Runtime>(app: AppHandle<R>, seconds: u64) -> CommandResult<DockMode> {
    let until = Instant::now() + Duration::from_secs(seconds.clamp(3, MOST_PREVIEW_SECONDS));
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _life = state(&handle).life();
        let mode = state(&handle).lock().mode;
        match mode {
            DockMode::Replace => {}
            DockMode::Preview => state(&handle).lock().preview_until = Some(until),
            DockMode::Off => {
                start_locked(&handle, DockMode::Preview);
                state(&handle).lock().preview_until = Some(until);
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(state(&app).lock().mode)
}

/// "Am Dock bearbeiten" (Design Studio): the dock's edit mode for its widgets. A dock that is off
/// shows for a while above the taskbar for it (the taskbar stays), its edit mode open.
#[tauri::command]
pub async fn dock_edit<R: Runtime>(app: AppHandle<R>, on: bool) -> CommandResult<DockMode> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _life = state(&handle).life();
        let mode = state(&handle).lock().mode;
        match mode {
            DockMode::Off if on => {
                state(&handle).lock().edit_pending = true;
                start_locked(&handle, DockMode::Preview);
                let mut inner = state(&handle).lock();
                if inner.mode == DockMode::Preview {
                    inner.preview_until = Some(Instant::now() + EDIT_PREVIEW);
                } else {
                    inner.edit_pending = false;
                }
            }
            DockMode::Off => {}
            _ => {
                if mode == DockMode::Preview && on {
                    state(&handle).lock().preview_until = Some(Instant::now() + EDIT_PREVIEW);
                }
                let _ = handle.emit_to(DOCK_LABEL, EVENT_EDIT, on);
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(state(&app).lock().mode)
}

/// Where the dock is now (Design Studio).
#[tauri::command]
pub async fn dock_mode<R: Runtime>(app: AppHandle<R>) -> CommandResult<DockMode> {
    Ok(state(&app).lock().mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_ones_the_page_knows() {
        let page: serde_json::Value = serde_json::from_str(include_str!("../../src/features/dock/default-prefs.json")).unwrap();
        assert_eq!(serde_json::to_value(DockPrefs::default()).unwrap(), page);
        assert_eq!(DockPrefs::default().sanitized(), DockPrefs::default());
    }

    #[test]
    fn sits_along_its_edge_in_the_taskbars_place_or_beside_it() {
        // 1920 x 1080 at 100 %, the taskbar's 48 px taken from the work area.
        let work = (0, 0, 1920, 1032);
        let replace = place_for((0, 0, 1920, 1080), work, 1.0, true, DockPosition::Bottom);
        assert_eq!((replace.x, replace.y, replace.width, replace.height), (0, 1080 - 560, 1920, 560));
        let preview = place_for((0, 0, 1920, 1080), work, 1.0, false, DockPosition::Bottom);
        assert_eq!(preview.y + preview.height, 1032);
        // At 150 %, everything grows with the display.
        let large = place_for((0, 0, 2880, 1620), (0, 0, 2880, 1548), 1.5, true, DockPosition::Bottom);
        assert_eq!((large.height, large.y), (840, 1620 - 840));
        // At the sides: the whole height, the taskbar's place included (or not, shown for a moment).
        let left = place_for((0, 0, 1920, 1080), work, 1.0, true, DockPosition::Left);
        assert_eq!((left.x, left.y, left.width, left.height), (0, 0, 560, 1080));
        let right = place_for((0, 0, 1920, 1080), work, 1.0, false, DockPosition::Right);
        assert_eq!((right.x, right.y, right.width, right.height), (1920 - 560, 0, 560, 1032));
        // The pointer against the edge.
        assert!(at_edge(left, (0, 500), 2) && !at_edge(left, (5, 500), 2));
        assert!(at_edge(right, (1919, 500), 2) && !at_edge(right, (1900, 500), 2));
        assert!(at_edge(replace, (960, 1079), 2) && !at_edge(replace, (960, 1070), 2));
        // Not on a display beyond the edge (one to the left has negative x), nor below.
        assert!(!at_edge(left, (-5, 500), 2) && !at_edge(left, (-1, 500), 6));
        assert!(!at_edge(replace, (960, 1085), 2));
        assert!(at_edge(left, (4, 500), 6), "a wider band where a display lies beyond");
    }

    #[test]
    fn keeps_only_widgets_it_can_trust() {
        let widget = |id: &str, kind: &str| DockWidget { id: id.into(), kind: kind.into(), ..DockWidget::default() };
        let mut big = widget("big", "note");
        big.config = serde_json::json!({ "text": "x".repeat(5000) });
        let mut odd = widget("odd", "timer");
        odd.config = serde_json::json!([1, 2]);
        odd.index = 900;
        let kept = sanitized_widgets(vec![widget("a", "cpu"), widget("a", "cpu"), widget("../x", "clock"), widget("b", "Bad Kind"), big, odd, widget("again", "cpu")]);
        assert_eq!(kept.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["a", "big", "odd"], "each widget once, by id and by kind");
        assert_eq!(kept[1].config, serde_json::json!({}), "too much to keep in the prefs");
        assert_eq!((kept[2].config.clone(), kept[2].index), (serde_json::json!({}), 64));
        let many = (0..40).map(|n| widget(&format!("w{n}"), &format!("kind-{n}"))).collect();
        assert_eq!(sanitized_widgets(many).len(), MOST_WIDGETS);
        // Older prefs without widgets still read.
        let old: DockPrefs = serde_json::from_str(r#"{"enabled":false,"hide":"never"}"#).unwrap();
        assert!(old.widgets.is_empty());
    }

    #[test]
    fn keeps_as_much_screen_as_its_look_needs() {
        // Names under the icons make a row thicker, not a column (they sit inside it there).
        let row = DockLook { labels: true, ..DockLook::default() };
        let column = DockLook { labels: true, position: DockPosition::Left, ..DockLook::default() };
        assert_eq!(row.thickness() - DockLook::default().thickness(), 14.0);
        assert_eq!(column.thickness(), DockLook::default().thickness());
        let look = DockLook::default();
        assert_eq!(look.thickness(), 68.0, "the lab's 68 px for the default look");
        let big = DockLook { icon_size: 56, padding: 16, labels: true, gap: 32, ..DockLook::default() };
        assert_eq!(big.thickness(), THICKEST.min(f64::from(56 + 32 + 14 + 32 + 4)));
        let edge = DockLook { form: DockForm::Edge, ..DockLook::default() };
        assert_eq!(edge.thickness(), 60.0, "no gap on the edge");
    }

    #[test]
    fn gets_out_of_the_way_while_nova_clicks_and_comes_back_whatever_happens() {
        let place = place_for((0, 0, 1920, 1080), (0, 0, 1920, 1080), 1.0, true, DockPosition::Bottom);
        let (icon, canvas) = ((960, 1040), (960, 700));
        assert!(!shows_at(icon), "no dock");
        now_on_screen(Some(OnScreen { hwnd: 0, pill: (560.0, 480.0, 800.0, 68.0), reach: REACH, place }));
        // The window reaches up there, but there is nothing of it to see.
        assert!(canvas.1 > place.y && shows_at(icon) && !shows_at(canvas));
        assert!(may_wake(false), "the user's own pointer");
        // An errand waits for the dock that just took the mouse, and it doesn't take it again.
        let watcher = std::thread::spawn(|| {
            while !gives_way() {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(30));
            AWAKE.store(false, Ordering::SeqCst);
        });
        let errand = step_aside();
        errand.wait();
        assert!(!AWAKE.load(Ordering::SeqCst) || crate::control::input::stopped());
        watcher.join().unwrap();
        assert!(!may_wake(false) && !AWAKE.load(Ordering::SeqCst));
        assert!(may_wake(true), "unless the user took the mouse back");
        AWAKE.store(false, Ordering::SeqCst);
        // One errand in another, and one that fails.
        drop(step_aside());
        assert!(gives_way());
        drop(errand);
        assert!(!gives_way());
        let failed = std::panic::catch_unwind(|| {
            let _errand = step_aside();
            panic!("on purpose");
        });
        assert!(failed.is_err() && !gives_way() && may_wake(false));
        AWAKE.store(false, Ordering::SeqCst);
        now_on_screen(None);
    }

    #[test]
    fn takes_the_pointer_only_over_the_bar_and_keeps_it_while_icons_grow() {
        let place = place_for((0, 0, 1920, 1080), (0, 0, 1920, 1032), 1.0, true, DockPosition::Bottom);
        // The bar: 600 px wide, 56 px tall, at the bottom of the window.
        let bar = (660.0, 446.0, 600.0, 56.0);
        let on = (place.x + 900, place.y + 466);
        assert!(over_bar(bar, REACH, place, false, on));
        assert!(!over_bar(bar, REACH, place, false, (place.x + 100, place.y + 466)), "beside it");
        let above = (place.x + 900, place.y + 426);
        assert!(!over_bar(bar, REACH, place, false, above), "above it, before");
        assert!(over_bar(bar, REACH, place, true, above), "above it, once inside: a grown icon");
        // Big icons that grow a lot reach higher: the page says how far.
        let high = (place.x + 900, place.y + 446 - 60);
        // At the left edge it grows to the right.
        let left = place_for((0, 0, 1920, 1080), (0, 0, 1920, 1080), 1.0, true, DockPosition::Left);
        let column = (8.0, 300.0, 56.0, 480.0);
        assert!(over_bar(column, REACH, left, false, (30, 500)));
        assert!(!over_bar(column, REACH, left, false, (90, 500)));
        assert!(over_bar(column, 70.0, left, true, (120, 500)));
        // Not on the display to the left of it (negative x), even right beside the edge.
        let edge_column = (0.0, 300.0, 56.0, 480.0);
        assert!(over_bar(edge_column, REACH, left, false, (0, 500)));
        assert!(!over_bar(edge_column, REACH, left, false, (-3, 500)));
        assert!(!over_bar(bar, REACH, place, true, high));
        assert!(over_bar(bar, 70.0, place, true, high));
    }

    #[test]
    fn makes_way_only_for_a_window_where_the_bar_is() {
        let place = place_for((0, 0, 1920, 1080), (0, 0, 1920, 1080), 1.0, true, DockPosition::Bottom);
        let bar = bar_on_screen((660.0, 446.0, 600.0, 56.0), place);
        assert_eq!(bar, (660, 1080 - 560 + 446, 600, 56));
        // A maximized window covers it; one in the upper half, or beside it, doesn't.
        assert!(overlaps(bar, (0, 0, 1920, 1080)));
        assert!(!overlaps(bar, (200, 100, 800, 500)));
        assert!(!overlaps(bar, (0, 600, 600, 480)), "left of the bar");
        assert!(overlaps(bar, (0, 600, 700, 480)), "reaching under its left end");
    }

    #[test]
    fn keeps_the_look_within_what_the_dock_can_show() {
        let wild = DockPrefs { enabled: true, look: DockLook { icon_size: 300, magnify: 500, radius: 0, spacing: 99, tint: "red".into(), opacity: 3, reach: 99, gap: 99, padding: 0, tint_strength: 0, ..DockLook::default() }, ..DockPrefs::default() }.sanitized();
        assert_eq!((wild.look.icon_size, wild.look.magnify, wild.look.radius, wild.look.spacing), (56, 80, 6, 14));
        assert_eq!((wild.look.tint.as_str(), wild.look.opacity, wild.look.reach, wild.look.gap, wild.look.padding, wild.look.tint_strength), ("", 40, 40, 32, 4, 5));
        let tinted = DockLook { tint: "#3A7BFF".into(), ..DockLook::default() }.sanitized();
        assert_eq!(tinted.tint, "#3A7BFF");
        // Older or partial preferences fill in from the defaults.
        let partial: DockPrefs = serde_json::from_str(r#"{"look":{"material":"black","form":"edge"}}"#).unwrap();
        assert_eq!((partial.enabled, partial.look.material, partial.look.form, partial.look.icon_size, partial.hide, partial.look.start_icon), (false, DockMaterial::Black, DockForm::Edge, 40, DockHide::Never, StartIcon::Nova));
        assert!(partial.look.status);
    }
}
