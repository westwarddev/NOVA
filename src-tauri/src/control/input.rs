//! NOVA 1.13's hands: the mouse and the keyboard, driven with `SendInput`, and a
//! watch on the user's own mouse and keyboard while NOVA has them.
//!
//! SAFETY RULES (user spec, section 7): NOVA never takes over unnoticed and the user can
//! always take back control. Every step here checks one stop flag; it is set by
//! - the user moving the mouse, clicking or pressing a key while NOVA controls the PC
//!   (a low-level hook sees input that NOVA didn't send itself),
//! - "Stopp" in NOVA's panel or by voice (`agent::assistant_cancel` → `control::stop`),
//! - the end of the request.
//!
//! When it is set, every held key and mouse button is let go at once, so nothing keeps
//! running (a character still walking, a drag still holding a file).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Marks every event NOVA sends (`dwExtraInfo`), so the watch can tell them from the user's.
pub const NOVA_INPUT: usize = 0x4E4F_5641;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// A key by its scan code: games read those, not the virtual keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub scan: u16,
    pub extended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Key(Key),
    Button(Button),
}

static STOP: AtomicBool = AtomicBool::new(false);
static WHY: Mutex<String> = Mutex::new(String::new());
static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());
/// What the last "user took over" was (for the log, when a stop surprises someone).
static TRIGGER: Mutex<String> = Mutex::new(String::new());
/// NOVA's own events the watch recognized as NOVA's (the real-input test checks it).
static OURS_SEEN: AtomicU32 = AtomicU32::new(0);
/// Called (on its own thread) when the user takes back control: cancels NOVA's request.
static ON_USER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn on_user_takes_over(callback: impl Fn() + Send + Sync + 'static) {
    let _ = ON_USER.set(Box::new(callback));
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Stops whatever NOVA does with mouse and keyboard and lets go of everything held.
pub fn stop(why: &str) {
    if !STOP.swap(true, Ordering::SeqCst) {
        *lock(&WHY) = why.to_string();
    }
    release_all();
}

/// Ready for a new request.
pub fn reset() {
    STOP.store(false, Ordering::SeqCst);
    lock(&WHY).clear();
}

pub fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// `Err` with the reason once NOVA has to stop.
pub fn check() -> Result<(), String> {
    if stopped() {
        let why = lock(&WHY).clone();
        Err(if why.is_empty() { "Stopped.".into() } else { why })
    } else {
        Ok(())
    }
}

/// Waits, but ends early (with `Err`) when NOVA has to stop.
pub fn pause(duration: Duration) -> Result<(), String> {
    let until = Instant::now() + duration;
    loop {
        check()?;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(15)));
    }
}

fn hold(item: Held, down: bool) {
    let mut held = lock(&HELD);
    held.retain(|h| *h != item);
    if down {
        held.push(item);
    }
}

/// Lets go of every key and button NOVA still holds.
pub fn release_all() {
    let held: Vec<Held> = std::mem::take(&mut *lock(&HELD));
    for item in held.into_iter().rev() {
        let _ = match item {
            Held::Key(key) => win::key(key, false),
            Held::Button(button) => win::button(button, false),
        };
    }
}

// ---------------------------------------------------------------------------
// Mouse

/// Where the mouse pointer is (physical virtual-desktop pixels).
pub fn cursor() -> Option<(i32, i32)> {
    win::cursor()
}

/// Glides the pointer to (x, y) so the user can follow it, then puts it exactly there.
pub fn move_to(x: i32, y: i32, glide: Duration) -> Result<(), String> {
    check()?;
    let (sx, sy) = cursor().unwrap_or((x, y));
    let steps = (glide.as_millis() / 12).clamp(1, 60) as i32;
    for step in 1..=steps {
        let t = step as f64 / steps as f64;
        // Ease out: fast start, gentle arrival.
        let e = 1.0 - (1.0 - t).powi(3);
        let px = sx + ((x - sx) as f64 * e).round() as i32;
        let py = sy + ((y - sy) as f64 * e).round() as i32;
        win::move_absolute(px, py)?;
        pause(Duration::from_millis(12))?;
    }
    win::move_absolute(x, y)
}

pub fn press(button: Button, down: bool) -> Result<(), String> {
    if down {
        check()?;
    }
    win::button(button, down)?;
    hold(Held::Button(button), down);
    Ok(())
}

pub fn click(x: i32, y: i32, button: Button, count: u32) -> Result<(), String> {
    move_to(x, y, Duration::from_millis(260))?;
    pause(Duration::from_millis(60))?;
    for i in 0..count.clamp(1, 3) {
        if i > 0 {
            pause(Duration::from_millis(70))?;
        }
        press(button, true)?;
        std::thread::sleep(Duration::from_millis(35));
        press(button, false)?;
    }
    Ok(())
}

pub fn drag(from: (i32, i32), to: (i32, i32)) -> Result<(), String> {
    move_to(from.0, from.1, Duration::from_millis(220))?;
    pause(Duration::from_millis(80))?;
    press(Button::Left, true)?;
    let result = pause(Duration::from_millis(120)).and_then(|_| move_to(to.0, to.1, Duration::from_millis(500))).and_then(|_| pause(Duration::from_millis(120)));
    // Always let go, also when stopped halfway.
    let released = press(Button::Left, false);
    result.and(released)
}

/// Scrolls at (x, y); positive notches go up (or right with `sideways`).
pub fn scroll(x: i32, y: i32, notches: i32, sideways: bool) -> Result<(), String> {
    move_to(x, y, Duration::from_millis(200))?;
    for _ in 0..notches.unsigned_abs().min(50) {
        check()?;
        win::wheel(notches.signum() * 120, sideways)?;
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Moves the mouse by (dx, dy) counts without a position: how games are turned.
/// Spread over `duration` in small steps, like a hand would.
pub fn move_relative(dx: i32, dy: i32, duration: Duration) -> Result<(), String> {
    let steps = ((duration.as_millis() / 8) as i32).max(1).max((dx.abs().max(dy.abs()) + 39) / 40).min(400);
    let (mut sent_x, mut sent_y) = (0, 0);
    for step in 1..=steps {
        check()?;
        let tx = (dx as f64 * step as f64 / steps as f64).round() as i32;
        let ty = (dy as f64 * step as f64 / steps as f64).round() as i32;
        if tx != sent_x || ty != sent_y {
            win::move_relative(tx - sent_x, ty - sent_y)?;
            (sent_x, sent_y) = (tx, ty);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

pub fn hold_button(button: Button, duration: Duration) -> Result<(), String> {
    press(button, true)?;
    let result = pause(duration);
    let released = press(button, false);
    result.and(released)
}

// ---------------------------------------------------------------------------
// Keyboard (scan codes)

pub fn key(key: Key, down: bool) -> Result<(), String> {
    if down {
        check()?;
    }
    win::key(key, down)?;
    hold(Held::Key(key), down);
    Ok(())
}

/// Holds several keys together for `duration` (e.g. W and Ctrl to sprint forward).
pub fn hold_keys(keys: &[Key], duration: Duration) -> Result<(), String> {
    let mut result = Ok(());
    let mut pressed = Vec::new();
    for k in keys {
        if let Err(e) = key(*k, true) {
            result = Err(e);
            break;
        }
        pressed.push(*k);
        std::thread::sleep(Duration::from_millis(15));
    }
    if result.is_ok() {
        result = pause(duration);
    }
    for k in pressed.into_iter().rev() {
        let _ = key(k, false);
    }
    result
}

pub fn tap(k: Key) -> Result<(), String> {
    hold_keys(&[k], Duration::from_millis(60))
}

// ---------------------------------------------------------------------------
// NOVA Stream (1.14): the person on the phone drives mouse and keyboard directly. Their
// events are NOVA-tagged like all of NOVA's, but NOVA's stop flag doesn't apply: that is
// for NOVA's own actions, and the stream has its own stop.

pub fn remote_move(x: i32, y: i32) -> Result<(), String> {
    win::move_absolute(x, y)
}

pub fn remote_button(button: Button, down: bool) -> Result<(), String> {
    win::button(button, down)
}

/// Positive notches go up (or right with `sideways`).
pub fn remote_wheel(notches: i32, sideways: bool) -> Result<(), String> {
    for _ in 0..notches.unsigned_abs().min(20) {
        win::wheel(notches.signum() * 120, sideways)?;
    }
    Ok(())
}

pub fn remote_key(key: Key, down: bool) -> Result<(), String> {
    win::key(key, down)
}

// ---------------------------------------------------------------------------
// The watch on the user's own input

/// While true, the user's own mouse movement, clicks and keys stop NOVA.
static TAKEOVER: AtomicBool = AtomicBool::new(false);
/// A marker waiting for the user's click: (x, y, radius) in screen pixels.
static WAIT_FOR: Mutex<Option<(i32, i32, i32)>> = Mutex::new(None);
static CLICKED_INSIDE: AtomicBool = AtomicBool::new(false);
static ESCAPED: AtomicBool = AtomicBool::new(false);
/// The hook thread (0 = none).
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// The user's own mouse moves: a burst of them (a hand on the mouse) takes back control,
/// a single nudge of the desk doesn't.
static MOVE_BURST_START: AtomicU64 = AtomicU64::new(0);
static MOVE_BURST: AtomicU32 = AtomicU32::new(0);
const MOVES_TO_TAKE_OVER: u32 = 8;
const MOVE_BURST_MS: u64 = 400;

fn since_start_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The user's own mouse moved: true once that is a real movement.
fn user_moved(now_ms: u64) -> bool {
    let start = MOVE_BURST_START.load(Ordering::Relaxed);
    if now_ms.saturating_sub(start) > MOVE_BURST_MS {
        MOVE_BURST_START.store(now_ms, Ordering::Relaxed);
        MOVE_BURST.store(1, Ordering::Relaxed);
        return false;
    }
    MOVE_BURST.fetch_add(1, Ordering::Relaxed) + 1 >= MOVES_TO_TAKE_OVER
}

/// What the user just did, as the hook reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UserInput {
    Move,
    Press { x: i32, y: i32 },
    Wheel,
    /// A key by its virtual-key code.
    Key { vk: u32 },
}

/// While a bot (Baritone) plays for the user, they may look around and use the game: only
/// these stop it. Mouse movement and the wheel never do.
static RELAXED: AtomicBool = AtomicBool::new(false);
/// W, A, S, D, Space, Shift (both), Esc: the keys that move the player or leave the game.
const RELAXED_STOP_KEYS: &[u32] = &[0x57, 0x41, 0x53, 0x44, 0x20, 0x10, 0xA0, 0xA1, 0x1B];
/// F9 and F10 answer NOVA's questions in games: never a taking-over.
const ANSWER_KEYS: &[u32] = &[0x78, 0x79];

/// Whether one of the user's own events stops NOVA (pure: tested below).
fn stops(event: UserInput, relaxed: bool, now_ms: u64) -> bool {
    match event {
        UserInput::Key { vk } if ANSWER_KEYS.contains(&vk) => false,
        UserInput::Move if relaxed => false,
        UserInput::Wheel if relaxed => false,
        UserInput::Key { vk } if relaxed => RELAXED_STOP_KEYS.contains(&vk),
        UserInput::Move => user_moved(now_ms),
        UserInput::Press { .. } | UserInput::Wheel | UserInput::Key { .. } => true,
    }
}

/// Decides about one event of the user's own: `true` = NOVA stops.
fn on_user_input(event: UserInput, now_ms: u64) -> bool {
    if let UserInput::Press { x, y } = event {
        if let Some((cx, cy, r)) = *lock(&WAIT_FOR) {
            let (dx, dy) = ((x - cx) as i64, (y - cy) as i64);
            if dx * dx + dy * dy <= (r as i64) * (r as i64) {
                CLICKED_INSIDE.store(true, Ordering::SeqCst);
            }
        }
    }
    if let UserInput::Key { vk: 0x1B } = event {
        ESCAPED.store(true, Ordering::SeqCst);
    }
    if !TAKEOVER.load(Ordering::SeqCst) {
        return false;
    }
    stops(event, RELAXED.load(Ordering::SeqCst), now_ms)
}

fn user_took_over() {
    TAKEOVER.store(false, Ordering::SeqCst);
    eprintln!("[NOVA] Control handed back: the user used {}", lock(&TRIGGER));
    stop("Stopped: the user took back the mouse or keyboard. Don't go on unless they ask again.");
    std::thread::spawn(|| {
        if let Some(callback) = ON_USER.get() {
            callback();
        }
    });
}

/// NOVA has mouse and keyboard now: the user's own input stops it.
pub fn begin_takeover() {
    RELAXED.store(false, Ordering::SeqCst);
    MOVE_BURST.store(0, Ordering::SeqCst);
    TAKEOVER.store(true, Ordering::SeqCst);
    win::ensure_hook();
}

/// A bot plays (Baritone): the user may look around; moving or Esc stops it.
pub fn begin_relaxed_takeover() {
    MOVE_BURST.store(0, Ordering::SeqCst);
    TAKEOVER.store(true, Ordering::SeqCst);
    RELAXED.store(true, Ordering::SeqCst);
    win::ensure_hook();
}

pub fn end_takeover() {
    RELAXED.store(false, Ordering::SeqCst);
    TAKEOVER.store(false, Ordering::SeqCst);
    win::release_hook_if_idle();
}

pub fn in_takeover() -> bool {
    TAKEOVER.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// The user clicked inside the marker.
    Clicked,
    /// They pressed Esc.
    Escaped,
    TimedOut,
    Stopped,
}

/// Waits until the user clicks within `radius` of (x, y) themselves.
pub fn wait_for_click(x: i32, y: i32, radius: i32, timeout: Duration) -> Waited {
    CLICKED_INSIDE.store(false, Ordering::SeqCst);
    ESCAPED.store(false, Ordering::SeqCst);
    *lock(&WAIT_FOR) = Some((x, y, radius.max(12)));
    win::ensure_hook();
    let until = Instant::now() + timeout;
    let waited = loop {
        if CLICKED_INSIDE.load(Ordering::SeqCst) {
            break Waited::Clicked;
        }
        if ESCAPED.load(Ordering::SeqCst) {
            break Waited::Escaped;
        }
        if stopped() {
            break Waited::Stopped;
        }
        if Instant::now() >= until {
            break Waited::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    *lock(&WAIT_FOR) = None;
    win::release_hook_if_idle();
    waited
}

fn hook_needed() -> bool {
    TAKEOVER.load(Ordering::SeqCst) || lock(&WAIT_FOR).is_some()
}

/// The client area of a window in screen pixels: (x, y, width, height).
pub fn client_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    win::client_rect(hwnd)
}

/// The top-level window under a screen point and its process id.
pub fn window_at(x: i32, y: i32) -> Option<(isize, u32)> {
    win::window_at(x, y)
}

pub fn foreground() -> Option<isize> {
    win::foreground()
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::Ordering;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
        MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetAncestor, GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        WindowFromPoint, GA_ROOT, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WH_KEYBOARD_LL,
        WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
    };

    use super::{Button, Key, UserInput, HOOK_THREAD, NOVA_INPUT};

    fn send(events: &[INPUT]) -> Result<(), String> {
        // SAFETY: the slice is valid for the call and the size matches INPUT.
        let sent = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
        if sent as usize == events.len() {
            Ok(())
        } else {
            Err("Windows blocked NOVA's mouse or keyboard input. The window in front probably runs with administrator rights.".into())
        }
    }

    fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: NOVA_INPUT } } }
    }

    pub fn cursor() -> Option<(i32, i32)> {
        let mut point = POINT::default();
        // SAFETY: valid out pointer.
        unsafe { GetCursorPos(&mut point).ok()? };
        Some((point.x, point.y))
    }

    pub fn move_absolute(x: i32, y: i32) -> Result<(), String> {
        // SAFETY: plain metrics.
        let (vx, vy, vw, vh) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        if vw <= 1 || vh <= 1 {
            return Err("Windows didn't report the screen size".into());
        }
        let nx = (((x - vx) as f64 + 0.5) * 65536.0 / vw as f64).round() as i32;
        let ny = (((y - vy) as f64 + 0.5) * 65536.0 / vh as f64).round() as i32;
        send(&[mouse(nx.clamp(0, 65535), ny.clamp(0, 65535), 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)])
    }

    pub fn move_relative(dx: i32, dy: i32) -> Result<(), String> {
        send(&[mouse(dx, dy, 0, MOUSEEVENTF_MOVE)])
    }

    pub fn button(button: Button, down: bool) -> Result<(), String> {
        let flags = match (button, down) {
            (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (Button::Left, false) => MOUSEEVENTF_LEFTUP,
            (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
            (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        send(&[mouse(0, 0, 0, flags)])
    }

    pub fn wheel(amount: i32, sideways: bool) -> Result<(), String> {
        send(&[mouse(0, 0, amount, if sideways { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL })])
    }

    pub fn key(key: Key, down: bool) -> Result<(), String> {
        let mut flags = KEYEVENTF_SCANCODE;
        if key.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let event = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: key.scan, dwFlags: flags | KEYBD_EVENT_FLAGS(0), time: 0, dwExtraInfo: NOVA_INPUT } } };
        send(&[event])
    }

    pub fn client_rect(raw: isize) -> Option<(i32, i32, i32, i32)> {
        let window = HWND(raw as *mut core::ffi::c_void);
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: valid out pointers; a stale handle just fails.
        unsafe {
            GetClientRect(window, &mut rect).ok()?;
            if !ClientToScreen(window, &mut origin).as_bool() {
                return None;
            }
        }
        Some((origin.x, origin.y, rect.right - rect.left, rect.bottom - rect.top))
    }

    pub fn window_at(x: i32, y: i32) -> Option<(isize, u32)> {
        // SAFETY: plain queries.
        unsafe {
            let window = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            if window.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, Some(&mut pid));
            Some((window.0 as isize, pid))
        }
    }

    pub fn foreground() -> Option<isize> {
        // SAFETY: plain query.
        let window = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        (!window.0.is_null()).then_some(window.0 as isize)
    }

    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let ours = info.flags & LLMHF_INJECTED != 0 && info.dwExtraInfo == NOVA_INPUT;
            if ours {
                super::OURS_SEEN.fetch_add(1, Ordering::Relaxed);
            } else {
                let event = match wparam.0 as u32 {
                    WM_MOUSEMOVE => Some(UserInput::Move),
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => Some(UserInput::Press { x: info.pt.x, y: info.pt.y }),
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(UserInput::Wheel),
                    _ => None,
                };
                if let Some(event) = event {
                    if super::on_user_input(event, super::since_start_ms()) {
                        *super::lock(&super::TRIGGER) = format!("mouse {:#x} flags {:#x} extra {:#x}", wparam.0, info.flags, info.dwExtraInfo);
                        super::user_took_over();
                    }
                }
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            // SAFETY: for WH_KEYBOARD_LL, lparam points to a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let ours = info.flags.0 & LLKHF_INJECTED.0 != 0 && info.dwExtraInfo == NOVA_INPUT;
            if ours {
                super::OURS_SEEN.fetch_add(1, Ordering::Relaxed);
            }
            if !ours && super::on_user_input(UserInput::Key { vk: info.vkCode }, super::since_start_ms()) {
                *super::lock(&super::TRIGGER) = format!("key {:#x} flags {:#x} extra {:#x}", info.vkCode, info.flags.0, info.dwExtraInfo);
                super::user_took_over();
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Starts the watch thread if it isn't running. Low-level hooks only while needed:
    /// they sit in the path of every key press on the PC.
    /// A quit was posted to the hook thread and it hasn't ended yet.
    static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub fn ensure_hook() {
        // A watch that is just ending can't be reused: wait for it, then start a new one.
        let since = std::time::Instant::now();
        while QUITTING.load(Ordering::SeqCst) && since.elapsed() < std::time::Duration::from_millis(500) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if HOOK_THREAD.load(Ordering::SeqCst) != 0 {
            return;
        }
        let (ready, started) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: hooks are installed and removed on this thread, which pumps messages for them.
            unsafe {
                let module = GetModuleHandleW(None).ok().map(|m| windows::Win32::Foundation::HINSTANCE(m.0));
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
                let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
                HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
                let _ = ready.send(());
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {}
                if let Ok(hook) = mouse {
                    let _ = UnhookWindowsHookEx(hook);
                }
                if let Ok(hook) = keys {
                    let _ = UnhookWindowsHookEx(hook);
                }
                HOOK_THREAD.store(0, Ordering::SeqCst);
                QUITTING.store(false, Ordering::SeqCst);
            }
        });
        let _ = started.recv_timeout(std::time::Duration::from_secs(2));
    }

    pub fn release_hook_if_idle() {
        if super::hook_needed() {
            return;
        }
        let thread = HOOK_THREAD.load(Ordering::SeqCst);
        if thread != 0 && !QUITTING.swap(true, Ordering::SeqCst) {
            // SAFETY: ends the hook thread's message loop.
            if unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_err() {
                QUITTING.store(false, Ordering::SeqCst);
            }
        }
    }
}

#[cfg(not(windows))]
mod win {
    use super::{Button, Key};
    const NO: &str = "Mouse and keyboard control needs Windows";
    pub fn cursor() -> Option<(i32, i32)> {
        None
    }
    pub fn move_absolute(_: i32, _: i32) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn move_relative(_: i32, _: i32) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn button(_: Button, _: bool) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn wheel(_: i32, _: bool) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn key(_: Key, _: bool) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn client_rect(_: isize) -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn window_at(_: i32, _: i32) -> Option<(isize, u32)> {
        None
    }
    pub fn foreground() -> Option<isize> {
        None
    }
    pub fn ensure_hook() {}
    pub fn release_hook_if_idle() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test touches the global flags, so they don't race each other.
    #[test]
    fn a_bot_lets_the_user_look_around() {
        // Baritone plays: looking around, scrolling, chat and other keys are fine.
        assert!(!stops(UserInput::Move, true, 0));
        assert!(!stops(UserInput::Wheel, true, 0));
        assert!(!stops(UserInput::Key { vk: 0x54 }, true, 0), "T opens the chat");
        assert!(!stops(UserInput::Key { vk: 0x74 }, true, 0), "F5 changes the camera");
        // Walking, jumping, sneaking, Esc or a click take over.
        for vk in [0x57, 0x41, 0x53, 0x44, 0x20, 0xA0, 0x1B] {
            assert!(stops(UserInput::Key { vk }, true, 0), "{vk:#x}");
        }
        assert!(stops(UserInput::Press { x: 0, y: 0 }, true, 0));
        // F9/F10 answer NOVA in both modes.
        assert!(!stops(UserInput::Key { vk: 0x78 }, true, 0) && !stops(UserInput::Key { vk: 0x79 }, false, 0));
        // NOVA itself on the mouse: every key and wheel counts.
        assert!(stops(UserInput::Key { vk: 0x54 }, false, 0) && stops(UserInput::Wheel, false, 0));
    }

    #[test]
    fn the_users_own_input_stops_nova_only_during_a_takeover() {
        reset();
        TAKEOVER.store(false, Ordering::SeqCst);
        assert!(!on_user_input(UserInput::Key { vk: 0x41 }, 0));
        assert!(!on_user_input(UserInput::Press { x: 1, y: 1 }, 0));

        TAKEOVER.store(true, Ordering::SeqCst);
        MOVE_BURST.store(0, Ordering::SeqCst);
        MOVE_BURST_START.store(0, Ordering::SeqCst);
        // A nudge of the desk: a few moves, then a pause.
        let base = 10_000;
        assert!(!(0..3).any(|i| on_user_input(UserInput::Move, base + i * 10)));
        // A hand on the mouse: many moves within a moment.
        let later = base + 2_000;
        let took_over = (0..MOVES_TO_TAKE_OVER as u64).map(|i| on_user_input(UserInput::Move, later + i * 8)).any(|stop| stop);
        assert!(took_over);
        assert!(on_user_input(UserInput::Key { vk: 0x41 }, later));
        assert!(on_user_input(UserInput::Wheel, later));

        // Waiting for the user's click inside a marker.
        TAKEOVER.store(false, Ordering::SeqCst);
        CLICKED_INSIDE.store(false, Ordering::SeqCst);
        *lock(&WAIT_FOR) = Some((100, 100, 30));
        on_user_input(UserInput::Press { x: 160, y: 100 }, later);
        assert!(!CLICKED_INSIDE.load(Ordering::SeqCst));
        on_user_input(UserInput::Press { x: 120, y: 110 }, later);
        assert!(CLICKED_INSIDE.load(Ordering::SeqCst));
        *lock(&WAIT_FOR) = None;

        // Stopping gives a reason and ends waits.
        stop("Stopped by test");
        assert_eq!(check(), Err("Stopped by test".into()));
        assert!(pause(Duration::from_secs(5)).is_err());
        reset();
        assert!(check().is_ok());
    }

    /// Real input on this PC: `cargo test --lib real_input -- --ignored --test-threads=1`.
    /// Sends F15 (no app uses it) and mouse moves of zero with the watch on: the watch
    /// must recognize every one of them as NOVA's, whatever the user does meanwhile.
    #[test]
    #[ignore]
    fn real_input_does_not_stop_itself() {
        reset();
        begin_takeover();
        std::thread::sleep(Duration::from_millis(100));
        let before = OURS_SEEN.load(Ordering::SeqCst);
        let f15 = Key { scan: 0x66, extended: false };
        win::key(f15, true).unwrap();
        win::key(f15, false).unwrap();
        // A move of zero sends no event; one pixel there and back does.
        win::move_relative(1, 0).unwrap();
        win::move_relative(-1, 0).unwrap();
        let (x, y) = cursor().unwrap();
        win::move_absolute(x, y).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let seen = OURS_SEEN.load(Ordering::SeqCst) - before;
        // Key down (the hook only looks at downs) + 3 mouse moves.
        assert!(seen >= 4, "the watch recognized only {seen} of NOVA's 4 events as NOVA's");
        let took_over = stopped().then(|| lock(&TRIGGER).clone());
        eprintln!("NOVA's events recognized: {seen}; user input during the test: {took_over:?}");
        if let Some(trigger) = &took_over {
            assert!(trigger.contains("extra 0x0"), "a stop came from NOVA's own event: {trigger}");
        }
        end_takeover();
        reset();
        // The watch ends and can start again.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(HOOK_THREAD.load(Ordering::SeqCst), 0);
        begin_takeover();
        assert_ne!(HOOK_THREAD.load(Ordering::SeqCst), 0);
        end_takeover();
        assert!(lock(&HELD).is_empty());
    }
}
