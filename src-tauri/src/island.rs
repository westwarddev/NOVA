//! Nova Island (1.12): a small, growing pill at the top of the screen for music, the
//! phone's notifications and calls, NOVA AI and, if wanted, the PC's load.
//! See docs/island/PLAN.md.
//!
//! The window has one fixed size, room for the largest pill at the largest size setting,
//! and never moves while the pill grows or shrinks inside it (resizing and moving a
//! window mid-animation made the pill jump for a frame). A change of look (Island
//! Studio) therefore never touches the window either; only the anchor, the offset and
//! the monitor move it. It ignores the mouse except while the pointer is over the
//! pill (`watch_pointer`), so the transparent rest never swallows clicks meant for the
//! desktop below. The page reports the pill's size with `island_resize`. Rust places
//! the window at the top of the chosen monitor's work area, from that monitor's scale.
//!
//! SECURITY: the island page gets media, system and its own commands only. What the
//! phone forwards (notifications, calls) is shown and forgotten; with "hide previews"
//! the text is removed here, before it reaches any webview.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::assistant::{Rect, Screen};
use crate::companion::protocol::{self, CallAction, CallState, PcMessage};
use crate::storage::Database;

mod prefs;
pub use prefs::{IslandAnchor, IslandPrefs, PreviewScene};

type CommandResult<T> = Result<T, String>;

pub const ISLAND_LABEL: &str = "island";
/// The window's title; `control::may_click` knows the island by it.
pub const TITLE: &str = "Nova Island";
const PREFS_KEY: &str = "nova.island";
const EVENT_PREFS: &str = "island://prefs";
const EVENT_PHONE: &str = "island://phone";
const EVENT_LEVEL: &str = "island://level";
/// → island: the pointer entered (`true`) or left the pill. The page can't tell by
/// itself: while the pointer is elsewhere, the window doesn't get mouse events at all.
const EVENT_HOVER: &str = "island://hover";
/// → island: play this scene from Island Studio for a moment (`null` ends it).
const EVENT_PREVIEW: &str = "island://preview";
/// → island: a maximized or edge-docked window lies under the island hanging from the edge
/// (it may slide in), or no longer.
const EVENT_COVERED: &str = "island://covered";
/// How many pointer ticks between two looks at the window in front (about 4 a second).
const COVER_EVERY: u32 = 5;
/// How often the pointer is compared with the pill (a cheap cursor query).
const POINTER_TICK: Duration = Duration::from_millis(50);
/// Transparent room around the pill for its shadow (logical px). The panel opens below it.
pub const PAD: f64 = 10.0;
/// Gap between the pill and the top of the work area (logical px).
const TOP_GAP: f64 = 6.0;
/// Gap to the screen's side for the left and right anchors (logical px).
const SIDE_GAP: f64 = 24.0;
/// What the page may ask for (logical px, pill only, before the size setting). The
/// largest is `MAX_PILL` in src/features/island/priority.ts.
const MIN_W: f64 = 40.0;
const MAX_W: f64 = 460.0;
const MIN_H: f64 = 22.0;
const MAX_H: f64 = 416.0;
/// The audio meter's pace: smooth enough for bars, cheap enough to forget.
const METER_TICK: Duration = Duration::from_millis(70);

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

pub fn load_prefs(db: &Database) -> IslandPrefs {
    stay_off_until_asked(db);
    db.with(|conn| crate::storage::kv_get(conn, PREFS_KEY))
        .ok()
        .flatten()
        .and_then(|raw| prefs::parse(&raw))
        .unwrap_or_default()
}

/// On a PC where NOVA starts for the very first time nothing of it appears on the desktop by
/// itself: the setup offers the island, and it stays off until it is switched on. Whoever ran
/// NOVA before has settings, and keeps the island as it was, also without ever having set it.
fn stay_off_until_asked(db: &Database) {
    let Ok(off) = serde_json::to_string(&IslandPrefs { enabled: false, ..IslandPrefs::default() }) else { return };
    let _ = db.with(|conn| {
        if crate::storage::kv_get(conn, "nova.settings")?.is_some() || crate::storage::kv_get(conn, PREFS_KEY)?.is_some() {
            return Ok(());
        }
        crate::storage::kv_set(conn, PREFS_KEY, &off)
    });
}

fn save_prefs<R: Runtime>(app: &AppHandle<R>, prefs: &IslandPrefs) -> CommandResult<()> {
    let json = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|conn| crate::storage::kv_set(conn, PREFS_KEY, &json))
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// A call the island shows; `device_id` stays here and never reaches the page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCallView {
    pub call_id: String,
    pub state: CallState,
    pub name: Option<String>,
    pub number: Option<String>,
    pub photo: Option<String>,
    pub can_answer: bool,
    pub can_decline: bool,
    #[serde(skip)]
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneNotice {
    pub notif_id: String,
    pub app: String,
    pub app_name: String,
    pub title: String,
    pub text: String,
    /// From the phone: base64 PNG/WebP. To the island: a `data:image/png|webp;base64,` URL, or `None`.
    pub icon: Option<String>,
    pub posted: u64,
}

#[derive(Default)]
struct Inner {
    prefs: IslandPrefs,
    /// Pill size the page asked for (logical px, before the size setting).
    size: (f64, f64),
    /// Where NOVA last put the window; a move to anywhere else came from Windows.
    placed_at: Option<PhysicalPosition<i32>>,
    /// The window's rectangle and its monitor's scale, as NOVA placed it.
    window: Option<(Rect, f64)>,
    /// Calls ringing or running on a phone.
    calls: Vec<PhoneCallView>,
    loaded: bool,
    /// The window is on the screen (see `settle`).
    up: bool,
    /// A window lies under the island on the edge (see `watch_pointer`).
    covered: bool,
    /// What NOVA has to show, from its engine (`island_nova`).
    nova: NovaNeeds,
    /// Switched off, and up all the same because NOVA is showing something (`island_shown`).
    guest: bool,
    /// When the page last said so.
    guest_word: Option<Instant>,
}

/// What NOVA has for the island right now. The island is NOVA's only face: switched off, its
/// window still comes up for this, and for nothing else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct NovaNeeds {
    /// NOVA listens, thinks, answers, has a problem or asks.
    shows: bool,
    /// NOVA waits for the user's yes.
    asks: bool,
}

impl Inner {
    /// The island may be on the screen: switched on, or NOVA needs it for a moment.
    fn stands(&self) -> bool {
        self.prefs.enabled || self.guest
    }

    /// Switched off, the window stays up for as long as NOVA has something to show or NOVA Live
    /// (`live`) is on: nobody's microphone is open without a sign of it on the screen.
    fn stay_for_nova(&mut self, live: bool) {
        self.guest = !self.prefs.enabled && (self.nova.shows || live);
    }

    /// Something waits for an answer: a ringing call, or a step NOVA may not do unasked. A
    /// fullscreen app doesn't hide that.
    fn urgent(&self) -> bool {
        self.nova.asks || (self.prefs.enabled && self.calls.iter().any(|c| c.state == CallState::Ringing))
    }
}

/// Whether the window belongs on the screen. `covered`: a fullscreen app is in front and the
/// island should keep out of its way.
fn belongs(stands: bool, urgent: bool, covered: bool) -> bool {
    stands && (urgent || !covered)
}

#[derive(Default)]
pub struct IslandState {
    inner: Mutex<Inner>,
    creating: AtomicBool,
    watching_fullscreen: AtomicBool,
    /// One decision about showing or hiding at a time (`settle`).
    settling: Mutex<()>,
    seeing_off: AtomicBool,
    meter_on: AtomicBool,
    meter_running: AtomicBool,
    watching_pointer: AtomicBool,
}

impl IslandState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn state<R: Runtime>(app: &AppHandle<R>) -> &IslandState {
    app.state::<IslandState>().inner()
}

pub fn prefs<R: Runtime>(app: &AppHandle<R>) -> IslandPrefs {
    state(app).lock().prefs.clone()
}

pub fn enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    state(app).lock().prefs.enabled
}

// ---------------------------------------------------------------------------
// Placement
// ---------------------------------------------------------------------------

fn px(logical: f64, scale: f64) -> i32 {
    (logical * scale).round() as i32
}

/// The monitor the island belongs on: the chosen one while it is connected, else the primary one.
fn target_screen<R: Runtime>(app: &AppHandle<R>, prefs: &IslandPrefs) -> Option<Screen> {
    let monitors = app.available_monitors().ok()?;
    let chosen = prefs.monitor.as_deref().and_then(|name| monitors.iter().find(|m| m.name().is_some_and(|n| n == name)));
    let monitor = match chosen {
        Some(monitor) => Some(monitor.clone()),
        None => app.primary_monitor().ok().flatten().or_else(|| monitors.first().cloned()),
    }?;
    Some(crate::assistant::screen_of(&monitor))
}

/// Room for the largest pill at the largest size setting (logical px, pill only).
fn window_size() -> (f64, f64) {
    let most = f64::from(prefs::SCALE_MAX) / 100.0;
    (MAX_W * most, MAX_H * most)
}

/// The window's rectangle for a pill of `size` (logical px) on `screen`, shifted by
/// `offset` (logical px) from its anchor as far as the screen has room. On the `edge`, the
/// pill's top is the top of the work area: the window starts its shadow room above it.
pub fn island_rect(screen: Screen, anchor: IslandAnchor, offset: i32, (w, h): (f64, f64), edge: bool) -> Rect {
    let s = screen.scale;
    let work = screen.work;
    let (width, height) = (px(w + 2.0 * PAD, s).min(work.w), px(h + 2.0 * PAD, s).min(work.h));
    let anchored = match anchor {
        IslandAnchor::Center => work.x + (work.w - width) / 2,
        IslandAnchor::Left => work.x + px(SIDE_GAP - PAD, s).max(0),
        IslandAnchor::Right => work.x + work.w - width - px(SIDE_GAP - PAD, s).max(0),
    };
    // Never off the monitor it belongs to, however far the offset asks.
    let x = (anchored + px(f64::from(offset), s)).clamp(work.x, work.x + work.w - width);
    let y = if edge { work.y - px(PAD, s) } else { work.y + px((TOP_GAP - PAD).max(0.0), s) };
    Rect { x, y, w: width, h: height }
}

/// The pill's rectangle inside the window (physical px): `PAD` from the top, and
/// centered or at the anchor's side, like `.island-stage` in island.css.
pub fn pill_in(window: Rect, dpi: f64, anchor: IslandAnchor, (w, h): (f64, f64)) -> Rect {
    let (pad, width, height) = (px(PAD, dpi), px(w, dpi).min(window.w), px(h, dpi).min(window.h));
    let x = match anchor {
        IslandAnchor::Center => window.x + (window.w - width) / 2,
        IslandAnchor::Left => window.x + pad,
        IslandAnchor::Right => window.x + window.w - pad - width,
    };
    Rect { x, y: window.y + pad, w: width, h: height }
}

/// The pill on screen right now, from the size the page last reported.
fn pill_now<R: Runtime>(app: &AppHandle<R>) -> Option<Rect> {
    let inner = state(app).lock();
    let (window, dpi) = inner.window?;
    let scale = inner.prefs.scale();
    Some(pill_in(window, dpi, inner.prefs.anchor, (inner.size.0 * scale, inner.size.1 * scale)))
}

/// Where the island is on the screen right now (physical px: x, y, width, height): its pill, not
/// the window, which is many times larger and lets everything through. None: it isn't up.
pub fn on_screen<R: Runtime>(app: &AppHandle<R>) -> Option<(i32, i32, i32, i32)> {
    if !state(app).lock().up {
        return None;
    }
    pill_now(app).map(|pill| (pill.x, pill.y, pill.w, pill.h))
}

/// Room for the largest pill; the window keeps this size whatever the pill does.
fn place<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let prefs = state(app).lock().prefs.clone();
    let Some(screen) = target_screen(app, &prefs) else { return };
    let rect = island_rect(screen, prefs.anchor, prefs.offset, window_size(), prefs.edge);
    let pos = PhysicalPosition::new(rect.x, rect.y);
    // Nothing to do while it already sits there: most changes from Island Studio are
    // looks, and those must not touch the window at all.
    if state(app).lock().window == Some((rect, screen.scale)) && window.outer_position().is_ok_and(|at| at == pos) {
        return;
    }
    {
        let mut inner = state(app).lock();
        inner.placed_at = Some(pos);
        inner.window = Some((rect, screen.scale));
    }
    // Moving first lets a DPI change between monitors happen before sizing; then pin the position again.
    let _ = window.set_position(pos);
    let _ = window.set_size(PhysicalSize::new(rect.w as u32, rect.h as u32));
    let _ = window.set_position(pos);
}

/// Windows moved the island (a monitor went away, the resolution changed): put it back.
pub fn on_moved<R: Runtime>(app: &AppHandle<R>, pos: PhysicalPosition<i32>) {
    let placed = state(app).lock().placed_at;
    if placed.is_some_and(|p| (p.x - pos.x).abs() <= 2 && (p.y - pos.y).abs() <= 2) {
        return;
    }
    if let Some(window) = app.get_webview_window(ISLAND_LABEL) {
        place(app, &window);
    }
}

/// The scale changed (moved between monitors, display settings): size it for the new scale.
pub fn on_rescaled<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    // Not inside the event handler: resizing there can re-enter it.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(ISLAND_LABEL) {
            place(&app, &window);
        }
    });
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// Created hidden; its page shows it with `island_ready`. Must not run on the main
/// thread's event handlers (WebView2 deadlocks there).
fn create<R: Runtime>(app: &AppHandle<R>) {
    if app.get_webview_window(ISLAND_LABEL).is_some() || state(app).creating.swap(true, Ordering::SeqCst) {
        return;
    }
    {
        let mut inner = state(app).lock();
        inner.size = (200.0, 36.0);
        inner.loaded = false;
        inner.up = false;
        inner.window = None;
    }
    let (width, height) = window_size();
    let built = WebviewWindowBuilder::new(app, ISLAND_LABEL, WebviewUrl::App("island.html".into()))
        .title(TITLE)
        .inner_size(width + 2.0 * PAD, height + 2.0 * PAD)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build();
    state(app).creating.store(false, Ordering::SeqCst);
    match built {
        Ok(window) => {
            crate::assistant::disable_animations(&window);
            // Clicks go through until the pointer is over the pill.
            let _ = window.set_ignore_cursor_events(true);
            place(app, &window);
            watch_pointer(app);
        }
        Err(error) => eprintln!("[NOVA] Nova Island unavailable: {error}"),
    }
}

fn destroy<R: Runtime>(app: &AppHandle<R>) {
    state(app).meter_on.store(false, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window(ISLAND_LABEL) {
        let _ = window.destroy();
    }
}

/// Startup: the island's preferences, before anything asks for them.
pub fn init<R: Runtime>(app: &AppHandle<R>, prefs: IslandPrefs) {
    state(app).lock().prefs = prefs;
}

pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let prefs = prefs(app);
    if prefs.enabled {
        create(app);
        if prefs.hide_in_fullscreen {
            watch_fullscreen(app);
        }
    }
}

/// Brings the window in line with changed preferences.
fn apply<R: Runtime>(app: &AppHandle<R>, prefs: &IslandPrefs) {
    let needed = {
        let mut inner = state(app).lock();
        // Switched off in the middle of a conversation: the window stays up until NOVA is done.
        inner.stay_for_nova(crate::nova_live::on());
        inner.guest_word = Some(Instant::now());
        if !prefs.enabled {
            inner.calls.clear();
        }
        inner.stands()
    };
    if needed {
        match app.get_webview_window(ISLAND_LABEL) {
            Some(window) => place(app, &window),
            None => create(app),
        }
        settle(app);
        if prefs.hide_in_fullscreen {
            watch_fullscreen(app);
        }
    } else {
        destroy(app);
    }
    let _ = app.emit_to(ISLAND_LABEL, EVENT_PREFS, prefs.clone());
}

/// Shows or hides the window as things are right now: the one place that decides it.
fn settle<R: Runtime>(app: &AppHandle<R>) {
    let island = state(app);
    let _one = island.settling.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(window) = app.get_webview_window(ISLAND_LABEL) else { return };
    let (loaded, up, stands, urgent, keeps_out) = {
        let inner = island.lock();
        (inner.loaded, inner.up, inner.stands(), inner.urgent(), inner.prefs.hide_in_fullscreen)
    };
    // Its page shows it for the first time (`island_ready`).
    if !loaded {
        return;
    }
    let visible = belongs(stands, urgent, stands && !urgent && keeps_out && crate::assistant::fullscreen_in_front());
    if visible == up {
        return;
    }
    island.lock().up = visible;
    if visible {
        // At NOVA's start together with the dock and the desktop (see reveal.rs); held until
        // then, only if it is still wanted.
        let (app, window) = (app.clone(), window.clone());
        crate::reveal::show(move || {
            if state(&app).lock().up {
                show_quietly(&window);
            }
        });
    } else {
        let _ = window.hide();
    }
    crate::desktop::set_page_visible(&window, visible);
}

/// Shows the window and leaves the keyboard (and a game) where it is. The window library would
/// activate it: it keeps `focused(false)` only for the moment the window is made. So Windows is
/// asked first, without activating; showing what is on the screen already does nothing more than
/// tell the library, which hides a window it believes hidden at the next change of a flag.
fn show_quietly<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        // SAFETY: NOVA's own window, alive as long as `window` is.
        let _ = unsafe { ShowWindow(windows::Win32::Foundation::HWND(hwnd.0 as _), SW_SHOWNOACTIVATE) };
    }
    let _ = window.show();
}

// ---------------------------------------------------------------------------
// The island as NOVA's face, also while it is switched off
// ---------------------------------------------------------------------------

/// A conversation is about to begin: with the island switched off, its window is made now,
/// hidden, so it is there when NOVA has something to show.
pub fn prepare<R: Runtime>(app: &AppHandle<R>) {
    if app.get_webview_window(ISLAND_LABEL).is_some() {
        return;
    }
    let app = app.clone();
    // Windows are created off the event handlers (WebView2 deadlocks there).
    std::thread::spawn(move || create(&app));
}

/// NOVA's engine says what there is to show.
fn nova_needs<R: Runtime>(app: &AppHandle<R>, needs: NovaNeeds) {
    let (enabled, keeps_out, was) = {
        let mut inner = state(app).lock();
        let was = std::mem::replace(&mut inner.nova, needs);
        (inner.prefs.enabled, inner.prefs.hide_in_fullscreen, was)
    };
    if was == needs {
        return;
    }
    settle(app);
    if enabled {
        return;
    }
    if needs.shows {
        prepare(app);
        if keeps_out {
            watch_fullscreen(app);
        }
    } else {
        see_off(app);
    }
}

/// The page of a switched-off island says every 10 seconds that there is still something on it
/// (a reply being read, a request being typed). Silent for this long, it is stuck.
const GUEST_SILENT: Duration = Duration::from_secs(35);

/// With the island switched off, nothing may stay on the screen once NOVA is done, also if the
/// page never says that it is.
fn see_off<R: Runtime>(app: &AppHandle<R>) {
    if state(app).seeing_off.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let mut inner = state(&app).lock();
            if inner.prefs.enabled || !inner.guest || inner.nova.shows {
                break;
            }
            if inner.guest_word.is_none_or(|word| word.elapsed() > GUEST_SILENT) {
                inner.guest = false;
                drop(inner);
                settle(&app);
                break;
            }
        }
        state(&app).seeing_off.store(false, Ordering::SeqCst);
    });
}

/// NOVA's engine is gone (put to rest, or crashed): nothing of NOVA is left to show, and a
/// window that was only up for it goes with it.
pub fn nova_gone<R: Runtime>(app: &AppHandle<R>) {
    let enabled = {
        let mut inner = state(app).lock();
        inner.nova = NovaNeeds::default();
        inner.stay_for_nova(crate::nova_live::on());
        inner.prefs.enabled
    };
    if enabled || app.get_webview_window(ISLAND_LABEL).is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Called again in the meantime: the window is needed after all.
        if !state(&app).lock().stands() {
            destroy(&app);
        }
    });
}

/// While "hide in fullscreen" is on, checks every two seconds (a cheap shell query).
/// A ringing call or a question of NOVA's shows the island anyway. Stops when the option is
/// off or the island has nothing to do on the screen.
fn watch_fullscreen<R: Runtime>(app: &AppHandle<R>) {
    let island = state(app);
    if island.watching_fullscreen.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let needed = {
                let inner = self::state(&app).lock();
                inner.prefs.hide_in_fullscreen && (inner.stands() || inner.nova.shows)
            };
            if !needed {
                break;
            }
            settle(&app);
            std::thread::sleep(Duration::from_secs(2));
        }
        self::state(&app).watching_fullscreen.store(false, Ordering::SeqCst);
        settle(&app);
    });
}

#[cfg(windows)]
fn cursor() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    // SAFETY: writes the cursor position into a valid POINT.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[cfg(not(windows))]
fn cursor() -> Option<(i32, i32)> {
    None
}

fn contains(rect: Rect, (x, y): (i32, i32)) -> bool {
    x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Where the closed island hangs (physical px): the pill's width, from its top down by its
/// closed height. Only on the edge and with sliding in on; the same whether it is in or out,
/// so it can't flip back and forth.
fn cover_band<R: Runtime>(app: &AppHandle<R>, pill: Rect) -> Option<(Rect, Vec<String>)> {
    let inner = state(app).lock();
    if !(inner.prefs.edge && inner.prefs.tuck) {
        return None;
    }
    let (_, dpi) = inner.window?;
    let height = px(f64::from(inner.prefs.look.closed_height) * inner.prefs.scale(), dpi);
    Some((Rect { x: pill.x, y: pill.y, w: pill.w, h: height }, inner.prefs.tuck_never.clone()))
}

/// Whether a window with this visible `frame` makes the island slide into the edge: it lies
/// under the island, and it takes the top of the screen there, maximized, snapped or pushed
/// up to the edge. A smaller window that only brushes the island leaves it out.
fn tucks_for(band: Rect, frame: Rect, maximized: bool) -> bool {
    /// How far below the edge a window's top may start and still count as at the edge (px).
    const AT_THE_EDGE: i32 = 2;
    overlaps(band, frame) && (maximized || frame.y <= band.y + AT_THE_EDGE)
}

/// Whether the window in front lies under the island so that it should slide in: an app,
/// a browser, NOVA's own window (see `tucks_for`). Not the desktop, the taskbar, a
/// minimized window, the island itself or a program in `never` (see `IslandPrefs::tuck_never`).
#[cfg(windows)]
fn window_in_front_over(band: Rect, island: isize, never: &[String]) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, IsIconic, IsWindowVisible, IsZoomed};
    // SAFETY: queries about the window in front; every buffer is passed with its size.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || front.0 as isize == island || !IsWindowVisible(front).as_bool() || IsIconic(front).as_bool() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(front, &mut class);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        if !never.is_empty() && never.contains(&crate::agent::pc::app_of_window(front.0 as isize)) {
            return false;
        }
        // The visible frame, without the invisible resize borders around it.
        let mut frame = RECT::default();
        if DwmGetWindowAttribute(HWND(front.0), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), std::mem::size_of::<RECT>() as u32).is_err() {
            return false;
        }
        let visible = Rect { x: frame.left, y: frame.top, w: frame.right - frame.left, h: frame.bottom - frame.top };
        tucks_for(band, visible, IsZoomed(front).as_bool())
    }
}

#[cfg(not(windows))]
fn window_in_front_over(_band: Rect, _island: isize, _never: &[String]) -> bool {
    false
}

/// A program with a window open, for Island Studio's "never slide in for".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenApp {
    /// Name without ".exe", lower case: what `tuck_never` holds.
    app: String,
    /// The title of its topmost window, to tell which one it is.
    title: String,
}

/// Each program once, by name, with its topmost window's title.
fn open_apps(windows: Vec<crate::agent::pc::WindowInfo>) -> Vec<OpenApp> {
    let mut apps: Vec<OpenApp> = Vec::new();
    for window in windows {
        if window.process.is_empty() || apps.iter().any(|a| a.app == window.process) {
            continue;
        }
        apps.push(OpenApp { app: window.process, title: window.title });
    }
    apps.sort_by(|a, b| a.app.cmp(&b.app));
    apps
}

/// While the island exists: lets the mouse through everywhere but the pill, and tells
/// the page when the pointer comes and goes. Stops with the window.
fn watch_pointer<R: Runtime>(app: &AppHandle<R>) {
    if state(app).watching_pointer.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut inside = None;
        let mut covered = None;
        let mut tick = 0u32;
        while let Some(window) = app.get_webview_window(ISLAND_LABEL) {
            // Not on the screen: there is nothing to point at, and no need to look this often.
            if !state(&app).lock().up {
                if inside != Some(false) {
                    let _ = window.set_ignore_cursor_events(true);
                    let _ = app.emit_to(ISLAND_LABEL, EVENT_HOVER, false);
                    inside = Some(false);
                }
                std::thread::sleep(POINTER_TICK * 4);
                continue;
            }
            let pill = pill_now(&app);
            // While NOVA has the mouse, the island is not in its way: a click goes to what is
            // behind. The user's own hand on the mouse ends that at once, and in Live they can
            // press "Stopp" here while the AI thinks (control/input.rs).
            let now = !crate::control::input::has_the_mouse()
                && match (pill, cursor()) {
                    (Some(pill), Some(point)) => contains(pill, point),
                    _ => false,
                };
            if inside != Some(now) {
                let _ = window.set_ignore_cursor_events(!now);
                let _ = app.emit_to(ISLAND_LABEL, EVENT_HOVER, now);
                inside = Some(now);
            }
            // On the edge, a few times a second: does a window lie where the island hangs?
            tick = tick.wrapping_add(1);
            if tick % COVER_EVERY == 0 {
                let under = pill.and_then(|pill| cover_band(&app, pill)).is_some_and(|(band, never)| {
                    let island = window.hwnd().map(|hwnd| hwnd.0 as isize).unwrap_or(0);
                    window_in_front_over(band, island, &never)
                });
                if covered != Some(under) {
                    state(&app).lock().covered = under;
                    let _ = app.emit_to(ISLAND_LABEL, EVENT_COVERED, under);
                    covered = Some(under);
                }
            }
            std::thread::sleep(POINTER_TICK);
        }
        state(&app).watching_pointer.store(false, Ordering::SeqCst);
    });
}

// ---------------------------------------------------------------------------
// The output's level, for the music visualizer
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn output_meter() -> CommandResult<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation> {
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    // SAFETY: called with COM initialized; interfaces are reference counted by the bindings.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| "Es ist keine Tonausgabe angeschlossen".to_string())?;
        device.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())
    }
}

/// Sends the default output's peak level (0–1) to the island while the page wants it.
/// Windows' own meter: no audio is captured, recorded or analysed.
#[cfg(windows)]
fn run_meter<R: Runtime>(app: AppHandle<R>) {
    let island = state(&app);
    if island.meter_running.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let _ = crate::shell::with_com(false, || {
            let mut meter = None;
            let mut ticks = 0u32;
            while state(&app).meter_on.load(Ordering::SeqCst) && app.get_webview_window(ISLAND_LABEL).is_some() {
                // Again now and then: the default output may have changed.
                if meter.is_none() || ticks % 80 == 0 {
                    meter = output_meter().ok();
                }
                ticks = ticks.wrapping_add(1);
                // SAFETY: a valid interface from above.
                let level = meter.as_ref().and_then(|m| unsafe { m.GetPeakValue() }.ok()).unwrap_or(0.0);
                let _ = app.emit_to(ISLAND_LABEL, EVENT_LEVEL, level.clamp(0.0, 1.0));
                std::thread::sleep(METER_TICK);
            }
            Ok(())
        });
        state(&app).meter_running.store(false, Ordering::SeqCst);
    });
}

#[cfg(not(windows))]
fn run_meter<R: Runtime>(_app: AppHandle<R>) {}

// ---------------------------------------------------------------------------
// From the phone (companion/tasks.rs)
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PhoneEvent {
    Notification(PhoneNotice),
    Call(PhoneCallView),
}

pub fn phone_notification<R: Runtime>(app: &AppHandle<R>, _device_id: &str, mut notice: PhoneNotice) {
    let prefs = prefs(app);
    if !prefs.enabled || !prefs.modules.notifications {
        return;
    }
    // SECURITY: with hidden previews the text never reaches a webview.
    if prefs.hide_previews {
        notice.title.clear();
        notice.text.clear();
    }
    // SECURITY: the icon is the phone's data. Only a small PNG or WebP passes, as a data URL.
    notice.icon = notice.icon.as_deref().and_then(crate::app_icons::phone_icon_url);
    let _ = app.emit_to(ISLAND_LABEL, EVENT_PHONE, PhoneEvent::Notification(notice));
}

/// A dock widget's message on the Island (a timer is done …), shown like a notification.
/// False when the Island is off or doesn't show notifications: the caller tells Windows instead.
pub fn dock_notice<R: Runtime>(app: &AppHandle<R>, title: &str, text: &str) -> bool {
    let prefs = prefs(app);
    if !prefs.enabled || !prefs.modules.notifications || app.get_webview_window(ISLAND_LABEL).is_none() {
        return false;
    }
    let posted = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let notice = PhoneNotice { notif_id: format!("dock-{posted}"), app: "nova.dock".into(), app_name: "NOVA".into(), title: title.into(), text: text.into(), icon: None, posted };
    app.emit_to(ISLAND_LABEL, EVENT_PHONE, PhoneEvent::Notification(notice)).is_ok()
}

pub fn phone_call<R: Runtime>(app: &AppHandle<R>, device_id: &str, mut call: PhoneCallView) {
    let prefs = prefs(app);
    if !prefs.enabled || !prefs.modules.calls {
        return;
    }
    call.device_id = device_id.to_string();
    if !prefs.show_caller_number {
        call.number = None;
    }
    {
        let mut inner = state(app).lock();
        inner.calls.retain(|c| c.call_id != call.call_id);
        if call.state != CallState::Ended {
            inner.calls.push(call.clone());
        }
        // A phone that went away mustn't leave a call ringing forever.
        inner.calls.truncate(4);
    }
    // A ringing call shows over a fullscreen app, at once.
    let rings = call.state == CallState::Ringing;
    let _ = app.emit_to(ISLAND_LABEL, EVENT_PHONE, PhoneEvent::Call(call));
    if rings {
        settle(app);
    }
}

/// Takes a phone's calls out of the list and returns them as ended.
fn end_calls_of(calls: &mut Vec<PhoneCallView>, device_id: &str) -> Vec<PhoneCallView> {
    let (mut gone, kept): (Vec<_>, Vec<_>) = std::mem::take(calls).into_iter().partition(|call| call.device_id == device_id);
    *calls = kept;
    for call in &mut gone {
        call.state = CallState::Ended;
    }
    gone
}

/// A phone's last connection closed. Its calls can neither be answered nor seen ending
/// any more, so the island lets go of them instead of ringing for a phone that is gone.
/// The phone reports its calls again when it reconnects.
pub fn phone_gone<R: Runtime>(app: &AppHandle<R>, device_id: &str) {
    let ended = end_calls_of(&mut state(app).lock().calls, device_id);
    for call in ended {
        let _ = app.emit_to(ISLAND_LABEL, EVENT_PHONE, PhoneEvent::Call(call));
    }
}

// ---------------------------------------------------------------------------
// Commands for the island window
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandView {
    prefs: IslandPrefs,
    calls: Vec<PhoneCallView>,
    /// A window lies under the island on the edge right now.
    covered: bool,
}

fn only_island<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == ISLAND_LABEL { Ok(()) } else { Err("Das geht nur in der Island".into()) }
}

fn only_engine<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == crate::assistant::PANEL_LABEL { Ok(()) } else { Err("Das geht nur in NOVAs Gespräch".into()) }
}

/// What NOVA's engine has to show: `shows` while it listens, thinks, answers, has a problem or
/// asks, `asks` while a step waits for the user's yes.
#[tauri::command]
pub async fn island_nova<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, shows: bool, asks: bool) -> CommandResult<()> {
    only_engine(&window)?;
    nova_needs(&app, NovaNeeds { shows: shows || asks, asks });
    Ok(())
}

/// The page of a switched-off island: it has something of NOVA's on it, or no longer.
#[tauri::command]
pub async fn island_shown<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, shown: bool) -> CommandResult<()> {
    only_island(&window)?;
    {
        let mut inner = state(&app).lock();
        inner.guest = shown && !inner.prefs.enabled;
        inner.guest_word = Some(Instant::now());
    }
    settle(&app);
    Ok(())
}

/// The island's page has loaded: show it (unless a fullscreen app is in front, or it is switched
/// off and NOVA has nothing to show yet).
#[tauri::command]
pub async fn island_ready<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<IslandView> {
    only_island(&window)?;
    let (prefs, calls, covered) = {
        let mut inner = state(&app).lock();
        inner.loaded = true;
        (inner.prefs.clone(), inner.calls.clone(), inner.covered)
    };
    place(&app, &window);
    settle(&app);
    crate::reveal::ready(crate::reveal::ISLAND);
    Ok(IslandView { prefs, calls, covered })
}

/// The programs with a window open right now (Island Studio: "never slide in for").
#[tauri::command]
pub async fn island_open_apps() -> CommandResult<Vec<OpenApp>> {
    tauri::async_runtime::spawn_blocking(|| open_apps(crate::agent::pc::open_windows())).await.map_err(|e| e.to_string())
}

/// The pill's new size (logical px, before the size setting): the window follows.
#[tauri::command]
pub async fn island_resize<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, width: f64, height: f64) -> CommandResult<()> {
    only_island(&window)?;
    if !width.is_finite() || !height.is_finite() {
        return Err("Ungültige Größe".into());
    }
    // Only the pill changes; the window stays where it is (see the module comment).
    state(&app).lock().size = (width.clamp(MIN_W, MAX_W), height.clamp(MIN_H, MAX_H));
    Ok(())
}

/// The music visualizer is on screen (`true`) or not.
#[tauri::command]
pub async fn island_meter<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, on: bool) -> CommandResult<()> {
    only_island(&window)?;
    state(&app).meter_on.store(on, Ordering::SeqCst);
    if on {
        run_meter(app);
    }
    Ok(())
}

/// Answer or decline a call on the phone it rings on.
/// SECURITY: only for a call that phone reported, and only what it said it can do.
#[tauri::command]
pub async fn island_call_action<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, call_id: String, action: CallAction) -> CommandResult<()> {
    only_island(&window)?;
    // These three reach the island's page as they are, so they are in the user's language.
    let call = state(&app).lock().calls.iter().find(|c| c.call_id == call_id).cloned().ok_or("Der Anruf ist schon vorbei")?;
    let allowed = match action {
        CallAction::Accept => call.can_answer && call.state == CallState::Ringing,
        CallAction::Decline => call.can_decline,
    };
    if !allowed {
        return Err("Das kann dein Handy bei diesem Anruf nicht".into());
    }
    let message = PcMessage::CallAction { id: protocol::new_id(), ts: protocol::now(), call_id, action };
    if crate::companion::send_to(&app, &call.device_id, message) {
        Ok(())
    } else {
        Err("Dein Handy ist gerade nicht verbunden".into())
    }
}

/// The island's microphone: NOVA listens, as after "Hey NOVA".
#[tauri::command]
pub async fn island_listen<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<()> {
    only_island(&window)?;
    crate::assistant::wake_from_island(&app, crate::wake::Source::Click, true, true, None);
    Ok(())
}

/// The longest request the island takes in one go.
const MOST_TYPED: usize = 4_000;

/// What the user typed into the island, as a request: the same way as a routine's prompt, so
/// it also wakes NOVA's engine when that was put to rest.
#[tauri::command]
pub async fn island_send<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, text: String) -> CommandResult<()> {
    only_island(&window)?;
    let text = typed_request(&text)?;
    crate::assistant::wake_from_island(&app, crate::wake::Source::Typed, false, false, Some(text));
    Ok(())
}

fn typed_request(text: &str) -> CommandResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Es gibt nichts zu senden".into());
    }
    Ok(text.chars().take(MOST_TYPED).collect())
}

// ---------------------------------------------------------------------------
// Commands for Settings → Nova Island (main window)
// ---------------------------------------------------------------------------

/// A connected display, for Island Studio's little map of them.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    name: String,
    primary: bool,
    /// Position and size on the virtual desktop (physical px).
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandStatus {
    prefs: IslandPrefs,
    /// Connected monitors, the primary one first.
    monitors: Vec<MonitorInfo>,
    /// The island window exists and its page has loaded.
    running: bool,
}

fn status<R: Runtime>(app: &AppHandle<R>) -> IslandStatus {
    let primary = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    let mut monitors: Vec<MonitorInfo> = app
        .available_monitors()
        .map(|all| {
            all.iter()
                .filter_map(|m| {
                    let name = m.name()?.clone();
                    Some(MonitorInfo { primary: Some(&name) == primary.as_ref(), name, x: m.position().x, y: m.position().y, width: m.size().width, height: m.size().height })
                })
                .collect()
        })
        .unwrap_or_default();
    monitors.sort_by_key(|monitor| !monitor.primary);
    let inner = state(app).lock();
    IslandStatus { prefs: inner.prefs.clone(), monitors, running: inner.prefs.enabled && inner.loaded && app.get_webview_window(ISLAND_LABEL).is_some() }
}

#[tauri::command]
pub async fn island_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<IslandStatus> {
    Ok(status(&app))
}

#[tauri::command]
pub async fn island_configure<R: Runtime>(app: AppHandle<R>, prefs: IslandPrefs) -> CommandResult<IslandStatus> {
    let prefs = prefs.sanitized();
    save_prefs(&app, &prefs)?;
    state(&app).lock().prefs = prefs.clone();
    // Windows are made off the async runtime's worker, like the assistant's.
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || apply(&handle, &prefs)).await.map_err(|e| e.to_string())?;
    Ok(status(&app))
}

/// Island Studio's "show on the desktop": the real island plays a scene for a moment.
/// The page ends it by itself after ten seconds, so a Studio that never says `None`
/// (closed, crashed) can't leave a made-up call on the screen.
#[tauri::command]
pub async fn island_preview<R: Runtime>(app: AppHandle<R>, scene: Option<PreviewScene>) -> CommandResult<()> {
    let ready = {
        let inner = state(&app).lock();
        inner.prefs.enabled && inner.loaded
    };
    if !ready || app.get_webview_window(ISLAND_LABEL).is_none() {
        // Ending a preview on an island that is gone is fine; starting one isn't possible.
        return if scene.is_none() { Ok(()) } else { Err("Nova Island ist ausgeschaltet".into()) };
    }
    app.emit_to(ISLAND_LABEL, EVENT_PREVIEW, scene).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Screen = Screen { work: Rect { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1.0 };
    /// A second monitor left of the primary one, at 150 %.
    const LEFT_4K: Screen = Screen { work: Rect { x: -3840, y: 0, w: 3840, h: 2100 }, scale: 1.5 };

    #[test]
    fn a_first_start_leaves_the_desktop_alone_and_an_update_keeps_the_island() {
        let fresh = Database::in_memory_for_tests();
        assert!(!load_prefs(&fresh).enabled);
        // Also on the second start, when there are settings.
        fresh.with(|conn| crate::storage::kv_set(conn, "nova.settings", "{}")).unwrap();
        assert!(!load_prefs(&fresh).enabled);
        // From 1.x, never having touched the island.
        let old = Database::in_memory_for_tests();
        old.with(|conn| crate::storage::kv_set(conn, "nova.settings", "{}")).unwrap();
        assert!(load_prefs(&old).enabled);
    }

    #[test]
    fn a_question_shows_over_fullscreen_and_nothing_else_does() {
        // Switched on: out of a game's way, unless something waits for an answer.
        assert!(belongs(true, false, false));
        assert!(!belongs(true, false, true));
        assert!(belongs(true, true, true));
        // Switched off and NOVA has nothing to show: never, whatever waits.
        assert!(!belongs(false, false, false));
        assert!(!belongs(false, true, false));
    }

    #[test]
    fn switched_off_the_island_stands_only_for_nova() {
        let ringing = PhoneCallView { call_id: "1".into(), state: CallState::Ringing, name: None, number: None, photo: None, can_answer: true, can_decline: true, device_id: "phone".into() };
        let off = IslandPrefs { enabled: false, ..IslandPrefs::default() };
        let mut inner = Inner { prefs: off, calls: vec![ringing], ..Inner::default() };
        assert!(!inner.stands() && !inner.urgent(), "a call is none of its business any more");
        inner.nova = NovaNeeds { shows: true, asks: true };
        inner.guest = true;
        assert!(inner.stands() && inner.urgent());
        inner.prefs.enabled = true;
        inner.guest = false;
        inner.nova = NovaNeeds::default();
        assert!(inner.stands() && inner.urgent(), "switched on, a ringing call comes through");
    }

    #[test]
    fn switched_off_the_island_stays_while_nova_live_listens() {
        let mut inner = Inner { prefs: IslandPrefs { enabled: false, ..IslandPrefs::default() }, ..Inner::default() };
        inner.stay_for_nova(true);
        assert!(inner.stands(), "NOVA has nothing to say, but the microphone is open");
        inner.stay_for_nova(false);
        assert!(!inner.stands());
        inner.nova.shows = true;
        inner.stay_for_nova(false);
        assert!(inner.stands());
        // Switched on, it needs nobody's leave.
        inner.prefs.enabled = true;
        inner.stay_for_nova(true);
        assert!(!inner.guest && inner.stands());
    }

    #[test]
    fn a_typed_request_is_trimmed_bounded_and_never_empty() {
        assert_eq!(typed_request("  Wie spät ist es?  ").unwrap(), "Wie spät ist es?");
        assert!(typed_request("   ").is_err());
        assert!(typed_request("").is_err());
        assert_eq!(typed_request(&"a".repeat(5_000)).unwrap().chars().count(), MOST_TYPED);
    }

    #[test]
    fn on_the_edge_the_pill_hangs_from_the_top_of_the_screen() {
        let hanging = island_rect(HD, IslandAnchor::Center, 0, (200.0, 36.0), true);
        assert_eq!(pill_in(hanging, 1.0, IslandAnchor::Center, (200.0, 36.0)).y, HD.work.y);
        let floating = island_rect(HD, IslandAnchor::Center, 0, (200.0, 36.0), false);
        assert!(pill_in(floating, 1.0, IslandAnchor::Center, (200.0, 36.0)).y > HD.work.y);
        // At 150 % as well, and only the height changes.
        let scaled = island_rect(LEFT_4K, IslandAnchor::Center, 0, (200.0, 36.0), true);
        assert_eq!(pill_in(scaled, 1.5, IslandAnchor::Center, (200.0, 36.0)).y, LEFT_4K.work.y);
        assert_eq!(scaled.x, island_rect(LEFT_4K, IslandAnchor::Center, 0, (200.0, 36.0), false).x);
    }

    #[test]
    fn a_window_counts_as_under_the_island_only_where_they_overlap() {
        let band = Rect { x: 800, y: 0, w: 300, h: 40 };
        assert!(overlaps(band, Rect { x: -8, y: -8, w: 1936, h: 1050 }), "a maximized window");
        assert!(!overlaps(band, Rect { x: 0, y: 40, w: 1920, h: 900 }), "just below it");
        assert!(!overlaps(band, Rect { x: 0, y: 0, w: 800, h: 900 }), "beside it");
        assert!(overlaps(band, Rect { x: 1099, y: 39, w: 10, h: 10 }), "a corner reaching in");
    }

    #[test]
    fn studio_lists_each_open_program_once_by_name() {
        let window = |hwnd: isize, title: &str, process: &str| crate::agent::pc::WindowInfo { hwnd, title: title.into(), process: process.into(), pid: 1, app_pid: 1, hung: false, minimized: false, foreground: false };
        let apps = open_apps(vec![window(1, "Musik - Spotify", "spotify"), window(2, "YouTube - Chrome", "chrome"), window(3, "Neuer Tab - Chrome", "chrome"), window(4, "?", "")]);
        assert_eq!(apps.iter().map(|a| (a.app.as_str(), a.title.as_str())).collect::<Vec<_>>(), vec![("chrome", "YouTube - Chrome"), ("spotify", "Musik - Spotify")]);
    }

    #[test]
    fn only_a_window_that_takes_the_top_sends_the_island_into_the_edge() {
        let band = Rect { x: 800, y: 0, w: 300, h: 40 };
        // Maximized, snapped to the left half, or pushed up to the edge.
        assert!(tucks_for(band, Rect { x: 0, y: 0, w: 1920, h: 1040 }, true));
        assert!(tucks_for(band, Rect { x: 0, y: 0, w: 960, h: 1040 }, false));
        assert!(tucks_for(band, Rect { x: 700, y: -30, w: 600, h: 400 }, false));
        // A smaller window whose title bar only reaches under the island leaves it out.
        assert!(!tucks_for(band, Rect { x: 600, y: 20, w: 800, h: 600 }, false));
        // And one beside the island never counts, maximized on another screen or not.
        assert!(!tucks_for(band, Rect { x: 0, y: 0, w: 780, h: 1040 }, false));
        assert!(!tucks_for(band, Rect { x: 1920, y: 0, w: 1920, h: 1040 }, true));
    }

    #[test]
    fn the_island_sits_centered_at_the_top() {
        let rect = island_rect(HD, IslandAnchor::Center, 0, (200.0, 36.0), false);
        assert_eq!((rect.w, rect.h), (220, 56));
        assert_eq!(rect.x, (1920 - 220) / 2);
        assert_eq!(rect.y, 0);
    }

    #[test]
    fn it_follows_the_monitor_and_its_scale() {
        let rect = island_rect(LEFT_4K, IslandAnchor::Center, 0, (200.0, 36.0), false);
        assert_eq!((rect.w, rect.h), (330, 84));
        assert_eq!(rect.x, -3840 + (3840 - 330) / 2);
        let right = island_rect(LEFT_4K, IslandAnchor::Right, 0, (200.0, 36.0), false);
        assert_eq!(right.x + right.w, -px(SIDE_GAP - PAD, 1.5));
        let left = island_rect(LEFT_4K, IslandAnchor::Left, 0, (200.0, 36.0), false);
        assert_eq!(left.x, -3840 + px(SIDE_GAP - PAD, 1.5));
    }

    #[test]
    fn an_offset_shifts_it_along_the_top_but_never_off_its_monitor() {
        let centered = island_rect(HD, IslandAnchor::Center, 0, (200.0, 36.0), false);
        assert_eq!(island_rect(HD, IslandAnchor::Center, 120, (200.0, 36.0), false).x, centered.x + 120);
        assert_eq!(island_rect(HD, IslandAnchor::Center, -120, (200.0, 36.0), false).x, centered.x - 120);
        // The offset is in logical px, like everything the page knows.
        let scaled = island_rect(LEFT_4K, IslandAnchor::Center, 0, (200.0, 36.0), false);
        assert_eq!(island_rect(LEFT_4K, IslandAnchor::Center, 100, (200.0, 36.0), false).x, scaled.x + 150);
        // However far it asks, the window stays on the monitor it belongs to.
        let far_right = island_rect(HD, IslandAnchor::Right, 600, (200.0, 36.0), false);
        assert_eq!(far_right.x + far_right.w, 1920);
        assert_eq!(island_rect(LEFT_4K, IslandAnchor::Left, -600, (200.0, 36.0), false).x, -3840);
        assert_eq!(island_rect(LEFT_4K, IslandAnchor::Center, 5000, (200.0, 36.0), false).x + 330, 0);
        assert_eq!(island_rect(HD, IslandAnchor::Center, 60, (200.0, 36.0), false).y, centered.y);
    }

    #[test]
    fn the_window_has_room_for_the_largest_pill_at_the_largest_size() {
        let (width, height) = window_size();
        let most = f64::from(prefs::SCALE_MAX) / 100.0;
        assert!(width >= MAX_W * most && height >= MAX_H * most);
        // A change of size setting leaves the window alone: the pill only takes more of it.
        let window = island_rect(HD, IslandAnchor::Center, 0, window_size(), false);
        let small = pill_in(window, 1.0, IslandAnchor::Center, (MAX_W * 0.8, MAX_H * 0.8));
        let large = pill_in(window, 1.0, IslandAnchor::Center, (MAX_W * most, MAX_H * most));
        assert!(large.w > small.w && large.x >= window.x && large.x + large.w <= window.x + window.w && large.y + large.h <= window.y + window.h);
    }

    #[test]
    fn the_pill_sits_in_the_window_like_the_page_draws_it() {
        let window = island_rect(HD, IslandAnchor::Center, 0, (MAX_W, MAX_H), false);
        let pill = pill_in(window, 1.0, IslandAnchor::Center, (200.0, 36.0));
        assert_eq!((pill.w, pill.h, pill.y), (200, 36, window.y + 10));
        assert_eq!(pill.x + pill.w / 2, window.x + window.w / 2);
        let left = pill_in(window, 1.5, IslandAnchor::Left, (200.0, 36.0));
        assert_eq!((left.x, left.w), (window.x + 15, 300));
        let right = pill_in(window, 1.0, IslandAnchor::Right, (200.0, 36.0));
        assert_eq!(right.x + right.w, window.x + window.w - 10);
        assert!(contains(pill, (pill.x, pill.y)) && !contains(pill, (pill.x + pill.w, pill.y)));
    }

    #[test]
    fn a_phone_that_is_gone_takes_its_calls_along() {
        let call = |id: &str, device: &str| PhoneCallView { call_id: id.into(), state: CallState::Ringing, name: None, number: None, photo: None, can_answer: true, can_decline: true, device_id: device.into() };
        let mut calls = vec![call("a", "pixel"), call("b", "tablet"), call("c", "pixel")];
        let ended = end_calls_of(&mut calls, "pixel");
        assert_eq!(ended.iter().map(|c| c.call_id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert!(ended.iter().all(|c| c.state == CallState::Ended));
        assert_eq!(calls.iter().map(|c| c.call_id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(end_calls_of(&mut calls, "pixel").is_empty());
    }

    #[test]
    fn it_never_grows_past_the_screen() {
        let tiny = Screen { work: Rect { x: 0, y: 0, w: 300, h: 200 }, scale: 1.0 };
        let rect = island_rect(tiny, IslandAnchor::Center, 400, window_size(), false);
        assert!(rect.w <= 300 && rect.h <= 200 && rect.x >= 0 && rect.x + rect.w <= 300);
    }
}
