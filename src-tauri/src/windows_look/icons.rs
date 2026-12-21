//! The icons on the desktop as glass tiles, and the little arrow on shortcuts (NOVA 2.0,
//! Gestalten → Desktop). NOVA puts the logo an icon has into a tile of glass and points the
//! shortcut at it; what the shortcut starts stays as it is.
//!
//! Who does what: `keep` puts tiles on files and brings the very same files back, `system` does
//! it for the Recycle Bin and its kind, `admin` for the desktop all accounts share and for the
//! arrow (both need Windows' administrator question). `glass` and `tile` draw, `source` reads
//! the logos, `desk` sees where the icons lie, `watch` looks after new ones.

mod admin;
mod arrows;
pub mod commands;
mod desk;
pub(super) mod explorer;
pub(super) mod glass;
pub(super) mod ini;
pub(super) mod keep;
mod lnk;
pub(super) mod picture;
pub(super) mod pictures;
mod reg;
pub(super) mod source;
mod system;
mod tile;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{self, Database};
use admin::{Answer, Job};
use glass::Look;
use keep::{id_of, FileNotes, Note, Notes, Shelf, Skip};
use picture::Picture;

pub use admin::{elevated_main, FLAG as ADMIN_FLAG};
pub use watch::start;

/// In front of the notes of this brick (see windows_look/mod.rs).
const FILES: &str = "icons.file.";
const SYSTEM: &str = "icons.system.";
/// The shared desktop: its originals lie in NOVA's folder for all accounts.
const SHARED: &str = "icons.shared";
const ARROWS: &str = "icons.arrows";
const PREFS: &str = "nova.windows.icons";

/// One change at a time: the page, the watcher and "Alles zurück" all write the same files.
static BUSY: Mutex<()> = Mutex::new(());

pub(super) fn alone() -> MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(|p| p.into_inner())
}

/// Where NOVA keeps originals and tiles of this account.
pub(super) fn shelf_folder<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(shelf_in(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

/// The same folder for someone who knows NOVA's data folder already.
pub(super) fn shelf_in(data: &Path) -> PathBuf {
    data.join("windows-look")
}

/// What the user chose, for the next visit to the page and for icons that come later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    look: Look,
    /// Icons that keep their own picture, by id.
    skipped: BTreeSet<String>,
    /// New icons get a tile by themselves.
    auto: bool,
    /// The icons on the shared desktop take part. On until the user switches it off or says no
    /// to Windows' administrator question: every icon wears the tile, also the ones installers
    /// put on the desktop of all accounts (EA, Epic Games, Avast …). Stored under a name of its
    /// own: until now it was off unless switched on, and that "off" was nobody's choice.
    #[serde(rename = "sharedTiles")]
    shared: bool,
    /// Tiles are on.
    applied: bool,
    /// How the shared icons were last done: Windows isn't asked again for the same.
    shared_as: Option<String>,
    /// When the arrow was last switched (Unix ms): Explorer shows it only after a new start.
    arrows_at: Option<i64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { look: Look::default(), skipped: BTreeSet::new(), auto: false, shared: true, applied: false, shared_as: None, arrows_at: None }
    }
}

impl Prefs {
    fn read(db: &Database) -> Self {
        let raw = db.with(|conn| storage::kv_get(conn, PREFS)).ok().flatten();
        raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
    }

    fn write(&self, db: &Database) -> Result<(), String> {
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.with(|conn| storage::kv_set(conn, PREFS, &raw)).map_err(|e| e.to_string())
    }
}

/// The keeper's notes among the notes of all bricks.
struct DbNotes<'a>(&'a Database);

impl Notes for DbNotes<'_> {
    fn remember(&self, id: &str, note: &Note) -> Result<(), String> {
        super::remember(self.0, &format!("{FILES}{id}"), serde_json::to_value(note).map_err(|e| e.to_string())?)
    }

    fn forget(&self, id: &str) -> Result<(), String> {
        super::forget(self.0, &format!("{FILES}{id}"))
    }

    fn mark_unseen(&self, id: &str, since: Option<i64>) -> Result<(), String> {
        super::mark_unseen(self.0, &format!("{FILES}{id}"), since)
    }

    fn all(&self) -> Result<BTreeMap<String, Note>, String> {
        let read = |(id, original): (String, super::Original)| Some((id.strip_prefix(FILES)?.to_string(), serde_json::from_value(original.value).ok()?));
        Ok(super::originals(self.0, FILES)?.into_iter().filter_map(read).collect())
    }
}

/// An icon that stayed as it was, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Left {
    pub name: String,
    pub reason: String,
}

impl Left {
    pub(super) fn of(path: &Path, skip: Skip) -> Self {
        Self { name: name_of(path), reason: skip.text().into() }
    }
}

/// How putting tiles on or taking them off went.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Outcome {
    /// Icons that wear the chosen tile now.
    pub dressed: usize,
    /// Icons that look as Windows had them again.
    pub back: usize,
    pub left: Vec<Left>,
    /// How Windows' administrator question ended, if it had to be asked.
    pub asked: Option<Answer>,
}

pub(super) fn name_of(path: &Path) -> String {
    path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Starts NOVA with administrator rights for these jobs.
type Ask<'a> = &'a dyn Fn(&[Job]) -> Answer;

/// Everything this brick works on; other folders and keys in tests.
struct Place<'a> {
    db: &'a Database,
    shelf: Shelf<DbNotes<'a>>,
    desktop: PathBuf,
    shared_desktop: PathBuf,
    shared: Shelf<FileNotes>,
    /// Where copies of desktop shortcuts can be.
    copies: Vec<PathBuf>,
    system: system::Place,
    arrows: arrows::Place,
}

impl<'a> Place<'a> {
    fn windows(db: &'a Database, shelf: PathBuf) -> Result<Self, String> {
        let missing = || "NOVA findet deinen Desktop gerade nicht.".to_string();
        let folder = admin::shared_folder().ok_or_else(missing)?;
        Ok(Self {
            db,
            shelf: Shelf::new(shelf, DbNotes(db)),
            desktop: explorer::desktop().ok_or_else(missing)?,
            shared_desktop: explorer::shared_desktop().ok_or_else(missing)?,
            shared: admin::shared_shelf(&folder),
            copies: explorer::copies_places(),
            system: system::Place::windows(),
            arrows: arrows::Place::windows(folder),
        })
    }

    /// The user's shortcuts on the desktop: the ones tiles go on.
    fn own(&self) -> Vec<PathBuf> {
        admin::shortcuts_in(&self.desktop)
    }

    /// All files that may wear a tile: also in folders on the desktop, pinned ones, copies.
    fn reachable(&self) -> Vec<PathBuf> {
        fn look(folder: &Path, depth: u8, found: &mut Vec<PathBuf>) {
            for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
                if keep::Kind::of(&path).is_some() {
                    found.push(path);
                } else if depth > 0 && path.symlink_metadata().is_ok_and(|about| about.is_dir()) {
                    look(&path, depth - 1, found);
                }
            }
        }
        let mut found = Vec::new();
        look(&self.desktop, 2, &mut found);
        self.copies.iter().for_each(|folder| look(folder, 4, &mut found));
        found
    }

    fn is_tile(&self, icon: &str) -> bool {
        self.shelf.owner(icon).is_some()
    }

    fn wears_tile(&self, path: &Path) -> bool {
        matches!(self.shelf.wears(path), Ok(Some(_))) || matches!(self.shared.wears(path), Ok(Some(_)))
    }

    /// The icon of a shortcut as it was without NOVA.
    fn plain(&self, path: &Path) -> Option<Picture> {
        let own = self.shelf.wears(path).ok().flatten().and_then(|id| self.shelf.logo(&id));
        let shared = || self.shared.wears(path).ok().flatten().and_then(|id| self.shared.logo(&id));
        own.or_else(shared).or_else(|| {
            let kind = keep::Kind::of(path).filter(|_| self.shelf.wears_foreign(path));
            kind.map_or_else(|| source::of_file(path), |kind| self.shelf.logo_without_icon(kind, &std::fs::read(path).ok()?, source::of_file))
        })
    }

    /// Windows' own icon as it was without NOVA.
    fn plain_system(&self, icon: &system::SystemIcon) -> Option<Picture> {
        let values = self.system_original(icon).or_else(|| self.system.values(icon).ok())?;
        system::Place::pictures(icon, &values).into_iter().next().map(|(_, picture)| picture)
    }

    /// How Windows had one of its own icons, if it wears a tile right now.
    fn system_original(&self, icon: &system::SystemIcon) -> Option<system::Values> {
        let note = super::original(self.db, &format!("{SYSTEM}{}", icon.class)).ok().flatten()?;
        self.system.wears(icon, |place| self.is_tile(place)).then(|| serde_json::from_value(note.value).ok()).flatten()
    }

    fn dress_system(&self, icon: &system::SystemIcon, look: &Look) -> Result<(), String> {
        let note = format!("{SYSTEM}{}", icon.class);
        let original = match self.system_original(icon) {
            Some(values) => values,
            None => {
                // Never tiled, or somebody chose another picture since: that one is the original.
                let values = self.system.values(icon)?;
                super::forget(self.db, &note)?;
                super::remember(self.db, &note, serde_json::to_value(&values).map_err(|e| e.to_string())?)?;
                values
            }
        };
        let mut tiles = BTreeMap::new();
        for (state, picture) in system::Place::pictures(icon, &original) {
            let id = id_of(Path::new(&format!("{}{state}", icon.class)));
            let tile = self.shelf.draw_tile(&id, &picture, look).map_err(|skip| skip.text().to_string())?;
            tiles.insert(state, (id, tile));
        }
        if tiles.is_empty() {
            super::forget(self.db, &note)?;
            return Err(Skip::NoIcon.text().into());
        }
        self.system.dress(icon, &tiles.iter().map(|(state, (_, tile))| (*state, tile.to_string_lossy().into_owned())).collect())?;
        tiles.values().for_each(|(id, tile)| self.shelf.clear_tiles(id, Some(tile)));
        Ok(())
    }

    /// True when there was a tile to take off.
    fn undress_system(&self, icon: &system::SystemIcon) -> Result<bool, String> {
        let note = format!("{SYSTEM}{}", icon.class);
        let Some(original) = super::original(self.db, &note)? else { return Ok(false) };
        let values: system::Values = serde_json::from_value(original.value).map_err(|e| e.to_string())?;
        let wore = self.system.wears(icon, |place| self.is_tile(place));
        self.system.undress(icon, &values, |place| self.is_tile(place))?;
        super::forget(self.db, &note)?;
        for state in ["", "empty", "full"] {
            self.shelf.clear_tiles(&id_of(Path::new(&format!("{}{state}", icon.class))), None);
        }
        Ok(wore)
    }

    /// Whether NOVA has tiles on the shared desktop.
    fn shared_dressed(&self) -> bool {
        self.shared.notes.all().is_ok_and(|notes| notes.values().any(|note| note.unseen.is_none()))
    }

    /// Keeps the one note for the shared desktop in step with what is really there.
    fn settle_shared(&self) -> Result<(), String> {
        if self.shared_dressed() { Ok(()) } else { super::forget(self.db, SHARED) }
    }

    /// Puts this look on every icon that takes part, and gives the others their own back.
    fn apply(&self, look: &Look, skipped: &BTreeSet<String>, shared: bool, ask: Ask, step: &mut dyn FnMut(usize, usize)) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();
        Prefs { look: look.clone(), skipped: skipped.clone(), applied: true, ..Prefs::read(self.db) }.write(self.db)?;

        let reachable = self.reachable();
        self.shelf.sweep(&reachable)?;
        let (off, on): (BTreeSet<PathBuf>, BTreeSet<PathBuf>) = self.own().into_iter().partition(|path| skipped.contains(&id_of(path)));
        let (system_off, system_on): (Vec<_>, Vec<_>) = system::ALL.iter().partition(|icon| skipped.contains(&id_of(Path::new(icon.class))));
        let system_on: Vec<_> = system_on.into_iter().filter(|icon| self.system.shown(icon)).collect();
        let total = on.len() + system_on.len();
        let mut done = 0;
        let mut stepped = |outcome: &mut Outcome, result: Result<(), Left>| {
            match result {
                Ok(()) => outcome.dressed += 1,
                Err(left) => outcome.left.push(left),
            }
            done += 1;
            step(done, total);
        };

        let (back, left) = self.shelf.back(Some(&off), &reachable, || ())?;
        back.iter().for_each(|path| explorer::changed(path));
        outcome.back = back.len();
        outcome.left.extend(left.iter().map(|(path, skip)| Left::of(path, *skip)));
        for path in &on {
            let result = self.shelf.dress(path, look, source::of_file);
            if result.is_ok() {
                explorer::changed(path);
            }
            stepped(&mut outcome, result.map_err(|skip| Left::of(path, skip)));
        }
        // A copy in the Start menu goes on wearing the tile of the last look.
        self.shelf.clear_unworn(&self.reachable());
        let mut system_changed = false;
        for icon in system_off {
            let back = self.undress_system(icon)?;
            system_changed |= back;
            outcome.back += usize::from(back);
        }
        for icon in system_on {
            let result = self.dress_system(icon, look);
            system_changed |= result.is_ok();
            stepped(&mut outcome, result.map_err(|reason| Left { name: icon.name.into(), reason }));
        }
        if system_changed {
            explorer::all_changed();
        }
        self.apply_shared(look, skipped, shared, ask, &mut outcome)?;
        Ok(outcome)
    }

    /// The shared desktop: only asks Windows when something there has to change.
    fn apply_shared(&self, look: &Look, skipped: &BTreeSet<String>, shared: bool, ask: Ask, outcome: &mut Outcome) -> Result<(), String> {
        let mut prefs = Prefs::read(self.db);
        let files = admin::shortcuts_in(&self.shared_desktop);
        let without: BTreeSet<String> = files.iter().map(|path| id_of(path)).filter(|id| skipped.contains(id)).collect();
        let wearing: Vec<&PathBuf> = files.iter().filter(|path| !without.contains(&id_of(path))).collect();
        let dressed = |path: &Path| matches!(self.shared.wears(path), Ok(Some(_)));
        let count = || files.iter().filter(|path| dressed(path)).count();
        let on = shared && !wearing.is_empty();
        let job = if on { Job::Tiles(look.clone(), without.clone()) } else { Job::NoTiles };
        let settled = if on { prefs.shared_as == Some(job.word()) && wearing.iter().all(|path| dressed(path)) } else { !self.shared_dressed() };
        if !settled {
            let before = count();
            super::remember(self.db, SHARED, Value::Null)?;
            let answer = ask(std::slice::from_ref(&job));
            files.iter().for_each(|path| explorer::changed(path));
            if answer == Answer::Done {
                // Not what the second NOVA says counts, but what is there now.
                outcome.dressed += count();
                outcome.back += before.saturating_sub(count());
                prefs.shared_as = on.then(|| job.word());
                if on {
                    outcome.left.extend(wearing.iter().filter(|path| !dressed(path)).map(|path| Left::of(path, Skip::NoIcon)));
                }
            }
            outcome.asked = Some(answer);
            self.settle_shared()?;
        } else if on {
            outcome.dressed += count();
        }
        prefs.shared = if matches!(outcome.asked, Some(Answer::Cancelled | Answer::Failed)) { self.shared_dressed() } else { shared };
        prefs.write(self.db)
    }

    /// Takes every tile off. `arrows`: the arrow comes back as well, with the same question.
    fn restore(&self, arrows: bool, ask: Ask, step: &mut dyn FnMut(usize, usize)) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();
        Prefs { applied: false, shared_as: None, ..Prefs::read(self.db) }.write(self.db)?;
        let total = self.shelf.notes.all()?.len();
        let mut done = 0;
        let (back, left) = self.shelf.back(None, &self.reachable(), || {
            done += 1;
            step(done.min(total), total);
        })?;
        back.iter().for_each(|path| explorer::changed(path));
        outcome.back = back.len();
        outcome.left.extend(left.iter().map(|(path, skip)| Left::of(path, *skip)));
        let mut system_changed = false;
        for icon in &system::ALL {
            match self.undress_system(icon) {
                Ok(back) => {
                    system_changed |= back;
                    outcome.back += usize::from(back);
                }
                Err(reason) => outcome.left.push(Left { name: icon.name.into(), reason }),
            }
        }
        if system_changed {
            explorer::all_changed();
        }

        let shared = self.shared_dressed();
        let hidden = arrows && self.arrows.state()? == arrows::State::Hidden;
        let jobs: Vec<Job> = [shared.then_some(Job::NoTiles), hidden.then_some(Job::ShowArrows)].into_iter().flatten().collect();
        if !jobs.is_empty() {
            let files = admin::shortcuts_in(&self.shared_desktop);
            let count = || files.iter().filter(|path| matches!(self.shared.wears(path), Ok(Some(_)))).count();
            let before = count();
            outcome.asked = Some(ask(&jobs));
            outcome.back += before.saturating_sub(count());
            files.iter().for_each(|path| explorer::changed(path));
        }
        self.settle_shared()?;
        if self.arrows.state()? != arrows::State::Hidden {
            super::forget(self.db, ARROWS)?;
            if hidden {
                Prefs { arrows_at: Some(now()), ..Prefs::read(self.db) }.write(self.db)?;
            }
        }
        Ok(outcome)
    }

    /// Takes the arrow off shortcuts or puts it back.
    fn set_arrows(&self, hidden: bool, ask: Ask) -> Result<Answer, String> {
        let is_hidden = || Ok::<_, String>(self.arrows.state()? == arrows::State::Hidden);
        if is_hidden()? == hidden {
            return Ok(Answer::Done);
        }
        if hidden {
            super::remember(self.db, ARROWS, serde_json::to_value(self.arrows.now()?).map_err(|e| e.to_string())?)?;
        }
        let answer = ask(&[if hidden { Job::HideArrows } else { Job::ShowArrows }]);
        if !is_hidden()? {
            super::forget(self.db, ARROWS)?;
        }
        if is_hidden()? == hidden {
            Prefs { arrows_at: Some(now()), ..Prefs::read(self.db) }.write(self.db)?;
            return Ok(Answer::Done);
        }
        Ok(if answer == Answer::Done { Answer::Failed } else { answer })
    }

    /// Tiles for shortcuts that came since; only while tiles are on and the user wants that.
    /// `fine` says whether this one may be done (again). One with the tile of another NOVA stays
    /// as it is: on a desktop in the cloud, two of them would dress it in turns forever.
    fn dress_new(&self, mut fine: impl FnMut(&Path) -> bool) -> Result<usize, String> {
        let prefs = Prefs::read(self.db);
        if !prefs.auto || !prefs.applied {
            return Ok(0);
        }
        let new: Vec<PathBuf> = self.own().into_iter().filter(|path| !prefs.skipped.contains(&id_of(path)) && !self.wears_tile(path) && !self.shelf.wears_foreign(path)).collect();
        if new.is_empty() {
            return Ok(0);
        }
        self.shelf.sweep(&self.reachable())?;
        let mut dressed = 0;
        for path in new.iter().filter(|path| fine(path)) {
            if self.shelf.dress(path, &prefs.look, source::of_file).is_ok() {
                explorer::changed(path);
                dressed += 1;
            }
        }
        Ok(dressed)
    }
}

pub(super) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Puts this part of Windows back as it was, the arrow on shortcuts included. `ask` opens
/// Windows' administrator question; None when nobody is there to answer it: then the shared
/// icons and the arrow stay, and so do the pictures they need.
pub fn restore_with(db: &Database, shelf: PathBuf, owner: Option<Option<isize>>) -> Result<(), String> {
    let _one = alone();
    let outcome = crate::shell::with_com(true, || {
        Place::windows(db, shelf)?.restore(true, &|jobs| owner.map_or(Answer::Cancelled, |owner| admin::start(owner, jobs)), &mut |_, _| ())
    })?;
    said(&outcome).map_or(Ok(()), Err)
}

/// Puts this part of Windows back as it was.
pub fn restore<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let done = restore_with(&app.state::<Database>(), shelf_folder(app)?, Some(commands::owner(app)));
    pictures::clear();
    watch::sync(app);
    done
}

/// What didn't come back, in one or two sentences; None when everything did.
fn said(outcome: &Outcome) -> Option<String> {
    let mut parts = Vec::new();
    if !outcome.left.is_empty() {
        let names: Vec<String> = outcome.left.iter().take(4).map(|left| format!("{} ({})", left.name, left.reason)).collect();
        let more = outcome.left.len().saturating_sub(4);
        parts.push(format!("Noch mit Kachel: {}{}.", names.join(", "), if more > 0 { format!(" und {more} weitere") } else { String::new() }));
    }
    match outcome.asked {
        Some(Answer::Cancelled) => parts.push("Für die Icons aller Konten und die kleinen Pfeile braucht Windows dein Ja zur Administrator-Frage.".into()),
        Some(Answer::Failed) => parts.push("Bei den Icons aller Konten oder den kleinen Pfeilen hat es trotz Administratorrechten nicht ganz geklappt.".into()),
        _ => {}
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests;
