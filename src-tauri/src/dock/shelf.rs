//! The dock's shelf: the newest downloads and the recycle bin (modules of the dock workshop).
//!
//! The page asks every few seconds while one of them is on. A download is opened only by the
//! id the shelf gave it, and only while it is still one of the newest in the Downloads folder:
//! the page never names a path.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::Serialize;

type CommandResult<T> = Result<T, String>;

/// How many downloads the shelf shows.
const MOST_DOWNLOADS: usize = 9;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    id: String,
    name: String,
    /// A PNG data URL of its icon, or None.
    icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    downloads: Vec<Download>,
    /// Items in the recycle bin (None: Windows didn't say).
    trash: Option<u64>,
}

/// The Downloads folder, where the user moved it to.
#[cfg(windows)]
pub(crate) fn downloads_folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Downloads, KF_FLAG_DEFAULT};
    // SAFETY: Windows allocates the path; it is copied and freed right away.
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    }
}

#[cfg(not(windows))]
pub(crate) fn downloads_folder() -> Option<PathBuf> {
    None
}

/// Half-done downloads and the like: not shown.
fn unfinished(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with('.') || lower == "desktop.ini" || [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload"].iter().any(|end| lower.ends_with(end))
}

/// The newest entries of a folder, newest first.
fn newest(folder: &Path, most: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| !unfinished(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            // Copied or unpacked files keep an old "modified" date: the newer of both counts.
            let when = match (meta.modified().ok(), meta.created().ok()) {
                (Some(modified), Some(created)) => modified.max(created),
                (one, other) => one.or(other)?,
            };
            Some((when, entry.path()))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().take(most).map(|(_, path)| path).collect()
}

fn download_id(path: &Path) -> String {
    crate::apps::stable_id("dl", &path.to_string_lossy())
}

/// A file's icon, kept per file as it is now (a new download of the same name gets its own);
/// one that couldn't be read yet (still scanned, still locked) is tried again next time.
fn icon_of(path: &Path) -> Option<String> {
    type Key = (PathBuf, Option<SystemTime>, u64);
    static ICONS: Mutex<Option<HashMap<Key, String>>> = Mutex::new(None);
    let meta = std::fs::metadata(path).ok();
    let key: Key = (path.to_path_buf(), meta.as_ref().and_then(|m| m.modified().ok()), meta.as_ref().map_or(0, std::fs::Metadata::len));
    {
        let mut icons = ICONS.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = icons.get_or_insert_with(HashMap::new).get(&key) {
            return Some(known.clone());
        }
    }
    let made = crate::shell::with_com(true, || crate::shell::icon_data_url(path, 48)).ok()?;
    let mut icons = ICONS.lock().unwrap_or_else(|p| p.into_inner());
    let icons = icons.get_or_insert_with(HashMap::new);
    if icons.len() > 200 {
        icons.clear();
    }
    icons.insert(key, made.clone());
    Some(made)
}

#[cfg(windows)]
fn trash_items() -> Option<u64> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: all drives' bins; the struct is sized for the call.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    u64::try_from(info.i64NumItems).ok()
}

#[cfg(not(windows))]
fn trash_items() -> Option<u64> {
    None
}

/// What the shelf shows now (blocking: a folder listing and, once each, icons).
pub fn read(downloads: bool, trash: bool) -> Shelf {
    let downloads = if downloads {
        downloads_folder()
            .map(|folder| newest(&folder, MOST_DOWNLOADS))
            .unwrap_or_default()
            .into_iter()
            .map(|path| Download { id: download_id(&path), name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), icon: icon_of(&path) })
            .collect()
    } else {
        Vec::new()
    };
    Shelf { downloads, trash: if trash { trash_items() } else { None } }
}

/// Opens one of the newest downloads (by the id the shelf gave it).
pub fn open_download(id: &str) -> CommandResult<()> {
    let folder = downloads_folder().ok_or("Der Download-Ordner ist nicht da.")?;
    let path = newest(&folder, MOST_DOWNLOADS).into_iter().find(|path| download_id(path) == id).ok_or("Diesen Download gibt es nicht mehr.")?;
    crate::shell::open_path(&path)
}

/// The Downloads folder in Explorer.
pub fn open_downloads() -> CommandResult<()> {
    crate::shell::open_path(&downloads_folder().ok_or("Der Download-Ordner ist nicht da.")?)
}

/// The recycle bin in Explorer.
pub fn open_trash() -> CommandResult<()> {
    crate::shell::run_program("shell:RecycleBinFolder", "")
}

/// Empties the recycle bin; Windows asks first (its own question, as always).
#[cfg(windows)]
pub fn empty_trash() -> CommandResult<()> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
    // The shell's own dialogs and progress want COM on this thread, like every shell call here.
    crate::shell::with_com(true, || {
        // SAFETY: all drives' bins, with Windows' own confirmation.
        match unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) } {
            Ok(()) => Ok(()),
            // The user said no (ERROR_CANCELLED), or the bin was empty already: nothing to report.
            Err(error) if matches!(error.code().0 as u32, 0x8007_04C7 | 0x8000_FFFF) => Ok(()),
            Err(error) => Err(format!("Der Papierkorb ließ sich nicht leeren: {}", error.message())),
        }
    })
}

#[cfg(not(windows))]
pub fn empty_trash() -> CommandResult<()> {
    Err("Das geht nur unter Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_downloads_that_are_not_done() {
        assert!(unfinished("film.mp4.crdownload"));
        assert!(unfinished("Setup.exe.part"));
        assert!(unfinished("desktop.ini"));
        assert!(unfinished(".hidden"));
        assert!(!unfinished("Rechnung.pdf"));
    }

    #[test]
    fn lists_the_newest_first() {
        let folder = std::env::temp_dir().join(format!("nova-shelf-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for (i, name) in ["a.txt", "b.txt", "c.txt.part", "d.txt"].iter().enumerate() {
            let path = folder.join(name);
            std::fs::write(&path, "x").unwrap();
            let when = SystemTime::now() - std::time::Duration::from_secs(100 - i as u64 * 10);
            // Made and changed then (both count: the newer of the two).
            let times = std::fs::FileTimes::new().set_modified(when);
            #[cfg(windows)]
            let times = {
                use std::os::windows::fs::FileTimesExt;
                times.set_created(when)
            };
            std::fs::File::options().write(true).open(&path).unwrap().set_times(times).unwrap();
        }
        let names: Vec<String> = newest(&folder, 2).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["d.txt", "b.txt"]);
        // Copied in just now, but changed long ago (unpacked, or kept the server's date): new all the same.
        #[cfg(windows)]
        {
            let copied = folder.join("e.txt");
            std::fs::write(&copied, "x").unwrap();
            std::fs::File::options().write(true).open(&copied).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(5000)).unwrap();
            let names: Vec<String> = newest(&folder, 2).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            assert_eq!(names, vec!["e.txt", "d.txt"]);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
