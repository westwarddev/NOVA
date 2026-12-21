use std::cell::RefCell;

use super::*;

/// Windows that only exist here: writes down what it is told.
#[derive(Default)]
struct Pretend {
    heard: RefCell<Vec<String>>,
    fails: bool,
}

impl Windows for Pretend {
    fn dress(&self, look: &Look, accent: wear::Rgb) -> CommandResult<()> {
        self.heard.borrow_mut().push(format!("dress {:?} {:?} {accent:02x?}", look.border, look.corners));
        if self.fails { Err("nein".into()) } else { Ok(()) }
    }
    fn undress(&self) -> CommandResult<()> {
        self.heard.borrow_mut().push("undress".into());
        if self.fails { Err("nein".into()) } else { Ok(()) }
    }
}

fn notes(db: &Database) -> Vec<String> {
    originals(db, NOTES).unwrap().into_iter().map(|(id, _)| id).collect()
}

const BOTH: fn() -> Look = || Look { on: true, corners: Corners::Round, except: vec!["winword".into()], ..Look::default() };

#[test]
fn nothing_happens_to_windows_before_the_switch_is_on() {
    let db = Database::in_memory_for_tests();
    let windows = Pretend::default();
    begin(&db, &windows).unwrap();
    end(&db, &windows).unwrap();
    assert!(windows.heard.take().is_empty(), "never switched on: nothing is even looked at");
    change(&db, &windows, &Look { on: false, ..BOTH() }).unwrap();
    assert_eq!(windows.heard.take(), ["undress"]);
    assert_eq!(saved(&db).corners, Corners::Round, "chosen all the same");
    assert!(notes(&db).is_empty());
}

#[test]
fn notes_what_windows_wear_and_forgets_it_when_it_is_off() {
    let db = Database::in_memory_for_tests();
    let windows = Pretend::default();
    db.with(|c| storage::kv_set(c, SETTINGS, r##"{"state":{"accent":{"kind":"custom","color":"#ff7eb3"}}}"##)).unwrap();
    change(&db, &windows, &BOTH()).unwrap();
    assert_eq!(windows.heard.take(), ["dress Accent Round [ff, 7e, b3]"]);
    assert_eq!(notes(&db), ["windows.border", "windows.corners"]);
    change(&db, &windows, &Look { corners: Corners::Windows, title_bar: TitleBar::Dark, ..BOTH() }).unwrap();
    assert_eq!(notes(&db), ["windows.border", "windows.titleBar"]);
    // On, but everything as Windows does it: no engine needed.
    windows.heard.take();
    change(&db, &windows, &Look { border: Border::Windows, corners: Corners::Windows, ..BOTH() }).unwrap();
    assert_eq!(windows.heard.take(), ["undress"]);
    assert!(notes(&db).is_empty());
}

#[test]
fn quitting_takes_it_off_and_the_next_start_puts_it_on() {
    let db = Database::in_memory_for_tests();
    let windows = Pretend::default();
    change(&db, &windows, &BOTH()).unwrap();
    windows.heard.take();
    end(&db, &windows).unwrap();
    assert_eq!(windows.heard.take(), ["undress"]);
    assert!(notes(&db).is_empty());
    assert!(saved(&db).on);
    begin(&db, &windows).unwrap();
    assert_eq!(windows.heard.take().len(), 1);
    assert_eq!(notes(&db).len(), 2);
}

#[test]
fn after_a_crash_a_start_with_the_look_off_cleans_up_once() {
    let db = Database::in_memory_for_tests();
    let windows = Pretend::default();
    // Dressed, then NOVA was gone; meanwhile the look was switched off elsewhere.
    remember(&db, "windows.border", serde_json::Value::Null).unwrap();
    save(&db, &Look::default()).unwrap();
    begin(&db, &windows).unwrap();
    begin(&db, &windows).unwrap();
    assert_eq!(windows.heard.take(), ["undress"]);
    assert!(notes(&db).is_empty());
}

#[test]
fn the_note_stays_while_windows_could_not_be_undressed() {
    let db = Database::in_memory_for_tests();
    change(&db, &Pretend::default(), &BOTH()).unwrap();
    let stuck = Pretend { fails: true, ..Default::default() };
    assert!(put_back(&db, &stuck).is_err());
    assert_eq!(notes(&db).len(), 2);
    assert!(!saved(&db).on);
    put_back(&db, &Pretend::default()).unwrap();
    assert!(notes(&db).is_empty());
    assert_eq!(saved(&db), Look { except: vec!["winword".into()], ..Look::default() }, "the exceptions stay the user's");
}

#[test]
fn refuses_what_the_page_cannot_have_sent() {
    let known = ["winword".to_string()];
    let look = Look { border_color: "#FF7EB3".into(), except: vec!["winword".into(), "winword".into()], ..Look::default() }.checked(&known).unwrap();
    assert_eq!((look.border_color.as_str(), look.except.len()), ("#ff7eb3", 1));
    assert!(Look { border_color: "red".into(), ..Look::default() }.checked(&known).is_err());
    assert!(Look { title_color: "#12345".into(), ..Look::default() }.checked(&known).is_err());
    assert!(Look { except: vec![r"c:\x\evil".into()], ..Look::default() }.checked(&known).is_err());
    assert!(serde_json::from_str::<Look>(r#"{"border":"gradient"}"#).is_err());
    // An older or damaged note: the page starts from scratch, no window changes.
    assert!(!serde_json::from_str::<Look>("{}").unwrap().on);
}

#[test]
fn names_programs_that_have_no_name() {
    assert_eq!(plain_name("winword"), "Winword");
    assert_eq!(plain_name(""), "");
}

/// The real thing, on windows nobody ever sees: a second process of this test makes them hidden,
/// and the engine hears only events of that process that mean nothing to anyone else. No window
/// of the user is looked at, let alone changed.
#[cfg(windows)]
mod unseen {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWINDOWATTRIBUTE};
    use windows::Win32::UI::Accessibility::NotifyWinEvent;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, IsWindowVisible, SetWindowPos, OBJID_WINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, WS_OVERLAPPEDWINDOW};

    use super::super::engine::{Desk, Desktop, Engine};
    use super::super::rules::Facts;
    use super::super::{hand, wear, Corners, Look, Others, TitleBar};

    const ROLE: &str = "NOVA_TEST_UNSEEN_WINDOWS";
    /// Events set aside for a program's own use (EVENT_OEM_DEFINED_START and on).
    const FRONT: u32 = 0x0101;
    const SHOWN: u32 = 0x0102;
    const WOKE: u32 = 0x0103;
    const MOVED: u32 = 0x0104;

    fn handle(window: isize) -> HWND {
        HWND(window as *mut core::ffi::c_void)
    }

    fn get(window: isize, what: DWMWINDOWATTRIBUTE) -> u32 {
        let mut value = 0u32;
        unsafe { DwmGetWindowAttribute(handle(window), what, (&raw mut value).cast(), 4) }.unwrap();
        value
    }

    fn corners(window: isize) -> u32 {
        get(window, DWMWA_WINDOW_CORNER_PREFERENCE)
    }

    fn dark(window: isize) -> u32 {
        get(window, DWMWA_USE_IMMERSIVE_DARK_MODE)
    }

    /// The other process: makes hidden windows and does as it is told, one line at a time.
    #[test]
    fn the_other_process() {
        if std::env::var_os(ROLE).is_none() {
            return;
        }
        let windows: Vec<isize> = (0..3).map(|_| unsafe { CreateWindowExW(Default::default(), w!("STATIC"), w!("NOVA Test"), WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, None, None, None, None) }.unwrap().0 as isize).collect();
        let mut out = std::io::stdout();
        writeln!(out, "\nwindows {} {} {}", windows[0], windows[1], windows[2]).unwrap();
        out.flush().unwrap();
        for line in std::io::stdin().lock().lines() {
            let line = line.unwrap();
            let parts: Vec<isize> = line.split(' ').skip(1).map(|n| n.parse().unwrap()).collect();
            let window = handle(parts[0]);
            unsafe {
                match line.split(' ').next() {
                    Some("say") => (0..parts[2]).for_each(|_| NotifyWinEvent(parts[1] as u32, window, OBJID_WINDOW.0, 0)),
                    Some("size") => SetWindowPos(window, None, 0, 0, parts[1] as i32, parts[2] as i32, SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER).unwrap(),
                    Some("corners") => {
                        let value = parts[1] as u32;
                        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const value).cast(), 4).unwrap();
                    }
                    _ => break,
                }
            }
            assert!(!unsafe { IsWindowVisible(window) }.as_bool());
            writeln!(out, "done").unwrap();
            out.flush().unwrap();
        }
        for window in windows {
            let _ = unsafe { DestroyWindow(handle(window)) };
        }
    }

    struct Other {
        process: Child,
        line: Option<ChildStdin>,
        answers: BufReader<std::process::ChildStdout>,
        windows: [isize; 3],
    }

    impl Other {
        fn start() -> Other {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut process = Command::new(std::env::current_exe().unwrap())
                .args(["windows_look::windows::tests::unseen::the_other_process", "--exact", "--nocapture", "--test-threads=1"])
                .env(ROLE, "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap();
            let mut answers = BufReader::new(process.stdout.take().unwrap());
            let windows = loop {
                let mut line = String::new();
                assert!(answers.read_line(&mut line).unwrap() > 0, "the other process ended");
                if let Some(list) = line.strip_prefix("windows ") {
                    let list: Vec<isize> = list.split_whitespace().map(|n| n.parse().unwrap()).collect();
                    break [list[0], list[1], list[2]];
                }
            };
            Other { line: process.stdin.take(), process, answers, windows }
        }

        fn tell(&mut self, what: &str) {
            writeln!(self.line.as_mut().unwrap(), "{what}").unwrap();
            let mut answer = String::new();
            self.answers.read_line(&mut answer).unwrap();
            assert_eq!(answer.trim(), "done");
        }

        fn say(&mut self, window: isize, event: u32) {
            self.tell(&format!("say {window} {event} 1"));
        }
    }

    impl Drop for Other {
        fn drop(&mut self) {
            drop(self.line.take());
            let _ = self.process.wait();
        }
    }

    /// A desk with nothing on it but those windows.
    #[derive(Clone)]
    struct Unseen {
        process: u32,
        windows: Arc<Mutex<Vec<(isize, Facts)>>>,
        front: Arc<AtomicIsize>,
    }

    impl Desk for Unseen {
        fn all(&self) -> Vec<isize> {
            self.windows.lock().unwrap().iter().map(|(window, _)| *window).collect()
        }
        fn front(&self) -> isize {
            self.front.load(Ordering::SeqCst)
        }
        fn facts(&self, window: isize) -> Option<Facts> {
            let facts = self.windows.lock().unwrap().iter().find(|(id, _)| *id == window).map(|(_, facts)| facts.clone())?;
            Some(Facts { fullscreen: facts.fullscreen || hand::place(window)?.1, ..facts })
        }
        fn events(&self) -> [u32; 4] {
            [FRONT, SHOWN, WOKE, MOVED]
        }
        fn process(&self) -> u32 {
            self.process
        }
    }

    fn plain(program: &str) -> Facts {
        Facts { class: "Test".into(), program: program.into(), path: format!(r"c:\test\{program}.exe"), fullscreen: false, elevated: false, title_bar: Some(true) }
    }

    fn soon(what: &str, is: impl Fn() -> bool) {
        let started = Instant::now();
        while !is() {
            assert!(started.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn look() -> Look {
        Look { on: true, corners: Corners::Square, others: Others::Quiet, title_bar: TitleBar::Dark, ..Look::default() }
    }

    const ACCENT: wear::Rgb = [0x8f, 0xb6, 0xff];

    #[test]
    fn puts_on_and_takes_off_another_programs_window_exactly() {
        let mut other = Other::start();
        let [window, own_corners, untouched] = other.windows;
        // This one chose its corners itself, before NOVA came.
        other.tell(&format!("corners {own_corners} 3"));
        let wear = wear::Wear::of(&look(), ACCENT, true);
        for window in [window, own_corners] {
            assert!(!hand::wears(window));
            hand::put_on(window, &wear);
            assert!(hand::wears(window) && hand::wears_title(window));
            assert_eq!((corners(window), dark(window)), (1, 1));
            // Again, as at every change of focus: the first original is kept.
            hand::put_on(window, &wear::Wear::of(&look(), ACCENT, false));
        }
        hand::take_off(window);
        hand::take_off(own_corners);
        assert_eq!((corners(window), dark(window), hand::wears(window)), (0, 0, false));
        assert_eq!((corners(own_corners), dark(own_corners), hand::wears(own_corners)), (3, 0, false));
        // What the program changes while it wears NOVA's look is its new wish.
        hand::put_on(window, &wear);
        other.tell(&format!("corners {window} 2"));
        hand::put_on(window, &wear);
        assert_eq!(corners(window), 1);
        hand::take_off(window);
        assert_eq!(corners(window), 2);
        // Only the corners: nothing else is noted or touched.
        hand::put_on(untouched, &wear::Wear::of(&Look { border: super::Border::Windows, others: Others::Windows, title_bar: TitleBar::Windows, ..look() }, ACCENT, true));
        assert_eq!((corners(untouched), dark(untouched), hand::wears_title(untouched)), (1, 0, false));
        hand::take_off(untouched);
        assert!(!hand::wears(untouched));
        assert!(!unsafe { IsWindowVisible(handle(window)) }.as_bool());
        // A window that is gone: nothing happens.
        drop(other);
        hand::put_on(window, &wear);
        assert!(!hand::wears(window));
    }

    #[test]
    fn follows_windows_as_they_come_and_go() {
        let mut other = Other::start();
        let [first, game, late] = other.windows;
        let game_facts = Facts { class: "UnityWndClass".into(), ..plain("mygame") };
        let desk = Unseen { process: other.process.id(), windows: Arc::new(Mutex::new(vec![(first, plain("editor")), (game, game_facts)])), front: Arc::new(AtomicIsize::new(first)) };
        let engine = Engine::new();
        engine.dress(desk.clone(), look(), ACCENT).unwrap();
        assert!(engine.is_on());
        assert!(hand::wears(first) && !hand::wears(game) && !hand::wears(late));

        // A window appears.
        desk.windows.lock().unwrap().push((late, plain("mail")));
        other.say(late, SHOWN);
        soon("a new window is dressed", || hand::wears(late));
        assert_eq!(corners(late), 1);

        // It comes to the front, and its program sets its own corners right then: a moment later NOVA's are back.
        desk.front.store(late, Ordering::SeqCst);
        other.say(late, FRONT);
        other.tell(&format!("corners {late} 2"));
        soon("looks again after a change of focus", || corners(late) == 1);

        // It goes fullscreen and back.
        other.tell(&format!("size {late} 20000 20000"));
        other.say(late, MOVED);
        soon("fullscreen: off", || !hand::wears(late));
        assert_eq!(corners(late), 2);
        other.tell(&format!("size {late} 400 300"));
        other.say(late, MOVED);
        soon("small again: on", || hand::wears(late));

        // The game in front: untouched, and nobody else is.
        desk.front.store(game, Ordering::SeqCst);
        other.say(game, FRONT);
        other.say(game, SHOWN);
        std::thread::sleep(Duration::from_millis(350));
        assert!(!hand::wears(game) && hand::wears(first) && hand::wears(late));

        // An exception, while it is on.
        engine.dress(desk.clone(), Look { except: vec!["mail".into()], corners: Corners::Windows, ..look() }, ACCENT).unwrap();
        assert!(!hand::wears(late));
        assert_eq!((corners(late), corners(first), dark(first)), (2, 0, 1));

        engine.stop().unwrap();
        assert!(!engine.is_on());
        assert!(other.windows.iter().all(|window| !hand::wears(*window)));
        assert_eq!((corners(first), dark(first)), (0, 0));
        // Off: nobody listens any more.
        other.say(first, SHOWN);
        std::thread::sleep(Duration::from_millis(60));
        assert!(!hand::wears(first));
    }

    /// Says what an event costs: `cargo test --lib unseen::costs -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn costs() {
        let mut other = Other::start();
        let [window, second, _] = other.windows;
        let desk = Unseen { process: other.process.id(), windows: Arc::new(Mutex::new(vec![(window, plain("editor")), (second, plain("mail"))])), front: Arc::new(AtomicIsize::new(window)) };
        let engine = Engine::new();
        engine.dress(desk, look(), ACCENT).unwrap();
        for (name, event) in [("a window appears", SHOWN), ("another one is in front", FRONT), ("it moves", MOVED)] {
            let before = own_time();
            other.tell(&format!("say {window} {event} 5000"));
            std::thread::sleep(Duration::from_millis(1500));
            println!("{name}: {:.1} µs", (own_time() - before).as_secs_f64() * 1e6 / 5000.0);
        }
        let before = own_time();
        std::thread::sleep(Duration::from_secs(5));
        println!("nothing happens for 5 s: {:.3} ms", (own_time() - before).as_secs_f64() * 1e3);
        engine.stop().unwrap();
    }

    /// Processor time this process used (the waiting test thread uses none).
    fn own_time() -> Duration {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut times = [FILETIME::default(); 4];
        let [made, gone, kernel, user] = &mut times;
        unsafe { GetProcessTimes(GetCurrentProcess(), made, gone, kernel, user) }.unwrap();
        let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
    }

    /// Looks, read only, at the windows open on this PC and says whom NOVA would dress. Nothing is
    /// changed and no title is read: `cargo test --lib unseen::who -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads this PC's open windows"]
    fn who_would_be_dressed() {
        let started = Instant::now();
        let windows = hand::all();
        let found: Vec<Facts> = windows.iter().filter_map(|window| hand::facts(*window)).map(|(facts, _)| facts).collect();
        println!("{} windows, {} of programs, looked at in {:.2} ms", windows.len(), found.len(), started.elapsed().as_secs_f64() * 1e3);
        for facts in found {
            println!("{:<28} {:<34} title bar {:<12} {:?}", facts.program, facts.class, format!("{:?}", facts.title_bar), super::super::rules::judge(&facts, &[]));
        }
    }

    /// The real desktop, only watched: every window passes for a fullscreen one, so none is dressed.
    struct Watched(Arc<AtomicIsize>);

    impl Desk for Watched {
        fn all(&self) -> Vec<isize> {
            Desktop.all()
        }
        fn front(&self) -> isize {
            Desktop.front()
        }
        fn facts(&self, window: isize) -> Option<Facts> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Desktop.facts(window).map(|facts| Facts { fullscreen: true, ..facts })
        }
        fn events(&self) -> [u32; 4] {
            Desktop.events()
        }
        fn process(&self) -> u32 {
            0
        }
    }

    /// What listening costs while someone works on this PC, for a minute. Changes nothing:
    /// `cargo test --lib unseen::a_minute -- --ignored --nocapture`.
    #[test]
    #[ignore = "listens to this PC's windows for a minute"]
    fn a_minute_of_listening() {
        let looked = Arc::new(AtomicIsize::new(0));
        let engine = Engine::new();
        let before = own_time();
        engine.dress(Watched(looked.clone()), look(), ACCENT).unwrap();
        println!("start: {:.2} ms, {} windows looked at", (own_time() - before).as_secs_f64() * 1e3, looked.swap(0, Ordering::SeqCst));
        let before = own_time();
        std::thread::sleep(Duration::from_secs(60));
        let used = (own_time() - before).as_secs_f64();
        println!("60 s: {:.2} ms of processor time ({:.4} % of one core), {} windows looked at", used * 1e3, used / 60.0 * 100.0, looked.load(Ordering::SeqCst));
        assert!(hand::all().iter().all(|window| !hand::wears(*window)));
        engine.stop().unwrap();
    }
}
