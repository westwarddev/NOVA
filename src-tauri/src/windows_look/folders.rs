//! Folders on the desktop in glass, in a color and with a sign the user picks (NOVA 2.0,
//! Gestalten → Desktop). Windows has a place for that: a hidden file `desktop.ini` inside the
//! folder names its icon, and the folder is marked so Explorer looks for it. NOVA adds its icon
//! to that file, keeps every other line, and brings file, marks and dates back exactly.

pub mod commands;
pub(super) mod draw;
mod signs;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::icons::glass::{color, Style};
use super::icons::keep::{by_number, hex, id_of, millis, number_of, put, rewrite, Skip};
use super::icons::picture::{icon_file, Picture};
use super::icons::{alone, explorer, ini, pictures, shelf_folder, source};
use crate::storage::Database;

/// In front of the notes of this brick (see windows_look/mod.rs).
const NOTES: &str = "folders.";
const INI: &str = "desktop.ini";
/// The desktop.ini exactly as NOVA wrote it last.
const WRITTEN: &str = "written";
const WAS: &str = "was.json";
const SECTION: &str = ".ShellClassInfo";
const ICON: &str = "IconResource";
/// Windows' own folder, for the picture "before".
const PLAIN_FOLDER: &str = r"%SystemRoot%\System32\imageres.dll,-3";

const READ_ONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const OF_WINDOWS: u32 = 0x4;
const KEPT_HERE: u32 = 0x0008_0000;
const ONLY_ONLINE: u32 = 0x0010_0000;

/// How a folder looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderLook {
    pub style: Style,
    /// "#rrggbb"
    pub color: String,
    /// One of `signs::SIGNS`, or none.
    pub sign: Option<String>,
}

impl FolderLook {
    /// Refuses what the page can't have sent.
    fn checked(self) -> Result<Self, String> {
        let known = self.sign.as_deref().is_none_or(|sign| signs::SIGNS.iter().any(|(name, _)| *name == sign));
        if known && color(&self.color).is_some() { Ok(self) } else { Err("Diese Einstellung für Ordner kennt NOVA nicht.".into()) }
    }
}

/// A folder before NOVA changed it. It lies beside the kept desktop.ini; the note among those of
/// all bricks only says that it is there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Was {
    path: PathBuf,
    number: Option<u64>,
    /// The folder's marks and when something in it last changed (Unix ms).
    marks: u32,
    modified: u64,
    /// The same for its desktop.ini; none when it had none.
    ini: Option<(u32, u64)>,
    /// What it wears now, for the page.
    look: FolderLook,
    /// Since when nobody has seen it (see `mark_unseen` in windows_look/mod.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unseen: Option<i64>,
}

/// The notes and NOVA's folder for originals and icons.
struct Place<'a> {
    db: &'a Database,
    root: PathBuf,
}

/// Windows' marks on a file: read-only, hidden, its own.
fn marks(path: &Path) -> io::Result<u32> {
    use std::os::windows::fs::MetadataExt;
    Ok(fs::symlink_metadata(path)?.file_attributes())
}

fn set_marks(path: &Path, marks: u32) -> io::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES};
    // Only those that can be set this way; 0x80 stands for "none". The last two are what the user
    // told OneDrive about this folder ("always keep on this device", "free up space").
    let marks = marks & (0x3127 | KEPT_HERE | ONLY_ONLINE);
    // SAFETY: a valid path.
    unsafe { SetFileAttributesW(&HSTRING::from(path.as_os_str()), FILE_FLAGS_AND_ATTRIBUTES(if marks == 0 { 0x80 } else { marks })) }.map_err(io::Error::from)
}

/// Sets when a file or folder was last changed.
fn set_modified(path: &Path, ms: u64) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const WRITE_ATTRIBUTES: u32 = 0x100;
    const FOLDERS_TOO: u32 = 0x0200_0000;
    let file = fs::OpenOptions::new().access_mode(WRITE_ATTRIBUTES).custom_flags(FOLDERS_TOO).open(path)?;
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms))
}

fn modified(path: &Path) -> io::Result<u64> {
    Ok(millis(fs::metadata(path)?.modified()?))
}

/// Reads a file that may be missing.
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Gives a folder's desktop.ini these bytes and marks; an existing file stays the same file.
fn write_ini(path: &Path, bytes: &[u8], wanted: u32) -> io::Result<()> {
    if path.exists() {
        // Windows doesn't let a hidden file be opened for writing anew, only as it is.
        rewrite(path, bytes)?;
    } else {
        put(path, bytes)?;
    }
    set_marks(path, wanted)
}

/// The icon file this folder's desktop.ini names.
fn named_icon(folder: &Path) -> io::Result<Option<String>> {
    let place = read(&folder.join(INI))?.and_then(|bytes| ini::get(&bytes, SECTION, ICON));
    Ok(place.map(|place| source::split_place(&place).0.to_string()))
}

/// Whose icon this folder's desktop.ini names, if it is one of NOVA's.
fn owner(tiles: &Path, folder: &Path) -> io::Result<Option<String>> {
    let Some(icon) = named_icon(folder)? else { return Ok(None) };
    let icon = Path::new(&icon);
    let mine = icon.parent().is_some_and(|parent| parent.to_string_lossy().eq_ignore_ascii_case(&tiles.to_string_lossy()));
    Ok(icon.file_stem().filter(|_| mine).and_then(|name| name.to_str()).and_then(|name| name.split_once('-')).map(|(id, _)| id.to_ascii_lowercase()))
}

impl Place<'_> {
    fn kept(&self, id: &str, what: &str) -> PathBuf {
        self.root.join("folders").join(id).join(what)
    }

    fn tiles(&self) -> PathBuf {
        self.root.join("tiles")
    }

    fn all(&self) -> Result<BTreeMap<String, Was>, String> {
        let noted = |(id, _): (String, super::Original)| {
            let id = id.strip_prefix(NOTES)?.to_string();
            Some((id.clone(), serde_json::from_slice(&fs::read(self.kept(&id, WAS)).ok()?).ok()?))
        };
        Ok(super::originals(self.db, NOTES)?.into_iter().filter_map(noted).collect())
    }

    fn wears(&self, folder: &Path) -> io::Result<Option<String>> {
        owner(&self.tiles(), folder)
    }

    fn dress(&self, folder: &Path, look: &FolderLook) -> Result<(), Skip> {
        let file = folder.join(INI);
        let now = read(&file)?;
        let foreign = named_icon(folder)?.is_some_and(|icon| super::is_novas_picture(&icon));
        let known = self.wears(folder)?.and_then(|id| Some((self.all().ok()?.remove(&id)?, id)));
        // The icon of another NOVA (a desktop in the cloud), but this one was here before.
        let known = known.or_else(|| self.all().ok().filter(|_| foreign)?.into_iter().find(|(_, was)| was.path == folder).map(|(id, was)| (was, id)));
        let (id, mut was): (String, Was) = match known {
            Some((mut was, id)) => {
                // Somebody changed the file but left the icon on: their version without it is
                // what "original" means from now on.
                if read(&self.kept(&id, WRITTEN))? != now {
                    let original = read(&self.kept(&id, INI))?.unwrap_or_default();
                    let theirs = ini::set(now.as_deref().unwrap_or_default(), SECTION, ICON, ini::get(&original, SECTION, ICON).as_deref()).ok_or(Skip::Unknown)?;
                    put(&self.kept(&id, INI), &theirs)?;
                    was.ini = Some((marks(&file)?, modified(&file)?));
                }
                (id, was)
            }
            None => {
                // NOVA's icon is never an original: what else is in the file is.
                let original = if foreign { now.as_deref().and_then(|now| ini::set(now, SECTION, ICON, None)).filter(|rest| !ini::is_empty(rest)) } else { now.clone() };
                let taken = self.all().map_err(|_| Skip::Disk)?;
                let id = (0..100).map(|n| if n == 0 { id_of(folder) } else { hex(format!("{}#{n}", folder.display()).as_bytes(), 8) }).find(|id| !taken.contains_key(id)).ok_or(Skip::Disk)?;
                if let Some(bytes) = &original {
                    put(&self.kept(&id, INI), bytes)?;
                }
                let ini = if original.is_some() { Some((marks(&file)?, modified(&file)?)) } else { None };
                (id, Was { path: folder.to_path_buf(), number: number_of(folder), marks: marks(folder)?, modified: modified(folder)?, ini, look: look.clone(), unseen: None })
            }
        };
        was.look = look.clone();
        was.unseen = None;

        let icon = self.tiles().join(format!("{id}-{}.ico", hex(format!("{look:?}").as_bytes(), 4)));
        if !icon.exists() {
            put(&icon, &icon_file(|size| draw::draw(look, size)).map_err(|_| Skip::Disk)?)?;
        }
        // A new file in the alphabet that has every letter; Windows reads both.
        let base = now.clone().unwrap_or_else(|| vec![0xFF, 0xFE]);
        let new = ini::set(&base, SECTION, ICON, Some(&format!("{},0", icon.to_str().ok_or(Skip::Unknown)?))).ok_or(Skip::Unknown)?;
        put(&self.kept(&id, WRITTEN), &new)?;
        put(&self.kept(&id, WAS), &serde_json::to_vec(&was).map_err(|_| Skip::Disk)?)?;
        let note = format!("{NOTES}{id}");
        super::remember(self.db, &note, serde_json::Value::Null).and_then(|()| super::mark_unseen(self.db, &note, None)).map_err(|_| Skip::Disk)?;

        write_ini(&file, &new, was.ini.map_or(0, |(marks, _)| marks) | HIDDEN | OF_WINDOWS)?;
        // Explorer only looks into folders that carry this mark (they stay writable).
        set_marks(folder, marks(folder)? | READ_ONLY)?;
        let _ = set_modified(folder, was.modified);
        self.clear_icons(&id, Some(&icon));
        Ok(())
    }

    fn clear_icons(&self, id: &str, except: Option<&Path>) {
        for path in fs::read_dir(self.tiles()).into_iter().flatten().flatten().map(|file| file.path()) {
            let its = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&format!("{id}-")));
            if its && Some(path.as_path()) != except {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Takes the icon off one folder that wears it.
    fn undress(&self, folder: &Path, id: &str, was: &Was) -> Result<(), Skip> {
        let file = folder.join(INI);
        let now = read(&file)?.unwrap_or_default();
        let original = read(&self.kept(id, INI))?;
        if was.ini.is_some() && original.is_none() {
            return Err(Skip::Disk);
        }
        let untouched = read(&self.kept(id, WRITTEN))?.as_ref() == Some(&now);
        match (&original, was.ini) {
            (Some(bytes), Some((marks, at))) if untouched => {
                write_ini(&file, bytes, marks)?;
                let _ = set_modified(&file, at);
            }
            (original, ini) => {
                // Changed since: only the icon goes back, and the file if nothing is left in it.
                let before = original.as_deref().and_then(|bytes| ini::get(bytes, SECTION, ICON));
                let rest = ini::set(&now, SECTION, ICON, before.as_deref()).ok_or(Skip::Unknown)?;
                if untouched || (ini.is_none() && ini::is_empty(&rest)) {
                    fs::remove_file(&file)?;
                } else {
                    write_ini(&file, &rest, marks(&file)?)?;
                }
            }
        }
        let marked = marks(folder)?;
        if was.marks & READ_ONLY == 0 && (untouched || !file.exists()) {
            set_marks(folder, marked & !READ_ONLY)?;
        }
        if untouched {
            let _ = set_modified(folder, was.modified);
        }
        Ok(())
    }

    /// Finishes a desktop.ini a crash cut off.
    fn recover(&self) -> Result<(), String> {
        for (id, was) in self.all()? {
            let file = was.path.join(INI);
            let Ok(Some(now)) = read(&file) else { continue };
            for whole in [WRITTEN, INI].iter().filter_map(|what| read(&self.kept(&id, what)).ok().flatten()) {
                if now.len() < whole.len() && whole.starts_with(&now) {
                    let _ = rewrite(&file, &whole);
                    break;
                }
            }
        }
        Ok(())
    }

    /// Nobody has seen the folder since then; None: it is there again.
    fn mark_unseen(&self, id: &str, was: Was, since: Option<i64>) -> Result<(), String> {
        put(&self.kept(id, WAS), &serde_json::to_vec(&Was { unseen: since, ..was }).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        super::mark_unseen(self.db, &format!("{NOTES}{id}"), since)
    }

    /// Lets go of a note: nobody needs the original and the icon any more.
    fn drop_note(&self, id: &str) -> Result<(), String> {
        super::forget(self.db, &format!("{NOTES}{id}"))?;
        let _ = fs::remove_dir_all(self.root.join("folders").join(id));
        self.clear_icons(id, None);
        Ok(())
    }

    /// Brings back the folders in `which` (all when None). `desktop`: where copies can be. One
    /// that is nowhere to be seen (deleted, or on another drive with NOVA's icon on it) is no
    /// failure: its note is marked, and its original and icon stay.
    fn back(&self, which: Option<&BTreeSet<PathBuf>>, desktop: Option<&Path>) -> Result<(Vec<PathBuf>, Vec<(PathBuf, Skip)>), String> {
        self.recover()?;
        let beside: Vec<PathBuf> = desktop.and_then(|desktop| fs::read_dir(desktop).ok()).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
        let (mut done, mut skipped, mut unseen) = (Vec::new(), Vec::new(), Vec::new());
        for (id, was) in self.all()? {
            let mine = |folder: &Path| self.wears(folder).map(|owner| owner.as_deref() == Some(&id));
            let itself = [Some(was.path.clone()), was.number.and_then(|number| by_number(&was.path, number))];
            let mut folders: BTreeSet<PathBuf> = beside.iter().filter(|folder| mine(folder).unwrap_or(false)).cloned().collect();
            let (mut blocked, mut let_go) = (None, false);
            for folder in itself.into_iter().flatten() {
                let foreign = || folder == was.path && named_icon(&folder).is_ok_and(|icon| icon.is_some_and(|icon| super::is_novas_picture(&icon)));
                match mine(&folder) {
                    Ok(owned) if owned || foreign() => drop(folders.insert(folder)),
                    // It is there with another icon; a new folder under its name says nothing.
                    Ok(_) => let_go |= folder.is_dir() && number_of(&folder) == was.number,
                    Err(error) => blocked = Some(Skip::from(error)),
                }
            }
            // It can't be read now: nothing can be said or done yet.
            if let Some(skip) = blocked {
                if which.is_none_or(|which| which.contains(&was.path)) {
                    skipped.push((was.path, skip));
                }
                continue;
            }
            if folders.is_empty() && !let_go {
                let since = was.unseen.unwrap_or_else(super::icons::now);
                if was.unseen.is_none() {
                    self.mark_unseen(&id, was, Some(since))?;
                }
                unseen.push((id, since));
                continue;
            }
            let mut left = false;
            for folder in folders {
                if which.is_some_and(|which| !which.contains(&folder)) {
                    left = true;
                    continue;
                }
                match self.undress(&folder, &id, &was) {
                    Ok(()) => done.push(folder),
                    Err(skip) => {
                        left = true;
                        skipped.push((folder, skip));
                    }
                }
            }
            if !left {
                self.drop_note(&id)?;
            } else if was.unseen.is_some() {
                self.mark_unseen(&id, was, None)?;
            }
        }
        super::too_many(unseen).iter().try_for_each(|id| self.drop_note(id))?;
        Ok((done, skipped))
    }
}

/// The looks of the folders that wear one, by the id the page knows them by.
pub(super) fn worn(db: &Database, root: &Path) -> Result<BTreeMap<String, FolderLook>, String> {
    let place = Place { db, root: root.to_path_buf() };
    let notes = place.all()?;
    Ok(notes.into_iter().filter(|(id, was)| place.wears(&was.path).is_ok_and(|owner| owner.as_deref() == Some(id))).map(|(_, was)| (id_of(&was.path), was.look)).collect())
}

/// The picture of a folder as it is without NOVA.
pub(super) fn plain(root: &Path, folder: &Path) -> Option<Picture> {
    let Some(id) = owner(&root.join("tiles"), folder).ok().flatten() else {
        let foreign = named_icon(folder).ok().flatten().is_some_and(|icon| super::is_novas_picture(&icon));
        return if foreign { source::of_place(PLAIN_FOLDER) } else { source::of_file(folder) };
    };
    // It wears NOVA's icon: what its desktop.ini named before, or Windows' own folder.
    let before = read(&root.join("folders").join(id).join(INI)).ok().flatten().and_then(|bytes| ini::get(&bytes, SECTION, ICON));
    before.and_then(|place| source::of_place(&place)).or_else(|| source::of_place(PLAIN_FOLDER))
}

/// Puts this part of Windows back as it was.
pub fn restore_with(db: &Database, root: PathBuf) -> Result<(), String> {
    let _one = alone();
    let (done, skipped) = Place { db, root }.back(None, explorer::desktop().as_deref())?;
    done.iter().for_each(|folder| explorer::folder_changed(folder));
    if skipped.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = skipped.iter().take(4).map(|(path, skip)| format!("{} ({})", path.file_name().unwrap_or_default().to_string_lossy(), skip.text())).collect();
    Err(format!("Noch nicht zurück: {}.", names.join(", ")))
}

/// Puts this part of Windows back as it was.
pub fn restore<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let done = restore_with(&app.state::<Database>(), shelf_folder(app)?);
    pictures::clear();
    done
}

#[cfg(test)]
mod tests;
