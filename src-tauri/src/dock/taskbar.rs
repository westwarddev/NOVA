//! The Windows taskbar while NOVA's dock stands in for it (proved in lab/m0): the dock
//! reserves the bottom strip as an app bar, the taskbar goes to auto-hide (which frees its
//! place) and its window is hidden (or it would pop up at the edge). Everything goes back
//! when the dock is switched off or NOVA ends, and also when NOVA crashes: the guard (see
//! guard.rs) waits for NOVA and restores what it left; and when even the guard is gone (the
//! PC was switched off), the next start of NOVA restores first.
//!
//! Order matters: the work area must never get smaller than it was, or Windows moves
//! desktop icons out of the way for good.

#![cfg(windows)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_BOTTOM, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible, RegisterWindowMessageW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};

use super::guard;

/// The file that says what the taskbar was like before the dock took its place, and whose dock
/// that is. Outlives a crash of NOVA. Not in the temp folder: Windows and NOVA itself tidy that up.
fn backup_file() -> PathBuf {
    let folder = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("NOVA");
    let _ = std::fs::create_dir_all(&folder);
    folder.join("dock-taskbar.txt")
}

/// Where earlier versions kept it (looked at once, at the start).
fn old_backup_file() -> PathBuf {
    std::env::temp_dir().join("nova-dock-taskbar.txt")
}

/// What that file says.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Note {
    /// No file: nobody has hidden the taskbar.
    None,
    /// There is one, so the taskbar is away, but how it was can't be read any more (earlier
    /// versions could be cut off in the middle of writing).
    Broken,
    Known { state: u32, owner: Option<u32> },
}

impl Note {
    /// The state to give back. Windows' own when the note is broken: how the taskbar is right
    /// now is NOVA's doing, and would leave it hiding itself for good.
    fn state(self) -> Option<u32> {
        match self {
            Note::None => None,
            Note::Broken => Some(0),
            Note::Known { state, .. } => Some(state),
        }
    }
}

fn read_note(file: &Path) -> Note {
    for _ in 0..3 {
        match std::fs::read(file) {
            Ok(bytes) => return String::from_utf8(bytes).ok().and_then(|text| parse_note(&text)).unwrap_or(Note::Broken),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Note::None,
            // A virus scanner looks at it, for instance.
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    Note::Broken
}

/// The taskbar's state before, and the process that hid it.
fn parse_note(text: &str) -> Option<Note> {
    let mut lines = text.lines().map(str::trim);
    let state = lines.next()?.parse().ok()?;
    Some(Note::Known { state, owner: lines.next().and_then(|line| line.parse().ok()) })
}

/// Written beside it first and then put in its place, so it is never half there; and not at all
/// when it says so already. Whether it is there now.
fn write_note(file: &Path, state: u32, owner: u32) -> bool {
    if read_note(file) == (Note::Known { state, owner: Some(owner) }) {
        return true;
    }
    let draft = file.with_extension("neu");
    let put = || -> std::io::Result<()> {
        let mut new = std::fs::File::create(&draft)?;
        new.write_all(format!("{state}\n{owner}").as_bytes())?;
        new.sync_all()?;
        drop(new);
        std::fs::rename(&draft, file)
    };
    (0..3).any(|_| put().is_ok() || {
        std::thread::sleep(Duration::from_millis(100));
        false
    })
}

/// The taskbar's state before the dock, known in memory too: a backup file that went missing
/// doesn't make NOVA forget it (nor take the hidden state for the original one). There from
/// before the first change until the taskbar really is as it was; whoever hides or gives back
/// holds it meanwhile.
static ORIGINAL: Mutex<Option<u32>> = Mutex::new(None);

fn original() -> MutexGuard<'static, Option<u32>> {
    ORIGINAL.lock().unwrap_or_else(|p| p.into_inner())
}

/// NOVA has changed the taskbar and not given it back yet.
pub fn is_owed() -> bool {
    original().is_some()
}

/// The shell's taskbar, as far as the dock deals with it. Tests use one of their own: they never
/// touch the real one.
trait Bar {
    /// Not while Explorer starts anew.
    fn is_there(&self) -> bool;
    fn state(&self) -> u32;
    fn set_state(&self, state: u32);
    fn show(&self, on: bool);
}

struct Shell;

impl Bar for Shell {
    fn is_there(&self) -> bool {
        tray().is_some()
    }

    fn state(&self) -> u32 {
        let Some(tray) = tray() else { return 0 };
        // SAFETY: the struct is sized for the call.
        unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(tray)) as u32 }
    }

    fn set_state(&self, state: u32) {
        let Some(tray) = tray() else { return };
        let mut bar = data(tray);
        bar.lParam = LPARAM(state as isize);
        // SAFETY: as above; ABM_SETSTATE is the documented way to switch auto-hide.
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut bar) };
    }

    fn show(&self, on: bool) {
        let Some(tray) = tray() else { return };
        // SAFETY: shows or hides the shell's taskbar window, without taking the focus.
        unsafe {
            let _ = ShowWindow(tray, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// Whether the taskbar hid itself (auto-hide) before the dock came: then windows had the
/// whole screen, and the dock keeps no strip of its own either.
pub fn was_auto_hide() -> bool {
    let known = *original();
    known.or_else(|| read_note(&backup_file()).state()).unwrap_or_else(|| Shell.state()) & ABS_AUTOHIDE != 0
}

pub fn tray() -> Option<HWND> {
    // SAFETY: looks up the shell's own window by its class name.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
}

/// Before the dock takes the taskbar's place: how it was is noted, in memory and on the disk (again
/// every time: the file may have gone missing since). Without that nothing may be hidden.
fn note_original(bar: &dyn Bar, file: &Path, owner: u32, known: &mut Option<u32>) -> bool {
    if !bar.is_there() {
        return false;
    }
    let state = known.or_else(|| read_note(file).state()).unwrap_or_else(|| bar.state());
    if !write_note(file, state, owner) {
        eprintln!("[NOVA] the dock can't note how the taskbar was, so it stays");
        return false;
    }
    *known = Some(state);
    true
}

/// The dock (window `dock`) takes the taskbar's place: a strip of `strip` physical pixels
/// at the bottom of the screen `(width, height)` (physical, primary display at 0,0), or no
/// strip at all (0) when the dock makes way for windows and they get the whole screen.
/// `go_on` is asked again right before the taskbar goes: NOVA may be ending by then. Says whether
/// the taskbar is hidden now.
pub fn hide(dock: isize, strip: i32, screen: (i32, i32), edge: super::DockPosition, go_on: impl Fn() -> bool) -> bool {
    if !note_original(&Shell, &backup_file(), std::process::id(), &mut original()) {
        return false;
    }
    guard::need(guard::Part::Taskbar);
    let now = Shell.state();
    if now & ABS_AUTOHIDE == 0 {
        Shell.set_state(now | ABS_AUTOHIDE);
        // Windows frees the taskbar's place a moment later; the strip is taken only then.
        std::thread::sleep(Duration::from_millis(700));
    }
    if strip > 0 && go_on() {
        let mut bar = data(HWND(dock as *mut _));
        // SAFETY: registers NOVA's own window as an app bar.
        unsafe {
            bar.uCallbackMessage = RegisterWindowMessageW(w!("NovaDockAppBar"));
            SHAppBarMessage(ABM_NEW, &mut bar);
        }
        reserve(dock, strip, screen, edge);
    }
    put_away(&Shell, &original(), &go_on)
}

/// The last step, with the original held: whoever gives the taskbar back comes before or after it,
/// never in between.
fn put_away(bar: &dyn Bar, known: &Option<u32>, go_on: &dyn Fn() -> bool) -> bool {
    let away = known.is_some() && go_on();
    if away {
        bar.show(false);
    }
    away
}

/// The strip the dock (an app bar already) keeps at its edge: `strip` physical px of the screen
/// `(width, height)`. Again whenever the bar gets thicker or thinner.
pub fn reserve(dock: isize, strip: i32, (width, height): (i32, i32), edge: super::DockPosition) {
    use windows::Win32::UI::Shell::{ABE_LEFT, ABE_RIGHT};
    let mut bar = data(HWND(dock as *mut _));
    let (side, rect) = match edge {
        super::DockPosition::Bottom => (ABE_BOTTOM, RECT { left: 0, top: height - strip, right: width, bottom: height }),
        super::DockPosition::Left => (ABE_LEFT, RECT { left: 0, top: 0, right: strip, bottom: height }),
        super::DockPosition::Right => (ABE_RIGHT, RECT { left: width - strip, top: 0, right: width, bottom: height }),
    };
    bar.uEdge = side;
    bar.rc = rect;
    // SAFETY: asks for NOVA's own app bar's place, then takes it, `strip` thick.
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut bar);
        match edge {
            super::DockPosition::Bottom => bar.rc.top = bar.rc.bottom - strip,
            super::DockPosition::Left => bar.rc.right = bar.rc.left + strip,
            super::DockPosition::Right => bar.rc.left = bar.rc.right - strip,
        }
        SHAppBarMessage(ABM_SETPOS, &mut bar);
    }
}

/// Windows shows a hidden taskbar again now and then (Start, notifications).
pub fn keep_hidden() {
    let Some(tray) = tray() else { return };
    // SAFETY: the visibility of the shell's taskbar window.
    if unsafe { IsWindowVisible(tray) }.as_bool() {
        // Not once it was given back, nor while somebody is at it (the pointer doesn't wait for that).
        if let Ok(known) = ORIGINAL.try_lock() {
            put_away(&Shell, &known, &|| true);
        }
    }
}

/// The dock moves (another edge, another way of making way): its strip goes, the taskbar stays
/// away (auto-hide and hidden, the original state remembered), so the desktop never gets the
/// taskbar's place back for a moment — that would move its icons for good.
pub fn release(dock: isize) {
    if dock != 0 {
        // SAFETY: removes NOVA's own app bar registration.
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(HWND(dock as *mut _))) };
    }
}

/// Gives everything back: the dock's strip first, then the taskbar and its own state. False when
/// that isn't so yet (Explorer is just starting anew): then NOVA still owes it.
pub fn restore(dock: Option<isize>) -> bool {
    let mut original = original();
    release(dock.unwrap_or(0));
    let back = give_back(&Shell, &backup_file(), std::process::id(), *original, false);
    if back {
        *original = None;
        guard::done(guard::Part::Taskbar);
    }
    back
}

/// NOVA ends, but a step that hides the taskbar is still under way somewhere: everything back as
/// far as that goes, and the guard stays to look again once NOVA is really gone.
pub fn restore_for_now(dock: Option<isize>) {
    let original = original();
    release(dock.unwrap_or(0));
    give_back(&Shell, &backup_file(), std::process::id(), *original, true);
}

/// Shows the taskbar and gives it the state it had for the NOVA numbered `owner` (this one, or one
/// that is gone); `known` if NOVA remembers it. The note goes only once the taskbar has that state,
/// and not at all with `keep_note`; another NOVA's stays. Whether everything is back.
fn give_back(bar: &dyn Bar, file: &Path, owner: u32, known: Option<u32>, keep_note: bool) -> bool {
    if !bar.is_there() {
        return false;
    }
    bar.show(true);
    let note = read_note(file);
    let mine = !matches!(note, Note::Known { owner: Some(by), .. } if by != owner);
    let back = known.or(note.state().filter(|_| mine)).is_none_or(|state| has_state(bar, state));
    if back && mine && !keep_note {
        let _ = std::fs::remove_file(file);
    }
    // Once more after the state change, so the taskbar is certainly back.
    bar.show(true);
    back
}

/// Sets the state and looks whether Windows took it: what the taskbar does counts, not that it was told.
fn has_state(bar: &dyn Bar, state: u32) -> bool {
    bar.set_state(state);
    (0..20).any(|_| bar.state() & ABS_AUTOHIDE == state & ABS_AUTOHIDE || {
        std::thread::sleep(Duration::from_millis(50));
        false
    })
}

/// For the guard, when NOVA `pid` is gone: what it left of the taskbar. A clean end has given it
/// back and taken the note along; and another NOVA may have taken over since.
pub fn left_by(pid: u32) {
    // Explorer may be starting anew just then: that takes a few seconds. Longer than this the
    // guard doesn't stay (an update wants `nova.exe`); the next start of NOVA looks again.
    give_back_left(&Shell, &backup_file(), pid, Duration::from_secs(10));
}

fn give_back_left(bar: &dyn Bar, file: &Path, pid: u32, patience: Duration) {
    let started = Instant::now();
    while matches!(read_note(file), Note::Known { owner: Some(by), .. } if by == pid) && !give_back(bar, file, pid, None, false) && started.elapsed() < patience {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// At every start: a note whose NOVA is gone means an earlier run ended without giving the
/// taskbar back and without its guard. That comes first. False when it isn't back yet.
pub fn recover() -> bool {
    // Where earlier versions kept the backup: moved over first.
    if let Ok(text) = std::fs::read_to_string(old_backup_file()) {
        if !backup_file().exists() {
            let _ = std::fs::write(backup_file(), text);
        }
        let _ = std::fs::remove_file(old_backup_file());
    }
    recover_from(&Shell, &backup_file(), &is_nova)
}

fn recover_from(bar: &dyn Bar, file: &Path, lives: &dyn Fn(u32) -> bool) -> bool {
    match read_note(file) {
        Note::None => true,
        Note::Known { owner: Some(pid), .. } if lives(pid) => true,
        Note::Known { owner, .. } => give_back(bar, file, owner.unwrap_or(0), None, false),
        Note::Broken => give_back(bar, file, 0, None, false),
    }
}

/// A process of this number runs, and it is a NOVA.
fn is_nova(pid: u32) -> bool {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid == std::process::id() {
        return false;
    }
    // SAFETY: a query on a process handle that is closed right away.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        named && String::from_utf16_lossy(&buffer[..len as usize]).to_lowercase().ends_with("nova.exe")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A taskbar that only exists here. `numb`: so many tries it doesn't take a new state.
    struct Pretend {
        there: Cell<bool>,
        state: Cell<u32>,
        shown: Cell<bool>,
        numb: Cell<u32>,
        asked: RefCell<Vec<u32>>,
    }

    impl Pretend {
        fn new(state: u32) -> Self {
            Pretend { there: Cell::new(true), state: Cell::new(state), shown: Cell::new(true), numb: Cell::new(0), asked: RefCell::default() }
        }
        /// As the dock leaves it: hiding itself, and hidden.
        fn away() -> Self {
            let bar = Pretend::new(ABS_AUTOHIDE);
            bar.shown.set(false);
            bar
        }
    }

    impl Bar for Pretend {
        fn is_there(&self) -> bool {
            self.there.get()
        }
        fn state(&self) -> u32 {
            self.state.get()
        }
        fn set_state(&self, state: u32) {
            self.asked.borrow_mut().push(state);
            if self.numb.get() > 0 {
                self.numb.set(self.numb.get() - 1);
            } else {
                self.state.set(state);
            }
        }
        fn show(&self, on: bool) {
            self.shown.set(on);
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("nova-taskbar-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Scratch(folder)
        }
        fn note(&self) -> PathBuf {
            self.0.join("dock-taskbar.txt")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const ME: u32 = 100;
    const GONE: u32 = 200;

    #[test]
    fn notes_the_state_whole_and_only_when_it_changes() {
        let temp = Scratch::new("note");
        let file = temp.note();
        assert_eq!(read_note(&file), Note::None);
        assert!(write_note(&file, 1, ME));
        assert_eq!(read_note(&file), Note::Known { state: 1, owner: Some(ME) });
        let at = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert!(write_note(&file, 1, ME));
        assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), at, "nothing new to say");
        assert!(write_note(&file, 0, GONE));
        assert_eq!(read_note(&file), Note::Known { state: 0, owner: Some(GONE) });
        assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 1, "the draft is gone");
        // What a PC that was switched off in the middle of it can leave.
        for cut in [&b""[..], b"\0\0\0\0\0\0", b"\xff\xfe1"] {
            std::fs::write(&file, cut).unwrap();
            assert_eq!(read_note(&file), Note::Broken);
        }
    }

    #[test]
    fn a_broken_note_never_makes_the_hidden_state_the_original() {
        let temp = Scratch::new("broken");
        let file = temp.note();
        std::fs::write(&file, "").unwrap();
        // The dock starts with the taskbar still away from the last time.
        let (bar, mut known) = (Pretend::away(), None);
        assert!(note_original(&bar, &file, ME, &mut known));
        assert_eq!(known, Some(0));
        // Or NOVA starts without its dock.
        std::fs::write(&file, "").unwrap();
        assert!(recover_from(&bar, &file, &|_| false));
        assert_eq!((bar.state.get(), bar.shown.get(), file.exists()), (0, true, false));
    }

    #[test]
    fn without_a_note_nothing_is_hidden() {
        let temp = Scratch::new("no-note");
        let (bar, mut known) = (Pretend::new(0), None);
        // The folder for the note is gone.
        assert!(!note_original(&bar, &temp.0.join("weg").join("note.txt"), ME, &mut known));
        assert_eq!(known, None);
        bar.there.set(false);
        assert!(!note_original(&bar, &temp.note(), ME, &mut known), "no taskbar, nothing to note");
        assert!(!temp.note().exists());
    }

    #[test]
    fn the_note_goes_only_when_the_taskbar_is_really_back() {
        let temp = Scratch::new("back");
        let file = temp.note();
        let (bar, mut known) = (Pretend::new(0), None);
        assert!(note_original(&bar, &file, ME, &mut known));
        bar.state.set(ABS_AUTOHIDE);
        assert!(put_away(&bar, &known, &|| true) && !bar.shown.get());
        // Explorer is starting anew.
        bar.there.set(false);
        assert!(!give_back(&bar, &file, ME, known, false) && file.exists());
        // It is back, but doesn't listen yet.
        bar.there.set(true);
        bar.numb.set(1);
        assert!(!give_back(&bar, &file, ME, known, false) && file.exists());
        assert!(give_back(&bar, &file, ME, known, false));
        assert_eq!((bar.state.get(), bar.shown.get(), file.exists()), (0, true, false));
    }

    #[test]
    fn nova_ending_comes_before_the_taskbar_goes() {
        let temp = Scratch::new("ending");
        let file = temp.note();
        let (bar, mut known) = (Pretend::new(0), None);
        assert!(note_original(&bar, &file, ME, &mut known));
        bar.state.set(ABS_AUTOHIDE);
        // NOVA ends while `hide` waits for Windows: the taskbar is never hidden after that.
        assert!(!put_away(&bar, &known, &|| false) && bar.shown.get());
        // The step still runs somewhere: everything back, and the note stays for the guard.
        assert!(give_back(&bar, &file, ME, known, true) && file.exists());
        assert_eq!(bar.state.get(), 0);
        bar.state.set(ABS_AUTOHIDE);
        give_back_left(&bar, &file, ME, Duration::from_secs(1));
        assert_eq!((bar.state.get(), file.exists()), (0, false));
        // Given back and forgotten: a last look at the taskbar doesn't hide it again.
        assert!(!put_away(&bar, &None, &|| true) && bar.shown.get());
    }

    #[test]
    fn the_guard_waits_for_explorer_and_leaves_another_novas_alone() {
        let temp = Scratch::new("guard");
        let file = temp.note();
        assert!(write_note(&file, 0, GONE));
        let bar = Pretend::away();
        give_back_left(&bar, &file, ME, Duration::ZERO);
        assert!(file.exists() && bar.asked.borrow().is_empty(), "another NOVA's");
        // No taskbar for longer than the guard stays: the note is still there for the next start.
        bar.there.set(false);
        give_back_left(&bar, &file, GONE, Duration::from_millis(300));
        assert!(file.exists());
        assert!(!recover_from(&bar, &file, &|_| false), "not even at the start");
        bar.there.set(true);
        assert!(recover_from(&bar, &file, &|pid| pid == GONE) && file.exists(), "its NOVA runs");
        // It takes a moment to listen.
        bar.numb.set(1);
        give_back_left(&bar, &file, GONE, Duration::from_secs(5));
        assert_eq!((bar.state.get(), bar.shown.get(), file.exists()), (0, true, false));
    }

    #[test]
    fn a_taskbar_that_hid_itself_before_hides_itself_again() {
        let temp = Scratch::new("auto-hide");
        let file = temp.note();
        let (bar, mut known) = (Pretend::new(ABS_AUTOHIDE), None);
        assert!(note_original(&bar, &file, ME, &mut known));
        put_away(&bar, &known, &|| true);
        assert!(give_back(&bar, &file, ME, None, false), "from the note alone");
        assert_eq!((bar.state.get(), bar.shown.get()), (ABS_AUTOHIDE, true));
    }
}
