//! The windows of every program, not only NOVA's (NOVA 2.0, Gestalten → Fenster → "Alle
//! Programme"): the colour of their frames, their corners, their title bars. Windows itself
//! draws these and lets any program say how, for any window of the same rights; NOVA does just
//! that, from outside, and puts nothing into other programs.
//!
//! What can't be done this way, and so isn't offered: a gradient or a thicker frame, other
//! buttons in the title bar (see `windhawk`), and title bars programs draw themselves (browsers,
//! Office, the Explorer with its tabs): those keep their own.
//!
//! - `rules`: which windows; never games, fullscreen, Windows itself, administrator windows.
//! - `wear`: the look as colours.
//! - `hand`: puts them on one window and takes them off; keeps the original on the window.
//! - `engine`: listens for windows while the look is on.
//!
//! Off, "Zurück auf Original", NOVA quitting and Windows shutting down all take the look off
//! every window. If NOVA crashes, its guard does (see dock/guard.rs). Should that be gone too, the
//! windows keep the look until they close or NOVA starts again: then they are dressed anew, or,
//! with the look switched off, get their own back (`start`).

#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod hand;
mod rules;
mod wear;
pub mod windhawk;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::{forget, only_main, originals, remember, CommandResult};
#[cfg(windows)]
use crate::dock::guard;
use crate::storage::{self, Database};

/// In front of every note of this brick (see windows_look/mod.rs).
const NOTES: &str = "windows.";
const KEY: &str = "nova.windows.frames";
/// NOVA's settings, which hold the accent.
const SETTINGS: &str = "nova.settings";
const MOST_EXCEPTIONS: usize = 100;

/// The frame of the window in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Border {
    Windows,
    Accent,
    Own,
}

/// The frame of all others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Others {
    Windows,
    Quiet,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corners {
    Windows,
    Round,
    Slight,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleBar {
    Windows,
    Dark,
    Accent,
    Own,
}

/// The look of all programs' windows; mirrors `FramesLook` in src/features/design/windows/frames.ts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    pub on: bool,
    pub border: Border,
    /// "#rrggbb", for `Border::Own`.
    pub border_color: String,
    pub others: Others,
    pub corners: Corners,
    pub title_bar: TitleBar,
    /// "#rrggbb", for `TitleBar::Own`.
    pub title_color: String,
    /// Programs the user wants left alone ("winword").
    pub except: Vec<String>,
}

impl Default for Look {
    /// What the page starts with: one thing to see, and no window changed before the switch is on.
    fn default() -> Self {
        Look { on: false, border: Border::Accent, border_color: "#8fb6ff".into(), others: Others::Windows, corners: Corners::Windows, title_bar: TitleBar::Windows, title_color: "#1d2433".into(), except: Vec::new() }
    }
}

impl Look {
    /// Refuses what the page can't have sent. `known`: programs that may become exceptions.
    fn checked(mut self, known: &[String]) -> CommandResult<Look> {
        for color in [&mut self.border_color, &mut self.title_color] {
            *color = color.to_ascii_lowercase();
            if wear::parse(color).is_none() {
                return Err("Diese Farbe kennt NOVA nicht.".into());
            }
        }
        if self.except.iter().any(|program| !known.contains(program)) {
            return Err("Dieses Programm kennt NOVA nicht. Öffne es einmal und versuch es nochmal.".into());
        }
        self.except.sort();
        self.except.dedup();
        if self.except.len() > MOST_EXCEPTIONS {
            return Err(format!("Mehr als {MOST_EXCEPTIONS} Ausnahmen gehen nicht."));
        }
        Ok(self)
    }

    /// What of the windows it changes, by the names of the notes.
    fn parts(&self) -> Vec<&'static str> {
        let used = [
            ("windows.border", self.border != Border::Windows || self.others != Others::Windows),
            ("windows.corners", self.corners != Corners::Windows),
            ("windows.titleBar", self.title_bar != TitleBar::Windows),
        ];
        used.into_iter().filter(|(_, used)| *used && self.on).map(|(part, _)| part).collect()
    }
}

fn saved(db: &Database) -> Look {
    db.with(|conn| storage::kv_get(conn, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save(db: &Database, look: &Look) -> CommandResult<()> {
    let raw = serde_json::to_string(look).map_err(|e| e.to_string())?;
    db.with(|conn| storage::kv_set(conn, KEY, &raw)).map_err(|e| e.to_string())
}

fn accent(db: &Database) -> wear::Rgb {
    accent_in(db.with(|conn| storage::kv_get(conn, SETTINGS)).ok().flatten().as_deref())
}

fn accent_in(settings: Option<&str>) -> wear::Rgb {
    wear::parse(&crate::companion::accent(settings)).unwrap_or([0x8f, 0xb6, 0xff])
}

/// What really changes windows; the tests put a recorder here.
trait Windows {
    fn dress(&self, look: &Look, accent: wear::Rgb) -> CommandResult<()>;
    fn undress(&self) -> CommandResult<()>;
}

#[cfg(windows)]
static ENGINE: engine::Engine = engine::Engine::new();

/// For the guard, when NOVA is gone and its look was on: every window gets its own back.
#[cfg(windows)]
pub fn left_behind() {
    hand::take_all_off();
}

struct Real;

#[cfg(windows)]
impl Windows for Real {
    fn dress(&self, look: &Look, accent: wear::Rgb) -> CommandResult<()> {
        guard::need(guard::Part::Windows);
        ENGINE.dress(engine::Desktop, look.clone(), accent)
    }
    fn undress(&self) -> CommandResult<()> {
        let stopped = ENGINE.stop();
        // What the engine couldn't (it hung), and what a crashed NOVA left.
        hand::take_all_off();
        if stopped.is_ok() {
            guard::done(guard::Part::Windows);
        }
        stopped
    }
}

#[cfg(not(windows))]
impl Windows for Real {
    fn dress(&self, _: &Look, _: wear::Rgb) -> CommandResult<()> {
        Err("Das geht nur unter Windows.".into())
    }
    fn undress(&self) -> CommandResult<()> {
        Ok(())
    }
}

/// One change at a time: notes, settings and windows belong together.
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Puts the look on, or everything back. The notes say which parts windows wear right now.
fn wear_it(db: &Database, windows: &impl Windows, look: &Look, accent: wear::Rgb) -> CommandResult<()> {
    let parts = look.parts();
    for part in &parts {
        // Windows' way is the original of all of them; a window that had its own keeps it on itself.
        remember(db, part, serde_json::Value::Null)?;
    }
    if parts.is_empty() {
        windows.undress()?;
    } else {
        windows.dress(look, accent)?;
    }
    for (part, _) in originals(db, NOTES)? {
        if !parts.contains(&part.as_str()) {
            forget(db, &part)?;
        }
    }
    Ok(())
}

fn change(db: &Database, windows: &impl Windows, look: &Look) -> CommandResult<()> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    save(db, look)?;
    wear_it(db, windows, look, accent(db))
}

/// NOVA starts: the look goes on again, or, when it is off and a crashed NOVA left windows
/// dressed, off for good.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = begin(&app.state::<Database>(), &Real) {
            eprintln!("[NOVA] the look of all windows: {error}");
        }
    });
}

fn begin(db: &Database, windows: &impl Windows) -> CommandResult<()> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let look = saved(db);
    if look.parts().is_empty() && originals(db, NOTES)?.is_empty() {
        return Ok(());
    }
    wear_it(db, windows, &look, accent(db))
}

/// NOVA quits: every window gets its own back; the look stays chosen for the next time.
pub fn shutdown<R: Runtime>(app: &AppHandle<R>) {
    if let Some(db) = app.try_state::<Database>() {
        let _ = end(&db, &Real);
    }
}

fn end(db: &Database, windows: &impl Windows) -> CommandResult<()> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    if originals(db, NOTES)?.is_empty() {
        return Ok(());
    }
    wear_it(db, windows, &Look { on: false, ..saved(db) }, [0; 3])
}

/// NOVA's settings were saved: a new accent goes to the windows too. Does nothing while the look
/// is off (one look at a switch).
pub fn settings_saved(key: &str, value: &str) {
    #[cfg(windows)]
    if key == SETTINGS && ENGINE.is_on() {
        ENGINE.recolour(accent_in(Some(value)));
    }
    #[cfg(not(windows))]
    let _ = (key, value);
}

/// "Alles zurück auf Original": off, and every window as it was.
pub fn restore<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    restore_with(&app.state::<Database>())
}

/// The same without a running NOVA (see `uninstall`).
pub fn restore_with(db: &Database) -> Result<(), String> {
    put_back(db, &Real)
}

fn put_back(db: &Database, windows: &impl Windows) -> CommandResult<()> {
    // Exceptions stay: they are the user's list, not a change.
    change(db, windows, &Look { except: saved(db).except, ..Look::default() })
}

/// A program for the list of exceptions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    /// Its file's name ("winword"); what `except` takes.
    pub id: String,
    pub name: String,
    /// A PNG data URL.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FramesState {
    pub look: Look,
    /// How many windows wear it right now.
    pub wearing: usize,
    /// Programs with a window open now that NOVA would dress, and the exceptions.
    pub programs: Vec<Program>,
    pub windhawk: windhawk::Windhawk,
    /// This Windows, "26200.9974".
    pub build: Option<String>,
}

/// Names and pictures of programs seen in this run, so the list is quick and an exception whose
/// program is closed still has its name.
static SEEN: std::sync::Mutex<Vec<Program>> = std::sync::Mutex::new(Vec::new());

/// The programs with a window NOVA may dress, as (id, path).
#[cfg(windows)]
fn open_programs() -> Vec<(String, String)> {
    let mut open: Vec<(String, String)> = hand::all().into_iter().filter_map(hand::facts).filter(|(facts, _)| matches!(rules::judge(facts, &[]), Ok(()) | Err(rules::Why::Fullscreen))).map(|(facts, path)| (facts.program, path)).collect();
    open.sort();
    open.dedup_by(|a, b| a.0 == b.0);
    open
}

#[cfg(not(windows))]
fn open_programs() -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(windows)]
fn meet(id: &str, path: &str) -> Program {
    let name = crate::shell::with_com(true, || Ok(hand::describe(path))).ok().flatten();
    Program { id: id.into(), name: name.unwrap_or_else(|| plain_name(id)), icon: crate::shell::icon_data_url(std::path::Path::new(path), 32).ok() }
}

#[cfg(not(windows))]
fn meet(id: &str, _: &str) -> Program {
    Program { id: id.into(), name: plain_name(id), icon: None }
}

/// "Winword": better than nothing.
fn plain_name(id: &str) -> String {
    let mut letters = id.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn programs(except: &[String]) -> Vec<Program> {
    let open = open_programs();
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    for (id, path) in &open {
        if !seen.iter().any(|program| program.id == *id) {
            seen.push(meet(id, path));
        }
    }
    let closed = except.iter().filter(|id| !open.iter().any(|(program, _)| program == *id));
    let mut list: Vec<Program> = open
        .iter()
        .map(|(id, _)| id)
        .chain(closed)
        .map(|id| seen.iter().find(|program| program.id == *id).cloned().unwrap_or_else(|| Program { id: id.clone(), name: plain_name(id), icon: None }))
        .collect();
    list.sort_by_key(|program| program.name.to_lowercase());
    list
}

#[cfg(windows)]
fn wearing() -> usize {
    hand::all().into_iter().filter(|window| hand::wears(*window)).count()
}

#[cfg(not(windows))]
fn wearing() -> usize {
    0
}

fn now(db: &Database) -> FramesState {
    let look = saved(db);
    FramesState { wearing: wearing(), programs: programs(&look.except), windhawk: windhawk::look(), build: windhawk::build(), look }
}

async fn run<T: Send + 'static>(work: impl FnOnce() -> CommandResult<T> + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// The look as it is saved, and whom it concerns.
#[tauri::command]
pub async fn windows_frames_state<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<FramesState> {
    only_main(&window)?;
    run(move || Ok(now(&app.state::<Database>()))).await
}

/// Saves the look; while it is on, the windows wear it when this returns.
#[tauri::command]
pub async fn windows_frames_set<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, look: Look) -> CommandResult<FramesState> {
    only_main(&window)?;
    run(move || {
        let db = app.state::<Database>();
        let mut known = saved(&db).except;
        // Only programs NOVA itself named.
        known.extend(SEEN.lock().unwrap_or_else(|p| p.into_inner()).iter().map(|program| program.id.clone()));
        change(&db, &Real, &look.checked(&known)?)?;
        Ok(now(&db))
    })
    .await
}

/// Off, every window as it was, and the choices as they came.
#[tauri::command]
pub async fn windows_frames_restore<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<FramesState> {
    only_main(&window)?;
    run(move || {
        restore(&app)?;
        Ok(now(&app.state::<Database>()))
    })
    .await
}

/// The official pages about the Mac dots, by name; never an address from the window.
#[tauri::command]
pub async fn windows_frames_open<R: Runtime>(window: WebviewWindow<R>, page: String) -> CommandResult<()> {
    only_main(&window)?;
    run(move || match page.as_str() {
        "dots" => crate::shell::open_url(windhawk::DOTS_PAGE),
        "windhawk" => crate::shell::open_url(windhawk::HOME_PAGE),
        _ => Err("Diese Seite kennt NOVA nicht.".into()),
    })
    .await
}

#[cfg(test)]
mod tests;
