//! Desktop aufräumen: where the files lying on the desktop would go, by kind and by year, into
//! the user's own libraries. It is a plan first; only what the user leaves ticked moves, nothing
//! is ever overwritten, and every round can be taken back later, also after a restart.
//!
//! What stays: shortcuts, programs, folders, anything new, and whatever NOVA doesn't know. A
//! desktop is also a workplace, so in doubt a file keeps its place.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::duplicates::Left;
use super::places::{self, Place};
use super::walk;
use crate::storage::{self, now_millis, Database};

const JOURNAL_KEY: &str = "nova.tidy.desktop";
/// How many rounds can be taken back.
const MOST_ROUNDS: usize = 10;
const MOST_FILES: usize = 2000;
/// The folder in each library where things from the desktop go, so they are easy to find.
const FROM_DESKTOP: &str = "Vom Desktop";
/// Younger files stay: they are what the user works with right now.
pub const AGES: [u32; 4] = [0, 7, 30, 90];
pub const DEFAULT_AGE: u32 = 7;
const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq)]
struct Item {
    id: String,
    from: PathBuf,
    /// The library it goes to ("pictures") and the folders inside it.
    library: &'static str,
    into: Vec<String>,
    size: u64,
    modified: Option<SystemTime>,
    days: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Staying {
    name: String,
    kind: &'static str,
    why: &'static str,
}

#[derive(Debug, Default)]
struct Plan {
    number: u64,
    items: Vec<Item>,
}

static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
/// One round at a time, whether it tidies or takes back.
static MOVING: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

/// The year of a moment, for the folder of older things.
fn year_of(at: SystemTime) -> i64 {
    let days = at.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() / DAY) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm), only the year of it.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let day_of_year = doe - (365 * yoe + yoe / 4 - yoe / 100);
    // The algorithm's year starts in March.
    yoe + era * 400 + i64::from(day_of_year >= 306)
}

fn is_installer(name: &str, ext: &str) -> bool {
    let lower = name.to_lowercase();
    matches!(ext, "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "iso" | "img") || (ext == "exe" && ["setup", "install", "update"].iter().any(|word| lower.contains(word)))
}

fn is_screenshot(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["screenshot", "bildschirmfoto", "screen shot", "snip", "bildschirmausschnitt"].iter().any(|word| lower.starts_with(word))
}

/// The library and folder for a file, or why it stays.
fn target(name: &str, ext: &str) -> Result<(&'static str, Option<&'static str>), &'static str> {
    if matches!(ext, "lnk" | "url" | "appref-ms" | "website") {
        return Err("Verknüpfungen bleiben liegen.");
    }
    if is_installer(name, ext) {
        return Ok(("downloads", Some("Installer")));
    }
    match crate::finder::kind_of(ext) {
        "image" if is_screenshot(name) => Ok(("pictures", Some("Screenshots"))),
        "image" => Ok(("pictures", None)),
        "video" => Ok(("videos", None)),
        "audio" => Ok(("music", None)),
        "pdf" | "document" | "spreadsheet" | "presentation" => Ok(("documents", None)),
        "archive" => Ok(("downloads", Some("Archive"))),
        "3d" => Ok(("documents", Some("3D"))),
        "code" => Ok(("documents", Some("Code"))),
        "program" => Err("Programme bleiben liegen."),
        _ => Err("Diese Art Datei kennt NOVA nicht."),
    }
}

/// What tidying `desktop` would do. `least_days`: younger files stay.
fn plan_for(desktop: &Path, libraries: &[Place], wallpaper: Option<&Path>, least_days: u32, now: SystemTime) -> Result<(Vec<Item>, Vec<Staying>), String> {
    let entries = std::fs::read_dir(desktop).map_err(|_| "NOVA kann deinen Desktop gerade nicht lesen.".to_string())?;
    let (mut items, mut staying) = (Vec::new(), Vec::new());
    let this_year = year_of(now);
    for entry in entries.flatten().take(MOST_FILES) {
        let (name, path) = (entry.file_name().to_string_lossy().into_owned(), entry.path());
        let Ok(meta) = entry.metadata() else { continue };
        if crate::files::is_hidden(&meta, &name) {
            continue;
        }
        let ext = walk::extension(&path);
        let kind = if meta.is_dir() { "folder" } else { crate::finder::kind_of(&ext) };
        let mut stays = |why: &'static str| staying.push(Staying { name: name.clone(), kind, why });
        if meta.is_dir() || meta.file_type().is_symlink() {
            stays("Ordner bleiben liegen.");
            continue;
        }
        let (library, sub) = match target(&name, &ext) {
            Ok(target) => target,
            Err(why) => {
                stays(why);
                continue;
            }
        };
        // Copied here yesterday counts as yesterday, however old the photo itself is.
        let modified = meta.modified().ok();
        let touched = [modified, meta.created().ok()].into_iter().flatten().max();
        let age = touched.and_then(|at| now.duration_since(at).ok()).unwrap_or_default();
        if crate::agent::tidy::PARTIAL.contains(&ext.as_str()) || age < Duration::from_secs(5 * 60) {
            stays("Wird gerade noch benutzt.");
        } else if age < Duration::from_secs(u64::from(least_days) * DAY) {
            stays("Noch ganz frisch.");
        } else if walk::in_the_cloud(walk::attributes(&meta)) {
            stays("Liegt nur in der Cloud.");
        } else if wallpaper.is_some_and(|wallpaper| same_path(wallpaper, &path)) {
            stays("Das ist dein Hintergrundbild.");
        } else if !libraries.iter().any(|place| place.id == library && !places::inside(&place.path, desktop)) {
            stays("Der passende Ordner fehlt.");
        } else {
            let mut into = vec![FROM_DESKTOP.to_string()];
            into.extend(sub.map(str::to_string));
            // Older things by their year, so one folder doesn't become the new mess.
            let year = modified.map_or(this_year, year_of);
            if year < this_year && year > 1980 {
                into.push(year.to_string());
            }
            items.push(Item { id: String::new(), from: path, library, into, size: meta.len(), modified, days: age.as_secs() / DAY });
        }
    }
    items.sort_by(|a, b| (a.library, &a.into, &a.from).cmp(&(b.library, &b.into, &b.from)));
    staying.sort_by(|a, b| (a.why, a.name.to_lowercase()).cmp(&(b.why, b.name.to_lowercase())));
    Ok((items, staying))
}

/// The picture behind the desktop: it may well lie on it, and Windows would lose it.
#[cfg(windows)]
fn wallpaper() -> Option<PathBuf> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};
    let mut buffer = [0u16; 1024];
    // SAFETY: the buffer holds as many UTF-16 units as the call is told; Windows writes a
    // NUL-terminated path into it.
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buffer.len() as u32, buffer.as_mut_ptr().cast(), 0) };
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(0);
    (ok != 0 && length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

#[cfg(not(windows))]
fn wallpaper() -> Option<PathBuf> {
    None
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    id: String,
    name: String,
    kind: &'static str,
    bytes: u64,
    days: u64,
}

/// Everything that goes to the same folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetView {
    /// "pictures", for its icon.
    library: &'static str,
    /// "Bilder › Vom Desktop › 2024"
    folder: String,
    items: Vec<ItemView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundView {
    id: String,
    at: i64,
    files: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    count: usize,
    targets: Vec<TargetView>,
    staying: Vec<Staying>,
    /// Rounds that can still be taken back, newest first.
    rounds: Vec<RoundView>,
}

fn folder_words(item: &Item, libraries: &[Place]) -> String {
    let library = libraries.iter().find(|place| place.id == item.library).map_or(item.library, |place| place.name.as_str());
    std::iter::once(library).chain(item.into.iter().map(String::as_str)).collect::<Vec<_>>().join(" › ")
}

fn look(libraries: &[Place], least_days: u32) -> Result<(Vec<Item>, Vec<Staying>), String> {
    let desktop = libraries.iter().find(|place| place.id == "desktop").ok_or("NOVA findet deinen Desktop nicht.")?;
    plan_for(&desktop.path, libraries, wallpaper().as_deref(), least_days, SystemTime::now())
}

/// Looks at the desktop and remembers the plan, so the page only sends back ids.
pub fn plan(db: &Database, least_days: u32) -> Result<PlanView, String> {
    if !AGES.contains(&least_days) {
        return Err("Dieses Alter kennt NOVA nicht.".into());
    }
    let libraries = places::libraries();
    let (items, staying) = look(&libraries, least_days)?;
    Ok(remember(db, items, staying, &libraries))
}

/// How many files could move, without touching the plan the page may be showing.
pub fn waiting(least_days: u32) -> usize {
    look(&places::libraries(), least_days).map_or(0, |(items, _)| items.len())
}

fn remember(db: &Database, mut items: Vec<Item>, staying: Vec<Staying>, libraries: &[Place]) -> PlanView {
    let mut plan = PLAN.lock().unwrap_or_else(|p| p.into_inner());
    let number = plan.as_ref().map_or(0, |plan| plan.number) + 1;
    for (at, item) in items.iter_mut().enumerate() {
        item.id = format!("{number}-{at}");
    }
    let mut targets: Vec<TargetView> = Vec::new();
    for item in &items {
        let folder = folder_words(item, libraries);
        let name = walk::file_name(&item.from);
        let view = ItemView { id: item.id.clone(), kind: crate::finder::kind_of(&walk::extension(&item.from)), name, bytes: item.size, days: item.days };
        match targets.iter_mut().find(|target| target.folder == folder) {
            Some(target) => target.items.push(view),
            None => targets.push(TargetView { library: item.library, folder, items: vec![view] }),
        }
    }
    let view = PlanView { count: items.len(), targets, staying, rounds: rounds(db) };
    *plan = Some(Plan { number, items });
    view
}

/// A file of the current plan by its id.
pub fn path_of(id: &str) -> Result<PathBuf, String> {
    let plan = PLAN.lock().unwrap_or_else(|p| p.into_inner());
    plan.as_ref().and_then(|plan| plan.items.iter().find(|item| item.id == id)).map(|item| item.from.clone()).ok_or_else(|| "Der Plan ist nicht mehr aktuell. Schau ihn dir noch einmal an.".into())
}

/// For NOVA AI: the plan in lines, and the ids of everything in it.
pub fn summary(view: &PlanView) -> (Vec<String>, Vec<String>) {
    let lines = view
        .targets
        .iter()
        .map(|target| {
            let names: Vec<&str> = target.items.iter().take(3).map(|item| item.name.as_str()).collect();
            format!("{} ({}): {}{}", target.folder, target.items.len(), names.join(", "), if target.items.len() > 3 { ", …" } else { "" })
        })
        .collect();
    (lines, view.targets.iter().flat_map(|target| target.items.iter().map(|item| item.id.clone())).collect())
}

impl PlanView {
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn staying(&self) -> usize {
        self.staying.len()
    }
}

// ---------------------------------------------------------------------------
// The journal
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Move {
    from: PathBuf,
    to: PathBuf,
    size: u64,
    /// Unix ms.
    modified: i64,
}

/// One round of tidying, kept so it can be taken back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Round {
    id: String,
    at: i64,
    moves: Vec<Move>,
    /// Folders NOVA made for it; they go again when they are empty.
    folders: Vec<PathBuf>,
}

fn journal(db: &Database) -> Vec<Round> {
    db.with(|c| storage::kv_get(c, JOURNAL_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn write_journal(db: &Database, rounds: &[Round]) -> Result<(), String> {
    let raw = serde_json::to_string(rounds).map_err(|e| e.to_string())?;
    db.with(|c| storage::kv_set(c, JOURNAL_KEY, &raw))
}

fn rounds(db: &Database) -> Vec<RoundView> {
    journal(db).iter().rev().map(|round| RoundView { id: round.id.clone(), at: round.at, files: round.moves.len() }).collect()
}

fn millis(at: Option<SystemTime>) -> i64 {
    at.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

fn is_as_before(path: &Path, size: u64, modified: i64) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size && millis(meta.modified().ok()) == modified)
}

/// The same for a file that moved, perhaps to a drive with another way of writing dates (a USB
/// stick, a memory card): those count in steps of up to two seconds, and some in the PC's own
/// time, which is an hour off after the clocks change.
fn is_as_moved(path: &Path, size: u64, modified: i64) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size && is_same_date(millis(meta.modified().ok()), modified))
}

fn is_same_date(one: i64, other: i64) -> bool {
    const STEP: i64 = 2_000;
    const HOUR: i64 = 3_600_000;
    let apart = (one - other).abs();
    apart <= STEP || (apart - HOUR).abs() <= STEP
}

/// Makes `folder` with everything above it, and returns the ones that weren't there.
fn make_folder(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let missing: Vec<PathBuf> = folder.ancestors().take_while(|folder| !folder.exists()).map(Path::to_path_buf).collect();
    std::fs::create_dir_all(folder)?;
    Ok(missing)
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    pub files: usize,
    pub left: Vec<Left>,
}

/// Moves the picked files of the current plan.
pub fn apply(db: &Database, ids: &[String]) -> Result<Moved, String> {
    apply_into(db, ids, &places::libraries())
}

fn apply_into(db: &Database, ids: &[String], libraries: &[Place]) -> Result<Moved, String> {
    let _one = MOVING.try_lock().map_err(|_| "NOVA räumt deinen Desktop gerade schon auf.")?;
    let picked: Vec<Item> = {
        let plan = PLAN.lock().unwrap_or_else(|p| p.into_inner());
        let items = plan.as_ref().map(|plan| plan.items.as_slice()).unwrap_or_default();
        ids.iter().map(|id| items.iter().find(|item| item.id == *id).cloned().ok_or("Der Plan ist nicht mehr aktuell. Schau ihn dir noch einmal an.")).collect::<Result<_, _>>()?
    };
    if picked.is_empty() {
        return Err("Wähl erst aus, was umziehen soll.".into());
    }
    let mut moved = Moved::default();
    let mut leave = |item: &Item, why: String| moved.left.push(Left { name: walk::file_name(&item.from), why });
    let mut round = Round { id: storage::new_id("tidy"), at: now_millis(), ..Round::default() };
    let mut ready = Vec::new();
    for item in &picked {
        if !is_as_before(&item.from, item.size, millis(item.modified)) {
            leave(item, if item.from.exists() { "Sie wurde inzwischen geändert.".into() } else { "Sie ist schon weg.".into() });
            continue;
        }
        let Some(library) = libraries.iter().find(|place| place.id == item.library) else {
            leave(item, "Der passende Ordner fehlt.".into());
            continue;
        };
        let folder = item.into.iter().fold(library.path.clone(), |folder, part| folder.join(part));
        match make_folder(&folder) {
            Ok(made) => round.folders.extend(made.into_iter().filter(|made| !round.folders.contains(made)).collect::<Vec<_>>()),
            Err(error) => {
                leave(item, sentence(&walk::why(&error)));
                continue;
            }
        }
        ready.push((item, folder));
    }
    // Written down before anything moves: after a crash the way back is still known. A move
    // that never happened does no harm there, taking back finds the file where it was.
    let mut journal = journal(db);
    journal.push(round.clone());
    let keep_from = journal.len().saturating_sub(MOST_ROUNDS);
    journal.drain(..keep_from);
    for (at, (item, folder)) in ready.iter().enumerate() {
        let to = walk::free_name(folder, &walk::file_name(&item.from));
        round.moves.push(Move { from: item.from.clone(), to: to.clone(), size: item.size, modified: millis(item.modified) });
        // Every few files is enough to lose at most a handful, and quick with hundreds.
        if at % 20 == 0 {
            let upcoming = ready[at + 1..].iter().take(19).map(|(item, folder)| Move { from: item.from.clone(), to: walk::free_name(folder, &walk::file_name(&item.from)), size: item.size, modified: millis(item.modified) });
            let mut ahead = round.clone();
            ahead.moves.extend(upcoming);
            *journal.last_mut().expect("just pushed") = ahead;
            write_journal(db, &journal)?;
        }
        if let Err(error) = walk::move_new(&item.from, &to) {
            round.moves.pop();
            leave(item, sentence(&walk::why(&error)));
        }
    }
    moved.files = round.moves.len();
    remove_empty(&round.folders);
    journal.pop();
    if !round.moves.is_empty() {
        journal.push(round);
    }
    write_journal(db, &journal)?;
    Ok(moved)
}

fn sentence(why: &str) -> String {
    let mut letters = why.chars();
    letters.next().map(|first| format!("{}{}.", first.to_uppercase(), letters.as_str())).unwrap_or_default()
}

/// Removes the folders that are empty, the inner ones first. Others stay: that fails by itself.
fn remove_empty(folders: &[PathBuf]) {
    let mut folders: Vec<&PathBuf> = folders.iter().collect();
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
    for folder in folders {
        let _ = std::fs::remove_dir(folder);
    }
}

/// Puts a round's files back on the desktop. What was changed, moved on or would replace
/// something stays where it is, and NOVA says so.
pub fn undo(db: &Database, id: &str) -> Result<Moved, String> {
    let _one = MOVING.try_lock().map_err(|_| "NOVA räumt deinen Desktop gerade noch auf.")?;
    let mut journal = journal(db);
    let at = journal.iter().position(|round| round.id == id).ok_or("Das lässt sich nicht mehr zurücknehmen.")?;
    let mut back = Moved::default();
    let mut again = Vec::new();
    for done in std::mem::take(&mut journal[at].moves) {
        let name = walk::file_name(&done.to);
        let mut leave = |why: String| back.left.push(Left { name: name.clone(), why });
        if !done.to.exists() {
            // It never moved (NOVA ended in between), or the user put it somewhere else.
            if !done.from.exists() {
                leave("Sie ist nicht mehr dort, wo NOVA sie hingelegt hat.".into());
            }
            continue;
        }
        if !is_as_moved(&done.to, done.size, done.modified) {
            leave("Du hast sie seitdem bearbeitet, darum bleibt sie dort.".into());
            // NOVA still knows where it came from, should the change itself be taken back.
            again.push(done);
            continue;
        }
        if std::fs::symlink_metadata(&done.from).is_ok() {
            leave("Auf dem Desktop liegt schon eine Datei mit diesem Namen.".into());
            again.push(done);
            continue;
        }
        match walk::move_new(&done.to, &done.from) {
            Ok(()) => back.files += 1,
            Err(error) => {
                leave(sentence(&walk::why(&error)));
                again.push(done);
            }
        }
    }
    remove_empty(&journal[at].folders);
    if again.is_empty() {
        journal.remove(at);
    } else {
        // Can be tried again once the way is free.
        journal[at].moves = again;
    }
    write_journal(db, &journal)?;
    Ok(back)
}

/// The newest round that can be taken back: its id and how many files.
pub fn last_round(db: &Database) -> Option<(String, usize)> {
    rounds(db).into_iter().next().map(|round| (round.id, round.files))
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{folder, write};
    use super::*;

    /// The plan is one for the whole app, so the tests that use it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn aged(path: &Path, days: u64) {
        let at = SystemTime::now() - Duration::from_secs(days * DAY);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    fn home(name: &str) -> (PathBuf, Vec<Place>) {
        let dir = folder(name);
        let libraries = [("desktop", "Desktop"), ("pictures", "Bilder"), ("documents", "Dokumente"), ("downloads", "Downloads"), ("videos", "Videos"), ("music", "Musik")]
            .map(|(id, name)| {
                std::fs::create_dir_all(dir.join(name)).unwrap();
                Place { id: id.into(), name: name.into(), path: dir.join(name), own: false }
            })
            .to_vec();
        (dir, libraries)
    }

    /// Files are made just now; a little later they are no longer "in use".
    fn soon() -> SystemTime {
        SystemTime::now() + Duration::from_secs(600)
    }

    fn made(desktop: &Path, names: &[&str]) {
        for name in names {
            write(&desktop.join(name), name.as_bytes());
        }
    }

    #[test]
    fn knows_the_year() {
        let at = |secs: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        assert_eq!(year_of(at(0)), 1970);
        assert_eq!(year_of(at(1_704_067_199)), 2023, "the last second of 2023");
        assert_eq!(year_of(at(1_704_067_200)), 2024);
        assert_eq!(year_of(at(1_709_251_200)), 2024, "1 March of a leap year");
        assert_eq!(year_of(at(1_798_675_200)), 2026, "31 December 2026");
    }

    #[test]
    fn sorts_by_kind_and_leaves_the_workplace_alone() {
        let (dir, libraries) = home("desk-plan");
        let desktop = dir.join("Desktop");
        made(&desktop, &["Urlaub.jpg", "Screenshot 2026-01-01.png", "Rechnung.pdf", "Film.mp4", "Lied.mp3", "Paket.zip", "SpielSetup.exe", "Werkzeug.exe", "Discord.lnk", "Rätsel.xyz", "Hintergrund.png", "halb.crdownload", "desktop.ini"]);
        std::fs::create_dir(desktop.join("Arbeit")).unwrap();
        aged(&desktop.join("Film.mp4"), 900);
        let wallpaper = desktop.join("hintergrund.PNG");
        let (items, staying) = plan_for(&desktop, &libraries, Some(&wallpaper), 0, soon()).unwrap();
        let to: Vec<(String, String)> = items.iter().map(|item| (walk::file_name(&item.from), folder_words(item, &libraries))).collect();
        let goes = |name: &str| to.iter().find(|(file, _)| file == name).map(|(_, folder)| folder.as_str());
        assert_eq!(goes("Urlaub.jpg"), Some("Bilder › Vom Desktop"));
        assert_eq!(goes("Screenshot 2026-01-01.png"), Some("Bilder › Vom Desktop › Screenshots"));
        assert_eq!(goes("Rechnung.pdf"), Some("Dokumente › Vom Desktop"));
        assert_eq!(goes("Lied.mp3"), Some("Musik › Vom Desktop"));
        assert_eq!(goes("Paket.zip"), Some("Downloads › Vom Desktop › Archive"));
        assert_eq!(goes("SpielSetup.exe"), Some("Downloads › Vom Desktop › Installer"));
        assert!(goes("Film.mp4").unwrap().starts_with("Videos › Vom Desktop › 20"), "older things by year");
        let stays: Vec<(&str, &str)> = staying.iter().map(|stay| (stay.name.as_str(), stay.why)).collect();
        assert_eq!(stays.len(), 6, "{stays:?}");
        assert!(stays.contains(&("Discord.lnk", "Verknüpfungen bleiben liegen.")));
        assert!(stays.contains(&("Werkzeug.exe", "Programme bleiben liegen.")));
        assert!(stays.contains(&("Arbeit", "Ordner bleiben liegen.")));
        assert!(stays.contains(&("Hintergrund.png", "Das ist dein Hintergrundbild.")));
        assert!(!stays.iter().any(|(name, _)| *name == "desktop.ini"), "hidden things aren't mentioned");
        // A week old is the default: all of it was put here just now.
        let (items, staying) = plan_for(&desktop, &libraries, None, 7, soon()).unwrap();
        assert!(items.is_empty() && staying.iter().any(|stay| stay.name == "Urlaub.jpg" && stay.why == "Noch ganz frisch."));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn planned(db: &Database, desktop: &Path, libraries: &[Place]) -> PlanView {
        let (items, staying) = plan_for(desktop, libraries, None, 0, soon()).unwrap();
        remember(db, items, staying, libraries)
    }

    #[test]
    fn moves_what_was_picked_and_takes_it_back_after_a_restart() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let (dir, libraries) = home("desk-move");
        let desktop = dir.join("Desktop");
        made(&desktop, &["a.jpg", "b.jpg", "c.pdf"]);
        // A file with the same name is already there.
        write(&dir.join("Bilder").join("Vom Desktop").join("a.jpg"), b"schon da");
        let db = Database::in_memory_for_tests();
        let view = planned(&db, &desktop, &libraries);
        assert_eq!(view.count, 3);
        let ids: Vec<String> = view.targets.iter().flat_map(|target| &target.items).filter(|item| item.name != "b.jpg").map(|item| item.id.clone()).collect();
        assert!(apply_into(&db, &["0-0".into()], &libraries).is_err(), "only ids of this plan");
        let moved = apply_into(&db, &ids, &libraries).unwrap();
        assert_eq!((moved.files, moved.left.len()), (2, 0));
        assert!(desktop.join("b.jpg").exists(), "unticked stays");
        assert_eq!(std::fs::read(dir.join("Bilder/Vom Desktop/a.jpg")).unwrap(), b"schon da", "nothing is overwritten");
        assert!(dir.join("Bilder/Vom Desktop/a (2).jpg").exists() && dir.join("Dokumente/Vom Desktop/c.pdf").exists());

        // The journal is all it takes: nothing of the plan is needed any more.
        *PLAN.lock().unwrap() = None;
        let (round, files) = last_round(&db).unwrap();
        assert_eq!(files, 2);
        let back = undo(&db, &round).unwrap();
        assert_eq!((back.files, back.left.len()), (2, 0));
        assert_eq!(std::fs::read(desktop.join("a.jpg")).unwrap(), b"a.jpg");
        assert!(desktop.join("c.pdf").exists());
        assert!(!dir.join("Dokumente/Vom Desktop").exists(), "NOVA's own empty folder goes again");
        assert!(dir.join("Bilder/Vom Desktop").exists(), "the user's stays");
        assert!(last_round(&db).is_none() && undo(&db, &round).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taking_back_leaves_what_changed_and_says_so() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let (dir, libraries) = home("desk-undo");
        let desktop = dir.join("Desktop");
        made(&desktop, &["bearbeitet.txt", "weg.txt", "belegt.txt", "gut.txt"]);
        let db = Database::in_memory_for_tests();
        let (_, ids) = summary(&planned(&db, &desktop, &libraries));
        assert_eq!(apply_into(&db, &ids, &libraries).unwrap().files, 4);
        let there = dir.join("Dokumente").join("Vom Desktop");
        std::fs::write(there.join("bearbeitet.txt"), b"neuer Text").unwrap();
        std::fs::remove_file(there.join("weg.txt")).unwrap();
        std::fs::write(desktop.join("belegt.txt"), b"inzwischen eine andere").unwrap();
        let (round, _) = last_round(&db).unwrap();
        let back = undo(&db, &round).unwrap();
        assert_eq!(back.files, 1);
        let why = |name: &str| back.left.iter().find(|left| left.name == name).map(|left| left.why.clone()).unwrap_or_default();
        assert!(why("bearbeitet.txt").contains("bearbeitet") && why("weg.txt").contains("nicht mehr dort") && why("belegt.txt").contains("diesem Namen"));
        assert!(there.join("bearbeitet.txt").exists());
        assert_eq!(std::fs::read(desktop.join("belegt.txt")).unwrap(), b"inzwischen eine andere");
        // With the name free again, the last one can still come back.
        std::fs::remove_file(desktop.join("belegt.txt")).unwrap();
        assert_eq!(undo(&db, &round).unwrap().files, 1);
        assert_eq!(std::fs::read(desktop.join("belegt.txt")).unwrap(), b"belegt.txt");
        // NOVA keeps in mind where the edited one belongs.
        assert_eq!(rounds(&db)[0].files, 1);
        assert_eq!(journal(&db)[0].moves[0].from, desktop.join("bearbeitet.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pictures on a memory card: its dates are only good to two seconds.
    #[test]
    fn comes_back_from_a_drive_that_rounds_dates() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let (dir, libraries) = home("desk-card");
        let desktop = dir.join("Desktop");
        made(&desktop, &["a.jpg"]);
        let db = Database::in_memory_for_tests();
        let (_, ids) = summary(&planned(&db, &desktop, &libraries));
        assert_eq!(apply_into(&db, &ids, &libraries).unwrap().files, 1);
        let there = dir.join("Bilder").join("Vom Desktop").join("a.jpg");
        let file = std::fs::OpenOptions::new().write(true).open(&there).unwrap();
        let exact = millis(Some(file.metadata().unwrap().modified().unwrap())) as u64;
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(exact / 2_000 * 2_000)).unwrap();
        drop(file);
        let (round, _) = last_round(&db).unwrap();
        assert_eq!(undo(&db, &round).unwrap().files, 1);
        assert!(desktop.join("a.jpg").exists());
        assert!(is_same_date(10_000, 12_000) && is_same_date(0, 3_600_500), "also after the clocks changed");
        assert!(!is_same_date(10_000, 12_001) && !is_same_date(0, 1_800_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_changed_since_the_plan_stays() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let (dir, libraries) = home("desk-changed");
        let desktop = dir.join("Desktop");
        made(&desktop, &["a.txt", "b.txt"]);
        let db = Database::in_memory_for_tests();
        let (_, ids) = summary(&planned(&db, &desktop, &libraries));
        std::fs::write(desktop.join("a.txt"), b"ganz anders").unwrap();
        std::fs::remove_file(desktop.join("b.txt")).unwrap();
        let moved = apply_into(&db, &ids, &libraries).unwrap();
        assert_eq!((moved.files, moved.left.len()), (0, 2));
        assert!(desktop.join("a.txt").exists() && last_round(&db).is_none());
        assert!(!dir.join("Dokumente").join("Vom Desktop").exists(), "no empty folder stays behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_newest_rounds_are_kept() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let (dir, libraries) = home("desk-rounds");
        let desktop = dir.join("Desktop");
        let db = Database::in_memory_for_tests();
        for round in 0..MOST_ROUNDS + 2 {
            made(&desktop, &[&format!("{round}.txt")]);
            let (_, ids) = summary(&planned(&db, &desktop, &libraries));
            apply_into(&db, &ids, &libraries).unwrap();
        }
        let rounds = rounds(&db);
        assert_eq!(rounds.len(), MOST_ROUNDS);
        assert!(rounds.iter().all(|round| round.files == 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
