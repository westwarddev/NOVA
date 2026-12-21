//! Keeps the look on while windows come, go and change places. Windows says when that happens
//! (WinEvent hooks, WINEVENT_OUTOFCONTEXT: nothing of NOVA is loaded into other programs); in
//! between this thread sleeps. There is no polling.
//!
//! - A window comes to the front: it and the one before it change clothes. A moment later both
//!   are looked at once more, since some programs (Explorer, Electron apps) colour themselves
//!   when they get the focus, and Windows sometimes names the window in front too early.
//! - A window appears, or wakes up: it is dressed.
//! - The window in front changes its size: when it went fullscreen its clothes come off, and
//!   back on afterwards. Only the program in front is listened to for this, as every moving
//!   window and blinking caret reports here.
//! - Windows' window manager started anew: everyone is dressed again.
//! - Windows ends the session: everything off, NOVA may not get to say goodbye.
//!
//! The thread lives only while the look is on. Its window is never shown: it receives orders
//! and hears what Windows says to every window.

use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, MSG, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_DWMCOMPOSITIONCHANGED, WM_ENDSESSION, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::rules::{self, Facts, Why};
use super::wear::{Rgb, Wear};
use super::{hand, Look};

/// An order lies in the channel.
const ORDERS: u32 = WM_APP + 1;
/// How long after a change of focus both windows are looked at again (ms).
const AGAIN_MS: u32 = 250;
/// How long NOVA waits for the thread to do as told (it needs a few ms).
const PATIENCE: Duration = Duration::from_secs(3);

/// What the engine hears and sees. The tests bring a desk of their own with windows nobody sees.
pub trait Desk: Send {
    fn all(&self) -> Vec<isize>;
    fn front(&self) -> isize;
    fn facts(&self, window: isize) -> Option<Facts>;
    /// Windows' numbers for: came to the front, appeared, woke up, moved.
    fn events(&self) -> [u32; 4];
    /// Only events of this process (0: of all).
    fn process(&self) -> u32;
}

/// The real desktop.
pub struct Desktop;

impl Desk for Desktop {
    fn all(&self) -> Vec<isize> {
        hand::all()
    }
    fn front(&self) -> isize {
        // SAFETY: a plain query.
        hand::root(unsafe { GetForegroundWindow() }.0 as isize)
    }
    fn facts(&self, window: isize) -> Option<Facts> {
        hand::facts(window).map(|(facts, _)| facts)
    }
    fn events(&self) -> [u32; 4] {
        [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_LOCATIONCHANGE]
    }
    fn process(&self) -> u32 {
        0
    }
}

enum Order {
    Dress(Box<Look>, Rgb),
    Accent(Rgb),
    Stop,
}

struct Running {
    /// The engine's own window, where orders are announced.
    window: isize,
    orders: Sender<(Order, Sender<()>)>,
    /// Closed when the thread is gone.
    gone: Receiver<()>,
}

/// One engine (the tests have more, each with a desk of its own).
pub struct Engine(Mutex<Option<Running>>);

impl Engine {
    pub const fn new() -> Self {
        Engine(Mutex::new(None))
    }

    pub fn is_on(&self) -> bool {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).is_some()
    }

    /// Every window wears this look from now on; returns when they do.
    pub fn dress(&self, desk: impl Desk + 'static, look: Look, accent: Rgb) -> Result<(), String> {
        let mut engine = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if engine.is_none() {
            let (orders, inbox) = channel();
            let (ready, started) = channel();
            let (alive, gone) = channel();
            std::thread::Builder::new()
                .name("nova-windows".into())
                .spawn(move || {
                    run(Box::new(desk), inbox, &ready);
                    drop(alive);
                })
                .map_err(|e| e.to_string())?;
            let window = started.recv_timeout(PATIENCE).map_err(|_| "Windows hat NOVA nicht zuhören lassen.".to_string())?;
            *engine = Some(Running { window, orders, gone });
        }
        order(engine.as_ref(), Order::Dress(Box::new(look), accent))
    }

    /// Everything off and the thread gone; returns when it is done.
    pub fn stop(&self) -> Result<(), String> {
        let mut engine = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if engine.is_none() {
            return Ok(());
        }
        let done = order(engine.as_ref(), Order::Stop);
        if let Some(running) = engine.take() {
            // Ends with an error: nothing is ever sent, the thread just lets go.
            let _ = running.gone.recv_timeout(PATIENCE);
        }
        done
    }

    /// The same look in this accent; doesn't wait.
    pub fn recolour(&self, accent: Rgb) {
        if let Some(running) = self.0.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            let (done, _) = channel();
            tell(running, Order::Accent(accent), done);
        }
    }
}

fn tell(running: &Running, order: Order, done: Sender<()>) {
    if running.orders.send((order, done)).is_ok() {
        // SAFETY: posts to the engine's own window; a dead one just fails.
        let _ = unsafe { PostMessageW(Some(HWND(running.window as *mut core::ffi::c_void)), ORDERS, WPARAM(0), LPARAM(0)) };
    }
}

fn order(running: Option<&Running>, order: Order) -> Result<(), String> {
    let Some(running) = running else { return Ok(()) };
    let (done, finished) = channel();
    tell(running, order, done);
    finished.recv_timeout(PATIENCE).map_err(|_| "Windows hat dafür zu lange gebraucht.".into())
}

struct Tailor {
    desk: Box<dyn Desk>,
    orders: Receiver<(Order, Sender<()>)>,
    look: Look,
    accent: Rgb,
    /// The engine's own window.
    window: HWND,
    front: isize,
    before: isize,
    /// Listens to the program in front: the hook, and the size the window had last.
    size: Option<HWINEVENTHOOK>,
    extent: (i32, i32),
}

thread_local! {
    /// The hooks' callback gets no pointer of NOVA's; it always runs on the engine's thread.
    static TAILOR: RefCell<Option<Tailor>> = const { RefCell::new(None) };
}

fn with_tailor<T>(work: impl FnOnce(&mut Tailor) -> T) -> Option<T> {
    // Never twice at once: a call into Windows may let the next event through.
    TAILOR.with(|tailor| tailor.try_borrow_mut().ok().and_then(|mut tailor| tailor.as_mut().map(work)))
}

impl Tailor {
    /// Puts the look on one window, or off when it isn't (or no longer) one to dress. A window that
    /// isn't on the screen now is dressed when it appears. Err(None): no program's window at all.
    fn dress(&self, window: isize) -> Result<(), Option<Why>> {
        let facts = self.desk.facts(window);
        let verdict = facts.as_ref().map_or(Err(None), |facts| rules::judge(facts, &self.look.except).map_err(Some));
        let Some(facts) = facts.filter(|_| verdict.is_ok()) else {
            hand::take_off(window);
            return verdict;
        };
        let mut wear = Wear::of(&self.look, self.accent, window == self.front);
        // Minimized, the measures say nothing: the title bar stays as it is.
        if !facts.title_bar.unwrap_or_else(|| hand::wears_title(window)) {
            wear.title = None;
        }
        hand::put_on(window, &wear);
        Ok(())
    }

    fn dress_all(&self) {
        for window in self.desk.all() {
            let _ = self.dress(window);
        }
    }

    /// Another window is in front.
    fn turn(&mut self, window: isize) {
        if window != self.front {
            self.before = self.front;
            self.front = window;
            if self.before != 0 {
                let _ = self.dress(self.before);
            }
        }
        let verdict = if self.front == 0 { Err(None) } else { self.dress(self.front) };
        // A game isn't even listened to; a film in fullscreen is, until it is small again.
        self.follow(matches!(verdict, Ok(()) | Err(Some(Why::Fullscreen))));
    }

    /// Listens for changes of the size of the window in front, and only there.
    fn follow(&mut self, worth_it: bool) {
        if let Some(hook) = self.size.take() {
            // SAFETY: NOVA's own hook, on the thread that set it.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        let Some((area, _)) = hand::place(self.front).filter(|_| worth_it) else { return };
        self.extent = (area.2 - area.0, area.3 - area.1);
        let mut pid = 0u32;
        let moved = self.desk.events()[3];
        // SAFETY: a plain query, and a hook with a plain callback for one thread's events.
        unsafe {
            let thread = GetWindowThreadProcessId(HWND(self.front as *mut core::ffi::c_void), Some(&mut pid));
            if thread != 0 {
                self.size = Some(SetWinEventHook(moved, moved, None, Some(on_event), pid, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)).filter(|hook| !hook.is_invalid());
            }
        }
    }

    /// The window in front moved or changed its size.
    fn moved(&mut self) {
        let Some((area, fullscreen)) = hand::place(self.front) else { return };
        let extent = (area.2 - area.0, area.3 - area.1);
        if extent == self.extent {
            return;
        }
        self.extent = extent;
        if fullscreen == hand::wears(self.front) {
            let _ = self.dress(self.front);
        }
    }

    fn hear(&mut self, event: u32, window: isize) {
        let [front, shown, woke, moved] = self.desk.events();
        if event == front {
            self.turn(hand::root(window));
            // SAFETY: a timer of NOVA's own window; a running one starts over.
            unsafe { SetTimer(Some(self.window), 1, AGAIN_MS, None) };
        } else if (event == shown || event == woke) && hand::root(window) == window {
            let _ = self.dress(window);
        } else if event == moved && window == self.front {
            self.moved();
        }
    }

    /// A moment after a change of focus: who is in front now, and do both still wear it?
    fn again(&mut self) {
        let front = self.desk.front();
        if front != self.front {
            self.turn(front);
        } else {
            for window in [self.before, self.front] {
                if window != 0 {
                    let _ = self.dress(window);
                }
            }
        }
    }

    /// Does what lies in the channel. True: that was the end.
    fn obey(&mut self) -> bool {
        while let Ok((order, done)) = self.orders.try_recv() {
            match order {
                Order::Dress(look, accent) => {
                    self.look = *look;
                    self.accent = accent;
                    self.before = 0;
                    self.front = self.desk.front();
                    self.dress_all();
                    self.turn(self.front);
                }
                Order::Accent(accent) => {
                    if accent != self.accent {
                        self.accent = accent;
                        self.dress_all();
                    }
                }
                Order::Stop => {
                    self.undress_all();
                    let _ = done.send(());
                    return true;
                }
            }
            let _ = done.send(());
        }
        false
    }

    fn undress_all(&mut self) {
        self.follow(false);
        for window in self.desk.all() {
            hand::take_off(window);
        }
    }
}

fn run(desk: Box<dyn Desk>, orders: Receiver<(Order, Sender<()>)>, ready: &Sender<isize>) {
    let [front, shown, woke, _] = desk.events();
    let process = desk.process();
    // SAFETY (whole block): plain Win32 calls with this thread's own window and hooks, which end
    // before the thread does.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("NovaWindowsLook");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module.into(), lpszClassName: class, ..Default::default() });
        // A top-level window (not message-only): it must hear what is said to every window.
        let Ok(window) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("NOVA Fenster"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None) else { return };
        TAILOR.with(|tailor| *tailor.borrow_mut() = Some(Tailor { desk, orders, look: Look::default(), accent: [0; 3], window, front: 0, before: 0, size: None, extent: (0, 0) }));
        // NOVA's own windows count only as the one in front: the one before steps back for them too.
        let hooks = [(front, 0), (shown, WINEVENT_SKIPOWNPROCESS), (woke, WINEVENT_SKIPOWNPROCESS)].map(|(event, more)| SetWinEventHook(event, event, None, Some(on_event), process, 0, WINEVENT_OUTOFCONTEXT | more));
        let _ = ready.send(window.0 as isize);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
        for hook in hooks.into_iter().filter(|hook| !hook.is_invalid()) {
            let _ = UnhookWinEvent(hook);
        }
        TAILOR.with(|tailor| tailor.borrow_mut().take());
        let _ = DestroyWindow(window);
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
    // Only windows themselves: carets, menus' entries and the mouse pointer report here too.
    if object != OBJID_WINDOW.0 || child != 0 || window.0.is_null() {
        return;
    }
    with_tailor(|tailor| tailor.hear(event, window.0 as isize));
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        ORDERS => {
            if with_tailor(Tailor::obey) == Some(true) {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            // SAFETY: NOVA's own timer; it rings once.
            let _ = unsafe { KillTimer(Some(window), wparam.0) };
            with_tailor(Tailor::again);
            return LRESULT(0);
        }
        WM_DWMCOMPOSITIONCHANGED => {
            with_tailor(|tailor| tailor.dress_all());
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            with_tailor(|tailor| {
                tailor.undress_all();
                // Whatever still happens now: nothing is put on any more.
                tailor.look = Look::default();
            });
        }
        _ => {}
    }
    // SAFETY: the engine's own window, on its own thread.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
