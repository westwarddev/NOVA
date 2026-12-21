//! What removed widgets kept: a note's text, a stopwatch's laps. Removing a widget is easily done
//! and just as easily taken back, so its content stays. It comes back with the widget, or with
//! the next one of its kind, in the dock as on the desktop. Nobody wanted it for 60 days: it goes.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::widget_data_key;
use crate::storage::{kv_delete, kv_get, kv_set, StorageError};

/// Beside the widgets' own rows (`nova.dock.widget.<id>`), under a name no widget can have.
const KEPT_KEY: &str = "nova.dock.widgets-kept";
const DAY: i64 = 24 * 60 * 60 * 1000;
/// How long the content of a removed widget waits for it.
const WAITS: i64 = 60 * DAY;
/// What a page still writes as its widget goes may come a moment later: only after this, a
/// widget that left nothing is forgotten.
const SETTLES: i64 = 60 * 1000;

/// A removed widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Gone {
    kind: String,
    id: String,
    /// When it was removed (ms).
    at: i64,
}

fn load(conn: &mut Connection) -> Result<Vec<Gone>, StorageError> {
    Ok(kv_get(conn, KEPT_KEY)?.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default())
}

fn save(conn: &mut Connection, gone: &[Gone]) -> Result<(), StorageError> {
    if gone.is_empty() {
        return kv_delete(conn, KEPT_KEY);
    }
    kv_set(conn, KEPT_KEY, &serde_json::to_string(gone).map_err(|e| StorageError::Invalid(e.to_string()))?)
}

/// All of it or nothing: content is never in neither place.
fn at_once<T>(conn: &mut Connection, work: impl FnOnce(&mut Connection) -> Result<T, StorageError>) -> Result<T, StorageError> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let done = work(conn).and_then(|done| conn.execute_batch("COMMIT").map(|()| done).map_err(StorageError::from));
    if done.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    done
}

/// The content under `from` is kept under `to` from now on.
fn hand_over(conn: &mut Connection, from: &str, to: &str) -> Result<Option<String>, StorageError> {
    let Some(value) = kv_get(conn, &widget_data_key(from))? else { return Ok(None) };
    kv_set(conn, &widget_data_key(to), &value)?;
    kv_delete(conn, &widget_data_key(from))?;
    Ok(Some(value))
}

/// The widgets changed: under which id each kind keeps its content (see `data_ids` in
/// desktop_layer/prefs.rs), before and after. Answers what is now under another id.
pub fn changed(conn: &mut Connection, before: &BTreeMap<String, String>, after: &BTreeMap<String, String>, now: i64) -> Result<Vec<(String, String)>, StorageError> {
    if before == after {
        return Ok(Vec::new());
    }
    at_once(conn, |conn| {
        let mut gone = load(conn)?;
        let mut moved = Vec::new();
        for (kind, id) in before {
            match after.get(kind) {
                Some(to) if to == id => {}
                // Another widget of the kind keeps it now (the desktop's, once the dock's is gone).
                Some(to) => moved.extend(hand_over(conn, id, to)?.map(|value| (to.clone(), value))),
                None => {
                    gone.retain(|old| old.id != *id);
                    gone.push(Gone { kind: kind.clone(), id: id.clone(), at: now });
                }
            }
        }
        for (kind, id) in after.iter().filter(|(kind, _)| !before.contains_key(*kind)) {
            // The very same widget again: its content still lies under its id.
            if let Some(same) = gone.iter().position(|old| old.id == *id) {
                gone.remove(same);
                continue;
            }
            // A new one: what the last one of its kind left.
            while let Some(last) = gone.iter().rposition(|old| old.kind == *kind) {
                let last = gone.remove(last);
                if let Some(value) = hand_over(conn, &last.id, id)? {
                    moved.push((id.clone(), value));
                    break;
                }
            }
        }
        // Whatever is in use again is not waiting anymore.
        gone.retain(|old| !after.values().any(|id| *id == old.id));
        forget_old(conn, &mut gone, now)?;
        save(conn, &gone)?;
        Ok(moved)
    })
}

/// When NOVA starts: what nobody wanted back goes.
pub fn tidy(conn: &mut Connection, now: i64) -> Result<(), StorageError> {
    at_once(conn, |conn| {
        let before = load(conn)?;
        let mut gone = before.clone();
        forget_old(conn, &mut gone, now)?;
        if gone != before {
            save(conn, &gone)?;
        }
        Ok(())
    })
}

fn forget_old(conn: &mut Connection, gone: &mut Vec<Gone>, now: i64) -> Result<(), StorageError> {
    let mut stay = Vec::with_capacity(gone.len());
    for mut old in gone.drain(..) {
        // The clock was set back since: the wait begins now, or it would never end.
        old.at = old.at.min(now);
        let key = widget_data_key(&old.id);
        if now - old.at > WAITS {
            kv_delete(conn, &key)?;
        } else if now - old.at <= SETTLES || kv_get(conn, &key)?.is_some() {
            stay.push(old);
        }
    }
    *gone = stay;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(kind, id)| (kind.to_string(), id.to_string())).collect()
    }

    fn read(conn: &mut Connection, id: &str) -> Option<String> {
        kv_get(conn, &widget_data_key(id)).unwrap()
    }

    fn write(conn: &mut Connection, id: &str, value: &str) {
        kv_set(conn, &widget_data_key(id), value).unwrap();
    }

    #[test]
    fn a_removed_widgets_content_comes_back() {
        let mut conn = crate::storage::test_connection();
        let (with, without) = (ids(&[("note", "note-1"), ("cpu", "cpu-1")]), ids(&[("cpu", "cpu-1")]));
        write(&mut conn, "note-1", "\"Milch\"");
        assert!(changed(&mut conn, &with, &without, 0).unwrap().is_empty());
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("\"Milch\""));
        // "Zurücknehmen": the same widget, with its words.
        assert!(changed(&mut conn, &without, &with, DAY).unwrap().is_empty());
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("\"Milch\""));
        assert!(load(&mut conn).unwrap().is_empty());
        // Removed again, and a new note added: the same words under its id, and only there.
        changed(&mut conn, &with, &without, 2 * DAY).unwrap();
        let moved = changed(&mut conn, &without, &ids(&[("note", "note-2"), ("cpu", "cpu-1")]), 3 * DAY).unwrap();
        assert_eq!(moved, [("note-2".to_string(), "\"Milch\"".to_string())]);
        assert_eq!((read(&mut conn, "note-1"), read(&mut conn, "note-2").as_deref()), (None, Some("\"Milch\"")));
        assert!(load(&mut conn).unwrap().is_empty());
    }

    #[test]
    fn the_latest_one_that_kept_something_counts() {
        let mut conn = crate::storage::test_connection();
        let none = ids(&[]);
        for (at, id, text) in [(0, "note-1", Some("\"alt\"")), (1, "note-2", Some("\"neu\"")), (2, "note-3", None)] {
            // Each was written while it stood there, whatever it took over.
            let one = ids(&[("note", id)]);
            if let Some(text) = text {
                write(&mut conn, id, text);
            }
            changed(&mut conn, &one, &none, at * DAY).unwrap();
        }
        // Another kind takes nothing of it.
        assert!(changed(&mut conn, &none, &ids(&[("todo", "todo-1")]), 3 * DAY).unwrap().is_empty());
        assert_eq!(changed(&mut conn, &none, &ids(&[("note", "note-4")]), 3 * DAY).unwrap(), [("note-4".to_string(), "\"neu\"".to_string())]);
        // The older one still waits.
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("\"alt\""));
    }

    #[test]
    fn the_dock_and_the_desktop_hand_it_to_each_other() {
        let mut conn = crate::storage::test_connection();
        let (dock, desktop) = (ids(&[("note", "note-1")]), ids(&[("note", "d-note")]));
        write(&mut conn, "note-1", "1");
        assert_eq!(changed(&mut conn, &dock, &desktop, 0).unwrap(), [("d-note".to_string(), "1".to_string())]);
        assert_eq!(read(&mut conn, "note-1"), None);
        assert_eq!(changed(&mut conn, &desktop, &dock, 0).unwrap(), [("note-1".to_string(), "1".to_string())]);
        // Nothing to hand over: what the other one has stays.
        changed(&mut conn, &ids(&[("note", "note-9")]), &dock, 0).unwrap();
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("1"));
    }

    #[test]
    fn unwanted_for_sixty_days_it_goes() {
        let mut conn = crate::storage::test_connection();
        let (note, none) = (ids(&[("note", "note-1")]), ids(&[]));
        write(&mut conn, "note-1", "1");
        changed(&mut conn, &note, &none, 10 * DAY).unwrap();
        tidy(&mut conn, 70 * DAY).unwrap();
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("1"));
        tidy(&mut conn, 70 * DAY + 1).unwrap();
        assert_eq!(read(&mut conn, "note-1"), None);
        assert!(load(&mut conn).unwrap().is_empty());
        // Back in use in time: it stays for good.
        write(&mut conn, "note-1", "2");
        changed(&mut conn, &note, &none, 100 * DAY).unwrap();
        changed(&mut conn, &none, &note, 101 * DAY).unwrap();
        tidy(&mut conn, 900 * DAY).unwrap();
        assert_eq!(read(&mut conn, "note-1").as_deref(), Some("2"));
    }

    #[test]
    fn what_is_still_being_written_as_it_goes_is_found() {
        let mut conn = crate::storage::test_connection();
        let (note, none) = (ids(&[("note", "note-1")]), ids(&[]));
        changed(&mut conn, &note, &none, 0).unwrap();
        // The page saves its last words a moment after.
        write(&mut conn, "note-1", "\"letzte Worte\"");
        assert_eq!(changed(&mut conn, &none, &ids(&[("note", "note-2")]), DAY).unwrap().len(), 1);
        // Nothing came: forgotten with the next change.
        changed(&mut conn, &ids(&[("cpu", "cpu-1")]), &none, 2 * DAY).unwrap();
        assert_eq!(load(&mut conn).unwrap().len(), 1);
        tidy(&mut conn, 3 * DAY).unwrap();
        assert!(load(&mut conn).unwrap().is_empty());
    }
}
