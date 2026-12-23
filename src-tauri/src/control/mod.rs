//! NOVA PC Control (1.13): showing where to click, clicking and typing for the user,
//! and playing Minecraft on request. The agent's tools (`agent/tools.rs`: show_on_screen,
//! mouse, game_control) call into here; this module keeps the rules in one place:
//!
//! - Nothing happens unnoticed: while NOVA works the PC, the mouse pointer is NOVA's own
//!   (`pointer`) and glides visibly. Outside NOVA Live a banner says so as well and a marker
//!   shows where it clicks; in Live the user asked for quiet hands, and the island tells.
//! - The user can always take back control: moving the mouse, clicking or pressing a key
//!   stops NOVA at once and cancels the request (`input`), and so does "Stopp".
//! - Control ends with the request: keys are let go, markers and banner disappear.
//! - Clicks need the user's OK like every other change (agent approval modes); games
//!   only after the user allowed game control in Settings → Steuerung, only Minecraft,
//!   and only for a limited time per request.

pub mod bridge;
pub mod draw;
pub mod hud;
pub mod input;
pub mod minecraft;
pub mod overlay;
pub mod pointer;
pub mod view;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use crate::agent::pc;
use crate::storage::Database;
use overlay::{Mark, MarkKind};

const PREFS_KEY: &str = "nova.control";
/// What the user sees while Baritone plays for them.
const BOT_BANNER: &str = "NOVA spielt mit Baritone · umschauen geht, WASD, Leertaste, Esc oder Klick stoppt";
/// What the user sees while NOVA has mouse and keyboard.
const BANNER: &str = "NOVA steuert Maus und Tastatur · Maus bewegen oder eine Taste drücken stoppt sofort";
/// The zoomed check of a marker: this many screen pixels around it.
const ZOOM: i32 = 320;
/// How long a "click here" marker waits for the user at most.
pub const MAX_WAIT_SECONDS: u64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlPrefs {
    /// NOVA may play Minecraft for the user (off until they turn it on).
    pub games: bool,
    /// How long one request may control a game.
    pub game_minutes: u32,
    /// Servers where NOVA may move the player with Baritone (singleplayer always).
    pub allowed_servers: Vec<String>,
    /// NOVA keeps its bridge and Baritone in every Fabric profile by itself (1.13.2).
    pub auto_setup: bool,
    /// Mods folders of clients NOVA can't find by itself (Lunar, NoRisk, Feather).
    pub custom_folders: Vec<bridge::CustomFolder>,
}

impl Default for ControlPrefs {
    fn default() -> Self {
        ControlPrefs { games: false, game_minutes: 10, allowed_servers: Vec::new(), auto_setup: true, custom_folders: Vec::new() }
    }
}

/// What NOVA remembers about Minecraft folders: games it saw running (their folders) and the
/// Baritone jars it put somewhere (only those it may take out again).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct MinecraftMemory {
    seen: Vec<String>,
    placed: Vec<String>,
}

const MEMORY_KEY: &str = "nova.control.minecraft";

fn memory<R: Runtime>(app: &AppHandle<R>) -> MinecraftMemory {
    app.try_state::<Database>()
        .and_then(|db| db.with(|c| crate::storage::kv_get(c, MEMORY_KEY)).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_memory<R: Runtime>(app: &AppHandle<R>, memory: &MinecraftMemory) {
    if let (Ok(raw), Some(db)) = (serde_json::to_string(memory), app.try_state::<Database>()) {
        let _ = db.with(|c| crate::storage::kv_set(c, MEMORY_KEY, &raw));
    }
}

fn seen_dirs(memory: &MinecraftMemory) -> Vec<std::path::PathBuf> {
    memory.seen.iter().map(std::path::PathBuf::from).collect()
}

fn known_profiles<R: Runtime>(app: &AppHandle<R>) -> Vec<bridge::Profile> {
    bridge::profiles(&seen_dirs(&memory(app)), &prefs(app).custom_folders)
}

/// Where NOVA keeps the Baritone jars it downloaded (so the next profile needs no download).
fn baritone_cache<R: Runtime>(app: &AppHandle<R>) -> std::path::PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("minecraft")
}

/// Sets one profile up and remembers what NOVA placed or took away.
async fn set_up_profile<R: Runtime>(app: &AppHandle<R>, profile: &bridge::Profile) -> Result<bridge::Setup, String> {
    let ours: Vec<std::path::PathBuf> = memory(app).placed.iter().map(std::path::PathBuf::from).collect();
    let setup = bridge::set_up(profile, &ours, &baritone_cache(app)).await?;
    if !setup.placed.is_empty() || !setup.removed.is_empty() {
        let mut memory = memory(app);
        memory.placed.retain(|p| !setup.removed.iter().any(|r| r.display().to_string() == *p));
        for placed in &setup.placed {
            let placed = placed.display().to_string();
            if !memory.placed.contains(&placed) {
                memory.placed.push(placed);
            }
        }
        save_memory(app, &memory);
    }
    Ok(setup)
}

/// One round of keeping things set up: games running now are remembered (any launcher), and
/// every profile with its own folder gets NOVA Bridge and Baritone for its version.
async fn keep_set_up<R: Runtime>(app: &AppHandle<R>) {
    let prefs = prefs(app);
    if !prefs.games || !prefs.auto_setup {
        return;
    }
    let running = tauri::async_runtime::spawn_blocking(bridge::running_game_dirs).await.unwrap_or_default();
    let mut memory = memory(app);
    let mut changed = false;
    for dir in running {
        let dir = dir.display().to_string();
        if !memory.seen.iter().any(|s| s.eq_ignore_ascii_case(&dir)) {
            memory.seen.push(dir);
            changed = true;
        }
    }
    if memory.seen.len() > 40 {
        let drop = memory.seen.len() - 40;
        memory.seen.drain(..drop);
    }
    if changed {
        save_memory(app, &memory);
    }
    let profiles = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || known_profiles(&app)).await.unwrap_or_default()
    };
    for profile in profiles.iter().filter(|p| p.automatic) {
        match set_up_profile(app, profile).await {
            Ok(setup) if !setup.said.is_empty() => {
                let later = if profile.running { " Ab dem nächsten Start von Minecraft dabei." } else { "" };
                crate::assistant::notify(app, "NOVA Bridge", &format!("{}.{later}", setup.said.join(". ")));
            }
            Ok(_) => {}
            Err(error) => eprintln!("[NOVA] Minecraft setup of {}: {error}", profile.name),
        }
    }
}

fn save_prefs<R: Runtime>(app: &AppHandle<R>, next: &ControlPrefs) -> Result<(), String> {
    let raw = serde_json::to_string(next).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| crate::storage::kv_set(c, PREFS_KEY, &raw))
}

pub fn prefs<R: Runtime>(app: &AppHandle<R>) -> ControlPrefs {
    app.try_state::<Database>()
        .and_then(|db| db.with(|c| crate::storage::kv_get(c, PREFS_KEY)).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// A Baritone job was started in this request (stopped when the request ends).
static BRIDGE_JOB: Mutex<bool> = Mutex::new(false);
/// NOVA worked with the game in this request (it lets Minecraft pause on focus loss again after).
static BRIDGE_TOUCHED: Mutex<bool> = Mutex::new(false);

/// When the current request started controlling a game.
static GAME_SINCE: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wires "the user took back control" to cancelling NOVA's request. Called once at start.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    pointer::init(app);
    let handle = app.clone();
    input::on_user_takes_over(move || {
        pointer::hide();
        crate::agent::cancel_run(&handle);
        overlay::clear(&handle);
        crate::nova_live::taken_back(&handle);
    });
    // Minecraft profiles stay set up by themselves: soon after start, then twice a minute.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            keep_set_up(&app).await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

/// A new request: nothing from the last one is still stopping it.
pub fn turn_started() {
    input::reset();
    view::forget();
}

/// The request is over: control goes back to the user.
pub fn turn_ended<R: Runtime>(app: &AppHandle<R>) {
    // Baritone never goes on alone after NOVA's request ended, and Minecraft pauses on focus loss again.
    let job = std::mem::take(&mut *lock(&BRIDGE_JOB));
    let touched = std::mem::take(&mut *lock(&BRIDGE_TOUCHED));
    if job || touched {
        std::thread::spawn(move || {
            if let Ok(connection) = bridge::connect() {
                if job {
                    let _ = bridge::call(&connection, "stop", serde_json::json!({}));
                }
                let _ = bridge::call(&connection, "release", serde_json::json!({}));
            }
        });
    }
    input::release_all();
    input::end_takeover();
    view::forget();
    pointer::hide();
    *lock(&GAME_SINCE) = None;
    hud::answer_keys(app, false);
    hud::done(app);
    overlay::clear(app);
    crate::nova_live::work_done();
}

/// "Stopp" in the panel or by voice.
pub fn stop<R: Runtime>(app: &AppHandle<R>) {
    input::stop("Von dir gestoppt. NOVA macht erst weiter, wenn du es sagst.");
    input::end_takeover();
    pointer::hide();
    overlay::clear(app);
}

fn take_over<R: Runtime>(app: &AppHandle<R>) {
    // Work that was stopped and comes to this only now: nobody would give the mouse back after it.
    if input::called_off().is_err() {
        return;
    }
    // Before the watch begins: it judges by it.
    let live = crate::nova_live::on();
    input::set_quick(live);
    // A bot let the user look around. NOVA's own hand on the mouse is another matter.
    if !input::in_takeover() || input::in_relaxed_takeover() {
        input::begin_takeover();
    }
    if !live {
        overlay::banner(app, Some(BANNER.into()));
    }
}

/// NOVA types, presses or clicks something now: the pointer shows it until the request ends.
/// In Live, Esc stops it like everything else, a long text too; their mouse stays the user's
/// (`input::in_live`: these aren't NOVA's hands on it).
pub fn at_work<R: Runtime>(app: &AppHandle<R>) {
    pointer::show(app);
    if crate::nova_live::on() && !input::in_takeover() {
        take_over(app);
    }
}

/// NOVA asks the user something (a confirmation card): mouse and keyboard are theirs
/// while they answer. The next mouse or game action takes over again.
pub fn pause_takeover<R: Runtime>(app: &AppHandle<R>) {
    pointer::hide();
    if input::in_takeover() {
        input::end_takeover();
        overlay::banner(app, None);
    }
}

/// A spot on the screen a tool means, in screen pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub radius: i32,
    /// For the user: what is there ("“Speichern” (button) in Paint").
    pub what: String,
    /// Named instead of shown: its window comes up first if another one lies over it.
    pub on: Option<On>,
}

/// Where a minimized window has its controls, for now: on no screen.
const NOWHERE: (i32, i32) = (-32000, -32000);
/// A window that was just brought up needs a moment until its controls are where they belong.
const COMES_UP: Duration = Duration::from_millis(200);

impl On {
    /// Where it is now, scrolled into view if need be, and its whole name.
    fn look(&self) -> Result<(Point, String), String> {
        let (kind, name, left, top, width, height) = crate::shell::with_com(false, || pc::element_bounds(&self.target, &self.name, self.kind.as_deref(), self.nth))?;
        let radius = (width.max(height) / 2 + 10).clamp(16, 140);
        let (x, y) = spot_in((left, top, width, height), input::on_a_screen);
        Ok((Point { x, y, radius, what: format!("„{name}“ ({kind}) in {}", self.target.label), on: Some(self.clone()) }, name))
    }

    fn minimized(&self, windows: &[pc::WindowInfo]) -> bool {
        windows.iter().any(|w| w.hwnd == self.target.hwnd && w.minimized)
    }

    /// Whether a click at `spot` would hit another window instead, or no screen at all.
    fn covered(&self, (x, y): (i32, i32), windows: &[pc::WindowInfo]) -> bool {
        !input::on_a_screen(x, y) || under((x, y), true).is_some_and(|(hwnd, pid)| self.is_under((hwnd, input::owner_of(hwnd), pid), windows))
    }

    /// `owner`: the window a dialog belongs to. A menu often names none, so what belongs to
    /// nobody in the list may be its own.
    fn is_under(&self, (hwnd, owner, pid): (isize, isize, u32), windows: &[pc::WindowInfo]) -> bool {
        hwnd != self.target.hwnd && owner != self.target.hwnd && (pid == std::process::id() || windows.iter().any(|w| w.hwnd == hwnd || w.hwnd == owner))
    }

    fn bring_up(&self) -> Result<(), String> {
        pc::window_action(&self.target, pc::WindowVerb::Focus)?;
        input::pause(COMES_UP)
    }

    fn hidden(&self) -> String {
        format!("„{}“ in {} ist gerade verdeckt oder nicht auf dem Bildschirm.", self.name, self.target.label)
    }
}

/// Where to click a control: its middle, or where it still shows when its window hangs over the
/// edge of the screen.
fn spot_in((left, top, width, height): (i32, i32, i32, i32), shows: impl Fn(i32, i32) -> bool) -> (i32, i32) {
    let at = |across: i32, down: i32| (left + width * across / 10, top + height * down / 10);
    [(5, 5), (2, 5), (8, 5), (5, 2), (5, 8)].map(|(across, down)| at(across, down)).into_iter().find(|(x, y)| shows(*x, *y)).unwrap_or(at(5, 5))
}

/// The spot with its window brought up, where it was named and something else lies there.
fn uncovered(point: &Point) -> Result<Point, String> {
    let Some(on) = point.on.as_ref().filter(|on| on.covered((point.x, point.y), &pc::windows())) else { return Ok(point.clone()) };
    on.bring_up()?;
    let (found, _) = on.look()?;
    if on.covered((found.x, found.y), &pc::windows()) { Err(on.hidden()) } else { Ok(found) }
}

/// From x/y in the last screenshot, or an element of a window (exact, via UI Automation).
pub fn resolve(input: &Value, x_key: &str, y_key: &str) -> Result<Point, String> {
    if let Some(element) = input["element"].as_str().map(str::trim).filter(|e| !e.is_empty()) {
        let windows = pc::windows();
        let on = On { target: meant_window(input, &windows)?, name: element.to_string(), kind: input["kind"].as_str().map(str::to_string), nth: input["index"].as_u64().unwrap_or(0) as usize };
        // Minimized it has no place. It gets one once NOVA may bring the window up.
        if on.minimized(&windows) {
            return Ok(Point { x: NOWHERE.0, y: NOWHERE.1, radius: 26, what: format!("„{element}“ in {}", on.target.label), on: Some(on) });
        }
        return on.look().map(|(point, _)| point);
    }
    let (Some(x), Some(y)) = (input[x_key].as_f64(), input[y_key].as_f64()) else {
        return Err(format!("Es fehlen {x_key} und {y_key} (Pixel im letzten Screenshot) oder element und window"));
    };
    let geometry = crate::capture::last_geometry().ok_or("Erst ein Screenshot mit look_at_screen: x und y sind Pixel darin.")?;
    let (sx, sy) = geometry.to_screen(x, y).ok_or_else(|| format!("({x:.0}, {y:.0}) liegt außerhalb des letzten Screenshots ({} × {} px)", geometry.image_width, geometry.image_height))?;
    let radius = (input["radius"].as_f64().unwrap_or(26.0).clamp(10.0, 160.0) * geometry.scale()).round() as i32;
    Ok(Point { x: sx, y: sy, radius, what: format!("({x:.0}, {y:.0}) im letzten Screenshot"), on: None })
}

const ITSELF: &str = "Dort ist NOVAs eigenes Fenster. Sich selbst klickt NOVA nicht an; das machst du.";

/// The window under a point may take NOVA's clicks: not the Registry Editor or Windows'
/// management consoles, not a game with anti-cheat, not NOVA itself. Terminals since 1.13.4,
/// but no right or middle click there: that pastes the clipboard and runs it, unseen.
pub fn may_click(point: &Point, action: MouseAction) -> Result<String, String> {
    let windows = pc::windows();
    // What lies over it now isn't what gets clicked. Only NOVA's panel stays on top of anything
    // that comes up.
    if let Some(on) = point.on.as_ref().filter(|on| on.covered((point.x, point.y), &windows)) {
        if under((point.x, point.y), true).is_some_and(|(hwnd, pid)| pid == std::process::id() && input::stays_on_top(hwnd)) {
            return Err(ITSELF.into());
        }
        return in_window(on.target.label.clone(), on.target.hwnd, action);
    }
    may_click_at(point.x, point.y, action, &windows)
}

/// The window a click there hits. The island lets the mouse through while NOVA has it
/// (island.rs), so what is behind it counts. The dock does for what lies in a window
/// (`dock_aside`, then `through_the_dock`), and around its bar there is nothing of it to see,
/// though its window takes the mouse there while the user's pointer rests on the bar.
fn under(spot: (i32, i32), through_the_dock: bool) -> Option<(isize, u32)> {
    let mut there = input::window_at(spot.0, spot.1)?;
    while there.1 == std::process::id() && looked_through(crate::capture::title_of(there.0).as_deref(), through_the_dock || !crate::dock::shows_at(spot)) {
        there = input::window_behind(there.0, spot.0, spot.1)?;
    }
    Some(there)
}

fn looked_through(title: Option<&str>, dock_too: bool) -> bool {
    title == Some(crate::island::TITLE) || (dock_too && title == Some(crate::dock::TITLE))
}

/// The dock out of the way of what this is for, until it is done. Not where the dock itself was
/// picked in a picture (`seen`): there it is the taskbar. A pointer that only moves is in nobody's
/// way, and may call it.
fn dock_aside(action: MouseAction, seen: impl IntoIterator<Item = (i32, i32)>) -> Option<crate::dock::Aside> {
    (action != MouseAction::Move && !seen.into_iter().any(crate::dock::shows_at)).then(crate::dock::step_aside)
}

fn may_click_at(x: i32, y: i32, action: MouseAction, windows: &[pc::WindowInfo]) -> Result<String, String> {
    // Windows would click at the nearest edge instead: on the Start button, or a window's X.
    if !input::on_a_screen(x, y) {
        return Err("Diese Stelle ist gerade auf keinem Bildschirm (weggescrollt, oder das Fenster ist minimiert).".into());
    }
    let Some((hwnd, pid)) = under((x, y), crate::dock::gives_way()) else { return Ok("Bildschirm".into()) };
    if pid == std::process::id() {
        // The dock is there instead of the taskbar, so NOVA may start things from it. Nothing
        // in it says yes to one of NOVA's own questions.
        if action == MouseAction::Click && crate::capture::title_of(hwnd).as_deref() == Some(crate::dock::TITLE) {
            return Ok(pc::DESKTOP.into());
        }
        // Its main window scrolls like any other; the wheel says yes to nothing.
        if action == MouseAction::Scroll && crate::capture::title_of(hwnd).as_deref() == Some(pc::OWN_TITLE) {
            return Ok(format!("{} (nova)", pc::OWN_TITLE));
        }
        return Err(ITSELF.into());
    }
    // Not in the list: the desktop, the taskbar, an open menu or a dialog. The guard needs its program.
    let label = match windows.iter().find(|w| w.hwnd == hwnd) {
        Some(info) => format!("{} ({})", info.title, info.process),
        None => {
            let process = pc::app_of_window(hwnd);
            if process == "explorer" || process.is_empty() {
                return Ok(pc::DESKTOP.into());
            }
            format!("Menü ({process})")
        }
    };
    in_window(label, hwnd, action)
}

/// The rules for a window, whichever part of it is clicked.
fn in_window(label: String, hwnd: isize, action: MouseAction) -> Result<String, String> {
    if !pc::accepts_input(&label) {
        return Err(format!("In {label} klickt NOVA nicht: Das verändert Windows selbst."));
    }
    if (pc::is_terminal(&label) || pc::is_console(hwnd)) && matches!(action, MouseAction::RightClick | MouseAction::MiddleClick) {
        return Err(format!("In {label} macht NOVA keinen Rechts- oder Mittelklick: Im Terminal fügt das die Zwischenablage ein und führt sie aus. Befehle tippt NOVA dort mit send_input."));
    }
    if pc::is_guarded_game(&label) {
        return Err(format!("In {label} benutzt NOVA die Maus nicht: Der Schutz gegen Schummeln kann das als Betrug werten und das Konto sperren."));
    }
    // `SendInput` would say that all is well.
    if action != MouseAction::Move && pc::out_of_reach(hwnd) {
        return Err(pc::ABOVE_NOVA.replace("{}", &label));
    }
    Ok(label)
}

/// Shows where NOVA will click while the user decides (cleared when the request ends). Not in
/// NOVA Live: nobody is asked there, and the marks were in the way (Luca, 2026-12-21).
pub fn preview<R: Runtime>(app: &AppHandle<R>, point: &Point, label: &str) {
    if crate::nova_live::on() || point.on.as_ref().is_some_and(|on| on.covered((point.x, point.y), &pc::windows())) {
        return;
    }
    overlay::show_mark(app, Mark { x: point.x, y: point.y, radius: point.radius, label: Some(label.to_string()), step: None, kind: MarkKind::Click, anchor: overlay::anchor_at(point.x, point.y) }, false);
}

/// Draws a ring and a crosshair into an RGBA picture.
pub fn draw_marker(rgba: &mut [u8], width: i32, height: i32, cx: i32, cy: i32, radius: i32) {
    let mut put = |x: i32, y: i32| {
        if x >= 0 && y >= 0 && x < width && y < height {
            let i = ((y * width + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[255, 40, 70, 255]);
        }
    };
    let r = radius.max(4) as f64;
    for step in 0..(r * 8.0) as i32 {
        let a = step as f64 / (r * 8.0) * std::f64::consts::TAU;
        for t in [-1.0, 0.0, 1.0] {
            put(cx + ((r + t) * a.cos()).round() as i32, cy + ((r + t) * a.sin()).round() as i32);
        }
    }
    for d in -6..=6 {
        put(cx + d, cy);
        put(cx, cy + d);
    }
}

/// A close-up of the marked spot (as on screen, with the marker drawn in), so the model
/// can check it points at the right thing before the user relies on it.
pub fn zoom(point: &Point) -> Result<String, String> {
    let (left, top) = (point.x - ZOOM / 2, point.y - ZOOM / 2);
    let mut rgba = crate::capture::grab(left, top, ZOOM, ZOOM)?;
    draw_marker(&mut rgba, ZOOM, ZOOM, ZOOM / 2, ZOOM / 2, point.radius.min(ZOOM / 2 - 4));
    let png = crate::shell::encode_png(ZOOM as u32, ZOOM as u32, &rgba)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

/// What a tool hands back: text for the model and maybe a picture.
pub struct Done {
    pub text: String,
    /// Its kind ("image/jpeg") and the picture in base64.
    pub image: Option<(String, String)>,
}

/// Visual guidance: marks the spot and, with `wait`, waits for the user's own click there.
pub fn guide<R: Runtime>(app: &AppHandle<R>, point: &Point, label: &str, step: Option<&str>, wait: bool, timeout: Duration) -> Result<Done, String> {
    // Here the user is the one who clicks: that is no taking back of control.
    pause_takeover(app);
    let point = &match uncovered(point) {
        // Under a window that stays on top, NOVA's own for instance: the user sees the mark and
        // can move that one away.
        Err(_) if input::on_a_screen(point.x, point.y) => point.clone(),
        found => found?,
    };
    let anchor = overlay::anchor_at(point.x, point.y);
    overlay::show_mark(app, Mark { x: point.x, y: point.y, radius: point.radius, label: Some(label.to_string()), step: step.map(str::to_string), kind: MarkKind::Guide, anchor }, false);
    if !wait {
        // The close-up is of what is marked, not of NOVA's island lying over it.
        let _left_out = crate::capture::leave_out_nova(app);
        return Ok(Done {
            text: format!("Marker shown at {} with the label “{label}”. The attached close-up shows the marked spot (red ring): if it isn't on the right thing, call show_on_screen again with corrected x/y. When it is right, call it with wait: true to wait for the user's click.", point.what),
            image: zoom(point).ok().map(|png| ("image/png".into(), png)),
        });
    }
    let waited = input::wait_for_click(point.x, point.y, point.radius + point.radius / 3 + 8, timeout);
    overlay::clear_marks(app);
    Ok(Done {
        text: match waited {
            input::Waited::Clicked => "The user clicked the marked spot. Look at the screen again before marking the next step.".into(),
            input::Waited::Escaped => "The user pressed Esc: they don't want this step now. Stop guiding unless they ask again.".into(),
            input::Waited::TimedOut => format!("The user didn't click the marked spot within {} seconds. The marker is gone; ask whether they need help with it.", timeout.as_secs()),
            input::Waited::Stopped => "Stopped by the user.".into(),
        },
        image: None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    Click,
    DoubleClick,
    RightClick,
    MiddleClick,
    Move,
    Drag,
    Scroll,
}

impl MouseAction {
    pub fn parse(name: &str) -> Option<MouseAction> {
        Some(match name {
            "click" => MouseAction::Click,
            "double_click" => MouseAction::DoubleClick,
            "right_click" => MouseAction::RightClick,
            "middle_click" => MouseAction::MiddleClick,
            "move" => MouseAction::Move,
            "drag" => MouseAction::Drag,
            "scroll" => MouseAction::Scroll,
            _ => return None,
        })
    }

    /// For the user, in front of what it hits: "Klicken: Speichern".
    pub fn verb(self) -> &'static str {
        match self {
            MouseAction::Click => "Klicken",
            MouseAction::DoubleClick => "Doppelklicken",
            MouseAction::RightClick => "Rechtsklicken",
            MouseAction::MiddleClick => "Mittelklicken",
            MouseAction::Move => "Maus bewegen",
            MouseAction::Drag => "Ziehen",
            MouseAction::Scroll => "Scrollen",
        }
    }
}

/// Clicks, drags or scrolls for the user, visibly.
pub fn mouse<R: Runtime>(app: &AppHandle<R>, action: MouseAction, point: &Point, to: Option<&Point>, amount: i32) -> Result<Done, String> {
    let dock = dock_aside(action, [Some(point), to].into_iter().flatten().filter(|p| p.on.is_none()).map(|p| (p.x, p.y)));
    may_click(point, action)?;
    if let Some(to) = to {
        may_click(to, action)?;
    }
    take_over(app);
    if let Some(dock) = &dock {
        dock.wait();
    }
    let point = &uncovered(point)?;
    let to = to.map(uncovered).transpose()?;
    let to = to.as_ref();
    // The window of the one end may have come up over the other.
    if let Some(on) = point.on.as_ref().filter(|on| to.is_some() && on.covered((point.x, point.y), &pc::windows())) {
        return Err(on.hidden());
    }
    let live = crate::nova_live::on();
    let clicks = !matches!(action, MouseAction::Move | MouseAction::Drag | MouseAction::Scroll);
    // A named one is exactly where it is.
    let (spot, hit) = if live && clicks && point.on.is_none() { aimed((point.x, point.y)) } else { ((point.x, point.y), None) };
    let point = &Point { x: spot.0, y: spot.1, what: hit.unwrap_or_else(|| point.what.clone()), ..point.clone() };
    may_click(point, action)?;
    if !live {
        overlay::show_mark(app, Mark { x: point.x, y: point.y, radius: point.radius, label: None, step: None, kind: MarkKind::Click, anchor: None }, false);
    }
    let result = match action {
        MouseAction::Click => input::click(point.x, point.y, input::Button::Left, 1),
        MouseAction::DoubleClick => input::click(point.x, point.y, input::Button::Left, 2),
        MouseAction::RightClick => input::click(point.x, point.y, input::Button::Right, 1),
        MouseAction::MiddleClick => input::click(point.x, point.y, input::Button::Middle, 1),
        MouseAction::Move => input::move_to(point.x, point.y, Duration::from_millis(300)),
        MouseAction::Drag => match to {
            Some(to) => input::drag((point.x, point.y), (to.x, to.y)),
            None => Err("drag braucht to_x und to_y (oder to_element)".into()),
        },
        MouseAction::Scroll => input::scroll(point.x, point.y, amount.clamp(-30, 30), false),
    };
    if !live {
        overlay::clear_marks(app);
    }
    result?;
    // The app reacts before the model looks again. (In Live the picture that follows waits.)
    std::thread::sleep(Duration::from_millis(if live { 40 } else { 250 }));
    let done = match action {
        MouseAction::Drag => format!("Dragged from {} to {}.", point.what, to.map_or("?", |t| t.what.as_str())),
        MouseAction::Scroll => format!("Scrolled {} notch(es) {} at {}.", amount.abs(), if amount >= 0 { "up" } else { "down" }, point.what),
        other => format!("Done ({}): {}.", other.verb(), point.what),
    };
    let next = if live { "" } else { " Use look_at_screen to see what happened before the next step." };
    Ok(Done { text: format!("{done}{next}"), image: None })
}

/// A control clicked by its name, scrolled into view first where that is needed.
pub fn click_named<R: Runtime>(app: &AppHandle<R>, target: &pc::Target, name: &str, kind: Option<&str>, nth: usize) -> Result<String, String> {
    let on = On { target: target.clone(), name: name.to_string(), kind: kind.map(str::to_string), nth };
    // First the window: minimized its controls are nowhere, and they move when it comes back.
    // With one of its dialogs in front it is up already.
    if input::foreground().map(input::owner_of) != Some(target.hwnd) {
        on.bring_up()?;
    }
    let (point, found) = on.look()?;
    mouse(app, MouseAction::Click, &point, None, 0)?;
    Ok(format!("„{found}“ angeklickt"))
}

/// Until when a click of NOVA Live's own is still on its way, once it was made.
static CLICKS: Mutex<Option<Instant>> = Mutex::new(None);

/// NOVA has the mouse: what NOVA shows on the screen lets it through.
pub fn has_mouse() -> bool {
    input::has_the_mouse() || lock(&CLICKS).is_some_and(|until| Instant::now() < until)
}

/// NOVA Live's own click, outside any request to the AI: nothing is taken over or shown, and
/// what an earlier "Stopp" held up doesn't hold up this.
pub fn click_now(x: i32, y: i32, action: MouseAction) -> Result<String, String> {
    // "Klick" is for what the pointer is on, the dock too. All else is a control of some window.
    let dock = dock_aside(action, input::cursor().filter(|at| *at == (x, y)));
    let window = may_click_at(x, y, action, &pc::windows())?;
    let clicked = input::by_itself(|| {
        if let Some(dock) = &dock {
            dock.wait();
        }
        match action {
            MouseAction::DoubleClick => input::click(x, y, input::Button::Left, 2),
            MouseAction::RightClick => input::click(x, y, input::Button::Right, 1),
            _ => input::click(x, y, input::Button::Left, 1),
        }
    });
    // A slow program looks only a moment later where the click went.
    *lock(&CLICKS) = Some(Instant::now() + Duration::from_millis(200));
    clicked.map(|()| window)
}

/// NOVA Live's own turn of the wheel over a window, where nothing better scrolls it.
pub fn wheel_now(x: i32, y: i32, notches: i32) -> Result<(), String> {
    let dock = crate::dock::step_aside();
    may_click_at(x, y, MouseAction::Scroll, &pc::windows())?;
    input::by_itself(|| {
        dock.wait();
        let before = input::cursor();
        let done = input::scroll(x, y, notches, false);
        // The pointer goes back to where the user had it.
        if let Some((x, y)) = before {
            let _ = input::move_to(x, y, Duration::ZERO);
        }
        done
    })
}

/// Steps one `mouse` call may bring along.
pub const MOST_STEPS: usize = 40;
/// Corners one stroke may have.
const MOST_POINTS: usize = 200;

/// One step of several in a single `mouse` call, in screen pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct MouseStep {
    pub action: MouseAction,
    /// Where it goes; more than one point only when it drags.
    pub points: Vec<(i32, i32)>,
    pub amount: i32,
    /// The window it lands in, for the guard.
    pub window: String,
    /// Named instead of shown: looked for when its turn comes, since the step before may have
    /// opened it (a menu, a window). `points` is where it was when planned, if it was there.
    pub on: Option<On>,
}

/// A control by its name, in that window.
#[derive(Debug, Clone, PartialEq)]
pub struct On {
    pub target: pc::Target,
    pub name: String,
    /// "button", "tab" …, and which one of several.
    pub kind: Option<String>,
    pub nth: usize,
}

/// `steps` of the `mouse` tool: x and y are pixels of the last screenshot, like a single step's.
pub fn plan(steps: &[Value]) -> Result<Vec<MouseStep>, String> {
    if steps.is_empty() || steps.len() > MOST_STEPS {
        return Err(format!("steps: 1 bis {MOST_STEPS} Schritte"));
    }
    let windows = pc::windows();
    let geometry = crate::capture::last_geometry();
    let mut named_before = false;
    steps.iter().enumerate().map(|(i, step)| {
        let named = named_step(step, &windows);
        named_before |= matches!(named, Some(Ok(_))) || step["action"].as_str().is_none_or(|action| action != "move");
        match named {
            // Not there yet is fine once an earlier step may have opened it.
            Some(found) => found.and_then(|step| if step.points.is_empty() && i == 0 { Err(missing(step.on.as_ref())) } else { Ok(step) }),
            None => geometry.ok_or_else(|| "Erst ein Screenshot mit look_at_screen: x und y sind Pixel darin.".to_string()).and_then(|geometry| read_step(step, &geometry)),
        }.and_then(|step| {
        if step.points.is_empty() {
            return Ok(step);
        }
        // SECURITY: the same rules as for one click, for where it starts and where it lets go.
        let (x, y) = step.points[0];
        let window = may_click(&Point { x, y, radius: 0, what: String::new(), on: step.on.clone() }, step.action)?;
        if let Some(end) = step.points[1..].last() {
            may_click_at(end.0, end.1, step.action, &windows)?;
        }
        Ok(MouseStep { window, ..step })
    }).map_err(|problem| format!("Schritt {}: {problem}", i + 1))}).collect()
}

fn missing(on: Option<&On>) -> String {
    on.map_or_else(String::new, |on| format!("„{}“ gibt es in {} gerade nicht. Nimm x und y aus dem letzten Bild.", on.name, on.target.label))
}

/// The window an `element` is in: `window`, or the one in front. The controls listed with a picture
/// are that one's, and the AI often leaves it out.
fn meant_window(input: &Value, windows: &[pc::WindowInfo]) -> Result<pc::Target, String> {
    match input["window"].as_str().map(str::trim).filter(|w| !w.is_empty()) {
        Some(window) => pc::pick_window(windows, window),
        None => windows.iter().find(|w| w.foreground).map(|w| pc::Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) }).ok_or_else(|| "Vorne ist kein Fenster. Nenn es mit window (aus list_windows).".into()),
    }
}

/// A step that names what it clicks (`element`), in the window in front or in `window`.
fn named_step(step: &Value, windows: &[pc::WindowInfo]) -> Option<Result<MouseStep, String>> {
    let name = step["element"].as_str().map(str::trim).filter(|name| !name.is_empty())?;
    let read = || -> Result<MouseStep, String> {
        let action = MouseAction::parse(step["action"].as_str().unwrap_or("click")).ok_or("action: click, double_click, right_click, middle_click, move, drag oder scroll")?;
        if action == MouseAction::Drag {
            return Err("drag braucht x und y (und to_x, to_y oder path)".into());
        }
        let on = On { name: name.to_string(), target: meant_window(step, windows)?, kind: None, nth: 0 };
        let spot = if on.minimized(windows) { Some(NOWHERE) } else { find(&on).map(|(spot, _)| spot) };
        Ok(MouseStep { action, points: spot.into_iter().collect(), amount: step["amount"].as_i64().unwrap_or(-3).clamp(-30, 30) as i32, window: on.target.label.clone(), on: Some(on) })
    };
    Some(read())
}

/// How long NOVA asks an app for one control, and how long it waits until one appears.
const ASKS: Duration = Duration::from_millis(1500);
const APPEARS: Duration = Duration::from_millis(2200);

/// Where a named control is now, and what it is. One that does more than its name says isn't it
/// (`pc::by_its_whole_name`).
fn find(on: &On) -> Option<((i32, i32), String)> {
    let controls = crate::shell::with_com(false, || Ok(pc::controls(&on.target, ASKS)?.into_iter().map(|c| (c.kind, c.name, c.rect)).collect::<Vec<_>>())).ok()?;
    let at = pc::closest_control(controls.iter().map(|(kind, name, rect)| (*kind, name.as_str(), *rect)), &on.name)?;
    let (kind, name, rect) = &controls[at];
    pc::by_its_whole_name(&on.name, kind, name).ok()?;
    Some((spot_in(*rect, input::on_a_screen), format!("{kind} „{name}“")))
}

fn read_step(step: &Value, geometry: &crate::capture::Geometry) -> Result<MouseStep, String> {
    let action = MouseAction::parse(step["action"].as_str().unwrap_or("click")).ok_or("action: click, double_click, right_click, middle_click, move, drag oder scroll")?;
    let on_screen = |x: Option<f64>, y: Option<f64>| {
        let (Some(x), Some(y)) = (x, y) else { return Err("x und y fehlen".to_string()) };
        geometry.to_screen(x, y).ok_or_else(|| format!("({x:.0}, {y:.0}) liegt außerhalb des letzten Screenshots ({} × {} px)", geometry.image_width, geometry.image_height))
    };
    // [[x, y], …] or, as some models write it, [x, y, x, y, …].
    let path: Vec<Value> = step["path"].as_array().cloned().unwrap_or_default();
    let mut points = Vec::new();
    if path.first().is_some_and(Value::is_number) {
        for pair in path.chunks(2) {
            points.push(on_screen(pair[0].as_f64(), pair.get(1).and_then(Value::as_f64))?);
        }
    } else {
        for point in &path {
            let (x, y) = if point.is_array() { (&point[0], &point[1]) } else { (&point["x"], &point["y"]) };
            points.push(on_screen(x.as_f64(), y.as_f64())?);
        }
    }
    if points.is_empty() {
        points.push(on_screen(step["x"].as_f64(), step["y"].as_f64())?);
        if action == MouseAction::Drag {
            points.push(on_screen(step["to_x"].as_f64(), step["to_y"].as_f64()).map_err(|e| if e.starts_with("x und") { "drag braucht to_x und to_y oder path".to_string() } else { e })?);
        }
    }
    if points.len() > MOST_POINTS {
        return Err(format!("path: höchstens {MOST_POINTS} Punkte"));
    }
    if action == MouseAction::Drag {
        if points.len() < 2 {
            return Err("path braucht mindestens zwei Punkte".into());
        }
    } else {
        points.truncate(1);
    }
    Ok(MouseStep { action, points, amount: step["amount"].as_i64().unwrap_or(-3).clamp(-30, 30) as i32, window: String::new(), on: None })
}

/// In what is said of steps that weren't all done.
pub const BROKE_OFF: &str = ", then stopped: ";

/// Works through the steps of one `mouse` call. A step that no longer may click where it would
/// land (a window came up meanwhile) ends it there.
pub fn mouse_steps<R: Runtime>(app: &AppHandle<R>, steps: &[MouseStep]) -> Result<Done, String> {
    take_over(app);
    let live = crate::nova_live::on();
    let mut done = 0;
    let mut result = Ok(());
    let mut hits: Vec<String> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let dock = dock_aside(step.action, [step.points.first(), step.points.last()].into_iter().flatten().copied().filter(|_| step.on.is_none()));
        if let Some(dock) = &dock {
            dock.wait();
        }
        let (x, y) = match landing(step, i > 0, live) {
            Ok((spot, hit)) => {
                hits.extend(hit.map(|hit| format!("{}: {hit}", i + 1)));
                spot
            }
            Err(problem) => {
                result = Err(problem);
                break;
            }
        };
        result = may_click_at(x, y, step.action, &pc::windows()).and_then(|_| match step.action {
            MouseAction::Click => input::click(x, y, input::Button::Left, 1),
            MouseAction::DoubleClick => input::click(x, y, input::Button::Left, 2),
            MouseAction::RightClick => input::click(x, y, input::Button::Right, 1),
            MouseAction::MiddleClick => input::click(x, y, input::Button::Middle, 1),
            MouseAction::Move => input::move_to(x, y, Duration::from_millis(120)),
            MouseAction::Drag => input::stroke(&step.points),
            MouseAction::Scroll => input::scroll(x, y, step.amount, false),
        });
        if result.is_err() {
            break;
        }
        done += 1;
        // A menu opens, a tool is picked: the next step finds it there.
        input::pause(Duration::from_millis(if step.action == MouseAction::Drag { 25 } else { 70 }))?;
    }
    match result {
        Err(problem) if done == 0 || input::check().is_err() => Err(problem),
        Err(problem) => Ok(Done { text: format!("Did {done} of {} steps{BROKE_OFF}{problem}{}", steps.len(), hit_words(&hits)), image: None }),
        Ok(()) => Ok(Done { text: format!("All {done} steps done.{}", hit_words(&hits)), image: None }),
    }
}

/// What the clicks landed on, so the AI notices a wrong one at once.
fn hit_words(hits: &[String]) -> String {
    if hits.is_empty() { String::new() } else { format!(" The clicks hit: {}.", hits.join("; ")) }
}

/// Where a step really goes, and what is there (without a name only in NOVA Live): a control by its
/// name wherever it is by now, and a click that only just misses one lands on it.
fn landing(step: &MouseStep, moved: bool, live: bool) -> Result<((i32, i32), Option<String>), String> {
    if let Some(on) = &step.on {
        let mut planned = step.points.first().copied().filter(|_| !moved).map(|spot| (spot, None));
        let mut up = false;
        if on.minimized(&pc::windows()) {
            on.bring_up()?;
            (planned, up) = (None, true);
        }
        let until = Instant::now() + APPEARS;
        loop {
            input::check()?;
            if let Some((spot, hit)) = planned.take().or_else(|| find(on).map(|(spot, hit)| (spot, Some(hit)))) {
                if !on.covered(spot, &pc::windows()) {
                    return Ok((spot, hit));
                }
                if up {
                    return Err(on.hidden());
                }
                on.bring_up()?;
                up = true;
                continue;
            }
            if Instant::now() > until {
                return Err(missing(Some(on)));
            }
            input::pause(Duration::from_millis(90))?;
        }
    }
    let spot = *step.points.first().ok_or("x und y fehlen")?;
    if !live || matches!(step.action, MouseAction::Move | MouseAction::Drag | MouseAction::Scroll) {
        return Ok((spot, None));
    }
    Ok(aimed(spot))
}

/// What a click at `spot` hits; just beside a control, that one is meant.
fn aimed(spot: (i32, i32)) -> ((i32, i32), Option<String>) {
    let there = crate::shell::with_com(false, || Ok(pc::control_at(spot.0, spot.1, Duration::from_millis(400)).map(|c| (c.kind, c.name, c.rect)))).ok().flatten();
    match there {
        // A big one (a list, a page's text field) is no aim, only the ground under it.
        Some((kind, name, _)) if !name.trim().is_empty() => (spot, Some(format!("{kind} „{}“", name.chars().take(60).collect::<String>()))),
        Some(_) => (spot, None),
        None => match view::meant(spot.0, spot.1) {
            Some((middle, what)) => (middle, Some(what)),
            None => (spot, None),
        },
    }
}

/// Plays Minecraft: runs the steps, then (by default) returns a fresh picture of the game.
pub fn game<R: Runtime>(app: &AppHandle<R>, steps: &[minecraft::Step], want_view: bool) -> Result<Done, String> {
    let prefs = prefs(app);
    if !prefs.games {
        return Err("Die Spielsteuerung ist aus. Erlauben kannst du sie unter Einstellungen → Steuerung → Spiele steuern.".into());
    }
    let started = *lock(&GAME_SINCE).get_or_insert_with(Instant::now);
    let limit = Duration::from_secs(prefs.game_minutes.clamp(1, 60) as u64 * 60);
    if started.elapsed() > limit {
        return Err(format!("NOVA hat das Spiel jetzt {} Minuten gesteuert, mehr erlaubst du pro Bitte nicht. Bitte einfach noch mal, dann geht es weiter.", prefs.game_minutes));
    }
    let (hwnd, title, front) = minecraft::find_window()?;
    if !front && !steps.is_empty() {
        let info = pc::windows().into_iter().find(|w| w.hwnd == hwnd).ok_or("Minecraft wurde geschlossen")?;
        pc::window_action(&pc::Target { hwnd, pid: info.pid, label: format!("{title} (javaw)") }, pc::WindowVerb::Focus)?;
        std::thread::sleep(Duration::from_millis(300));
    }
    let options = minecraft::load_options();
    let mut text = String::new();
    if !steps.is_empty() {
        take_over(app);
        let outcome = minecraft::run(steps, &options, hwnd);
        // Nothing keeps walking or mining after the step.
        input::release_all();
        match outcome {
            Ok(done) => text.push_str(&format!("Done: {}.", done.join(", "))),
            Err(error) if input::check().is_err() => return Err(error),
            Err(error) => text.push_str(&format!("Stopped early: {error}")),
        }
    }
    let notes = minecraft::bindings_summary(&options);
    if !notes.is_empty() {
        text.push_str(&format!(" Note: {notes}."));
    }
    let image = if want_view {
        std::thread::sleep(Duration::from_millis(150));
        let shot = minecraft::view(app, hwnd)?;
        text.push_str(&format!(" Game picture attached ({}×{} px; aim takes x and y in it; the crosshair is the center).", shot.width, shot.height));
        Some((shot.mime.into(), shot.data))
    } else {
        None
    };
    let left = limit.saturating_sub(started.elapsed()).as_secs() / 60;
    text.push_str(&format!(" About {left} min of game control left in this request."));
    Ok(Done { text: text.trim().to_string(), image })
}

// ---------------------------------------------------------------------------
// Minecraft with NOVA Bridge and Baritone (1.13.1)

/// What the `minecraft` tool asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum McTask {
    Status,
    FindTrees { radius: i64 },
    ChopTrees { radius: i64, max_trees: i64 },
    Mine { blocks: Vec<String>, count: i64 },
    Goto { x: i64, y: Option<i64>, z: i64 },
    Follow { player: String },
    Farm { radius: i64 },
    /// Crafts an item (and the planks and sticks it needs) from the inventory.
    Craft { item: String, count: i64 },
    /// Keep watching a job that is still running.
    Wait,
    Stop,
}

/// How long one tool call watches a Baritone job before it reports back (the job goes on).
const WATCH_PER_CALL: Duration = Duration::from_secs(4 * 60);

fn require_allowed<R: Runtime>(app: &AppHandle<R>, state: &Value) -> Result<(), String> {
    if state["inWorld"].as_bool() != Some(true) {
        return Err("Du bist gerade in keiner Minecraft-Welt.".into());
    }
    let server = state["server"].as_str().unwrap_or("unknown");
    if server_allowed(&prefs(app), server) {
        Ok(())
    } else {
        Err(format!("Auf dem Server „{server}“ bewegt NOVA dich nicht mit Baritone: Auf fremden Servern sind Bots meistens verboten, und du könntest gesperrt werden. Ist es dein eigener Server, oder sind Bots dort erlaubt? Dann gib ihn unter Einstellungen → Steuerung → Minecraft frei. Nachsehen (status, find_trees) geht trotzdem."))
    }
}

/// Minecraft in front, without the pause menu, so Baritone can move.
/// Closes the pause menu and keeps Minecraft running while NOVA works with it, also when the
/// user looks at another window (Baritone doesn't need Minecraft in front, so NOVA never pulls it there).
fn focus_game(connection: &bridge::Connection) {
    *lock(&BRIDGE_TOUCHED) = true;
    let _ = bridge::call(connection, "resume", serde_json::json!({}));
}

/// A bot plays for the user: they may look around; walking keys, Esc or a click stop it.
fn take_over_relaxed<R: Runtime>(app: &AppHandle<R>) {
    input::begin_relaxed_takeover();
    overlay::banner(app, Some(BOT_BANNER.into()));
}

fn stop_job(connection: &bridge::Connection) {
    let _ = bridge::call(connection, "stop", serde_json::json!({}));
    *lock(&BRIDGE_JOB) = false;
}

/// "12 of 40 collected" for jobs that count something.
fn progress(job: &Value) -> String {
    if job["target"].as_i64().unwrap_or(0) > 0 {
        format!("{} of {} collected", job["collected"], job["target"])
    } else {
        String::new()
    }
}

/// Watches the running job until it is done, the user takes over, the player gets hurt,
/// or the time is up; then says what happened.
fn watch_job(connection: &bridge::Connection, started: Instant, limit: Duration) -> Result<String, String> {
    let until = Instant::now() + WATCH_PER_CALL;
    let first = bridge::call(connection, "state", serde_json::json!({}))?;
    let start_health = first["health"].as_f64().unwrap_or(20.0);
    let mut resumed_at = Instant::now();
    loop {
        if input::pause(Duration::from_millis(1000)).is_err() {
            stop_job(connection);
            return Err(input::check().err().unwrap_or_else(|| "Gestoppt.".into()));
        }
        let state = bridge::call(connection, "state", serde_json::json!({})).map_err(|e| format!("Die Verbindung zur NOVA Bridge ist weg: {e}"))?;
        let job = &state["job"];
        let health = state["health"].as_f64().unwrap_or(20.0);
        if state["dead"].as_bool() == Some(true) || health <= 6.0 || start_health - health >= 8.0 {
            stop_job(connection);
            return Ok(format!("Stopped for safety: health is {health:.0}/20 (was {start_health:.0}). {}. Tell the user and ask before going on.", progress(job)));
        }
        if state["paused"].as_bool() == Some(true) && resumed_at.elapsed() > Duration::from_secs(5) {
            focus_game(connection);
            resumed_at = Instant::now();
        }
        let running = job["running"].as_bool().unwrap_or(false);
        if !running && job["seconds"].as_i64().unwrap_or(0) >= 2 {
            *lock(&BRIDGE_JOB) = false;
            let p = progress(job);
            return Ok(format!("Baritone is done after {} s.{} {}", job["seconds"], if p.is_empty() { String::new() } else { format!(" {p}.") }, bridge::describe_state(&state)));
        }
        if started.elapsed() > limit {
            stop_job(connection);
            return Ok(format!("Stopped at the time limit the user set ({} min). {}. Say how far it got.", limit.as_secs() / 60, progress(job)));
        }
        if Instant::now() > until {
            let p = progress(job);
            return Ok(format!("Still running ({} s so far{}). Call minecraft with wait to keep watching, or stop.", job["seconds"], if p.is_empty() { String::new() } else { format!(", {p}") }));
        }
    }
}

/// The `minecraft` tool: reads the game and gives Baritone its jobs through NOVA Bridge.
pub fn minecraft_task<R: Runtime>(app: &AppHandle<R>, task: &McTask) -> Result<String, String> {
    let prefs = prefs(app);
    if !prefs.games {
        return Err("Die Spielsteuerung ist aus. Erlauben kannst du sie unter Einstellungen → Steuerung → Spiele steuern.".into());
    }
    let connection = bridge::connect()?;
    if *task == McTask::Stop {
        bridge::call(&connection, "stop", serde_json::json!({}))?;
        *lock(&BRIDGE_JOB) = false;
        return Ok("Baritone stopped.".into());
    }
    let state = bridge::call(&connection, "state", serde_json::json!({}))?;
    match task {
        McTask::Status => return Ok(bridge::describe_state(&state)),
        McTask::Craft { item, count } => {
            focus_game(&connection);
            hud::say(app, &format!("Crafte {count} × {}", item.trim_start_matches("minecraft:")), false);
            let answer = bridge::call_slow(&connection, "craft", serde_json::json!({ "item": item, "count": count }));
            let made = |value: &Value| value["made"].as_object().map(|m| m.iter().map(|(k, v)| format!("{v} {}", k.trim_start_matches("minecraft:"))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            return match answer {
                Ok(value) => {
                    let text = format!("Gecraftet: {}.", made(&value));
                    hud::say(app, &text, false);
                    Ok(text)
                }
                Err(error) => Err(format!("{item} ließ sich nicht craften: {error}")),
            };
        }
        McTask::FindTrees { radius } => {
            let scan = bridge::call(&connection, "scan", serde_json::json!({ "radius": radius }))?;
            return Ok(bridge::describe_scan(&scan));
        }
        _ => {}
    }
    require_allowed(app, &state)?;
    if state["baritone"]["installed"].as_bool() != Some(true) {
        return Err("In diesem Minecraft-Profil fehlt Baritone. Einrichten kannst du es mit NOVA Bridge unter Einstellungen → Steuerung (danach Minecraft neu starten).".into());
    }
    let started = *lock(&GAME_SINCE).get_or_insert_with(Instant::now);
    let limit = Duration::from_secs(prefs.game_minutes.clamp(1, 60) as u64 * 60);
    if started.elapsed() > limit {
        return Err(format!("NOVA hat das Spiel jetzt {} Minuten gesteuert, mehr erlaubst du pro Bitte nicht. Bitte einfach noch mal, dann geht es weiter.", prefs.game_minutes));
    }
    focus_game(&connection);
    let begun = match task {
        McTask::ChopTrees { radius, max_trees } => {
            let answer = bridge::call(&connection, "chop", serde_json::json!({ "radius": radius, "maxTrees": max_trees }))?;
            let ids = answer["ids"].as_array().map(|i| i.iter().filter_map(Value::as_str).map(|s| s.trim_start_matches("minecraft:")).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            format!("Fällt Bäume: {} mit {} Stämmen ({ids}).", answer["trees"], answer["logs"])
        }
        McTask::Mine { blocks, count } => {
            bridge::call(&connection, "mine", serde_json::json!({ "blocks": blocks, "count": count }))?;
            format!("Baut {count} × {} ab.", blocks.join(", "))
        }
        McTask::Goto { x, y, z } => {
            bridge::call(&connection, "goto", serde_json::json!({ "x": x, "y": y, "z": z }))?;
            format!("Geht nach x {x}{} z {z}.", y.map(|y| format!(" y {y}")).unwrap_or_default())
        }
        McTask::Follow { player } => {
            bridge::call(&connection, "follow", serde_json::json!({ "player": player }))?;
            format!("Folgt {player}.")
        }
        McTask::Farm { radius } => {
            bridge::call(&connection, "farm", serde_json::json!({ "radius": radius }))?;
            format!("Erntet die Felder im Umkreis von {radius} Blöcken.")
        }
        McTask::Wait => {
            if state["job"].is_null() {
                return Ok(format!("No job is running. {}", bridge::describe_state(&state)));
            }
            "Sieht dem laufenden Auftrag zu.".to_string()
        }
        McTask::Status | McTask::FindTrees { .. } | McTask::Craft { .. } | McTask::Stop => unreachable!("handled above"),
    };
    *lock(&BRIDGE_JOB) = true;
    take_over_relaxed(app);
    hud::say(app, &begun, false);
    let watched = watch_job(&connection, started, limit)?;
    Ok(format!("{begun} {watched}"))
}

// ---------------------------------------------------------------------------
// Commands (Settings → Steuerung)

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftInfo {
    /// options.txt was found.
    pub installed: bool,
    pub running: bool,
    pub sensitivity: f64,
    pub fov: f64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlView {
    pub prefs: ControlPrefs,
    pub minecraft: MinecraftInfo,
    pub in_control: bool,
    /// Minecraft folders NOVA found, the running one first.
    pub profiles: Vec<bridge::Profile>,
    /// The bridge of the running game answers, and where it plays.
    pub bridge: Option<BridgeInfo>,
    /// "1.20.1 bis 1.21.11"
    pub supported_versions: String,
    /// Every Minecraft version NOVA Bridge supports, newest first.
    pub supported_list: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeInfo {
    pub connected: bool,
    pub in_world: bool,
    pub server: Option<String>,
    pub baritone: bool,
    pub allowed: bool,
    pub error: Option<String>,
}

fn bridge_info(prefs: &ControlPrefs) -> Option<BridgeInfo> {
    if bridge::registered().is_empty() && bridge::running_game_dir().is_none() {
        return None;
    }
    Some(match bridge::connect().and_then(|c| bridge::call(&c, "state", serde_json::json!({}))) {
        Ok(state) => {
            let server = state["server"].as_str().map(str::to_string);
            BridgeInfo {
                connected: true,
                in_world: state["inWorld"].as_bool() == Some(true),
                allowed: server.as_deref().is_some_and(|s| server_allowed(prefs, s)),
                server,
                baritone: state["baritone"]["installed"].as_bool() == Some(true),
                error: None,
            }
        }
        Err(error) => BridgeInfo { connected: false, in_world: false, server: None, baritone: false, allowed: false, error: Some(error) },
    })
}

/// Singleplayer always; servers only when the user allowed them.
pub fn server_allowed(prefs: &ControlPrefs, server: &str) -> bool {
    server == "singleplayer" || prefs.allowed_servers.iter().any(|s| s.eq_ignore_ascii_case(server.trim()))
}

fn view<R: Runtime>(app: &AppHandle<R>) -> ControlView {
    let options = minecraft::load_options();
    ControlView {
        prefs: prefs(app),
        minecraft: MinecraftInfo {
            installed: options.from_file,
            running: minecraft::find_window().is_ok(),
            sensitivity: options.sensitivity,
            fov: options.fov,
            notes: minecraft::bindings_summary(&options),
        },
        in_control: input::in_takeover(),
        bridge: bridge_info(&prefs(app)),
        profiles: known_profiles(app),
        supported_versions: bridge::supported_range(),
        supported_list: bridge::BRIDGES.iter().rev().flat_map(|b| b.minecraft.iter().rev().map(|v| v.to_string())).collect(),
    }
}

#[tauri::command]
pub async fn control_status<R: Runtime>(app: AppHandle<R>) -> Result<ControlView, String> {
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn control_configure<R: Runtime>(app: AppHandle<R>, games: Option<bool>, game_minutes: Option<u32>, auto_setup: Option<bool>) -> Result<ControlView, String> {
    let mut next = prefs(&app);
    if let Some(auto_setup) = auto_setup {
        next.auto_setup = auto_setup;
    }
    if let Some(games) = games {
        next.games = games;
    }
    if let Some(minutes) = game_minutes {
        next.game_minutes = minutes.clamp(1, 60);
    }
    save_prefs(&app, &next)?;
    if next.games && next.auto_setup {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { keep_set_up(&app).await });
    }
    if !next.games {
        input::release_all();
    }
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

/// Installs NOVA Bridge and Baritone into one of the profiles NOVA found (only those).
#[tauri::command]
pub async fn minecraft_install<R: Runtime>(app: AppHandle<R>, dir: String) -> Result<String, String> {
    let known = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || known_profiles(&app)).await.map_err(|e| e.to_string())?
    };
    // SECURITY: the page names a profile; NOVA writes only into folders it found itself.
    let profile = known.into_iter().find(|p| p.dir == dir).ok_or("Dieses Minecraft-Profil kennt NOVA nicht.")?;
    if !profile.fabric {
        return Err("Dieses Profil nutzt kein Fabric. NOVA Bridge und Baritone brauchen Fabric.".into());
    }
    if !profile.supported {
        return Err(format!("Minecraft {} unterstützt NOVA Bridge noch nicht (unterstützt: {}).", profile.minecraft.as_deref().unwrap_or("?"), bridge::supported_range()));
    }
    let setup = set_up_profile(&app, &profile).await?;
    let mut said = if setup.said.is_empty() { vec!["NOVA Bridge und Baritone waren schon da".to_string()] } else { setup.said };
    if profile.running {
        said.push("Starte Minecraft neu, damit beides geladen wird".into());
    }
    Ok(said.join(". ") + ".")
}

/// A mods folder of a client NOVA can't find by itself (Lunar, NoRisk, Feather), picked by
/// the user in Windows' folder dialog, with the Minecraft version it runs.
#[tauri::command]
pub async fn minecraft_add_folder<R: Runtime>(app: AppHandle<R>, dir: String, minecraft: String) -> Result<ControlView, String> {
    let path = std::path::PathBuf::from(dir.trim());
    if !path.is_absolute() || !path.is_dir() {
        return Err("Diesen Ordner gibt es nicht.".into());
    }
    // SECURITY: NOVA only ever writes its own two jars there; still, only a folder that is
    // plainly a mods folder (its path says so) is taken.
    let lower = path.to_string_lossy().to_lowercase();
    if !lower.split(['\\', '/']).any(|part| part.starts_with("mods") || part.starts_with("fabric")) {
        return Err("Das sieht nicht nach einem Mods-Ordner aus. Wähle den Ordner, in den der Client seine Mods legt (z. B. „mods“).".into());
    }
    if bridge::supported(minecraft.trim()).is_none() {
        return Err(format!("Minecraft {} unterstützt NOVA Bridge noch nicht (unterstützt: {}).", minecraft.trim(), bridge::supported_range()));
    }
    let mut next = prefs(&app);
    let dir = path.display().to_string();
    next.custom_folders.retain(|f| !f.dir.eq_ignore_ascii_case(&dir));
    next.custom_folders.push(bridge::CustomFolder { dir, minecraft: minecraft.trim().to_string() });
    save_prefs(&app, &next)?;
    keep_set_up(&app).await;
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn minecraft_remove_folder<R: Runtime>(app: AppHandle<R>, dir: String) -> Result<ControlView, String> {
    let mut next = prefs(&app);
    next.custom_folders.retain(|f| !f.dir.eq_ignore_ascii_case(dir.trim()));
    save_prefs(&app, &next)?;
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn control_allow_server<R: Runtime>(app: AppHandle<R>, server: String, allowed: bool) -> Result<ControlView, String> {
    let server = server.trim().to_string();
    if server.is_empty() || server == "singleplayer" || server.len() > 255 {
        return Err("Kein Server angegeben".into());
    }
    let mut next = prefs(&app);
    next.allowed_servers.retain(|s| !s.eq_ignore_ascii_case(&server));
    if allowed {
        next.allowed_servers.push(server);
    }
    save_prefs(&app, &next)?;
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn control_stop<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    crate::agent::cancel_run(&app);
    stop(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_default_to_no_games() {
        let prefs: ControlPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, ControlPrefs { games: false, game_minutes: 10, allowed_servers: Vec::new(), auto_setup: true, custom_folders: Vec::new() });
        assert_eq!(serde_json::to_value(&prefs).unwrap(), serde_json::json!({ "games": false, "gameMinutes": 10, "allowedServers": [], "autoSetup": true, "customFolders": [] }));
        let allowed = ControlPrefs { allowed_servers: vec!["mc.friends.example".into()], ..ControlPrefs::default() };
        assert!(server_allowed(&allowed, "singleplayer") && server_allowed(&allowed, "MC.friends.example") && !server_allowed(&allowed, "hypixel.net"));
    }

    #[test]
    fn mouse_actions_parse() {
        assert_eq!(MouseAction::parse("double_click"), Some(MouseAction::DoubleClick));
        assert_eq!(MouseAction::parse("tap"), None);
    }

    #[test]
    fn steps_land_where_the_picture_shows_them() {
        // A second display left of the main one, seen at half its size.
        let geometry = crate::capture::Geometry { x: -2560, y: 0, width: 2560, height: 1440, image_width: 1280, image_height: 720 };
        let read = |step: Value| read_step(&step, &geometry);
        let click = read(serde_json::json!({ "x": 10, "y": 20 })).unwrap();
        assert_eq!((click.action, click.points), (MouseAction::Click, vec![(-2540, 40)]));
        assert_eq!(read(serde_json::json!({ "action": "drag", "x": 0, "y": 0, "to_x": 100, "to_y": 50 })).unwrap().points, vec![(-2560, 0), (-2360, 100)]);
        // A curve, in every way the AI writes one.
        let curve = vec![(-2560, 0), (-2540, 20), (-2520, 0)];
        for path in [serde_json::json!([[0, 0], [10, 10], [20, 0]]), serde_json::json!([0, 0, 10, 10, 20, 0]), serde_json::json!([{ "x": 0, "y": 0 }, { "x": 10, "y": 10 }, { "x": 20, "y": 0 }])] {
            assert_eq!(read(serde_json::json!({ "action": "drag", "path": path })).unwrap().points, curve);
        }
        assert_eq!(read(serde_json::json!({ "action": "scroll", "x": 1, "y": 1, "amount": 900 })).unwrap().amount, 30);
        for wrong in [
            serde_json::json!({ "action": "tap", "x": 1, "y": 1 }),
            serde_json::json!({ "x": 1 }),
            serde_json::json!({ "x": 1281, "y": 1 }),
            serde_json::json!({ "action": "drag", "x": 1, "y": 1 }),
            serde_json::json!({ "action": "drag", "path": [0, 0, 10] }),
            serde_json::json!({ "action": "drag", "path": vec![[1, 1]; MOST_POINTS + 1] }),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
        assert!(plan(&[]).is_err());
        assert!(plan(&vec![serde_json::json!({ "x": 1, "y": 1 }); MOST_STEPS + 1]).is_err());
    }

    #[test]
    fn a_name_finds_its_control() {
        let controls = [("text", "Speichern", (0, 0, 60, 20)), ("menu", "Speichern unter", (0, 30, 100, 20)), ("button", "Speichern", (0, 60, 80, 30)), ("button", "Alles speichern", (0, 90, 80, 30)), ("button", "Abbrechen", (0, 120, 0, 0))];
        let find = |name| pc::closest_control(controls.iter().copied(), name);
        assert_eq!((find("speichern"), find("Speichern u"), find("alles"), find(" SPEICHERN UNTER ")), (Some(2), Some(1), Some(3), Some(1)));
        assert_eq!((find("Abbrechen"), find("Drucken"), find("")), (None, None, None), "not on view, not there");
        // Dots, ampersands and more words don't matter; a whole word goes before part of one.
        let menu = [("menu", "Dateien", (0, 0, 40, 20)), ("menu", "Datei öffnen", (0, 30, 100, 20)), ("menu", "&Drucken …", (0, 60, 100, 20))];
        let find = |name| pc::closest_control(menu.iter().copied(), name);
        assert_eq!((find("datei"), find("Drucken"), find("drucken...")), (Some(1), Some(2), Some(2)));
    }

    fn window(hwnd: isize, title: &str, process: &str) -> pc::WindowInfo {
        pc::WindowInfo { hwnd, title: title.into(), process: process.into(), pid: hwnd as u32, app_pid: hwnd as u32, hung: false, minimized: false, foreground: false }
    }

    #[test]
    fn a_control_without_a_window_is_in_the_one_in_front() {
        let mut windows = [window(10, "Unbenannt - Paint", "mspaint"), window(20, "YouTube - Opera", "opera")];
        let meant = |input: Value, windows: &[pc::WindowInfo]| meant_window(&input, windows).map(|target| (target.hwnd, target.label));
        assert!(meant(serde_json::json!({ "element": "Pinsel" }), &windows).unwrap_err().contains("list_windows"));
        windows[1].foreground = true;
        assert_eq!(meant(serde_json::json!({ "element": "Suchen" }), &windows), Ok((20, "YouTube - Opera (opera)".into())));
        assert_eq!(meant(serde_json::json!({ "element": "Suchen", "window": " " }), &windows).unwrap().0, 20);
        assert_eq!(meant(serde_json::json!({ "element": "Pinsel", "window": "Paint" }), &windows).unwrap().0, 10);
    }

    #[test]
    fn a_named_control_is_only_clicked_in_its_own_window() {
        let windows = [window(10, "Unbenannt - Paint", "mspaint"), window(20, "YouTube - Opera", "opera")];
        let on = On { target: pc::pick_window(&windows, "paint").unwrap(), name: "Pinsel".into(), kind: None, nth: 0 };
        assert!(!on.is_under((10, 10, 10), &windows));
        assert!(on.is_under((20, 20, 20), &windows), "the browser lies over it");
        assert!(on.is_under((21, 20, 20), &windows), "or a dialog of the browser");
        assert!(on.is_under((5, 5, std::process::id()), &windows), "NOVA's own window lies over it");
        // Its own dialog, and an open menu, whichever process shows it.
        assert!(!on.is_under((11, 10, 10), &windows) && !on.is_under((30, 30, 10), &windows) && !on.is_under((31, 31, 77), &windows));
    }

    #[test]
    fn a_click_goes_through_the_island_and_the_dock_but_not_the_rest_of_nova() {
        for dock_too in [false, true] {
            assert!(looked_through(Some(crate::island::TITLE), dock_too));
            assert_eq!(looked_through(Some(crate::dock::TITLE), dock_too), dock_too, "a click on the dock's bar is for the dock");
            assert!(!looked_through(Some("NOVA AI"), dock_too) && !looked_through(Some("NOVA"), dock_too) && !looked_through(None, dock_too));
        }
    }

    #[test]
    #[cfg(windows)]
    fn what_lies_under_the_empty_part_of_the_docks_window_is_clicked() {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE};
        let canvas = "Leinwand";
        // SAFETY: windows of this thread, gone at the end of the test.
        let made = [(canvas, 0), (crate::dock::TITLE, 100), (crate::island::TITLE, 100)].map(|(title, y)| unsafe {
            CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Button"), &HSTRING::from(title), WS_POPUP | WS_VISIBLE, 0, y, 200, 200, None, None, None, None)
        });
        let title = |found: Option<(isize, u32)>| found.and_then(|(hwnd, _)| crate::capture::title_of(hwnd));
        let found = [input::window_at(50, 150), under((50, 150), false), under((50, 50), false)].map(title);
        // Without a desktop there are no windows.
        let all_there = made.iter().all(Result::is_ok);
        for window in made.into_iter().flatten() {
            // SAFETY: as above.
            let _ = unsafe { DestroyWindow(window) };
        }
        if all_there {
            assert_eq!(found, [Some(crate::island::TITLE.to_string()), Some(canvas.into()), Some(canvas.into())]);
        }
    }

    #[test]
    #[cfg(windows)]
    fn what_is_on_no_screen_is_not_clicked_at_its_edge() {
        // Where Windows puts minimized windows, and with them their buttons.
        for action in [MouseAction::Click, MouseAction::Scroll, MouseAction::Drag] {
            assert!(may_click_at(-31_900, -31_900, action, &[]).unwrap_err().contains("auf keinem Bildschirm"));
        }
        assert!(!input::on_a_screen(NOWHERE.0, NOWHERE.1));
    }

    #[test]
    fn a_control_half_off_the_screen_is_clicked_where_it_shows() {
        let screen = |x: i32, y: i32| (0..1920).contains(&x) && (0..1080).contains(&y);
        assert_eq!(spot_in((100, 100, 81, 31), screen), (140, 115));
        assert_eq!(spot_in((1880, 100, 100, 30), screen), (1900, 115));
        assert_eq!(spot_in((-60, 100, 100, 30), screen), (20, 115));
        assert_eq!(spot_in((-32000, -32000, 100, 30), screen), (-31950, -31985), "nowhere: refused later");
    }

    #[test]
    #[cfg(windows)]
    fn a_minimized_window_still_has_its_controls() {
        let windows = [pc::WindowInfo { minimized: true, ..window(10, "Unbenannt - Paint", "mspaint") }];
        let step = named_step(&serde_json::json!({ "element": "Pinsel", "window": "paint" }), &windows).unwrap().unwrap();
        assert_eq!(step.points, vec![NOWHERE], "it is looked for once the window is up");
        // Whoever approves it reads the window's name, not that of what lies there now.
        let point = Point { x: NOWHERE.0, y: NOWHERE.1, radius: 0, what: String::new(), on: step.on };
        assert!(may_click(&point, MouseAction::Click).unwrap().contains("Paint"));
    }

    #[test]
    fn a_dialog_follows_the_rules_of_its_program() {
        // Without a title of its own it isn't in the list of windows.
        let label = |process: &str| format!("Menü ({process})");
        assert!(in_window(label("regedit"), 0, MouseAction::Click).is_err());
        assert!(in_window(label("mmc"), 0, MouseAction::Click).is_err());
        assert!(in_window(label("mspaint"), 0, MouseAction::Click).is_ok());
        assert!(in_window(label("putty"), 0, MouseAction::RightClick).is_err() && in_window(label("putty"), 0, MouseAction::Click).is_ok(), "it pastes and runs with the right button");
    }

    #[test]
    fn the_marker_is_drawn_into_the_close_up() {
        let (w, h) = (40, 40);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        draw_marker(&mut rgba, w, h, 20, 20, 10);
        let red = |x: i32, y: i32| rgba[((y * w + x) * 4) as usize] == 255;
        assert!(red(30, 20) && red(10, 20) && red(20, 30));
        assert!(red(20, 20), "crosshair in the middle");
        assert!(!red(0, 0));
        // Off the picture: no panic.
        draw_marker(&mut rgba, w, h, -100, -100, 8);
    }

    #[test]
    fn points_need_a_screenshot_or_an_element() {
        let error = resolve(&serde_json::json!({}), "x", "y").unwrap_err();
        assert!(error.contains("x und y"));
    }
}
