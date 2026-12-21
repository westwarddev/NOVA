//! What NOVA changes about Windows itself (NOVA 2.0, page "Gestalten"): the taskbar, the icons
//! on the desktop, folders. Every such change is a brick that can put things on, take them back
//! and say what is on. Before a brick changes anything for the first time, it writes down here
//! how Windows had it; "Alles zurück auf Original" puts exactly that back.
//!
//! The notes live in NOVA's database under `nova.windows.originals`, one per thing changed
//! ("taskbar.TaskbarAl", "icons.arrows"). A note is written before the change and goes only after
//! the original is back, so a crash in between never loses how it was.

pub mod folders;
pub mod icons;
pub mod taskbar;
pub mod uninstall;
pub mod windows;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const KEY: &str = "nova.windows.originals";

/// How Windows had one thing before NOVA changed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Original {
    /// When NOVA first changed it (Unix ms).
    pub since: i64,
    /// The value as the brick wrote it down; null when there was none.
    pub value: Value,
}

type Originals = BTreeMap<String, Original>;

/// One writer at a time: notes are read, changed and written back as a whole.
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn read(db: &Database) -> CommandResult<Originals> {
    let raw = db.with(|conn| storage::kv_get(conn, KEY)).map_err(|e| e.to_string())?;
    // Unreadable notes are an error, not "nothing changed": overwriting them would lose the originals.
    raw.map_or_else(|| Ok(Originals::new()), |raw| serde_json::from_str(&raw).map_err(|e| format!("NOVAs Notizen zum Original sind beschädigt: {e}")))
}

fn write(db: &Database, originals: &Originals) -> CommandResult<()> {
    let raw = serde_json::to_string(originals).map_err(|e| e.to_string())?;
    db.with(|conn| storage::kv_set(conn, KEY, &raw)).map_err(|e| e.to_string())
}

/// Notes how Windows had `id`, before its first change. A later call keeps the first note: what
/// NOVA itself set since is not the original.
pub fn remember(db: &Database, id: &str, value: Value) -> CommandResult<()> {
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    let mut originals = read(db)?;
    if originals.contains_key(id) {
        return Ok(());
    }
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    originals.insert(id.to_string(), Original { since, value });
    write(db, &originals)
}

/// How Windows had `id`, when NOVA changed it.
pub fn original(db: &Database, id: &str) -> CommandResult<Option<Original>> {
    Ok(read(db)?.remove(id))
}

/// Everything noted whose id starts with `prefix` ("icons." for a whole brick).
pub fn originals(db: &Database, prefix: &str) -> CommandResult<Vec<(String, Original)>> {
    Ok(read(db)?.into_iter().filter(|(id, _)| id.starts_with(prefix)).collect())
}

/// The original of `id` is back: the note goes.
pub fn forget(db: &Database, id: &str) -> CommandResult<()> {
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    let mut originals = read(db)?;
    if originals.remove(id).is_some() {
        write(db, &originals)?;
    }
    Ok(())
}

/// In a note's value: since when nobody has seen what wears NOVA's picture (Unix ms).
const UNSEEN: &str = "unseen";
/// Of those, only so many of a brick are kept; the oldest goes first.
const MOST_UNSEEN: usize = 200;

impl Original {
    fn unseen(&self) -> Option<i64> {
        self.value.get(UNSEEN)?.as_i64()
    }
}

/// What wears NOVA's picture is gone without NOVA having taken it off: deleted, or on a drive or
/// another PC where it still needs the picture. Nobody can tell which, so picture, original and
/// note stay; the page doesn't count it any more. None: it is there again.
fn mark_unseen(db: &Database, id: &str, since: Option<i64>) -> CommandResult<()> {
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    let mut originals = read(db)?;
    let Some(original) = originals.get_mut(id).filter(|original| original.unseen() != since) else { return Ok(()) };
    if !original.value.is_object() {
        original.value = Value::Object(serde_json::Map::new());
    }
    if let Some(value) = original.value.as_object_mut() {
        match since {
            Some(since) => drop(value.insert(UNSEEN.into(), since.into())),
            None => drop(value.remove(UNSEEN)),
        }
    }
    write(db, &originals)
}

/// How many things may still wear one of NOVA's pictures somewhere out of its sight.
fn unseen(db: &Database) -> CommandResult<usize> {
    Ok(read(db)?.values().filter(|original| original.unseen().is_some()).count())
}

/// Which of these (id, unseen since) are too many: the oldest ones.
fn too_many(mut unseen: Vec<(String, i64)>) -> Vec<String> {
    unseen.sort_by_key(|(_, since)| std::cmp::Reverse(*since));
    unseen.into_iter().skip(MOST_UNSEEN).map(|(id, _)| id).collect()
}

/// Whether an icon's place is one of NOVA's pictures, of whichever NOVA: a desktop in the cloud
/// brings along the icons that NOVA on another PC made. Such a picture is never an original.
fn is_novas_picture(place: &str) -> bool {
    let named = |folder: Option<&std::path::Path>, name: &str| folder.and_then(|folder| folder.file_name()).is_some_and(|its| its.to_string_lossy().to_lowercase().ends_with(name));
    let folder = std::path::Path::new(place).parent();
    named(folder, "tiles") && named(folder.and_then(|folder| folder.parent()), "windows-look")
}

/// A part of Windows NOVA has changed, for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    /// "taskbar", "icons", "folders" or "windows".
    pub brick: &'static str,
    /// How many things of it differ from the original.
    pub count: usize,
    pub since: i64,
}

/// How putting one part back went.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    pub brick: &'static str,
    /// What went wrong, in German; none when it is all back.
    pub error: Option<String>,
}

const BRICKS: [&str; 4] = ["taskbar", "icons", "folders", "windows"];

fn changed(db: &Database) -> CommandResult<Vec<Changed>> {
    let originals = read(db)?;
    Ok(BRICKS
        .into_iter()
        .filter_map(|brick| {
            let its = |(id, original): &(&String, &Original)| id.strip_prefix(brick).is_some_and(|rest| rest.starts_with('.')) && original.unseen().is_none();
            let mine: Vec<i64> = originals.iter().filter(its).map(|(_, o)| o.since).collect();
            mine.iter().min().map(|since| Changed { brick, count: mine.len(), since: *since })
        })
        .collect())
}

fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    (window.label() == "main").then_some(()).ok_or_else(|| "Das geht nur in NOVAs Fenster.".to_string())
}

/// Which parts of Windows NOVA has changed.
#[tauri::command]
pub async fn windows_look_status<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Vec<Changed>> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || changed(&app.state::<Database>())).await.map_err(|e| e.to_string())?
}

/// "Alles zurück auf Original": every part as Windows had it. One that fails doesn't stop the others.
#[tauri::command]
pub async fn windows_look_restore_all<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Vec<Restored>> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        vec![
            Restored { brick: "taskbar", error: taskbar::restore(&app).err() },
            Restored { brick: "icons", error: icons::restore(&app).err() },
            Restored { brick: "folders", error: folders::restore(&app).err() },
            Restored { brick: "windows", error: windows::restore(&app).err() },
        ]
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Database {
        Database::in_memory_for_tests()
    }

    #[test]
    fn keeps_the_first_original_until_it_is_back() {
        let db = db();
        remember(&db, "taskbar.TaskbarAl", json!(1)).unwrap();
        remember(&db, "taskbar.TaskbarAl", json!(0)).unwrap();
        assert_eq!(original(&db, "taskbar.TaskbarAl").unwrap().unwrap().value, json!(1));
        remember(&db, "icons.arrows", Value::Null).unwrap();
        assert_eq!(originals(&db, "icons.").unwrap().len(), 1);
        let status = changed(&db).unwrap();
        assert_eq!(status.iter().map(|c| (c.brick, c.count)).collect::<Vec<_>>(), [("taskbar", 1), ("icons", 1)]);
        forget(&db, "taskbar.TaskbarAl").unwrap();
        assert_eq!(original(&db, "taskbar.TaskbarAl").unwrap(), None);
        // Changed again later: a new original.
        remember(&db, "taskbar.TaskbarAl", json!(0)).unwrap();
        assert_eq!(original(&db, "taskbar.TaskbarAl").unwrap().unwrap().value, json!(0));
    }

    #[test]
    fn what_nobody_sees_stays_noted_but_is_not_counted() {
        let db = db();
        remember(&db, "icons.file.a", json!({ "path": "x" })).unwrap();
        remember(&db, "folders.b", Value::Null).unwrap();
        for id in ["icons.file.a", "folders.b", "icons.file.unknown"] {
            mark_unseen(&db, id, Some(7)).unwrap();
        }
        assert_eq!((changed(&db).unwrap().len(), unseen(&db).unwrap()), (0, 2));
        assert_eq!(original(&db, "icons.file.a").unwrap().unwrap().value, json!({ "path": "x", "unseen": 7 }));
        mark_unseen(&db, "icons.file.a", None).unwrap();
        assert_eq!((changed(&db).unwrap().len(), unseen(&db).unwrap()), (1, 1));
        assert_eq!(original(&db, "icons.file.a").unwrap().unwrap().value, json!({ "path": "x" }));
        let many: Vec<(String, i64)> = (0..MOST_UNSEEN as i64 + 2).map(|n| (n.to_string(), n)).collect();
        assert_eq!(too_many(many), ["1", "0"]);
        assert!(too_many(vec![("a".into(), 1)]).is_empty());
    }

    #[test]
    fn knows_the_picture_of_any_nova() {
        for place in [r"C:\Users\a\AppData\Roaming\dev.nova.commandcenter\windows-look\tiles\0123456789abcdef-01.ico", r"c:\programdata\NOVA Windows-Look\Tiles\x.ico"] {
            assert!(is_novas_picture(place), "{place}");
        }
        for place in ["", "tiles", r"tiles\x.ico", r"C:\Spiele\tiles\x.ico", r"C:\windows-look\x.ico", r"C:\Windows\System32\imageres.dll"] {
            assert!(!is_novas_picture(place), "{place}");
        }
    }

    #[test]
    fn never_overwrites_notes_it_cannot_read() {
        let db = db();
        db.with(|conn| storage::kv_set(conn, KEY, "[1]")).unwrap();
        assert!(remember(&db, "icons.arrows", Value::Null).is_err());
        assert_eq!(db.with(|conn| storage::kv_get(conn, KEY)).unwrap().as_deref(), Some("[1]"));
    }
}
