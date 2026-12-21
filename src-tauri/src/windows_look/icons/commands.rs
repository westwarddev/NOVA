//! What the page "Desktop" can ask for. It gets ids instead of paths, and only ids a scan handed
//! out are taken back.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::admin::{self, Answer};
use super::glass::Look;
use super::keep::{id_of, is_id};
use super::pictures::{self, Shown};
use super::{alone, arrows, desk, explorer, name_of, shelf_folder, system, watch, Outcome, Place, Prefs};
use crate::storage::Database;
use crate::windows_look::{folders, only_main};

type CommandResult<T> = Result<T, String>;

/// Nobody has more on their desktop; a page that asks for more is broken.
const MOST_IDS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The user's own shortcut.
    Own,
    /// A shortcut on the desktop of all accounts: needs administrator rights.
    Shared,
    /// The Recycle Bin and its kind.
    System,
    Folder,
    /// Any other file; NOVA leaves those alone, they are only part of the picture.
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    id: String,
    name: String,
    kind: Kind,
    /// Wears one of NOVA's tiles.
    dressed: bool,
    /// Where its icon lies on the screen of the preview; null when it lies on another one.
    x: Option<i32>,
    y: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Screen {
    width: i32,
    height: i32,
    icon: i32,
    scale: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Arrows {
    state: arrows::State,
    /// Switched since Explorer started: it shows after a new start of Explorer.
    pending: bool,
}

/// The desktop as it is, and what the user chose the last time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scan {
    /// Null when the desktop can't be looked at (icons switched off, Explorer away).
    screen: Option<Screen>,
    items: Vec<Item>,
    look: Look,
    skipped: BTreeSet<String>,
    auto: bool,
    shared: bool,
    applied: bool,
    arrows: Arrows,
    /// The looks of the folders that wear one, by id.
    folders: BTreeMap<String, folders::FolderLook>,
    /// The desktop lies in OneDrive: other PCs get the shortcuts, but not the tiles' pictures.
    synced: bool,
}

#[derive(Debug, Clone)]
enum Target {
    File(PathBuf),
    System(&'static system::SystemIcon),
}

/// What the last scan handed out.
static KNOWN: Mutex<BTreeMap<String, Target>> = Mutex::new(BTreeMap::new());

/// The window Windows puts its administrator question in front of.
pub(super) fn owner<R: Runtime>(app: &AppHandle<R>) -> Option<isize> {
    app.get_webview_window("main").and_then(|window| window.hwnd().ok()).map(|hwnd| hwnd.0 as isize)
}

/// Folders and files of a desktop that aren't shortcuts, without the hidden ones.
fn others_in(folder: &std::path::Path) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    let visible = |path: &PathBuf| path.symlink_metadata().is_ok_and(|about| about.file_attributes() & HIDDEN == 0);
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| super::keep::Kind::of(path).is_none()).filter(visible).collect()
}

fn scan(place: &Place, folders: BTreeMap<String, folders::FolderLook>) -> CommandResult<Scan> {
    let desk = desk::look();
    // Explorer's own name and place for each thing it shows.
    let mut spots = BTreeMap::new();
    for spot in desk.iter().flat_map(|desk| &desk.spots) {
        spots.insert(id_of(spot.target.trim_start_matches(':').as_ref()), spot);
    }
    let mut known = BTreeMap::new();
    let mut items = Vec::new();
    let mut add = |id: String, target: Target, kind: Kind, name: String, dressed: bool| {
        let spot = spots.get(&id);
        let name = spot.map(|spot| spot.name.clone()).filter(|name| !name.is_empty()).unwrap_or(name);
        items.push(Item { id: id.clone(), name, kind, dressed, x: spot.map(|spot| spot.x), y: spot.map(|spot| spot.y) });
        known.insert(id, target);
    };
    for icon in system::ALL.iter().filter(|icon| place.system.shown(icon)) {
        add(id_of(icon.class.as_ref()), Target::System(icon), Kind::System, icon.name.into(), place.system_original(icon).is_some());
    }
    for path in place.own() {
        add(id_of(&path), Target::File(path.clone()), Kind::Own, name_of(&path), place.wears_tile(&path));
    }
    for path in admin::shortcuts_in(&place.shared_desktop) {
        add(id_of(&path), Target::File(path.clone()), Kind::Shared, name_of(&path), place.wears_tile(&path));
    }
    for path in [&place.desktop, &place.shared_desktop].into_iter().flat_map(|folder| others_in(folder)) {
        let id = id_of(&path);
        // Only the user's own folders: the shared ones belong to everybody.
        let own_folder = path.is_dir() && path.parent() == Some(&place.desktop);
        let name = if path.is_dir() { path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default() } else { name_of(&path) };
        add(id.clone(), Target::File(path), if own_folder { Kind::Folder } else { Kind::Other }, name, folders.contains_key(&id));
    }
    items.sort_by_key(|item| item.name.to_lowercase());
    *KNOWN.lock().unwrap_or_else(|p| p.into_inner()) = known;

    let prefs = Prefs::read(place.db);
    let pending = prefs.arrows_at.is_some_and(|at| explorer::started().is_some_and(|started| started < at));
    Ok(Scan {
        screen: desk.map(|desk| Screen { width: desk.width, height: desk.height, icon: desk.icon, scale: desk.scale }),
        items,
        look: prefs.look,
        skipped: prefs.skipped,
        auto: prefs.auto,
        shared: prefs.shared,
        applied: prefs.applied,
        arrows: Arrows { state: place.arrows.state()?, pending },
        folders,
        synced: explorer::in_onedrive(&place.desktop),
    })
}

/// The paths behind ids of a scan. Unknown ones are refused, not left out.
pub(in crate::windows_look) fn paths_of(ids: &[String]) -> CommandResult<Vec<PathBuf>> {
    let known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    ids.iter().map(|id| if let Some(Target::File(path)) = known.get(id) { Ok(path.clone()) } else { Err("Das liegt nicht mehr auf deinem Desktop. Schau noch einmal nach.".to_string()) }).collect()
}

/// Runs work on the desktop off the window's thread, with Windows' COM at hand.
pub(in crate::windows_look) async fn run<T: Send + 'static>(work: impl FnOnce() -> CommandResult<T> + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(move || crate::shell::with_com(true, work)).await.map_err(|e| e.to_string())?
}

fn checked(skipped: Vec<String>) -> CommandResult<BTreeSet<String>> {
    (skipped.len() <= MOST_IDS && skipped.iter().all(|id| is_id(id))).then(|| skipped.into_iter().collect()).ok_or_else(|| "Diese Auswahl kennt NOVA nicht.".to_string())
}

/// What lies on the desktop, and how the tiles are set. Only looks.
#[tauri::command]
pub async fn windows_desktop_scan<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Scan> {
    only_main(&window)?;
    pictures::clear();
    run(move || {
        let db = app.state::<Database>();
        let shelf = shelf_folder(&app)?;
        scan(&Place::windows(&db, shelf.clone())?, folders::worn(&db, &shelf)?)
    })
    .await
}

/// Pictures of these icons: as they are without NOVA, or (with a look) as tiles. Nothing changes.
#[tauri::command]
pub async fn windows_desktop_pictures<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ids: Vec<String>, look: Option<Look>, size: usize) -> CommandResult<Vec<Shown>> {
    only_main(&window)?;
    if !(16..=256).contains(&size) || ids.len() > MOST_IDS {
        return Err("Diese Vorschau kennt NOVA nicht.".into());
    }
    let look = look.map(Look::checked).transpose()?;
    tauri::async_runtime::spawn(pictures::clear_when_idle());
    run(move || {
        let known = KNOWN.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if ids.iter().any(|id| !known.contains_key(id)) {
            return Err("Auf deinem Desktop hat sich etwas geändert. Schau noch einmal nach.".into());
        }
        let db = app.state::<Database>();
        let shelf = shelf_folder(&app)?;
        let place = Place::windows(&db, shelf.clone())?;
        pictures::show(&ids, look.as_ref(), size, |id| match known.get(id)? {
            Target::System(icon) => place.plain_system(icon),
            Target::File(path) if path.is_dir() => folders::plain(&shelf, path),
            Target::File(path) => place.plain(path),
        })
    })
    .await
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Puts this look on every icon except `skipped`. `shared`: also on the desktop of all accounts;
/// Windows asks for administrator rights when something has to change there.
#[tauri::command]
pub async fn windows_icons_apply<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, look: Look, skipped: Vec<String>, shared: bool, progress: Channel<Progress>) -> CommandResult<Outcome> {
    only_main(&window)?;
    let (look, skipped) = (look.checked()?, checked(skipped)?);
    run(move || {
        let outcome = {
            let _one = alone();
            let db = app.state::<Database>();
            Place::windows(&db, shelf_folder(&app)?)?.apply(&look, &skipped, shared, &|jobs| admin::start(owner(&app), jobs), &mut |done, total| drop(progress.send(Progress { done, total })))
        };
        pictures::clear();
        watch::sync(&app);
        outcome
    })
    .await
}

/// "Zurück auf Original" for the icons. The arrow stays as the user set it.
#[tauri::command]
pub async fn windows_icons_restore<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, progress: Channel<Progress>) -> CommandResult<Outcome> {
    only_main(&window)?;
    run(move || {
        let outcome = {
            let _one = alone();
            let db = app.state::<Database>();
            Place::windows(&db, shelf_folder(&app)?)?.restore(false, &|jobs| admin::start(owner(&app), jobs), &mut |done, total| drop(progress.send(Progress { done, total })))
        };
        pictures::clear();
        watch::sync(&app);
        outcome
    })
    .await
}

/// "Neue Icons automatisch anpassen"
#[tauri::command]
pub async fn windows_icons_auto<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, enabled: bool) -> CommandResult<()> {
    only_main(&window)?;
    run(move || {
        let db = app.state::<Database>();
        {
            let _one = alone();
            Prefs { auto: enabled, ..Prefs::read(&db) }.write(&db)?;
        }
        watch::sync(&app);
        Ok(())
    })
    .await
}

/// Takes the little arrow off all shortcuts, or puts it back. Windows asks for administrator
/// rights; the change shows after Explorer started anew.
#[tauri::command]
pub async fn windows_arrows_set<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, hidden: bool) -> CommandResult<Answer> {
    only_main(&window)?;
    run(move || {
        let _one = alone();
        let db = app.state::<Database>();
        Place::windows(&db, shelf_folder(&app)?)?.set_arrows(hidden, &|jobs| admin::start(owner(&app), jobs))
    })
    .await
}

/// Starts Explorer anew, so a changed arrow shows. The page asks the user first.
#[tauri::command]
pub async fn windows_explorer_restart<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<()> {
    only_main(&window)?;
    run(explorer::restart).await
}
