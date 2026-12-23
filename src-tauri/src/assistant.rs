//! NOVA AI desktop assistant: NOVA's engine page (the panel window, never shown in
//! NOVA 2.0: the island shows the conversation), waking it, and the global shortcut.
//!
//! The panel is a transparent always-on-top window that stays hidden; its page runs
//! the conversation, the voice and the timers. Nothing in this module records audio
//! or captures the screen.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Monitor, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut};
use tauri_plugin_notification::NotificationExt;

use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

pub const PANEL_LABEL: &str = "assistant";
pub const PANEL_TITLE: &str = "NOVA AI";
/// Ctrl+Alt+Space is often taken by other assistants; AltGr+N types nothing on common layouts.
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+N";
const PREFS_KEY: &str = "nova.assistant";
const SETTINGS_KEY: &str = "nova.settings";
const MAX_SHORTCUT_LEN: usize = 40;

/// Transparent room around the panel for its shadow.
const PANEL_PAD: f64 = 16.0;
const PANEL_WIDTH: f64 = 460.0;
const PANEL_MAX_HEIGHT: f64 = 620.0;
/// The panel hides by itself if its exit animation never reports back.
const COLLAPSE_FALLBACK: Duration = Duration::from_millis(600);
/// How often a closed panel is looked at: has it been closed for long enough to go?
const PANEL_IDLE_CHECK: Duration = Duration::from_secs(30);
/// A conversation larger than this (screenshots in it) stays with its page instead of being kept for a new one.
const LARGEST_SNAPSHOT: usize = 4 << 20;

const EVENT_EXPAND: &str = "assistant://expand";
const EVENT_COLLAPSE: &str = "assistant://collapse";
const EVENT_PREFS: &str = "assistant://prefs";
const EVENT_WAKE: &str = "assistant://wake";
const EVENT_RETIRE: &str = "assistant://retire";
const EVENT_NOTICE: &str = "assistant://notice";
const EVENT_QUIET: &str = "assistant://quiet";

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

/// The panel corner its page grows out of. The page is never shown in NOVA 2.0, so it is
/// always the same one; the page still reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

/// The preferences of NOVA's assistant. What NOVA before 2.0 stored for its floating dot
/// (its look, place, taskbar spot, the panel's dragged position) is still in old files;
/// it is ignored when read and gone the next time they are written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssistantPrefs {
    /// Global shortcut that starts and ends a conversation; empty means none.
    pub shortcut: String,
    /// Keep NOVA running with the assistant when the main window is closed.
    pub background: bool,
    /// The panel stays where it is, and stays open when NOVA's main window comes up.
    pub panel_pinned: bool,
    /// Before NOVA 2.0: "show the floating dot", which also kept NOVA running when its
    /// window closed. Read once so that carries over to `background`; never written.
    #[serde(rename = "enabled", skip_serializing)]
    legacy_dot: Option<bool>,
}

impl Default for AssistantPrefs {
    fn default() -> Self {
        // NOVA stays around by default, as it did with the dot shown by default.
        Self { shortcut: DEFAULT_SHORTCUT.into(), background: true, panel_pinned: false, legacy_dot: None }
    }
}

/// Reads the stored preferences; anything malformed falls back to defaults.
pub fn load_prefs(db: &Database) -> AssistantPrefs {
    db.with(|conn| crate::storage::kv_get(conn, PREFS_KEY)).ok().flatten().map(|raw| prefs_from(&raw)).unwrap_or_default()
}

/// The preferences in a stored document, also one written before NOVA 2.0.
fn prefs_from(raw: &str) -> AssistantPrefs {
    let Ok(mut prefs) = serde_json::from_str::<AssistantPrefs>(raw) else { return AssistantPrefs::default() };
    if prefs.shortcut.len() > MAX_SHORTCUT_LEN || parse_shortcut(&prefs.shortcut).is_err() {
        prefs.shortcut = DEFAULT_SHORTCUT.into();
    }
    // A shown dot kept NOVA running in the background; that is now `background` alone.
    if prefs.legacy_dot.take() == Some(true) {
        prefs.background = true;
    }
    prefs
}

fn save_prefs<R: Runtime>(app: &AppHandle<R>, prefs: &AssistantPrefs) {
    let Ok(json) = serde_json::to_string(prefs) else { return };
    if let Err(error) = app.state::<Database>().with(|conn| crate::storage::kv_set(conn, PREFS_KEY, &json)) {
        eprintln!("[NOVA] could not save assistant preferences: {error}");
    }
}

/// Validates a shortcut such as `Ctrl+Alt+Space`. It needs Ctrl, Alt or Win,
/// so ordinary typing (letters, Shift+letter) is never intercepted.
pub fn parse_shortcut(raw: &str) -> Result<Option<Shortcut>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    if raw.len() > MAX_SHORTCUT_LEN {
        return Err("Diese Tastenkombination ist zu lang.".into());
    }
    let shortcut: Shortcut = raw.parse().map_err(|_| format!("„{raw}“ versteht NOVA nicht als Tastenkombination."))?;
    if !shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
        return Err("Nimm eine Taste zusammen mit Strg, Alt oder Win, damit normales Tippen frei bleibt.".into());
    }
    Ok(Some(shortcut))
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Inner {
    prefs: AssistantPrefs,
    registered: Option<Shortcut>,
    shortcut_error: Option<String>,
    /// The panel is shown, or will be as soon as its page has loaded.
    panel_open: bool,
    /// Its exit animation is playing: it still counts as open, but is on its way out.
    collapsing: bool,
    panel_loaded: bool,
    panel_creating: bool,
    /// "Hey NOVA" or a double clap opened the panel; handed to it when it shows.
    pending_wake: Option<WakeCall>,
    /// Since when the panel's page has nothing to do: its window is closed and
    /// no voice-only turn runs in it. After the idle time it is ended.
    panel_idle_since: Option<Instant>,
    /// The panel is being ended; until it is gone, a new one can't take its place.
    panel_retiring: bool,
    /// The conversation of a panel that was ended, for the next one to show again.
    panel_snapshot: Option<String>,
    /// When the panel was asked for and had to be made first (for the time that takes).
    panel_asked_at: Option<Instant>,
}

impl Inner {
    /// The conversation is over. False if it was already: the page has said so itself, and this is
    /// the fallback of the same closing. NOVA Live may have handed the page a request since, which
    /// needs it awake.
    fn close(&mut self) -> bool {
        if !self.panel_open && !self.collapsing {
            return false;
        }
        self.panel_open = false;
        self.collapsing = false;
        // A wake-up cancelled before the page loaded mustn't fire at the next opening.
        self.pending_wake = None;
        self.panel_idle_since = Some(Instant::now());
        true
    }

    /// The page is loaded once more: until it reports, what comes waits for it (`pending_wake`).
    /// What it never took on doesn't come up again by itself, the user has been told.
    fn load_again(&mut self) {
        self.panel_loaded = false;
        self.pending_wake = None;
    }
}

#[derive(Default)]
pub struct AssistantState {
    inner: Mutex<Inner>,
    collapse_generation: AtomicU64,
    watching_panel: AtomicBool,
}

impl AssistantState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere must not take the assistant down with it.
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn state<R: Runtime>(app: &AppHandle<R>) -> &AssistantState {
    app.state::<AssistantState>().inner()
}

/// Whether closing the main window should keep NOVA running for the assistant.
/// The island stays on the screen after the window closes; quit from the tray or the island's menu.
pub fn runs_in_background<R: Runtime>(app: &AppHandle<R>) -> bool {
    let island = crate::island::enabled(app);
    state(app).lock().prefs.background || island
}

// ---------------------------------------------------------------------------
// Screens (physical pixels on the virtual desktop), for Nova Island
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A monitor's work area (the desktop without the taskbar) and its scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub work: Rect,
    pub scale: f64,
}

pub(crate) fn screen_of(monitor: &Monitor) -> Screen {
    let area = monitor.work_area();
    Screen {
        work: Rect { x: area.position.x, y: area.position.y, w: area.size.width as i32, h: area.size.height as i32 },
        scale: monitor.scale_factor(),
    }
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

/// The windows animate themselves; Windows' own show/hide animation would play on top.
#[cfg(windows)]
fn disable_system_animations<R: Runtime>(window: &WebviewWindow<R>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    if let Ok(hwnd) = window.hwnd() {
        let disabled: i32 = 1;
        // SAFETY: valid window handle; the attribute value is a BOOL (i32) whose size is passed exactly.
        let _ = unsafe {
            DwmSetWindowAttribute(HWND(hwnd.0), DWMWA_TRANSITIONS_FORCEDISABLED, &disabled as *const i32 as *const _, size_of::<i32>() as u32)
        };
    }
}

#[cfg(not(windows))]
fn disable_system_animations<R: Runtime>(_: &WebviewWindow<R>) {}

/// For Nova Island's window, which animates itself the same way.
pub(crate) fn disable_animations<R: Runtime>(window: &WebviewWindow<R>) {
    disable_system_animations(window);
}

/// The panel's window, unless it is on its way out (ended for being idle).
fn panel_window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(PANEL_LABEL).filter(|_| !state(app).lock().panel_retiring)
}

/// Creates the panel window, hidden. Must not run on the main thread's event
/// handlers (WebView2 deadlocks there), which also lets it wait for a panel
/// that is just being ended: two windows can't share the label.
fn create_panel<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    let asked = Instant::now();
    while app.get_webview_window(PANEL_LABEL).is_some() && asked.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    state(app).lock().panel_asked_at = Some(asked);
    let window = WebviewWindowBuilder::new(app, PANEL_LABEL, WebviewUrl::App("assistant.html".into()))
        .title(PANEL_TITLE)
        .inner_size(PANEL_WIDTH + 2.0 * PANEL_PAD, PANEL_MAX_HEIGHT + 2.0 * PANEL_PAD)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    disable_system_animations(&window);
    Ok(window)
}

/// A request needs the user's OK: the panel has to be up for them to give it.
pub fn ensure_open<R: Runtime>(app: &AppHandle<R>) {
    let open = {
        let inner = state(app).lock();
        inner.panel_open && !inner.collapsing
    };
    if !open {
        expand(app);
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExpandEvent {
    origin: Corner,
    wake: Option<WakeCall>,
}

/// The panel opened by itself: what woke NOVA and what the panel should do.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeCall {
    source: crate::wake::Source,
    /// Start listening for a spoken request.
    listen: bool,
    /// Something can listen on this PC right now. If not, NOVA says what is missing
    /// at once instead of greeting first.
    hears: bool,
    /// Play the wake sound.
    chime: bool,
    /// A game fills the screen: answer by voice, without the panel.
    headless: bool,
    /// What was said right after the call: goes straight to NOVA AI, without a greeting.
    request: Option<String>,
    /// The shortcut: if NOVA is listening, thinking or speaking, this ends it instead.
    toggle: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CollapseEvent {
    generation: u64,
}

/// NOVA 2.0: the panel's page is NOVA's engine and is never shown; the island shows the
/// conversation. "Open" means a conversation is under way and the page runs at full speed.
fn show_panel<R: Runtime>(app: &AppHandle<R>, panel: &WebviewWindow<R>) {
    crate::desktop::set_page_visible(panel, true);
    let wake = state(app).lock().pending_wake.take();
    let asks = wake.as_ref().is_some_and(|wake| wake.request.is_some());
    let _ = app.emit_to(PANEL_LABEL, EVENT_EXPAND, ExpandEvent { origin: Corner::default(), wake });
    // A question is likely next: warm the AI provider's cache (skipped while
    // it's still warm) and NOVA's voice.
    crate::tts::warm(app);
    if asks {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move { crate::agent::prewarm(&handle).await });
}

/// Starts a conversation in the panel's page (creating it on first use).
pub fn expand<R: Runtime>(app: &AppHandle<R>) {
    let state = state(app);
    state.collapse_generation.fetch_add(1, Ordering::SeqCst);
    let (loaded, creating) = {
        let mut inner = state.lock();
        inner.panel_open = true;
        inner.collapsing = false;
        inner.panel_idle_since = None;
        (inner.panel_loaded, inner.panel_creating)
    };
    // NOVA answers in the island, also when the user keeps it switched off.
    crate::island::prepare(app);
    if let Some(panel) = panel_window(app) {
        if loaded {
            show_panel(app, &panel);
        }
        return;
    }
    if creating {
        return;
    }
    state.lock().panel_creating = true;
    // Windows are created off the main thread (WebView2 deadlocks in event handlers).
    // The page takes over once it is ready: see `assistant_panel_ready`.
    let app = app.clone();
    std::thread::spawn(move || {
        let created = create_panel(&app);
        self::state(&app).lock().panel_creating = false;
        if let Err(error) = created {
            eprintln!("[NOVA] assistant panel unavailable: {error}");
            self::state(&app).lock().panel_open = false;
        }
    });
}

/// Asks the panel to play its exit animation; it then reports back through
/// `assistant_panel_hidden`. Hides it anyway if it never does.
pub fn request_collapse<R: Runtime>(app: &AppHandle<R>) {
    let state = state(app);
    {
        let mut inner = state.lock();
        if !inner.panel_open {
            return;
        }
        inner.collapsing = true;
    }
    let generation = state.collapse_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit_to(PANEL_LABEL, EVENT_COLLAPSE, CollapseEvent { generation });
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(COLLAPSE_FALLBACK);
        hide_panel(&app, generation);
    });
}

/// Hides the panel unless it was reopened since `generation` was issued.
fn hide_panel<R: Runtime>(app: &AppHandle<R>, generation: u64) {
    let state = state(app);
    if state.collapse_generation.load(Ordering::SeqCst) != generation {
        return;
    }
    if !state.lock().close() {
        return;
    }
    if let Some(panel) = app.get_webview_window(PANEL_LABEL) {
        let _ = panel.hide();
        crate::desktop::set_page_visible(&panel, false);
    }
    watch_panel_idle(app);
}

/// Whether a panel's page has been of no use for long enough to be ended.
/// `idle`: for how long its window has been closed with nothing going on in
/// it; `minutes`: the user's limit, 0 keeps it. A timer that is still running
/// keeps it too: the page is what rings when it runs out.
fn panel_may_retire(open: bool, loaded: bool, idle: Option<Duration>, minutes: u32, timers_running: bool) -> bool {
    !open && loaded && !timers_running && minutes > 0 && idle.is_some_and(|idle| idle >= Duration::from_secs(minutes as u64 * 60))
}

/// While a closed panel exists, looks now and then whether its time is up,
/// and then asks its page to go. The page knows what would be lost (a reply
/// still coming in, something being said) and answers with
/// `assistant_panel_retire` only when nothing would.
pub fn watch_panel_idle<R: Runtime>(app: &AppHandle<R>) {
    if state(app).watching_panel.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let (open, loaded, idle) = {
                let inner = state(&app).lock();
                (inner.panel_open || inner.panel_creating || inner.panel_retiring, inner.panel_loaded, inner.panel_idle_since.map(|since| since.elapsed()))
            };
            // Nothing to wait for: `hide_panel` starts this again when a panel closes.
            if app.get_webview_window(PANEL_LABEL).is_none() || open {
                break;
            }
            let minutes = crate::performance::prefs(&app).panel_idle_minutes;
            // While NOVA Live is on it hands requests to this page: keep it ready.
            if panel_may_retire(open, loaded, idle, minutes, !crate::agent::everyday::timers().is_empty() || crate::nova_live::on()) {
                let _ = app.emit_to(PANEL_LABEL, EVENT_RETIRE, ());
            }
            std::thread::sleep(PANEL_IDLE_CHECK);
        }
        state(&app).watching_panel.store(false, Ordering::SeqCst);
        // Closed just while this was on its way out: that call found a watcher still there.
        let closed = {
            let inner = state(&app).lock();
            !(inner.panel_open || inner.panel_creating || inner.panel_retiring) && inner.panel_idle_since.is_some()
        };
        if closed && app.get_webview_window(PANEL_LABEL).is_some() {
            watch_panel_idle(&app);
        }
    });
}

/// The panel's window is gone.
pub fn on_panel_destroyed<R: Runtime>(app: &AppHandle<R>) {
    crate::wake::voice_gone(app);
    crate::island::nova_gone(app);
    let mut inner = state(app).lock();
    inner.panel_loaded = false;
    inner.panel_retiring = false;
    inner.panel_idle_since = None;
}

pub fn notify<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    // The plugin isn't there in tests with the mock runtime; `notification()` would panic.
    if app.try_state::<tauri_plugin_notification::Notification<R>>().is_none() {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

/// NOVA speaks up by itself: a notification, and the panel's page says it, also with
/// its window closed or a game in front. The page is made first if it never opened.
pub fn announce<R: Runtime>(app: &AppHandle<R>, text: String) {
    notify(app, "NOVA", &text);
    let app = app.clone();
    std::thread::spawn(move || {
        let (loaded, creating) = {
            let mut inner = state(&app).lock();
            let exists = inner.panel_creating || (!inner.panel_retiring && app.get_webview_window(PANEL_LABEL).is_some());
            inner.panel_creating |= !exists;
            // The page is about to speak: it isn't idle until it says so (`assistant_headless_done`).
            inner.panel_idle_since = None;
            (inner.panel_loaded && !inner.panel_retiring, exists)
        };
        if !loaded && !creating {
            let created = create_panel(&app);
            state(&app).lock().panel_creating = false;
            if let Err(error) = created {
                eprintln!("[NOVA] assistant panel unavailable: {error}");
                return;
            }
        }
        for _ in 0..80 {
            if state(&app).lock().panel_loaded {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if let Some(panel) = app.get_webview_window(PANEL_LABEL) {
            crate::desktop::set_page_visible(&panel, true);
        }
        let _ = app.emit_to(PANEL_LABEL, EVENT_NOTICE, NoticeEvent { text });
    });
}

#[derive(Clone, Serialize)]
struct NoticeEvent {
    text: String,
}

/// A game is in front and NOVA's window isn't open, so nobody can see or click anything of NOVA's.
pub fn in_game<R: Runtime>(app: &AppHandle<R>) -> bool {
    !state(app).lock().panel_open && fullscreen_in_front()
}

/// Wakes NOVA in the panel's page without showing its window or taking the
/// game's focus. The page counts as visible meanwhile, so its timers keep their pace.
fn wake_without_panel<R: Runtime>(app: &AppHandle<R>, call: WakeCall, loaded: bool) {
    // A voice-only turn begins in the page: it isn't idle until the turn is over.
    let loaded = {
        let mut inner = state(app).lock();
        inner.panel_idle_since = None;
        // Looked at once more together with leaving the call there: a page that got ready in
        // between would never ask for it.
        let loaded = loaded || (inner.panel_loaded && !inner.panel_retiring);
        if !loaded {
            inner.pending_wake = Some(call.clone());
        }
        loaded
    };
    if loaded {
        if let Some(panel) = app.get_webview_window(PANEL_LABEL) {
            crate::desktop::set_page_visible(&panel, true);
        }
        let _ = app.emit_to(PANEL_LABEL, EVENT_WAKE, call);
        return;
    }
    let creating = {
        let mut inner = state(app).lock();
        std::mem::replace(&mut inner.panel_creating, true)
    };
    if creating || panel_window(app).is_some() {
        state(app).lock().panel_creating = creating;
        return;
    }
    // The page picks the wake-up up when it reports ready: see `assistant_panel_ready`.
    let app = app.clone();
    std::thread::spawn(move || {
        let created = create_panel(&app);
        self::state(&app).lock().panel_creating = false;
        if let Err(error) = created {
            eprintln!("[NOVA] assistant panel unavailable: {error}");
        }
    });
}

/// The voice-only turn in a game is over.
#[tauri::command]
pub async fn assistant_headless_done<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<()> {
    let closed = {
        let mut inner = state(&app).lock();
        if !inner.panel_open {
            inner.panel_idle_since = Some(Instant::now());
        }
        !inner.panel_open
    };
    if closed {
        crate::desktop::set_page_visible(&window, false);
        watch_panel_idle(&app);
    }
    Ok(())
}

/// NOVA Live starts: the engine's page, the app list and the AI's cache are ready before the
/// first command, not made for it (the page alone takes a second or two).
pub fn ready_for_live<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move { crate::agent::prewarm(&handle).await });
    // The island shows that the microphone is open, also while the user keeps it switched off.
    crate::island::prepare(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let there = {
            let mut inner = state(&app).lock();
            let there = inner.panel_creating || (!inner.panel_retiring && app.get_webview_window(PANEL_LABEL).is_some());
            inner.panel_creating |= !there;
            there
        };
        if !there {
            let created = create_panel(&app);
            let mut inner = state(&app).lock();
            inner.panel_creating = false;
            // Nothing under way in it yet: after Live it may go again (`watch_panel_idle`).
            inner.panel_idle_since = Some(Instant::now());
            drop(inner);
            match created {
                Ok(_) => watch_panel_idle(&app),
                Err(error) => eprintln!("[NOVA] assistant panel unavailable: {error}"),
            }
        }
        // What was installed since NOVA started can be opened by its name too.
        let apps = app.state::<crate::apps::AppCatalog>();
        let _ = apps.scanned(apps.older_than(Duration::from_secs(5 * 60)));
    });
}

/// NOVA Live hands a request to the AI: into the panel if it is open, else to the page
/// unseen. Opening the panel for every request would take time and cover what the user
/// works in; the island shows what happens, and asks there when something needs a yes.
pub fn hand_on<R: Runtime>(app: &AppHandle<R>, request: String) {
    let open = {
        let mut inner = state(app).lock();
        // The conversation before is just closing: that is done with this, or `hide_panel` would
        // send the page to sleep in the middle of the request.
        if inner.collapsing {
            inner.panel_open = false;
            inner.collapsing = false;
        }
        inner.panel_open
    };
    wake_with(app, crate::wake::Source::Typed, false, false, Some(request), !open, false);
}

/// "Stopp" in NOVA Live: NOVA falls silent, and what the page was about to begin with is off.
pub fn be_quiet<R: Runtime>(app: &AppHandle<R>) {
    let waiting = {
        let mut inner = state(app).lock();
        let ours = inner.pending_wake.as_ref().is_some_and(|call| call.source == crate::wake::Source::Typed && call.headless);
        if ours { inner.pending_wake.take() } else { None }
    };
    if waiting.is_none() {
        let _ = app.emit_to(PANEL_LABEL, EVENT_QUIET, ());
    }
}

/// NOVA's page is there and takes requests.
pub fn page_ready<R: Runtime>(app: &AppHandle<R>) -> bool {
    let inner = state(app).lock();
    inner.panel_loaded && !inner.panel_retiring
}

/// NOVA's page took nothing on, although it is there: its process has ended (short of memory, a
/// graphics driver that started over after the PC slept) or hangs, and Windows leaves it like that.
/// Loaded again it is there for the next wish; otherwise none would come through any more until
/// NOVA itself is started again.
pub fn load_page_again<R: Runtime>(app: &AppHandle<R>) {
    let Some(panel) = panel_window(app) else { return };
    crate::faultlog::note("NOVA", || "Die Seite für die KI rührt sich nicht, sie wird neu geladen".into());
    state(app).lock().load_again();
    // Neither its voice nor what it showed ends by itself now.
    crate::wake::voice_gone(app);
    crate::island::nova_gone(app);
    if let Err(error) = panel.reload() {
        eprintln!("[NOVA] assistant panel doesn't load again: {error}");
    }
}

/// "Hey NOVA" or a double clap: opens the panel, or asks an open one to listen.
pub fn wake<R: Runtime>(app: &AppHandle<R>, source: crate::wake::Source, listen: bool, chime: bool, request: Option<String>) {
    let headless = in_game(app);
    wake_with(app, source, listen, chime, request, headless, false);
}

/// From the island itself (a click on it, or typing into it): the user is looking at it, so
/// never the voice-only turn a game gets, whatever fills the screen.
pub fn wake_from_island<R: Runtime>(app: &AppHandle<R>, source: crate::wake::Source, listen: bool, chime: bool, request: Option<String>) {
    wake_with(app, source, listen, chime, request, false, false);
}

fn wake_with<R: Runtime>(app: &AppHandle<R>, source: crate::wake::Source, listen: bool, chime: bool, request: Option<String>, headless: bool, toggle: bool) {
    if listen && request.is_none() {
        crate::control::hud::doing(app, "hört zu …");
    }
    let hears = !listen || crate::voice::can_listen(app);
    let call = WakeCall { source, listen, hears, chime, headless, request, toggle };
    // While NOVA greets: get recognition, the voice and the AI provider's cache ready.
    if listen {
        crate::voice::prepare(app);
    }
    crate::tts::warm(app);
    let (open, loaded) = {
        let inner = state(app).lock();
        (inner.panel_open && !inner.collapsing, inner.panel_loaded && !inner.panel_retiring)
    };
    // The question is here already and goes out in a moment: warming the cache beside it is the
    // whole prompt twice, and with a small plan's limit per minute the question was refused.
    if call.request.is_none() || !loaded {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move { crate::agent::prewarm(&handle).await });
    }
    if headless {
        wake_without_panel(app, call, loaded);
        return;
    }
    if open && loaded {
        let _ = app.emit_to(PANEL_LABEL, EVENT_WAKE, call);
        return;
    }
    state(app).lock().pending_wake = Some(call);
    expand(app);
}

/// Tray menu, command palette, shortcut: NOVA listens; while it listens, thinks or speaks, the
/// same ends that. Only the engine's page knows which (a finished reply may still be on
/// screen, and then the shortcut means "listen again"), so it decides.
pub fn toggle<R: Runtime>(app: &AppHandle<R>) {
    let (open, loaded) = {
        let inner = state(app).lock();
        (inner.panel_open && !inner.collapsing, inner.panel_loaded && !inner.panel_retiring)
    };
    // Asked again before the page was even there: the user changed their mind.
    if open && !loaded {
        request_collapse(app);
        return;
    }
    let headless = in_game(app);
    wake_with(app, crate::wake::Source::Click, true, true, None, headless, true);
}

/// Global shortcut: talk to NOVA, or end the conversation.
pub fn on_shortcut<R: Runtime>(app: &AppHandle<R>) {
    toggle(app);
}

fn register_shortcut<R: Runtime>(app: &AppHandle<R>, shortcut: Option<Shortcut>) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    let previous = state(app).lock().registered.take();
    if let Some(previous) = previous {
        let _ = shortcuts.unregister(previous);
    }
    if let Some(shortcut) = shortcut {
        shortcuts.register(shortcut).map_err(|_| "Diese Tastenkombination benutzt schon eine andere App. Nimm eine andere.".to_string())?;
        state(app).lock().registered = Some(shortcut);
    }
    Ok(())
}

/// Startup: register the shortcut according to the saved preferences.
pub fn init<R: Runtime>(app: &AppHandle<R>, prefs: AssistantPrefs) {
    let shortcut = parse_shortcut(&prefs.shortcut).ok().flatten();
    state(app).lock().prefs = prefs;
    let error = register_shortcut(app, shortcut).err();
    state(app).lock().shortcut_error = error;
}

/// Whether a fullscreen app, game or presentation is in front. Windows' own report says
/// "busy" for any window that covers a display, also for a while after it closed and for
/// NOVA's own overlay; NOVA hid its island and dot then (1.13.2 fix). So "busy" counts only
/// when the window in front really fills its display and isn't NOVA's.
#[cfg(windows)]
pub(crate) fn fullscreen_in_front() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    // SAFETY: a read-only query of the shell's notification state.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE => true,
        Ok(s) if s == QUNS_BUSY => foreground_fills_display(),
        _ => false,
    }
}

/// The window in front belongs to another program and covers its whole display, and it is not
/// merely maximized: with the taskbar hidden (NOVA's dock making way, or Windows' own
/// auto-hide), a maximized window fills the display too, and that is no game or video.
#[cfg(windows)]
fn foreground_fills_display() -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsZoomed};
    // SAFETY: plain queries with valid out pointers.
    unsafe {
        let window = GetForegroundWindow();
        if window.0.is_null() || IsZoomed(window).as_bool() {
            return false;
        }
        // The desktop (and the taskbar) cover the display too, but they are no game: a click on
        // the desktop shortly after a game (Windows still says "busy") hid NOVA's surfaces.
        let mut class = [0u16; 64];
        let len = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(window, &mut class);
        if matches!(String::from_utf16_lossy(&class[..len.max(0) as usize]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        covers((rect.left, rect.top, rect.right, rect.bottom), (info.rcMonitor.left, info.rcMonitor.top, info.rcMonitor.right, info.rcMonitor.bottom))
    }
}

/// `window` covers all of `display` (left, top, right, bottom); fullscreen windows often reach
/// a few pixels beyond. The desktop and maximized windows stop at the taskbar, so they don't
/// (where there is none, `foreground_fills_display` leaves maximized windows out itself).
pub(crate) fn covers(window: (i32, i32, i32, i32), display: (i32, i32, i32, i32)) -> bool {
    window.0 <= display.0 && window.1 <= display.1 && window.2 >= display.2 && window.3 >= display.3
}

#[cfg(not(windows))]
pub(crate) fn fullscreen_in_front() -> bool {
    false
}

/// Whether a presentation is running: nobody wants NOVA answering a clap then.
#[cfg(windows)]
pub(crate) fn presenting() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE};
    // SAFETY: a read-only query of the shell's notification state.
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(s) if s == QUNS_PRESENTATION_MODE)
}

#[cfg(not(windows))]
pub(crate) fn presenting() -> bool {
    false
}

// ---------------------------------------------------------------------------
// Menus
// ---------------------------------------------------------------------------

const MENU_TALK: &str = "assistant-talk";
const MENU_OPEN: &str = "assistant-open";
const MENU_SETTINGS: &str = "assistant-settings";
const MENU_QUIT: &str = "assistant-quit";
const MENU_LISTEN: &str = "assistant-listen";
const MENU_PLAY: &str = "assistant-play";
const MENU_NEXT: &str = "assistant-next";

/// Handles the assistant's items in the tray and island menus.
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    match event.id().as_ref() {
        MENU_PLAY | MENU_NEXT => {
            let action = if event.id().as_ref() == MENU_PLAY { "toggle" } else { "next" };
            // Off the main thread: asking the player can take a moment.
            std::thread::spawn(move || {
                let _ = crate::media::platform::control(action);
            });
        }
        MENU_TALK => toggle(app),
        MENU_OPEN => open_main(app, None),
        MENU_SETTINGS => open_main(app, Some(("settings", "assistant"))),
        MENU_QUIT => app.exit(0),
        MENU_LISTEN => crate::wake::toggle_muted(app),
        _ => {}
    }
}

/// The tray's "Mit NOVA sprechen" item.
pub fn tray_item<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<MenuItem<R>> {
    MenuItem::with_id(app, MENU_TALK, "Mit NOVA sprechen", true, None::<&str>)
}

/// Opens NOVA's main window, at `route` (and in Settings at `section`) if one is given.
fn open_main<R: Runtime>(app: &AppHandle<R>, at: Option<(&'static str, &'static str)>) {
    // The always-on-top panel would cover the window it opens; a pinned one stays on purpose.
    if !state(app).lock().prefs.panel_pinned {
        request_collapse(app);
    }
    match at {
        Some((route, section)) => crate::desktop::open_main_at(app, route, section),
        None => crate::desktop::show_main_window(app),
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantStatus {
    shortcut: String,
    background: bool,
    /// Why the saved shortcut couldn't be registered at startup.
    shortcut_error: Option<String>,
    default_shortcut: &'static str,
    panel_open: bool,
    panel_pinned: bool,
}

fn status<R: Runtime>(app: &AppHandle<R>) -> AssistantStatus {
    let inner = state(app).lock();
    AssistantStatus {
        shortcut: inner.prefs.shortcut.clone(),
        background: inner.prefs.background,
        shortcut_error: inner.shortcut_error.clone(),
        default_shortcut: DEFAULT_SHORTCUT,
        panel_open: inner.panel_open,
        panel_pinned: inner.prefs.panel_pinned,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrefsUpdate {
    shortcut: String,
    background: bool,
}

#[tauri::command]
pub async fn assistant_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<AssistantStatus> {
    Ok(status(&app))
}

/// Applies new preferences. A shortcut that can't be registered is rejected
/// and nothing changes; the previous shortcut stays active.
#[tauri::command]
pub async fn assistant_configure<R: Runtime>(app: AppHandle<R>, update: PrefsUpdate) -> CommandResult<AssistantStatus> {
    let shortcut_text = update.shortcut.trim().to_string();
    let shortcut = parse_shortcut(&shortcut_text)?;
    let previous = state(&app).lock().prefs.clone();

    if shortcut_text != previous.shortcut || state(&app).lock().shortcut_error.is_some() {
        if let Err(error) = register_shortcut(&app, shortcut) {
            let restored = register_shortcut(&app, parse_shortcut(&previous.shortcut).ok().flatten()).err();
            state(&app).lock().shortcut_error = restored;
            return Err(error);
        }
        state(&app).lock().shortcut_error = None;
    }

    let prefs = {
        let mut inner = state(&app).lock();
        inner.prefs.shortcut = shortcut_text;
        inner.prefs.background = update.background;
        inner.prefs.clone()
    };
    save_prefs(&app, &prefs);
    let status = status(&app);
    let _ = app.emit(EVENT_PREFS, status.clone());
    Ok(status)
}

/// Pins the panel where it is, or lets it be moved again.
#[tauri::command]
pub async fn assistant_panel_pin<R: Runtime>(app: AppHandle<R>, pinned: bool) -> CommandResult<AssistantStatus> {
    let prefs = {
        let mut inner = state(&app).lock();
        inner.prefs.panel_pinned = pinned;
        inner.prefs.clone()
    };
    save_prefs(&app, &prefs);
    let status = status(&app);
    let _ = app.emit(EVENT_PREFS, status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn assistant_toggle<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    toggle(&app);
    Ok(())
}

#[tauri::command]
pub async fn assistant_collapse<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    request_collapse(&app);
    Ok(())
}

/// The panel finished its exit animation for `generation`.
#[tauri::command]
pub async fn assistant_panel_hidden<R: Runtime>(app: AppHandle<R>, generation: u64) -> CommandResult<()> {
    hide_panel(&app, generation);
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelView {
    open: bool,
    origin: Corner,
    wake: Option<WakeCall>,
    /// The conversation of the panel before this one (ended for being idle), as its page wrote it.
    snapshot: Option<String>,
}

/// The panel's page has loaded: show it if it was requested meanwhile.
#[tauri::command]
pub async fn assistant_panel_ready<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<PanelView> {
    if window.label() != PANEL_LABEL {
        return Err("Das geht nur im NOVA-Panel".into());
    }
    let (open, wake, snapshot, asked_at) = {
        let mut inner = state(&app).lock();
        inner.panel_loaded = true;
        let waiting = inner.pending_wake.as_ref().is_some_and(|call| call.headless);
        let wake = if inner.panel_open || waiting { inner.pending_wake.take() } else { None };
        (inner.panel_open, wake, inner.panel_snapshot.take(), inner.panel_asked_at.take())
    };
    if let Some(asked_at) = asked_at {
        crate::performance::note_panel_opened(&app, asked_at.elapsed().as_millis() as u64);
    }
    if open {
        // Closed and reopened during the first load: the page may have been marked hidden.
        // Never shown (NOVA 2.0): the island shows the conversation.
        crate::desktop::set_page_visible(&window, true);
    } else if wake.is_some() {
        crate::desktop::set_page_visible(&window, true);
    }
    Ok(PanelView { open, origin: Corner::default(), wake, snapshot })
}

/// The panel's page agrees to go (see `watch_panel_idle`): nothing is under way
/// in it. Its conversation is kept for the next panel, and the window with its
/// page ends. Refused if the panel was opened or woken in the meantime.
#[tauri::command]
pub async fn assistant_panel_retire<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, snapshot: String) -> CommandResult<()> {
    if window.label() != PANEL_LABEL {
        return Err("Das geht nur im NOVA-Panel".into());
    }
    if snapshot.len() > LARGEST_SNAPSHOT {
        return Err("Das Gespräch ist zu groß, um es ohne seine Seite aufzuheben".into());
    }
    {
        let mut inner = state(&app).lock();
        if inner.panel_open || inner.panel_idle_since.is_none() || inner.pending_wake.is_some() || inner.panel_retiring {
            return Err("Das Panel ist gerade in Benutzung".into());
        }
        inner.panel_retiring = true;
        inner.panel_loaded = false;
        inner.panel_snapshot = Some(snapshot);
    }
    if let Err(error) = window.destroy() {
        // Still there after all: it goes on as before.
        let mut inner = state(&app).lock();
        inner.panel_retiring = false;
        inner.panel_loaded = true;
        inner.panel_snapshot = None;
        return Err(error.to_string());
    }
    Ok(())
}

/// NOVA's right-click menu, opened by Nova Island (named after the dot that opened it
/// before NOVA 2.0). Synchronous so the menu runs on the main thread.
#[tauri::command]
pub fn assistant_dot_menu<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<()> {
    let open = state(&app).lock().panel_open;
    // What plays right now, when the player tells: the smallest music player there is.
    // On its own thread: this one is the UI's, and Windows' media session needs another kind.
    let playing = std::thread::spawn(|| crate::media::platform::state().ok().flatten()).join().ok().flatten().filter(|media| !media.title().is_empty());
    let build = || -> tauri::Result<Menu<R>> {
        let talk = MenuItem::with_id(&app, MENU_TALK, if open { "Gespräch beenden" } else { "Mit NOVA sprechen" }, true, None::<&str>)?;
        let main = MenuItem::with_id(&app, MENU_OPEN, "NOVA öffnen", true, None::<&str>)?;
        let settings = MenuItem::with_id(&app, MENU_SETTINGS, "NOVA-Einstellungen …", true, None::<&str>)?;
        let quit = MenuItem::with_id(&app, MENU_QUIT, "NOVA beenden", true, None::<&str>)?;
        let separator = PredefinedMenuItem::separator(&app)?;
        let music_line = PredefinedMenuItem::separator(&app)?;
        let listen = crate::wake::listening(&app).map(|on| MenuItem::with_id(&app, MENU_LISTEN, if on { "Zuhören pausieren" } else { "Zuhören fortsetzen" }, true, None::<&str>)).transpose()?;
        let song = playing.as_ref().map(|media| MenuItem::with_id(&app, "assistant-song", media.track().chars().take(50).collect::<String>(), false, None::<&str>)).transpose()?;
        let play = playing.as_ref().map(|media| MenuItem::with_id(&app, MENU_PLAY, if media.is_playing() { "Pause" } else { "Abspielen" }, true, None::<&str>)).transpose()?;
        let next = playing.as_ref().map(|_| MenuItem::with_id(&app, MENU_NEXT, "Nächster Titel", true, None::<&str>)).transpose()?;
        let mut items: Vec<&dyn tauri::menu::IsMenuItem<R>> = Vec::new();
        if let (Some(song), Some(play), Some(next)) = (&song, &play, &next) {
            items.extend([song as &dyn tauri::menu::IsMenuItem<R>, play, next, &music_line]);
        }
        items.push(&talk);
        if let Some(listen) = &listen {
            items.push(listen);
        }
        items.extend([&main as &dyn tauri::menu::IsMenuItem<R>, &settings, &separator, &quit]);
        Menu::with_items(&app, &items)
    };
    let menu = build().map_err(|e| e.to_string())?;
    window.popup_menu(&menu).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn assistant_open_main<R: Runtime>(app: AppHandle<R>, section: Option<String>) -> CommandResult<()> {
    if let Some(route) = ["productivity", "routines", "media"].into_iter().find(|route| section.as_deref() == Some(route)) {
        open_main(&app, Some((route, "")));
        return Ok(());
    }
    let section = match section.as_deref() {
        None => None,
        Some("assistant") => Some("assistant"),
        Some("assistant-brain") => Some("assistant-brain"),
        Some("ai") => Some("ai"),
        Some("finder") => Some("finder"),
        Some(other) => return Err(format!("Den Bereich „{other}“ gibt es in den Einstellungen nicht")),
    };
    open_main(&app, section.map(|section| ("settings", section)));
    Ok(())
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    accent: Option<Value>,
    transparency: Option<bool>,
    motion: Option<String>,
    display_name: Option<String>,
    backdrop_gradient: Option<Value>,
    ui_font: Option<String>,
}

/// The appearance subset of the persisted settings document ({ state, version }).
fn appearance_from(document: &Value) -> Appearance {
    let settings = document.get("state").unwrap_or(document);
    Appearance {
        accent: settings.get("accent").filter(|v| v.is_object()).cloned(),
        transparency: settings.get("transparency").and_then(Value::as_bool),
        motion: settings.get("motion").and_then(Value::as_str).map(|m| m.chars().take(16).collect()),
        display_name: settings.get("displayName").and_then(Value::as_str).map(|n| n.chars().take(40).collect()),
        backdrop_gradient: settings.get("backdropGradient").filter(|v| v.is_object()).cloned(),
        ui_font: settings.get("uiFont").and_then(Value::as_str).map(|f| f.chars().take(16).collect()),
    }
}

/// Accent, motion and name for the assistant windows, which don't get the
/// full settings document.
#[tauri::command]
pub async fn assistant_appearance(db: tauri::State<'_, Database>) -> CommandResult<Appearance> {
    let raw = db.with(|conn| crate::storage::kv_get(conn, SETTINGS_KEY))?;
    Ok(raw.and_then(|r| serde_json::from_str::<Value>(&r).ok()).map(|doc| appearance_from(&doc)).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_that_closed_takes_no_later_request_with_it() {
        let handed_on = || WakeCall { source: crate::wake::Source::Typed, listen: false, hears: true, chime: false, headless: true, request: Some("Mal ein Haus".into()), toggle: false };
        // Woken and closed again before the page was there: that call is off.
        let mut inner = Inner { panel_open: true, collapsing: true, pending_wake: Some(handed_on()), ..Inner::default() };
        assert!(inner.close());
        assert!(!inner.panel_open && !inner.collapsing && inner.pending_wake.is_none() && inner.panel_idle_since.is_some());
        // Closing falls back on itself a moment later. NOVA Live has handed on something since.
        inner.pending_wake = Some(handed_on());
        inner.panel_idle_since = None;
        assert!(!inner.close());
        assert!(inner.pending_wake.is_some() && inner.panel_idle_since.is_none());
    }

    #[test]
    fn a_page_loaded_again_gets_the_next_wish_once_it_is_there() {
        let call = |request: &str| WakeCall { source: crate::wake::Source::Typed, listen: false, hears: true, chime: false, headless: true, request: Some(request.into()), toggle: false };
        let mut inner = Inner { panel_loaded: true, panel_open: true, pending_wake: Some(call("Mal ein Haus")), ..Inner::default() };
        inner.load_again();
        // Not ready, so the next one waits for it; the one that got stuck is over.
        assert!(!inner.panel_loaded && inner.pending_wake.is_none());
        assert!(inner.panel_open, "a conversation that is open goes on in it");
    }

    #[test]
    fn validates_shortcuts() {
        assert!(parse_shortcut("Ctrl+Alt+Space").unwrap().is_some());
        assert!(parse_shortcut("Super+Shift+N").unwrap().is_some());
        assert_eq!(parse_shortcut("  ").unwrap(), None);
        assert!(parse_shortcut("Shift+A").is_err());
        assert!(parse_shortcut("A").is_err());
        assert!(parse_shortcut("Ctrl+Nope").is_err());
        assert!(parse_shortcut(&"Ctrl+".repeat(20)).is_err());
    }

    #[test]
    fn preferences_fill_in_defaults() {
        let prefs: AssistantPrefs = serde_json::from_str(r#"{"panelPinned":true}"#).unwrap();
        assert!(prefs.panel_pinned && prefs.background);
        assert_eq!(prefs.shortcut, DEFAULT_SHORTCUT);
        assert!(serde_json::from_str::<PrefsUpdate>(r#"{"shortcut":"","background":false,"enabled":true}"#).is_err(), "nothing but what can be set");
    }

    #[test]
    fn preferences_from_before_nova_2_still_load() {
        // What 1.14 stored, the dot's look and places included.
        let shown = r#"{"enabled":true,"placement":"taskbar","corner":"topLeft","look":{"style":"ring","diameter":30},"shortcut":"Ctrl+Alt+Space","background":false,"hideInFullscreen":true,"position":{"x":-10,"y":20},"taskbarSpot":300,"panelPosition":{"x":5,"y":5},"panelPinned":true}"#;
        let prefs = prefs_from(shown);
        assert_eq!(prefs.shortcut, "Ctrl+Alt+Space");
        assert!(prefs.panel_pinned);
        // A shown dot kept NOVA running in the background: so it still does.
        assert!(prefs.background);
        // Written again, nothing of the dot is left.
        let written = serde_json::to_value(&prefs).unwrap();
        assert_eq!(written, serde_json::json!({ "shortcut": "Ctrl+Alt+Space", "background": true, "panelPinned": true }));
        // A hidden dot and no background: background stays off (only the island may keep NOVA).
        assert!(!prefs_from(r#"{"enabled":false,"background":false,"shortcut":"Ctrl+Alt+N"}"#).background);
        // Broken documents and shortcuts fall back to the defaults.
        assert_eq!(prefs_from("not json"), AssistantPrefs::default());
        assert_eq!(prefs_from(r#"{"shortcut":"A"}"#).shortcut, DEFAULT_SHORTCUT);
    }

    #[test]
    fn a_closed_panel_goes_after_its_idle_time() {
        let minutes = |m: u64| Some(Duration::from_secs(m * 60));
        assert!(panel_may_retire(false, true, minutes(5), 5, false));
        assert!(panel_may_retire(false, true, minutes(90), 5, false));
        assert!(!panel_may_retire(false, true, Some(Duration::from_secs(299)), 5, false), "not yet");
        // Open, still loading, or busy with a voice-only turn (no idle time runs): it stays.
        assert!(!panel_may_retire(true, true, minutes(60), 5, false));
        assert!(!panel_may_retire(false, false, minutes(60), 5, false));
        assert!(!panel_may_retire(false, true, None, 5, false));
        // A timer rings in the panel's page; and 0 minutes means "keep it".
        assert!(!panel_may_retire(false, true, minutes(60), 5, true));
        assert!(!panel_may_retire(false, true, minutes(600), 0, false));
    }

    /// On this PC: `cargo test --lib real_fullscreen_state -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_fullscreen_state() {
        use windows::Win32::UI::Shell::SHQueryUserNotificationState;
        // SAFETY: read-only query.
        let raw = unsafe { SHQueryUserNotificationState() };
        eprintln!("Windows reports: {raw:?} (2 = busy, 3 = D3D fullscreen, 4 = presentation, 5 = accepts notifications)");
        eprintln!("foreground fills its display: {}, NOVA counts it as fullscreen: {}", foreground_fills_display(), fullscreen_in_front());
    }

    #[test]
    fn only_a_window_filling_its_display_counts_as_fullscreen() {
        let display = (0, 0, 1920, 1080);
        // A game, also one reaching past the edges.
        assert!(covers((0, 0, 1920, 1080), display));
        assert!(covers((-8, -8, 1928, 1088), display));
        // A maximized window ends above the taskbar; NOVA's overlay is a pixel short.
        assert!(!covers((-8, -8, 1928, 1040), display));
        assert!(!covers((0, 0, 1920, 1079), display));
        // On the second display, not the first.
        assert!(!covers((1920, 0, 3840, 1080), display));
        assert!(covers((1920, 0, 3840, 1080), (1920, 0, 3840, 1080)));
    }

    #[test]
    fn appearance_reads_only_its_fields() {
        let doc = serde_json::json!({
            "state": { "accent": { "kind": "preset", "id": "blue" }, "motion": "reduced", "transparency": false, "displayName": "Luca", "weatherPlace": { "name": "Berlin" } },
            "version": 1
        });
        let appearance = appearance_from(&doc);
        assert_eq!(appearance.accent, Some(serde_json::json!({ "kind": "preset", "id": "blue" })));
        assert_eq!(appearance.motion.as_deref(), Some("reduced"));
        assert_eq!(appearance.transparency, Some(false));
        assert_eq!(appearance.display_name.as_deref(), Some("Luca"));
        assert_eq!(appearance_from(&serde_json::json!("garbage")), Appearance::default());
    }
}
