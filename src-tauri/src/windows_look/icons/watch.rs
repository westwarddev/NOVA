//! "Neue Icons automatisch anpassen": while it is on, Windows tells NOVA when something on the
//! desktop changes, and a new shortcut gets its tile. No timer, nothing to pay while nothing
//! happens, and no thread at all while it is off.

use std::collections::BTreeMap;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};
use windows::core::{Owned, PCWSTR};
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, SetEvent, WaitForMultipleObjects, INFINITE};

use super::{alone, explorer, pictures, shelf_folder, Place, Prefs};
use crate::storage::Database;

/// An installer writes a shortcut in several steps; NOVA waits until it is quiet.
const QUIET: Duration = Duration::from_millis(1500);
/// A program that sets its own icon again and again wins after this many tries an hour.
const MOST_PER_HOUR: usize = 4;

/// An event of Windows'; who holds it can wait for it or set it.
struct Event(Owned<HANDLE>);

// SAFETY: a handle is a number; Windows' events are made to be used from several threads.
unsafe impl Send for Event {}

impl Event {
    fn new() -> Option<Self> {
        // SAFETY: an unnamed event that stays set once it is set; it belongs to the new value.
        unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok().map(|handle| Self(Owned::new(handle))) }
    }

    /// The same event with a handle of its own, so nobody closes it under the other's feet.
    fn again(&self) -> Option<Self> {
        let mut copy = HANDLE::default();
        // SAFETY: within this process; the copy belongs to the new value.
        unsafe {
            DuplicateHandle(GetCurrentProcess(), *self.0, GetCurrentProcess(), &mut copy, 0, false, DUPLICATE_SAME_ACCESS).ok()?;
            Some(Self(Owned::new(copy)))
        }
    }
}

/// The running watcher; its thread ends when this goes.
struct Watcher(Event);

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: the event is there until after this call.
        let _ = unsafe { SetEvent(*self.0 .0) };
    }
}

static WATCHER: Mutex<Option<Watcher>> = Mutex::new(None);

/// At NOVA's start: finishes what a crash interrupted, lets go of shortcuts that are gone, and
/// looks after new ones if the user wants that. At once, on a thread of its own: icons that came
/// or lost their tile while NOVA was off get it while the windows are still being drawn, not
/// seconds after the user is on the desktop. The watcher's first look is that pass.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let db = app.state::<Database>();
        if super::super::originals(&db, super::FILES).is_ok_and(|notes| !notes.is_empty()) {
            let _one = alone();
            let tidied = shelf_folder(&app).and_then(|shelf| Place::windows(&db, shelf)).and_then(|place| {
                place.shelf.recover()?;
                place.shelf.sweep(&place.reachable())
            });
            if let Err(error) = tidied {
                eprintln!("icons: {error}");
            }
        }
        sync(&app);
    });
}

/// Starts or ends the watcher, whichever fits what the user chose.
pub fn sync<R: Runtime>(app: &AppHandle<R>) {
    let prefs = Prefs::read(&app.state::<Database>());
    let mut watcher = WATCHER.lock().unwrap_or_else(|p| p.into_inner());
    if !(prefs.auto && prefs.applied) {
        *watcher = None;
    } else if watcher.is_none() {
        let app = app.clone();
        *watcher = explorer::desktop().and_then(|desktop| run(desktop, move || look_after(&app)));
    }
}

/// Calls `changed` once at the beginning, and whenever it is quiet again after a change in
/// `folder`.
fn run(folder: PathBuf, mut changed: impl FnMut() + Send + 'static) -> Option<Watcher> {
    let stop = Event::new()?;
    let watcher = Watcher(stop.again()?);
    std::thread::spawn(move || {
        let stop = stop;
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends with a zero; the handle is closed below.
        let Ok(news) = (unsafe { FindFirstChangeNotificationW(PCWSTR(name.as_ptr()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) }) else { return };
        changed();
        let mut waiting = INFINITE;
        loop {
            // SAFETY: both handles are open until the loop ends.
            let woken = unsafe { WaitForMultipleObjects(&[*stop.0, news], false, waiting) };
            if woken.0 == WAIT_OBJECT_0.0 + 1 {
                waiting = QUIET.as_millis() as u32;
                // SAFETY: the handle from above.
                if unsafe { FindNextChangeNotification(news) }.is_err() {
                    break;
                }
            } else if woken != WAIT_OBJECT_0 && waiting != INFINITE {
                waiting = INFINITE;
                changed();
            } else {
                break;
            }
        }
        // SAFETY: closed once.
        let _ = unsafe { FindCloseChangeNotification(news) };
    });
    Some(watcher)
}

fn look_after<R: Runtime>(app: &AppHandle<R>) {
    static TRIES: Mutex<BTreeMap<PathBuf, Vec<Instant>>> = Mutex::new(BTreeMap::new());
    let Ok(shelf) = shelf_folder(app) else { return };
    let db = app.state::<Database>();
    let _one = alone();
    let mut tries = TRIES.lock().unwrap_or_else(|p| p.into_inner());
    match crate::shell::with_com(true, || Place::windows(&db, shelf)?.dress_new(|path| may(&mut tries, path, Instant::now()))) {
        Ok(0) => {}
        Ok(_) => pictures::clear(),
        Err(error) => eprintln!("icons: {error}"),
    }
}

/// Whether this shortcut may be tiled (again) now.
fn may(tries: &mut BTreeMap<PathBuf, Vec<Instant>>, path: &Path, now: Instant) -> bool {
    let mine = tries.entry(path.to_path_buf()).or_default();
    mine.retain(|at| now.duration_since(*at) < Duration::from_secs(3600));
    mine.push(now);
    mine.len() <= MOST_PER_HOUR
}

#[cfg(test)]
mod tests {
    use super::super::keep::tests::Temp;
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn hears_of_new_files_until_it_is_switched_off() {
        let temp = Temp::new("watch");
        let (send, hear) = mpsc::channel();
        let watcher = run(temp.desktop(), move || { let _ = send.send(()); }).unwrap();
        let wait = || hear.recv_timeout(Duration::from_secs(8));
        wait().expect("once at the beginning");
        // Several steps, one call.
        for step in 0..3 {
            std::fs::write(temp.desktop().join("Neu.lnk"), [step]).unwrap();
        }
        wait().expect("after the change");
        assert!(hear.recv_timeout(Duration::from_millis(400)).is_err());
        drop(watcher);
        // The thread ends and takes its end of the line along.
        assert_eq!(wait(), Err(mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn a_program_that_insists_wins() {
        let (mut tries, path, start) = (BTreeMap::new(), Path::new("App.lnk"), Instant::now());
        assert!((0..MOST_PER_HOUR).all(|_| may(&mut tries, path, start)));
        assert!(!may(&mut tries, path, start));
        assert!(may(&mut tries, Path::new("Andere.lnk"), start));
        assert!(may(&mut tries, path, start + Duration::from_secs(3601)));
    }
}
