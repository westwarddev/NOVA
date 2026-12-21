//! A tiny second NOVA that outlives this one, for what must never stay the way NOVA left it: the
//! hidden taskbar, the look on other programs' windows and NOVA's own mouse pointer. It is there
//! while the dock has the taskbar's place, the windows wear a look or NOVA works the mouse, sleeps
//! until NOVA is gone, gives everything back if NOVA couldn't, and ends. One for everything, never two.
//!
//! - It isn't a child of NOVA: ending NOVA "with everything it started" (Task Manager, taskkill /T)
//!   would take it along. So `nova.exe --dock-guard <pid> <n>` starts the guard and ends at once;
//!   with that one gone, nothing leads from NOVA to the guard any more.
//! - It never stays for nothing: NOVA tells it to go as soon as everything is back, which is also
//!   what a clean end does. An update or an uninstall finds `nova.exe` free.
//! - When even the guard is gone (the PC was switched off), the next start of NOVA comes first.

#![cfg(windows)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, OpenProcess, QueryFullProcessImageNameW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};

/// The last word of the guard itself; without it, the process only starts the guard.
const WATCH: &str = "watch";
/// A guard this young may not be up yet.
const STARTING: Duration = Duration::from_secs(10);

/// What the guard is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Taskbar,
    Windows,
    /// Windows shows NOVA's pointer instead of the user's.
    Pointer,
}

/// What NOVA and its guard call the things they share. `n` counts the guards of one NOVA, so a
/// new one never hears what was said to the one before.
fn name(pid: u32, n: u32, what: &str) -> HSTRING {
    HSTRING::from(format!("Local\\NOVA.Guard.{pid}.{n}.{what}"))
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn owned(handle: windows::core::Result<HANDLE>) -> Option<OwnedHandle> {
    // SAFETY: a handle Windows just gave to this process alone; closed when it is dropped.
    handle.ok().map(|handle| unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// A switch both processes see: off at first, stays as it is set.
fn new_event(pid: u32, n: u32, what: &str) -> Option<OwnedHandle> {
    // SAFETY: a valid name; the handle is owned.
    owned(unsafe { CreateEventW(None, true, false, &name(pid, n, what)) })
}

fn is_set(event: &OwnedHandle) -> bool {
    // SAFETY: an open handle.
    unsafe { WaitForSingleObject(raw(event), 0) == WAIT_OBJECT_0 }
}

struct Running {
    pid: u32,
    n: u32,
    /// "Go, everything is back."
    end: OwnedHandle,
    /// The windows wear a look.
    windows: OwnedHandle,
    since: Instant,
    seen: bool,
}

impl Running {
    /// The guard holds this name for as long as it lives.
    fn is_up(&self) -> bool {
        // SAFETY: a valid name; the handle is closed right away.
        owned(unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name(self.pid, self.n, "alive")) }).is_some()
    }
}

/// NOVA's side: who needs the guard, and the one that runs.
struct Keeper {
    running: Option<Running>,
    started: u32,
    taskbar: bool,
    windows: bool,
    pointer: bool,
}

type Start<'a> = &'a dyn Fn(u32, u32) -> io::Result<()>;

impl Keeper {
    const fn new() -> Self {
        Keeper { running: None, started: 0, taskbar: false, windows: false, pointer: false }
    }

    fn set(&mut self, part: Part, on: bool) {
        match part {
            Part::Taskbar => self.taskbar = on,
            Part::Windows => self.windows = on,
            Part::Pointer => self.pointer = on,
        }
        if let Some(running) = &self.running {
            // SAFETY: an open event of this process.
            let _ = unsafe { if self.windows { SetEvent(raw(&running.windows)) } else { ResetEvent(raw(&running.windows)) } };
        }
    }

    fn need(&mut self, part: Part, start: Start) {
        self.set(part, true);
        if let Some(running) = &mut self.running {
            let up = running.is_up();
            running.seen |= up;
            if up || (!running.seen && running.since.elapsed() < STARTING) {
                return;
            }
        }
        // None yet, or somebody ended it.
        self.running = None;
        self.started += 1;
        let (pid, n) = (std::process::id(), self.started);
        // Made before the guard starts: it looks for them.
        let (Some(end), Some(windows)) = (new_event(pid, n, "end"), new_event(pid, n, "windows")) else { return };
        self.running = Some(Running { pid, n, end, windows, since: Instant::now(), seen: false });
        self.set(part, true);
        if let Err(error) = start(pid, n) {
            eprintln!("[NOVA] no guard for the taskbar, the windows and the pointer: {error}");
            self.running = None;
        }
    }

    fn done(&mut self, part: Part) {
        self.set(part, false);
        if !self.taskbar && !self.windows && !self.pointer {
            if let Some(running) = self.running.take() {
                // SAFETY: an open event of this process.
                let _ = unsafe { SetEvent(raw(&running.end)) };
            }
        }
    }
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());

/// NOVA is about to change `part` of Windows: from now on somebody has to give it back.
pub fn need(part: Part) {
    KEEPER.lock().unwrap_or_else(|p| p.into_inner()).need(part, &|pid, n| start(&[super::GUARD_FLAG.into(), pid.to_string(), n.to_string()]));
}

/// `part` is as it was. With nothing left to look after, the guard goes.
pub fn done(part: Part) {
    KEEPER.lock().unwrap_or_else(|p| p.into_inner()).done(part);
}

/// NOVA once more, with these words, on its own: no window, no input or output of this one, and
/// not in the folder it was installed to (that must be free to go).
fn start(words: &[String]) -> io::Result<()> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(words);
    detached(&mut command)
}

fn detached(command: &mut std::process::Command) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(windows) = std::env::var_os("SystemRoot") {
        command.current_dir(windows);
    }
    // Whoever started NOVA may have put it in a job that ends everything in it together; not
    // every job lets go.
    command.creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB).spawn().or_else(|_| command.creation_flags(CREATE_NO_WINDOW).spawn()).map(drop)
}

/// `nova.exe --dock-guard <pid> <n> [watch]`.
pub fn main(pid: u32) {
    let words: Vec<String> = std::env::args().skip_while(|word| word != super::GUARD_FLAG).skip(2).collect();
    let Some(n) = words.first().and_then(|n| n.parse::<u32>().ok()) else { return };
    if words.get(1).is_some_and(|word| word == WATCH) {
        watch(pid, n, |windows| {
            // First what takes no waiting: a NOVA that starts anew dresses them again.
            crate::control::pointer::give_back();
            if windows {
                crate::windows_look::windows::left_behind();
            }
            super::taskbar::left_by(pid);
        });
    } else if let Err(error) = start(&[super::GUARD_FLAG.into(), pid.to_string(), n.to_string(), WATCH.into()]) {
        eprintln!("[NOVA] the guard didn't start: {error}");
    }
}

/// Sleeps until NOVA `pid` is gone, then runs `give_back` (were windows dressed?); or until NOVA
/// says that there is nothing to give back.
fn watch(pid: u32, n: u32, give_back: impl FnOnce(bool)) {
    // SAFETY: valid names; every handle is owned and open while it is waited for.
    unsafe {
        let Some(_alive) = owned(CreateMutexW(None, false, &name(pid, n, "alive"))).filter(|_| GetLastError() != ERROR_ALREADY_EXISTS) else { return };
        let nova = nova(pid);
        let open = |what| owned(OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &name(pid, n, what)));
        let (end, windows) = (open("end"), open("windows"));
        match (&nova, &end) {
            // It went before this one was up. Whether windows were dressed can't be told: those
            // that are say so themselves.
            (None, _) => {}
            (Some(nova), Some(end)) => {
                // In this order: a NOVA that said "go" and ended at once has given everything back.
                if WaitForMultipleObjects(&[raw(end), raw(nova)], false, INFINITE).0 != WAIT_OBJECT_0.0 + 1 {
                    return;
                }
            }
            // NOVA is there and has taken its word back already.
            (Some(nova), None) => {
                if !is_set(nova) {
                    return;
                }
            }
        }
        give_back(windows.as_ref().is_none_or(is_set));
    }
}

/// The NOVA with this number, if it still runs: another program may have got the number since.
fn nova(pid: u32) -> Option<OwnedHandle> {
    use windows::core::PWSTR;
    // SAFETY: the handle is owned; the buffer is passed with its length.
    unsafe {
        let process = owned(OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid))?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).ok()?;
        let its = String::from_utf16_lossy(&buffer[..len as usize]);
        let same = std::env::current_exe().is_ok_and(|mine| mine.to_string_lossy().eq_ignore_ascii_case(&its));
        (same && !is_set(&process)).then_some(process)
    }
}

/// The real thing, with processes of this test alone: one plays NOVA, and its guard writes into a
/// file instead of touching Windows.
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};

    const ROLE: &str = "NOVA_TEST_GUARD";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn this_test(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["dock::guard::tests::the_other_processes", "--exact", "--nocapture", "--test-threads=1"]).env(ROLE, role);
        command
    }

    #[test]
    fn the_other_processes() {
        let Ok(role) = std::env::var(ROLE) else { return };
        let words: Vec<&str> = role.split('|').collect();
        let number = |at: usize| words[at].parse::<u32>().unwrap();
        match words[0] {
            // Starts the guard and ends, as `main` does.
            "start" => detached(&mut this_test(&role.replacen("start", "watch", 1))).unwrap(),
            "watch" => {
                std::fs::write(format!("{}.{}", words[3], words[2]), std::process::id().to_string()).unwrap();
                watch(number(1), number(2), |windows| std::fs::write(words[3], format!("windows {windows}")).unwrap());
            }
            "nova" => {
                let mut keeper = Keeper::new();
                let start = |pid: u32, n: u32| detached(&mut this_test(&format!("start|{pid}|{n}|{}", words[1])));
                for line in std::io::stdin().lock().lines() {
                    match line.unwrap().as_str() {
                        "need taskbar" => keeper.need(Part::Taskbar, &start),
                        "need windows" => keeper.need(Part::Windows, &start),
                        "done taskbar" => keeper.done(Part::Taskbar),
                        "done windows" => keeper.done(Part::Windows),
                        _ => return,
                    }
                    println!("\nstarted {}", keeper.started);
                }
            }
            _ => unreachable!(),
        }
    }

    struct Nova {
        process: Child,
        answers: BufReader<std::process::ChildStdout>,
        file: PathBuf,
    }

    impl Nova {
        fn new(label: &str) -> Nova {
            let file = std::env::temp_dir().join(format!("nova-guard-{label}-{}", std::process::id()));
            let _ = std::fs::remove_file(&file);
            let mut process = this_test(&format!("nova|{}", file.display())).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
            let answers = BufReader::new(process.stdout.take().unwrap());
            Nova { process, answers, file }
        }

        /// How many guards it has started so far.
        fn tell(&mut self, what: &str) -> u32 {
            writeln!(self.process.stdin.as_mut().unwrap(), "{what}").unwrap();
            loop {
                let mut line = String::new();
                assert!(self.answers.read_line(&mut line).unwrap() > 0, "it ended");
                if let Some(count) = line.strip_prefix("started ") {
                    return count.trim().parse().unwrap();
                }
            }
        }

        fn guard_lives(&self, n: u32) -> bool {
            owned(unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name(self.process.id(), n, "alive")) }).is_some()
        }

        fn said(&self) -> Option<String> {
            std::fs::read_to_string(&self.file).ok().filter(|text| !text.is_empty())
        }
    }

    impl Drop for Nova {
        fn drop(&mut self) {
            let _ = self.process.kill();
            let _ = self.process.wait();
            let _ = std::fs::remove_file(&self.file);
            for n in 1..5 {
                let _ = std::fs::remove_file(format!("{}.{n}", self.file.display()));
            }
        }
    }

    fn soon(what: &str, is: impl Fn() -> bool) {
        let started = Instant::now();
        while !is() {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Ends a process and everything it started, as Task Manager's "End process tree" does.
    fn end_tree(pid: u32) {
        let done = Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status().unwrap();
        assert!(done.success());
    }

    fn pid_in(file: &Path, n: u32) -> u32 {
        std::fs::read_to_string(format!("{}.{n}", file.display())).unwrap().parse().unwrap()
    }

    #[test]
    fn outlives_nova_and_everything_nova_started() {
        let mut nova = Nova::new("crash");
        assert_eq!(nova.tell("need taskbar"), 1);
        assert_eq!(nova.tell("need windows"), 1, "one guard for both");
        soon("the guard is up", || nova.guard_lives(1));
        assert_eq!(nova.tell("need taskbar"), 1, "and still one");
        assert_eq!(nova.said(), None);
        end_tree(nova.process.id());
        soon("it gives back what NOVA left", || nova.said().as_deref() == Some("windows true"));
        soon("and goes", || !nova.guard_lives(1));
    }

    #[test]
    fn goes_without_a_word_when_everything_is_back() {
        let mut nova = Nova::new("clean");
        nova.tell("need windows");
        nova.tell("need taskbar");
        soon("the guard is up", || nova.guard_lives(1));
        nova.tell("done windows");
        std::thread::sleep(Duration::from_millis(100));
        assert!(nova.guard_lives(1), "the taskbar is still away");
        nova.tell("done taskbar");
        soon("the guard goes", || !nova.guard_lives(1));
        // Needed again, and NOVA says so and ends before it is up: nothing to do either.
        assert_eq!(nova.tell("need taskbar"), 2);
        nova.tell("done taskbar");
        nova.tell("need taskbar");
        soon("the third guard is up", || nova.guard_lives(3));
        nova.process.kill().unwrap();
        soon("only the taskbar this time", || nova.said().as_deref() == Some("windows false"));
    }

    #[test]
    fn a_guard_somebody_ended_is_replaced() {
        let mut nova = Nova::new("gone");
        nova.tell("need taskbar");
        soon("the guard is up", || nova.guard_lives(1));
        assert_eq!(nova.tell("need taskbar"), 1);
        end_tree(pid_in(&nova.file, 1));
        soon("it is gone", || !nova.guard_lives(1));
        assert_eq!(nova.tell("need taskbar"), 2);
        soon("the next one is up", || nova.guard_lives(2));
        nova.tell("done taskbar");
        soon("and goes", || !nova.guard_lives(2));
        assert_eq!(nova.said(), None);
    }

    #[test]
    fn is_not_fooled_by_another_program_with_that_number() {
        // This very process is no "nova" of another file's name: a number of something else.
        assert!(nova(std::process::id()).is_some());
        assert!(nova(4).is_none(), "Windows itself");
        assert!(nova(u32::MAX - 1).is_none());
    }
}
