//! `nova.exe --restore-windows [--quiet]`: NOVA is about to be removed (the uninstaller calls
//! this first, see windows/uninstall-hooks.nsh), so Windows gets back everything NOVA changed
//! about it. Otherwise shortcuts would keep pointing at tiles nobody looks after any more.
//!
//! There is no window, no tray and no dock here: only NOVA's notes and the four bricks.

use std::path::Path;

use super::{changed, folders, icons, taskbar, unseen, windows};
use crate::storage::Database;

pub const FLAG: &str = "--restore-windows";
/// Nobody is there to answer Windows' administrator question (a silent uninstall).
const QUIET: &str = "--quiet";

/// Everything is as Windows had it.
const ALL_BACK: i32 = 0;
/// Something still needs NOVA's pictures: the uninstaller leaves NOVA's data where it is.
const SOME_LEFT: i32 = 2;
/// Everything NOVA can find is back. A few shortcuts it once dressed are gone: most likely
/// deleted, perhaps on a stick or another PC. The uninstaller asks before it deletes their pictures.
const ONLY_UNSEEN: i32 = 3;

/// The folder Tauri gives the app (tauri.conf.json, `identifier`).
const IDENTIFIER: &str = "dev.nova.commandcenter";

pub fn main(args: &[String]) -> i32 {
    // The dock hid the taskbar, and the uninstaller has just ended NOVA and perhaps its guard.
    // Explorer may be starting anew just now; it gets a few seconds.
    #[cfg(windows)]
    for _ in 0..20 {
        if crate::dock::taskbar::recover() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let Some(data) = icons::explorer::roaming().map(|roaming| roaming.join(IDENTIFIER)) else { return SOME_LEFT };
    // Windows' question needs no parent window here: the uninstaller is in front.
    let owner = (!args.iter().any(|arg| arg == QUIET)).then_some(None);
    give_back(&data, |db| [taskbar::restore_with(db), icons::restore_with(db, icons::shelf_in(&data), owner), folders::restore_with(db, icons::shelf_in(&data)), windows::restore_with(db)])
}

/// Runs the bricks when NOVA has changed anything at all, and says how it went.
fn give_back(data: &Path, bricks: impl FnOnce(&Database) -> [Result<(), String>; 4]) -> i32 {
    let file = data.join("nova.db");
    // Never creates anything: a NOVA that was never started changed nothing.
    if !file.is_file() {
        return ALL_BACK;
    }
    let db = Database::open(file);
    // Notes nobody can read may still be needed: then the pictures stay.
    let (Ok(parts), Ok(out_of_sight)) = (changed(&db), unseen(&db)) else { return SOME_LEFT };
    if parts.is_empty() && out_of_sight == 0 {
        return ALL_BACK;
    }
    let failed: Vec<String> = bricks(&db).into_iter().filter_map(Result::err).collect();
    failed.iter().for_each(|error| eprintln!("[NOVA] not back to the original: {error}"));
    match unseen(&db) {
        Ok(0) if failed.is_empty() => ALL_BACK,
        Ok(_) if failed.is_empty() => ONLY_UNSEEN,
        _ => SOME_LEFT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use crate::windows_look::remember;
    use serde_json::Value;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nova-uninstall-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn looks_in_the_folder_tauri_gives_the_app() {
        let config: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], IDENTIFIER);
        assert_eq!(config["bundle"]["windows"]["nsis"]["installerHooks"], "windows/uninstall-hooks.nsh");
        let hooks = include_str!("../../windows/uninstall-hooks.nsh");
        assert!(hooks.contains(FLAG) && hooks.contains(QUIET) && hooks.contains(&format!("$0 = {ONLY_UNSEEN}")));
    }

    #[test]
    fn leaves_a_nova_alone_that_changed_nothing() {
        let data = folder("nothing");
        assert_eq!(give_back(&data, |_| panic!("no database, nothing to do")), ALL_BACK);
        assert!(!data.join("nova.db").exists());
        drop(Database::open(data.join("nova.db")));
        assert_eq!(give_back(&data, |_| panic!("no notes, nothing to do")), ALL_BACK);
        let _ = std::fs::remove_dir_all(data);
    }

    /// Its picture, and the original with it, must outlive NOVA.
    #[test]
    fn says_when_a_wearer_is_out_of_sight() {
        let data = folder("unseen");
        let db = Database::open(data.join("nova.db"));
        remember(&db, "icons.file.0123456789abcdef", serde_json::json!({ "path": "E:\\App.lnk" })).unwrap();
        crate::windows_look::mark_unseen(&db, "icons.file.0123456789abcdef", Some(5)).unwrap();
        assert!(changed(&db).unwrap().is_empty(), "nothing the page could put back");
        drop(db);
        assert_eq!(give_back(&data, |_| [Ok(()), Ok(()), Ok(()), Ok(())]), ONLY_UNSEEN);
        assert_eq!(give_back(&data, |_| [Ok(()), Err("nein".into()), Ok(()), Ok(())]), SOME_LEFT, "a real failure weighs more");
        // The stick was plugged in: it is back, and nothing holds NOVA's data any more.
        assert_eq!(give_back(&data, |db| [Ok(()), crate::windows_look::forget(db, "icons.file.0123456789abcdef"), Ok(()), Ok(())]), ALL_BACK);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn says_when_something_stays_changed() {
        let data = folder("left");
        let db = Database::open(data.join("nova.db"));
        remember(&db, "icons.arrows", Value::Null).unwrap();
        drop(db);
        assert_eq!(give_back(&data, |_| [Ok(()), Ok(()), Ok(()), Ok(())]), ALL_BACK);
        // One that fails doesn't stop the others; the data has to stay then.
        assert_eq!(give_back(&data, |_| [Ok(()), Err("nein".into()), Ok(()), Ok(())]), SOME_LEFT);
        let _ = std::fs::remove_dir_all(data);
    }
}
