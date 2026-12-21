//! Tiles on files, and the way back (shortcuts and internet shortcuts).
//!
//! Before a file changes for the first time, its complete bytes are kept; so what comes back is
//! the very same file. The order makes a crash harmless at any moment: original kept, tile
//! drawn, noted what NOVA is about to write, and only then the file itself. A file that
//! somebody else changed since (the user, an installer) keeps their change: only the icon's
//! place goes back.
//!
//! A tile's name carries the id of its original, so a shortcut can be renamed, copied or moved
//! and NOVA still knows what belongs to it. One that is nowhere to be found may still lie on a
//! stick or on another PC, pointing at its tile: original, tile and note stay for it. Files are written in place: a new file under the
//! old name would lose its spot on the desktop.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::glass::Look;
use super::picture::{icon_file, Picture};
use super::tile::{draw, Logo};
use super::{ini, lnk::Link};
use crate::windows_look::{is_novas_picture, too_many};

const ORIGINAL: &str = "original";
/// The file exactly as NOVA wrote it last.
const WRITTEN: &str = "written";
const LOGO: &str = "logo.png";
const WEB: &str = "InternetShortcut";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// .lnk
    Link,
    /// .url, as Steam and the Epic Games Launcher make them
    Web,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Self> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();
        match ending.as_str() {
            "lnk" => Some(Self::Link),
            "url" => Some(Self::Web),
            _ => None,
        }
    }

    /// Where the icon comes from. The outer None: NOVA doesn't understand this file.
    pub fn icon(self, bytes: &[u8]) -> Option<Option<String>> {
        match self {
            Self::Link => Link::read(bytes).map(|link| link.icon()),
            Self::Web => ini::get(bytes, WEB, "URL").map(|_| ini::get(bytes, WEB, "IconFile")),
        }
    }

    fn with_tile(self, bytes: &[u8], tile: &Path) -> Option<Vec<u8>> {
        let tile = tile.to_str()?;
        match self {
            Self::Link => {
                let mut link = Link::read(bytes)?;
                link.set_icon(tile).then(|| link.bytes())
            }
            Self::Web => ini::set(&ini::set(bytes, WEB, "IconFile", Some(tile))?, WEB, "IconIndex", Some("0")),
        }
    }

    /// `bytes` without an icon of its own: Windows shows the one of what it starts.
    fn without_icon(self, bytes: &[u8]) -> Option<Vec<u8>> {
        match self {
            Self::Link => {
                let mut link = Link::read(bytes)?;
                link.clear_icon();
                Some(link.bytes())
            }
            Self::Web => ini::set(&ini::set(bytes, WEB, "IconFile", None)?, WEB, "IconIndex", None),
        }
    }

    fn ending(self) -> &'static str {
        match self {
            Self::Link => "lnk",
            Self::Web => "url",
        }
    }

    /// `bytes`, with the icon's place as it is in `original`.
    fn icon_like(self, bytes: &[u8], original: &[u8]) -> Option<Vec<u8>> {
        match self {
            Self::Link => {
                let mut link = Link::read(bytes)?;
                link.icon_like(&Link::read(original)?);
                Some(link.bytes())
            }
            Self::Web => ["IconFile", "IconIndex"].iter().try_fold(bytes.to_vec(), |now, key| ini::set(&now, WEB, key, ini::get(original, WEB, key).as_deref())),
        }
    }
}

/// What is remembered about a file besides its bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub path: PathBuf,
    /// Windows' own number for the file on its drive: stays when it is renamed or moved.
    pub number: Option<u64>,
    /// When it was last changed, in Unix ms.
    pub modified: u64,
    /// Since when nobody has seen it (see `mark_unseen` in windows_look/mod.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unseen: Option<i64>,
}

/// Where the notes are: NOVA's database for the user's own desktop, files beside the originals
/// for the shared one (that is another process with other rights).
pub trait Notes {
    fn remember(&self, id: &str, note: &Note) -> Result<(), String>;
    fn forget(&self, id: &str) -> Result<(), String>;
    /// Nobody has seen the file since then; None: it is there again.
    fn mark_unseen(&self, id: &str, since: Option<i64>) -> Result<(), String>;
    fn all(&self) -> Result<BTreeMap<String, Note>, String>;
}

/// Notes as small files in the shelf itself.
pub struct FileNotes(PathBuf);

impl FileNotes {
    pub fn on(shelf: &Path) -> Self {
        Self(shelf.join("kept"))
    }
}

impl Notes for FileNotes {
    fn remember(&self, id: &str, note: &Note) -> Result<(), String> {
        let path = self.0.join(id).join("note.json");
        if path.exists() {
            return Ok(());
        }
        put(&path, &serde_json::to_vec(note).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    fn forget(&self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.0.join(id).join("note.json")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    fn mark_unseen(&self, id: &str, since: Option<i64>) -> Result<(), String> {
        let path = self.0.join(id).join("note.json");
        let mut note: Note = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        note.unseen = since;
        put(&path, &serde_json::to_vec(&note).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    fn all(&self) -> Result<BTreeMap<String, Note>, String> {
        let Ok(folders) = fs::read_dir(&self.0) else { return Ok(BTreeMap::new()) };
        Ok(folders
            .flatten()
            .filter_map(|folder| {
                let note = fs::read(folder.path().join("note.json")).ok()?;
                Some((folder.file_name().into_string().ok()?, serde_json::from_slice(&note).ok()?))
            })
            .collect())
    }
}

/// Why one file keeps the icon it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    Gone,
    Busy,
    NotAllowed,
    Unknown,
    NoIcon,
    Disk,
}

impl Skip {
    /// Said to the user, after the icon's name and a colon.
    pub fn text(self) -> &'static str {
        match self {
            Self::Gone => "gibt es nicht mehr",
            Self::Busy => "wird gerade benutzt",
            Self::NotAllowed => "Windows lässt NOVA hier nichts ändern",
            Self::Unknown => "ist ungewöhnlich aufgebaut, NOVA lässt sie in Ruhe",
            Self::NoIcon => "hat kein eigenes Bild",
            Self::Disk => "die Kachel ließ sich nicht speichern",
        }
    }
}

impl From<io::Error> for Skip {
    fn from(error: io::Error) -> Self {
        match (error.kind(), error.raw_os_error()) {
            (io::ErrorKind::NotFound, _) => Self::Gone,
            // Sharing or lock violation: another program has it open.
            (_, Some(32 | 33)) => Self::Busy,
            (io::ErrorKind::PermissionDenied, _) => Self::NotAllowed,
            _ => Self::Disk,
        }
    }
}

pub fn hex(bytes: &[u8], len: usize) -> String {
    Sha256::digest(bytes).iter().take(len).map(|b| format!("{b:02x}")).collect()
}

/// Sixteen hex digits for a path, whatever its spelling.
pub fn id_of(path: &Path) -> String {
    hex(path.to_string_lossy().to_lowercase().as_bytes(), 8)
}

pub fn is_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Writes a file NOVA owns and waits until it is really on the disk. An older version stays
/// whole until the new one is: there is never half a file under this name.
pub fn put(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = path.with_extension("neu");
    let mut file = fs::File::create(&draft)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&draft, path)
}

#[allow(clippy::permissions_set_readonly_false)]
pub fn set_readonly(path: &Path, on: bool) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(on);
    fs::set_permissions(path, permissions)
}

/// Runs `change` on a file that may be write-protected, and protects it again afterwards.
fn unlocked(path: &Path, change: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let locked = fs::metadata(path)?.permissions().readonly();
    if locked {
        set_readonly(path, false)?;
    }
    let done = change();
    if locked {
        set_readonly(path, true)?;
    }
    done
}

/// Gives an existing file new contents without making it a new file.
pub fn rewrite(path: &Path, bytes: &[u8]) -> io::Result<()> {
    unlocked(path, || {
        let mut attempt = 0;
        loop {
            match fs::OpenOptions::new().write(true).open(path) {
                // Explorer or a virus scanner looks at it for a moment.
                Err(e) if attempt < 4 && matches!(e.raw_os_error(), Some(32 | 33)) => std::thread::sleep(Duration::from_millis(60)),
                Err(e) => return Err(e),
                Ok(mut file) => {
                    file.set_len(0)?;
                    file.write_all(bytes)?;
                    return file.sync_all();
                }
            }
            attempt += 1;
        }
    })
}

pub fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn set_modified(path: &Path, ms: u64) -> io::Result<()> {
    unlocked(path, || fs::OpenOptions::new().write(true).open(path)?.set_modified(UNIX_EPOCH + Duration::from_millis(ms)))
}

/// The kept originals and the tiles, in a folder of NOVA's.
pub struct Shelf<N> {
    root: PathBuf,
    pub notes: N,
}

/// What a round of putting back did: whose original is there again, and what stayed as it is.
pub type Returned = (Vec<PathBuf>, Vec<(PathBuf, Skip)>);

impl<N: Notes> Shelf<N> {
    pub fn new(root: PathBuf, notes: N) -> Self {
        Self { root, notes }
    }

    fn kept(&self, id: &str, what: &str) -> PathBuf {
        self.root.join("kept").join(id).join(what)
    }

    pub fn tiles(&self) -> PathBuf {
        self.root.join("tiles")
    }

    /// Whose tile an icon's place names; None when it isn't one of these.
    pub fn owner(&self, icon: &str) -> Option<String> {
        let path = Path::new(icon);
        if !path.parent()?.to_string_lossy().eq_ignore_ascii_case(&self.tiles().to_string_lossy()) {
            return None;
        }
        let id = path.file_stem()?.to_str()?.split_once('-')?.0.to_ascii_lowercase();
        is_id(&id).then_some(id)
    }

    /// The logo of a file that wears a tile already, as it was without.
    pub fn logo(&self, id: &str) -> Option<Picture> {
        Picture::from_png(&fs::read(self.kept(id, LOGO)).ok()?)
    }

    /// Whose tile this file wears right now.
    pub fn wears(&self, path: &Path) -> Result<Option<String>, Skip> {
        let Some(kind) = Kind::of(path) else { return Ok(None) };
        let bytes = fs::read(path)?;
        Ok(kind.icon(&bytes).flatten().and_then(|icon| self.owner(&icon)))
    }

    /// Draws the icon file of `id` in this look. Its name changes with the picture, because
    /// Windows goes on showing a picture it has once seen under a name.
    pub fn draw_tile(&self, id: &str, logo: &Picture, look: &Look) -> Result<PathBuf, Skip> {
        let version = hex(format!("{look:?}{}", hex(&logo.to_rgba(), 8)).as_bytes(), 4);
        let path = self.tiles().join(format!("{id}-{version}.ico"));
        if !path.exists() {
            let logo = Logo::new(logo);
            put(&path, &icon_file(|size| draw(Some(&logo), look, size)).map_err(|_| Skip::Disk)?)?;
        }
        Ok(path)
    }

    /// The icon's place in this file is a tile of some NOVA's, and not (or no longer) one this
    /// shelf knows the original of.
    pub fn wears_foreign(&self, path: &Path) -> bool {
        let icon = Kind::of(path).and_then(|kind| kind.icon(&fs::read(path).ok()?).flatten());
        icon.is_some_and(|icon| is_novas_picture(&icon) && !self.owner(&icon).is_some_and(|id| self.kept(&id, ORIGINAL).is_file()))
    }

    /// Asks `logo` for the picture of these bytes without any icon of their own: for a file
    /// with a foreign tile on, whose own picture would be that tile.
    pub fn logo_without_icon<T>(&self, kind: Kind, bytes: &[u8], logo: impl FnOnce(&Path) -> Option<T>) -> Option<T> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        // A name of its own each time: Windows remembers the picture of a file it has seen.
        let name = format!("{}-{}.{}", hex(bytes, 8), COUNT.fetch_add(1, Ordering::Relaxed), kind.ending());
        let copy = self.root.join("plain").join(name);
        put(&copy, &kind.without_icon(bytes)?).ok()?;
        let picture = logo(&copy);
        let _ = fs::remove_file(&copy);
        picture
    }

    /// Removes the tiles of `id` except the one in use.
    pub fn clear_tiles(&self, id: &str, except: Option<&Path>) {
        let Ok(files) = fs::read_dir(self.tiles()) else { return };
        for path in files.flatten().map(|file| file.path()) {
            let its = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&format!("{id}-")));
            if its && Some(path.as_path()) != except {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// After a new look: the tiles nobody wears any more go. `files` are the ones that may wear
    /// one; as long as none of them wears a tile of an id, all of its tiles stay.
    pub fn clear_unworn(&self, files: &[PathBuf]) {
        let mut worn: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for path in files {
            let bytes = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                // Nobody knows what it wears: the old tiles go after the next look.
                Err(_) => return,
            };
            let icon = Kind::of(path).and_then(|kind| kind.icon(&bytes).flatten());
            if let Some((id, icon)) = icon.and_then(|icon| Some((self.owner(&icon)?, icon))) {
                worn.entry(id).or_default().insert(icon.to_lowercase());
            }
        }
        for path in fs::read_dir(self.tiles()).into_iter().flatten().flatten().map(|file| file.path()) {
            let id = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.split_once('-')).map(|(id, _)| id.to_string());
            if id.and_then(|id| worn.get(&id)).is_some_and(|its| !its.contains(&path.to_string_lossy().to_lowercase())) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// What NOVA knows about a file that wears a tile: its original, its logo and its id.
    fn known(&self, path: &Path, icon: &str) -> Option<(Vec<u8>, Picture, String)> {
        let kept = |id: String| Some((fs::read(self.kept(&id, ORIGINAL)).ok()?, self.logo(&id)?, id));
        if let Some(known) = self.owner(icon).and_then(kept) {
            return Some(known);
        }
        if !is_novas_picture(icon) {
            return None;
        }
        // Another NOVA's tile on it (a desktop in the cloud): but this one was here before.
        let (id, _) = self.notes.all().ok()?.into_iter().find(|(_, note)| note.path == path)?;
        kept(id)
    }

    /// Puts a tile on one file. `logo` is asked for its picture only when NOVA sees it for the
    /// first time (of this file or of a copy without the tile another NOVA put on it); later
    /// ones are drawn from the kept logo.
    pub fn dress(&self, path: &Path, look: &Look, logo: impl FnOnce(&Path) -> Option<Picture>) -> Result<(), Skip> {
        let kind = Kind::of(path).ok_or(Skip::Unknown)?;
        let now = fs::read(path)?;
        let icon = kind.icon(&now).ok_or(Skip::Unknown)?;
        let known = icon.as_deref().and_then(|icon| self.known(path, icon));
        let (id, picture) = match known {
            Some((original, picture, id)) => {
                // Somebody changed the file but left the tile on: their version, without the
                // tile, is what "original" means from now on.
                if fs::read(self.kept(&id, WRITTEN)).ok().as_ref() != Some(&now) {
                    put(&self.kept(&id, ORIGINAL), &kind.icon_like(&now, &original).ok_or(Skip::Unknown)?)?;
                }
                (id, picture)
            }
            None => {
                // A tile is never an original: without it, the shortcut shows what it starts.
                let foreign = icon.as_deref().is_some_and(is_novas_picture);
                let original = if foreign { kind.without_icon(&now).ok_or(Skip::Unknown)? } else { now.clone() };
                let picture = if foreign { self.logo_without_icon(kind, &now, logo) } else { logo(path) }.ok_or(Skip::NoIcon)?;
                // The id of a file that was here before and has moved on stays with that file.
                let taken = self.notes.all().map_err(|_| Skip::Disk)?;
                let candidates = (0..100).map(|n| if n == 0 { id_of(path) } else { hex(format!("{}#{n}", path.display()).as_bytes(), 8) });
                let id = candidates.into_iter().find(|id| !taken.contains_key(id)).ok_or(Skip::Disk)?;
                put(&self.kept(&id, ORIGINAL), &original)?;
                put(&self.kept(&id, LOGO), &picture.png().map_err(|_| Skip::Disk)?)?;
                (id, picture)
            }
        };
        let tile = self.draw_tile(&id, &picture, look)?;
        let new = kind.with_tile(&now, &tile).ok_or(Skip::Unknown)?;
        let modified = fs::metadata(path)?.modified().map_or(0, millis);
        put(&self.kept(&id, WRITTEN), &new)?;
        self.notes.remember(&id, &Note { path: path.to_path_buf(), number: number_of(path), modified, unseen: None }).map_err(|_| Skip::Disk)?;
        if new != now {
            rewrite(path, &new)?;
        }
        Ok(())
    }

    /// Takes the tile off one file. `modified` is when the original was last changed.
    fn undress(&self, path: &Path, id: &str, modified: Option<u64>) -> Result<(), Skip> {
        let kind = Kind::of(path).ok_or(Skip::Unknown)?;
        let now = fs::read(path)?;
        let original = fs::read(self.kept(id, ORIGINAL)).map_err(|_| Skip::Disk)?;
        if fs::read(self.kept(id, WRITTEN)).ok().as_ref() == Some(&now) {
            rewrite(path, &original)?;
            if let Some(ms) = modified {
                // A date that doesn't come back is no reason to say the icon didn't.
                let _ = set_modified(path, ms);
            }
        } else {
            rewrite(path, &kind.icon_like(&now, &original).ok_or(Skip::Unknown)?)?;
        }
        Ok(())
    }

    /// Finishes what a crash interrupted: a file that was being written gets its last bytes.
    pub fn recover(&self) -> Result<(), String> {
        for (id, note) in self.notes.all()? {
            let Ok(now) = fs::read(&note.path) else { continue };
            for what in [WRITTEN, ORIGINAL] {
                let Ok(whole) = fs::read(self.kept(&id, what)) else { continue };
                if now.len() < whole.len() && whole.starts_with(&now) {
                    let _ = rewrite(&note.path, &whole);
                    break;
                }
            }
        }
        Ok(())
    }

    /// Every file that wears the tile of a note: among `known`, where it was, or wherever on the
    /// drive it went (the Recycle Bin too, so it comes back from there with its old icon). An
    /// empty set: the file is there and has another icon. None: it is nowhere to be seen, and
    /// may wear its tile on a stick, on another drive or on another PC.
    fn wearers(&self, id: &str, note: &Note, known: Option<&BTreeSet<PathBuf>>) -> Result<Option<BTreeSet<PathBuf>>, Skip> {
        let mut found = known.cloned().unwrap_or_default();
        // The whole folder is missing: a drive that isn't plugged in, a cloud folder that isn't
        // there yet.
        if found.is_empty() && !note.path.parent().is_some_and(Path::is_dir) {
            return Ok(None);
        }
        let mut let_go = false;
        for path in [Some(note.path.clone()), note.number.filter(|_| found.is_empty()).and_then(|number| by_number(&note.path, number))].into_iter().flatten() {
            match self.wears(&path) {
                // Where it was, the tile of another NOVA lies over this one's (a desktop in the
                // cloud): what comes back is still the original here.
                Ok(owner) if owner.as_deref() == Some(id) || (path == note.path && self.wears_foreign(&path)) => {
                    found.insert(path);
                }
                // Another file may have taken its place since: that one says nothing.
                Ok(_) => let_go |= number_of(&path) == note.number,
                Err(Skip::Gone) => {}
                // It is there but can't be read now: not the moment to let go of its original.
                Err(skip) => return Err(skip),
            }
        }
        Ok((let_go || !found.is_empty()).then_some(found))
    }

    /// Lets go of a note: nobody needs the original and the tiles any more.
    fn drop_note(&self, id: &str) -> Result<(), String> {
        self.notes.forget(id)?;
        let _ = fs::remove_dir_all(self.root.join("kept").join(id));
        self.clear_tiles(id, None);
        Ok(())
    }

    /// Takes off the tiles of the files in `which` (all when None). `files` are the ones to look
    /// through for renamed and copied shortcuts. One that is nowhere to be seen is no failure:
    /// its note is marked, and its original and tile stay.
    pub fn back(&self, which: Option<&BTreeSet<PathBuf>>, files: &[PathBuf], mut step: impl FnMut()) -> Result<Returned, String> {
        self.recover()?;
        let mut wearing: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
        for path in files {
            if let Ok(Some(id)) = self.wears(path) {
                wearing.entry(id).or_default().insert(path.clone());
            }
        }
        let (mut done, mut skipped, mut unseen) = (Vec::new(), Vec::new(), Vec::new());
        for (id, note) in self.notes.all()? {
            let wearers = match self.wearers(&id, &note, wearing.get(&id)) {
                Ok(Some(wearers)) => wearers,
                Ok(None) => {
                    let since = note.unseen.unwrap_or_else(super::now);
                    if note.unseen.is_none() {
                        self.notes.mark_unseen(&id, Some(since))?;
                    }
                    unseen.push((id, since));
                    if which.is_none() {
                        step();
                    }
                    continue;
                }
                Err(skip) => {
                    if which.is_none_or(|which| which.contains(&note.path)) {
                        skipped.push((note.path, skip));
                        step();
                    }
                    continue;
                }
            };
            let mut left = false;
            for path in wearers {
                if which.is_some_and(|which| !which.contains(&path)) {
                    left = true;
                    continue;
                }
                match self.undress(&path, &id, (path == note.path).then_some(note.modified)) {
                    Ok(()) => done.push(path),
                    Err(skip) => {
                        left = true;
                        skipped.push((path, skip));
                    }
                }
                step();
            }
            // Nobody wears it any more: it is back, or somebody gave it another icon.
            if !left {
                self.drop_note(&id)?;
            } else if note.unseen.is_some() {
                self.notes.mark_unseen(&id, None)?;
            }
        }
        too_many(unseen).iter().try_for_each(|id| self.drop_note(id))?;
        Ok((done, skipped))
    }

    /// Lets go of notes whose shortcut got another icon since.
    pub fn sweep(&self, files: &[PathBuf]) -> Result<(), String> {
        self.back(Some(&BTreeSet::new()), files, || ()).map(|_| ())
    }
}

/// Windows' number for a file or folder on its drive.
#[cfg(windows)]
pub fn number_of(path: &Path) -> Option<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};
    // The flag lets folders be opened, too.
    let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(path).ok()?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle lives as long as `file`.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut about) }.ok()?;
    Some(u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow))
}

/// Where the file or folder with this number is now, on the drive `was` is on.
#[cfg(windows)]
pub fn by_number(was: &Path, number: u64) -> Option<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{FileIdType, GetFinalPathNameByHandleW, OpenFileById, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GETFINALPATHNAMEBYHANDLE_FLAGS};

    // Any folder on the drive tells Windows which drive is meant.
    let anchor = was.ancestors().skip(1).find(|folder| folder.is_dir())?;
    let folder = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(anchor).ok()?;
    let wanted = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: number as i64 } };
    let mut name = vec![0u16; 1024];
    // SAFETY: both handles are open during the calls; the one opened here is closed here.
    let len = unsafe {
        let file = OpenFileById(HANDLE(folder.as_raw_handle()), &wanted, FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, FILE_FLAG_BACKUP_SEMANTICS).ok()?;
        let len = GetFinalPathNameByHandleW(file, &mut name, GETFINALPATHNAMEBYHANDLE_FLAGS(0)) as usize;
        let _ = CloseHandle(file);
        len
    };
    let path = String::from_utf16_lossy(name.get(..len).filter(|name| !name.is_empty())?);
    Some(PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(&path)))
}

#[cfg(not(windows))]
pub fn number_of(_path: &Path) -> Option<u64> {
    None
}

#[cfg(not(windows))]
pub fn by_number(_was: &Path, _number: u64) -> Option<PathBuf> {
    None
}

#[cfg(test)]
#[path = "keep_tests.rs"]
pub mod tests;
