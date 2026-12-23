//! NOVA 1.13's hands: the mouse and the keyboard, driven with `SendInput`, and a
//! watch on the user's own mouse and keyboard while NOVA has them.
//!
//! SAFETY RULES (user spec, section 7): NOVA never takes over unnoticed and the user can
//! always take back control. Every step here checks one stop flag; it is set by
//! - the user moving the mouse, clicking or pressing a key while NOVA controls the PC
//!   (a low-level hook sees input that NOVA didn't send itself). In NOVA Live a hand that just
//!   rests on the mouse doesn't: a click, Esc, typing or shaking the mouse does,
//! - "Stopp" in NOVA's panel or by voice (`agent::assistant_cancel` → `control::stop`),
//! - the end of the request.
//!
//! When it is set, every held key and mouse button is let go at once, so nothing keeps
//! running (a character still walking, a drag still holding a file).

use std::cell::Cell;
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
static STOPPED_AT: Mutex<Option<Instant>> = Mutex::new(None);
static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());
/// How often NOVA was stopped so far.
static STOPS: AtomicU64 = AtomicU64::new(0);
thread_local! {
    /// What STOPS was when the work of this thread was asked for. None: work of no request.
    static ASKED: Cell<Option<u64>> = const { Cell::new(None) };
}
/// What the last "user took over" was (for the log, when a stop surprises someone).
static TRIGGER: Mutex<String> = Mutex::new(String::new());
/// NOVA's own events the watch recognized as NOVA's (the real-input test checks it).
static OURS_SEEN: AtomicU32 = AtomicU32::new(0);
/// Called (on its own thread) when the user takes back control: cancels NOVA's request.
static ON_USER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn on_user_takes_over(callback: impl Fn() + Send + Sync + 'static) {
    let _ = ON_USER.set(Box::new(callback));
}

/// NOVA Live: the user said it and waits for it, so the hand is quick.
static QUICK: AtomicBool = AtomicBool::new(false);

pub fn set_quick(on: bool) {
    QUICK.store(on, Ordering::SeqCst);
}

/// A glide or a wait of `ms` at NOVA's calm pace.
fn paced(ms: u64) -> Duration {
    Duration::from_millis(if QUICK.load(Ordering::SeqCst) { ms * 2 / 5 } else { ms })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Work that somebody asked for: a stop after that ends it for good, also when the next request
/// has begun meanwhile and `reset` freed the hands for that one. An app that answers slowly may
/// hold a thread for seconds, and it must not go on with the old picture then.
#[derive(Debug, Clone, Copy)]
pub struct Errand(u64);

/// Taken where the work is asked for; `run` it on the thread that does it.
pub fn errand() -> Errand {
    Errand(STOPS.load(Ordering::SeqCst))
}

impl Errand {
    pub fn run<T>(self, work: impl FnOnce() -> T) -> T {
        struct Before(Option<u64>);
        impl Drop for Before {
            fn drop(&mut self) {
                ASKED.set(self.0);
            }
        }
        let _before = Before(ASKED.replace(Some(self.0)));
        work()
    }
}

/// `Err` once the request this thread works for was stopped. What NOVA does without a request
/// (Live's own quick commands) isn't held up by an earlier "Stopp".
pub fn called_off() -> Result<(), String> {
    if ASKED.get().is_some_and(|asked| asked != STOPS.load(Ordering::SeqCst)) {
        let why = lock(&WHY).clone();
        return Err(if why.is_empty() { "Gestoppt.".into() } else { why });
    }
    Ok(())
}

/// Ends the errands that are under way. The hands stay free for what comes next.
pub fn call_off() {
    STOPS.fetch_add(1, Ordering::SeqCst);
    release_all();
}

/// Stops whatever NOVA does with mouse and keyboard and lets go of everything held.
pub fn stop(why: &str) {
    if !STOP.swap(true, Ordering::SeqCst) {
        *lock(&WHY) = why.to_string();
    }
    *lock(&STOPPED_AT) = Some(Instant::now());
    STOPS.fetch_add(1, Ordering::SeqCst);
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

/// When NOVA was stopped last. None: nothing has stopped it since the last request began.
pub fn stopped_at() -> Option<Instant> {
    lock(&STOPPED_AT).filter(|_| stopped())
}

/// `Err` with the reason once NOVA has to stop.
pub fn check() -> Result<(), String> {
    if stopped() {
        let why = lock(&WHY).clone();
        Err(if why.is_empty() { "Gestoppt.".into() } else { why })
    } else {
        called_off()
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

/// Lets go of one key or button, if NOVA still holds it. After a stop it doesn't any more, and
/// the user may hold it themselves by now: letting go once more would end their own drag.
fn let_go(item: Held, at: Option<(i32, i32)>) -> Result<(), String> {
    if !lock(&HELD).contains(&item) {
        return Ok(());
    }
    match item {
        Held::Key(key) => win::key(key, false),
        Held::Button(button) => win::button(button, false, at),
    }?;
    hold(item, false);
    Ok(())
}

/// Lets go of every key and button NOVA still holds.
pub fn release_all() {
    let held: Vec<Held> = std::mem::take(&mut *lock(&HELD));
    let_go_of(held);
}

/// The same while NOVA crashes: nothing may be waited for then, the thread that has the list may be
/// the one that broke.
pub fn release_in_a_crash() {
    if let Ok(mut held) = HELD.try_lock() {
        let_go_of(std::mem::take(&mut *held));
    }
}

fn let_go_of(held: Vec<Held>) {
    for item in held.into_iter().rev() {
        let _ = match item {
            Held::Key(key) => win::key(key, false),
            Held::Button(button) => win::button(button, false, None),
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
    press_at(button, down, None)
}

/// Presses or lets go exactly there. The way there and the button are one: a hand on the mouse
/// would move the pointer on in between, and the click would land beside what is meant.
fn press_at(button: Button, down: bool, at: Option<(i32, i32)>) -> Result<(), String> {
    if !down {
        return let_go(Held::Button(button), at);
    }
    check()?;
    win::button(button, true, at)?;
    hold(Held::Button(button), true);
    Ok(())
}

/// Makes sure that the pointer can get to (x, y) before a button goes down there. A game may keep
/// it in its window, and the click would hit whatever lies at the edge.
fn reach((x, y): (i32, i32)) -> Result<(), String> {
    /// Pixels. A hand on the mouse moves the pointer on at once; one that is held is far off.
    const NEAR: i32 = 24;
    let there = || cursor().is_none_or(|at| (at.0 - x).abs() <= NEAR && (at.1 - y).abs() <= NEAR);
    for _ in 0..5 {
        check()?;
        if there() {
            return Ok(());
        }
        win::let_loose();
        win::move_absolute(x, y)?;
        if there() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    Err("Der Mauszeiger kommt gerade nicht dorthin. Vielleicht hält ihn ein Spiel in seinem Fenster fest.".into())
}

pub fn click(x: i32, y: i32, button: Button, count: u32) -> Result<(), String> {
    move_to(x, y, paced(260))?;
    pause(paced(60))?;
    reach((x, y))?;
    for i in 0..count.clamp(1, 3) {
        if i > 0 {
            pause(paced(70))?;
        }
        press_at(button, true, Some((x, y)))?;
        std::thread::sleep(Duration::from_millis(35));
        press_at(button, false, Some((x, y)))?;
    }
    Ok(())
}

pub fn drag(from: (i32, i32), to: (i32, i32)) -> Result<(), String> {
    held(from, to, || move_to(to.0, to.1, paced(500)))
}

/// Draws along `points` with the button held: a stroke, a curve, an outline. Even speed, so
/// no corner is cut, and the more there is to draw the faster.
pub fn stroke(points: &[(i32, i32)]) -> Result<(), String> {
    let (Some(&from), Some(&to)) = (points.first(), points.last()) else { return Ok(()) };
    let length = |a: (i32, i32), b: (i32, i32)| f64::from(b.0 - a.0).hypot(f64::from(b.1 - a.1));
    let all: f64 = points.windows(2).map(|pair| length(pair[0], pair[1])).sum();
    let took = paced(300 + (all * 0.6) as u64).min(Duration::from_millis(2500));
    // Pixels between two events, and the time between them.
    let steps = (took.as_millis() as f64 / 8.0).max(1.0);
    let reach = (all / steps).max(1.0);
    held(from, to, || {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let count = (length(a, b) / reach).ceil().max(1.0) as i32;
            for step in 1..=count {
                let t = f64::from(step) / f64::from(count);
                win::move_absolute(a.0 + (f64::from(b.0 - a.0) * t).round() as i32, a.1 + (f64::from(b.1 - a.1) * t).round() as i32)?;
                pause(Duration::from_millis(8))?;
            }
        }
        Ok(())
    })
}

/// How fast a pen goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// Pixels a millisecond, where it is straight.
    pub speed: f64,
    /// How long it stays where it turns, starts and ends. Many apps take one move per picture (60 a
    /// second) and draw a straight line between two: a turn that falls between two pictures would
    /// be cut off. A PC that is busy draws fewer.
    pub turn: Duration,
    /// How long the way to where it begins takes at most.
    pub way: Duration,
}

/// Draws along `points` with the button held, for a drawing that is looked at afterwards (`draw`).
/// Corners are reached exactly; a curve gets as many points as it needs to stay round. A single
/// point: one click.
pub fn trace(points: &[(i32, i32)], pace: Pace) -> Result<(), String> {
    const BEAT: Duration = Duration::from_millis(5);
    let Some(&from) = points.first() else { return Ok(()) };
    let far = cursor().map_or(0.0, |at| f64::from(at.0 - from.0).hypot(f64::from(at.1 - from.1)));
    move_to(from.0, from.1, Duration::from_millis((far / 9.0) as u64).min(pace.way))?;
    pause(pace.turn / 2)?;
    reach(from)?;
    press_at(Button::Left, true, Some(from))?;
    let travel = || -> Result<(), String> {
        pause(pace.turn / 2)?;
        let way = beats(points, pace.speed.max(0.1) * BEAT.as_millis() as f64);
        let (mut due, mut at) = (Instant::now(), 0);
        for (i, ((x, y), turns)) in way.iter().copied().enumerate() {
            due += BEAT;
            // On a PC that is busy each move takes a multiple of that. Straight on none is missed:
            // the app draws the line to the next one by itself.
            if !turns && Instant::now() > due {
                continue;
            }
            if turns {
                let share = sharp(from, &way, i);
                // An app that takes every move draws the curve rounder for the points in between.
                let (along, there) = between(points, at, (x, y));
                let along = if share < 1.0 { along } else { Vec::new() };
                let each = pace.turn.mul_f64(share / (along.len() + 1) as f64);
                for spot in along.into_iter().chain([(x, y)]) {
                    win::move_absolute(spot.0, spot.1)?;
                    pause(each)?;
                }
                (due, at) = (Instant::now(), there);
            } else {
                win::move_absolute(x, y)?;
                pause(BEAT)?;
            }
        }
        pause(pace.turn / 2)
    };
    let result = travel();
    // Always let go, also when stopped halfway: then wherever it is.
    let released = press_at(Button::Left, false, points.last().copied().filter(|_| result.is_ok()));
    result.and(released)
}

/// Where the mouse goes along a path, and whether it turns there: `reach` pixels further each time
/// where it is straight, and to every point a straight line would miss by more than a hair.
fn beats(points: &[(i32, i32)], reach: f64) -> Vec<((i32, i32), bool)> {
    /// Pixels. The points are whole pixels themselves, so less than this says nothing.
    const HAIR: f64 = 0.5;
    let mut turns: Vec<(i32, i32)> = points.first().copied().into_iter().collect();
    let mut from = 0;
    for to in 2..points.len() {
        let (a, b) = (points[from], points[to]);
        let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
        let length = dx.hypot(dy);
        let off = |p: &(i32, i32)| {
            let (px, py) = (f64::from(p.0 - a.0), f64::from(p.1 - a.1));
            // Beside the line, or past one of its ends: the path turned back.
            let along = if length > 0.0 { (px * dx + py * dy) / (length * length) } else { 0.0 };
            let near = along.clamp(0.0, 1.0);
            (px - dx * near).hypot(py - dy * near)
        };
        if points[from + 1..to].iter().any(|p| off(p) > HAIR) {
            from = to - 1;
            turns.push(points[from]);
        }
    }
    if let Some(last) = points.last().filter(|_| points.len() > 1) {
        turns.push(*last);
    }
    let mut out = Vec::new();
    for pair in turns.windows(2) {
        let (dx, dy) = (f64::from(pair[1].0 - pair[0].0), f64::from(pair[1].1 - pair[0].1));
        let count = (dx.hypot(dy) / reach.max(1.0)).ceil().max(1.0) as i32;
        for i in 1..count {
            let t = f64::from(i) / f64::from(count);
            out.push(((pair[0].0 + (dx * t).round() as i32, pair[0].1 + (dy * t).round() as i32), false));
        }
        out.push((pair[1], true));
    }
    out
}

/// The points of a path from its `at`th to its next turn, no nearer to each other than whole pixels
/// are good for, and which one that turn is.
fn between(points: &[(i32, i32)], at: usize, turn: (i32, i32)) -> (Vec<(i32, i32)>, usize) {
    const NEAR: f64 = 7.0;
    let far = |p: (i32, i32), q: (i32, i32)| f64::from(p.0 - q.0).hypot(f64::from(p.1 - q.1)) >= NEAR;
    let there = (at + 1..points.len()).find(|i| points[*i] == turn).unwrap_or(at);
    let mut out = vec![points[at]];
    for p in points[at..there].iter().skip(1) {
        if far(*p, out[out.len() - 1]) && far(*p, turn) {
            out.push(*p);
        }
    }
    (out.split_off(1), there)
}

/// How much of the time for a turn the one at `way[at]` needs: all of it (1.0) at a corner. A circle
/// has forty small ones, and where the app takes only some of them it stays as round: so much less
/// time at each that what is cut off between two pictures stays about a pixel.
fn sharp(from: (i32, i32), way: &[((i32, i32), bool)], at: usize) -> f64 {
    /// The cosine of a bend up to which it is a curve.
    const CURVE: f64 = 0.82;
    let turn = |spot: &&((i32, i32), bool)| spot.1;
    let before = way[..at].iter().rev().find(turn).map_or(from, |w| w.0);
    let Some(&(after, _)) = way[at + 1..].iter().find(turn) else { return 1.0 };
    let line = |a: (i32, i32), b: (i32, i32)| (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
    let (u, v) = (line(before, way[at].0), line(way[at].0, after));
    let (long, on) = (u.0.hypot(u.1) * v.0.hypot(v.1), u.0 * v.0 + u.1 * v.1);
    if on <= long * CURVE {
        return 1.0;
    }
    // How far the turn lies beside the line that leaves it out. (Twice as many left out cut off four
    // times as much.)
    let beside = (u.0 * v.1 - u.1 * v.0).abs() / (u.0 + v.0).hypot(u.1 + v.1).max(1.0);
    (beside.sqrt() / 2.0).clamp(0.25, 1.0)
}

/// Goes to `from`, holds the left button while `travel` moves the mouse, and lets go at `to`.
fn held(from: (i32, i32), to: (i32, i32), travel: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    move_to(from.0, from.1, paced(220))?;
    pause(paced(80))?;
    reach(from)?;
    press_at(Button::Left, true, Some(from))?;
    let result = pause(paced(120)).and_then(|_| travel()).and_then(|_| pause(paced(120)));
    // Always let go, also when stopped halfway: then wherever it is.
    let released = press_at(Button::Left, false, result.is_ok().then_some(to));
    result.and(released)
}

/// Scrolls at (x, y); positive notches go up (or right with `sideways`).
pub fn scroll(x: i32, y: i32, notches: i32, sideways: bool) -> Result<(), String> {
    move_to(x, y, paced(200))?;
    for _ in 0..notches.unsigned_abs().min(50) {
        check()?;
        win::wheel(notches.signum() * 120, sideways)?;
        std::thread::sleep(paced(30));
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
    if !down {
        return let_go(Held::Key(key), None);
    }
    check()?;
    win::key(key, true)?;
    hold(Held::Key(key), true);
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
    win::button(button, down, None)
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
/// How far it went meanwhile: a gaming mouse reports a thousand times a second, so the number of
/// moves alone says nothing.
static MOVE_FAR: AtomicU32 = AtomicU32::new(0);
const MOVES_TO_TAKE_OVER: u32 = 8;
const FAR_TO_TAKE_OVER: u32 = 80;
const MOVE_BURST_MS: u64 = 400;

/// When NOVA last moved, clicked or typed itself (`since_start_ms`).
static LAST_SENT: AtomicU64 = AtomicU64::new(0);
/// So long after its last event NOVA's hands still count as busy: between two strokes it looks.
const HANDS_BUSY_MS: u64 = 250;

/// The pointer is NOVA's right now: a click goes to what lies behind NOVA's island. In Live only
/// while the hands move; while the AI thinks the user must be able to press the island's "Stopp".
/// Where NOVA left the pointer is no hand on the island.
pub fn has_the_mouse() -> bool {
    if QUICK_CLICK.load(Ordering::SeqCst) {
        return true;
    }
    if !in_takeover() {
        return false;
    }
    let live = QUICK.load(Ordering::SeqCst) && !RELAXED.load(Ordering::SeqCst);
    !live || hands_busy(since_start_ms()) || cursor().is_some_and(|at| lock(&SENT_TO).last().is_some_and(|sent| sent.0 == at))
}

fn hands_busy(now_ms: u64) -> bool {
    AT_IT.load(Ordering::SeqCst) > 0 || LAST_SENT.load(Ordering::Relaxed).checked_add(HANDS_BUSY_MS).is_some_and(|until| now_ms < until)
}

/// NOVA is in the middle of something (`at_it`).
static AT_IT: AtomicU32 = AtomicU32::new(0);

/// Work whose parts belong together, like the strokes of one shape: NOVA's hands count as busy all
/// the way. On a slow PC the look between two strokes takes longer than they would otherwise, and
/// the user's click to stop would leave a dot in the picture and stop nothing.
pub fn at_it<T>(work: impl FnOnce() -> T) -> T {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            AT_IT.fetch_sub(1, Ordering::SeqCst);
        }
    }
    AT_IT.fetch_add(1, Ordering::SeqCst);
    let _done = Done;
    work()
}

/// Live clicks or scrolls by itself, without a request (`by_itself`).
static QUICK_CLICK: AtomicBool = AtomicBool::new(false);

/// NOVA Live's own click or turn of the wheel: at its pace, and past the island.
pub fn by_itself<T>(work: impl FnOnce() -> T) -> T {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            QUICK_CLICK.store(false, Ordering::SeqCst);
        }
    }
    reset();
    set_quick(true);
    QUICK_CLICK.store(true, Ordering::SeqCst);
    let _done = Done;
    work()
}

/// Where NOVA sent the pointer lately, and when (`since_start_ms`).
static SENT_TO: Mutex<Vec<((i32, i32), u64)>> = Mutex::new(Vec::new());
/// On a loaded PC a move of the user's may be looked at so much later than it happened.
const LATE_MS: u64 = 40;

/// NOVA sends the pointer there.
fn sent(sent: &mut Vec<((i32, i32), u64)>, to: (i32, i32), now_ms: u64) {
    if sent.last().is_some_and(|last| last.0 == to) {
        return;
    }
    // Where it was when the oldest of these moves came: one more than the late ones.
    while sent.get(1).is_some_and(|next| now_ms.saturating_sub(next.1) > LATE_MS) {
        sent.remove(0);
    }
    sent.push((to, now_ms));
}

/// How far the user's own move goes that would end at `to`; `at`: where the pointer may have been.
/// Windows adds a move to where the pointer was when the hand moved, and NOVA may have sent it
/// elsewhere since then: NOVA's own way must not count as the user's.
fn went(to: (i32, i32), at: [Option<(i32, i32)>; 2], sent: &[((i32, i32), u64)], now_ms: u64) -> f64 {
    let far = |from: (i32, i32)| f64::from(to.0 - from.0).hypot(f64::from(to.1 - from.1));
    let late = sent.iter().enumerate().filter(|(i, _)| sent.get(i + 1).is_none_or(|next| now_ms.saturating_sub(next.1) <= LATE_MS)).map(|(_, sent)| sent.0);
    at.into_iter().flatten().chain(late).map(far).min_by(f64::total_cmp).unwrap_or(0.0)
}

/// When the user last answered one of NOVA's questions (`since_start_ms`).
static ANSWERED: AtomicU64 = AtomicU64::new(0);
/// So long after that the hand is still on its way back from the button.
const HAND_LEAVES_MS: u64 = 900;

/// The user said yes or no to a question, most likely with the mouse.
pub fn answered() {
    ANSWERED.store(since_start_ms(), Ordering::Relaxed);
}

/// The user's own input while NOVA Live works, to tell a wish to take over from a resting hand.
#[derive(Default)]
struct Own {
    moved: f64,
    moved_since: u64,
    keys: u32,
    keys_since: u64,
    last_key: (u32, u64),
}

static OWN: Mutex<Own> = Mutex::new(Own { moved: 0.0, moved_since: 0, keys: 0, keys_since: 0, last_key: (0, 0) });
/// Shaking the mouse: so many pixels within so long.
const SHAKEN: f64 = 3000.0;
const SHAKEN_MS: u64 = 1200;
/// Typing: so many different presses within so long.
const TYPED: u32 = 3;
const TYPED_MS: u64 = 1500;

/// What happens with one of the user's own events.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    /// It goes where it was meant to go.
    Pass,
    /// It goes nowhere: a nudge would bend the stroke NOVA draws right now.
    Hold,
    /// The user takes over.
    Stop,
}

/// NOVA Live: whoever asked by voice often still has a hand on the mouse, plays on or watches
/// something. Only what is clearly meant takes over; the rest doesn't get into NOVA's strokes.
fn in_live(own: &mut Own, event: UserInput, busy: bool, now_ms: u64) -> Verdict {
    match event {
        UserInput::Key { vk: 0x1B } => Verdict::Stop,
        // Between two steps the PC is the user's.
        _ if !busy => Verdict::Pass,
        UserInput::Move { by } => {
            if now_ms.saturating_sub(own.moved_since) > SHAKEN_MS {
                (own.moved, own.moved_since) = (0.0, now_ms);
            }
            own.moved += by;
            if own.moved >= SHAKEN { Verdict::Stop } else { Verdict::Hold }
        }
        UserInput::Wheel => Verdict::Hold,
        UserInput::Press { .. } => Verdict::Stop,
        UserInput::Key { vk } => {
            // Shift, Ctrl, Alt, Windows, volume, media and F keys (push-to-talk) aren't typing,
            // and a key that is held repeats itself.
            let typed = !matches!(vk, 0x10..=0x14 | 0x5B..=0x5D | 0x70..=0x87 | 0xA0..=0xB7);
            let repeated = own.last_key.0 == vk && now_ms.saturating_sub(own.last_key.1) < 600;
            own.last_key = (vk, now_ms);
            if !typed || repeated {
                return Verdict::Pass;
            }
            if now_ms.saturating_sub(own.keys_since) > TYPED_MS {
                (own.keys, own.keys_since) = (0, now_ms);
            }
            own.keys += 1;
            if own.keys >= TYPED { Verdict::Stop } else { Verdict::Pass }
        }
    }
}

/// Decides about one event of the user's own.
fn judge(event: UserInput, now_ms: u64) -> Verdict {
    if QUICK.load(Ordering::SeqCst) && TAKEOVER.load(Ordering::SeqCst) && !RELAXED.load(Ordering::SeqCst) {
        note(event);
        return in_live(&mut lock(&OWN), event, hands_busy(now_ms), now_ms);
    }
    if on_user_input(event, now_ms) { Verdict::Stop } else { Verdict::Pass }
}

/// Never near zero: that stands for "never".
fn since_start_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 60_000
}

/// The user's own mouse moved: true once that is a real movement.
fn user_moved(now_ms: u64, by: f64) -> bool {
    let by = by.round().max(0.0) as u32;
    // Whoever just clicked "Erlauben" takes the hand off the mouse, and NOVA begins at once.
    if now_ms.saturating_sub(ANSWERED.load(Ordering::Relaxed)) < HAND_LEAVES_MS {
        MOVE_BURST_START.store(0, Ordering::Relaxed);
        return false;
    }
    let start = MOVE_BURST_START.load(Ordering::Relaxed);
    if now_ms.saturating_sub(start) > MOVE_BURST_MS {
        MOVE_BURST_START.store(now_ms, Ordering::Relaxed);
        MOVE_BURST.store(1, Ordering::Relaxed);
        MOVE_FAR.store(by, Ordering::Relaxed);
        return false;
    }
    let far = MOVE_FAR.fetch_add(by, Ordering::Relaxed) + by;
    MOVE_BURST.fetch_add(1, Ordering::Relaxed) + 1 >= MOVES_TO_TAKE_OVER && far >= FAR_TO_TAKE_OVER
}

/// What the user just did, as the hook reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UserInput {
    /// So many pixels.
    Move { by: f64 },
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
        UserInput::Move { .. } if relaxed => false,
        UserInput::Wheel if relaxed => false,
        UserInput::Key { vk } if relaxed => RELAXED_STOP_KEYS.contains(&vk),
        UserInput::Move { by } => user_moved(now_ms, by),
        UserInput::Press { .. } | UserInput::Wheel | UserInput::Key { .. } => true,
    }
}

/// Somebody may be waiting for just this click, or for Esc.
fn note(event: UserInput) {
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
}

/// Outside NOVA Live: `true` = NOVA stops.
fn on_user_input(event: UserInput, now_ms: u64) -> bool {
    note(event);
    if !TAKEOVER.load(Ordering::SeqCst) {
        return false;
    }
    stops(event, RELAXED.load(Ordering::SeqCst), now_ms)
}

fn user_took_over() {
    TAKEOVER.store(false, Ordering::SeqCst);
    eprintln!("[NOVA] Control handed back: the user used {}", lock(&TRIGGER));
    stop("Gestoppt: Du hast Maus oder Tastatur wieder übernommen. NOVA macht erst weiter, wenn du es sagst.");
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
    *lock(&OWN) = Own::default();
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

/// A bot plays, and the user may look around.
pub fn in_relaxed_takeover() -> bool {
    in_takeover() && RELAXED.load(Ordering::SeqCst)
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
        if check().is_err() {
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

/// The same behind `above`: what a click hits once that window lets the mouse through.
pub fn window_behind(above: isize, x: i32, y: i32) -> Option<(isize, u32)> {
    win::window_behind(above, x, y)
}

/// Whether a window lies over all the others, whichever is in front.
pub fn stays_on_top(window: isize) -> bool {
    win::stays_on_top(window)
}

/// The window a dialog belongs to; any other window is its own.
pub fn owner_of(window: isize) -> isize {
    win::owner_of(window)
}

pub fn foreground() -> Option<isize> {
    win::foreground()
}

/// Whether a screen shows this point. Windows sends the pointer to the nearest edge otherwise.
pub fn on_a_screen(x: i32, y: i32) -> bool {
    win::on_a_screen(x, y)
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::Ordering;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromPoint, MONITOR_DEFAULTTONULL};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
        MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, ClipCursor, GetAncestor, GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, WindowFromPoint, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GW_HWNDNEXT, WINDOW_EX_STYLE, WS_EX_TOPMOST, WS_EX_TRANSPARENT, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WH_KEYBOARD_LL,
        WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    use super::{Button, Key, UserInput, HOOK_THREAD, NOVA_INPUT};

    fn send(events: &[INPUT]) -> Result<(), String> {
        // SAFETY: the slice is valid for the call and the size matches INPUT.
        let sent = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
        super::LAST_SENT.store(super::since_start_ms(), Ordering::Relaxed);
        if sent as usize == events.len() {
            Ok(())
        } else {
            Err("Windows lässt NOVA hier nicht an Maus und Tastatur. Das vordere Fenster läuft vermutlich mit Administratorrechten.".into())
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

    fn moved_to(x: i32, y: i32) -> Result<INPUT, String> {
        // SAFETY: plain metrics.
        let (vx, vy, vw, vh) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        if vw <= 1 || vh <= 1 {
            return Err("Windows hat die Bildschirmgröße nicht verraten".into());
        }
        let nx = (((x - vx) as f64 + 0.5) * 65536.0 / vw as f64).round() as i32;
        let ny = (((y - vy) as f64 + 0.5) * 65536.0 / vh as f64).round() as i32;
        super::sent(&mut super::lock(&super::SENT_TO), (x, y), super::since_start_ms());
        Ok(mouse(nx.clamp(0, 65535), ny.clamp(0, 65535), 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK))
    }

    pub fn move_absolute(x: i32, y: i32) -> Result<(), String> {
        send(&[moved_to(x, y)?])
    }

    pub fn move_relative(dx: i32, dy: i32) -> Result<(), String> {
        send(&[mouse(dx, dy, 0, MOUSEEVENTF_MOVE)])
    }

    /// `at`: exactly there; nothing can come in between the way there and the button.
    pub fn button(button: Button, down: bool, at: Option<(i32, i32)>) -> Result<(), String> {
        // Windows takes "left" for the button on the left of the mouse. For whoever swapped the two
        // (left-handed) that one is the right click.
        // SAFETY: a plain metric.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let flags = match (on_the_mouse(button, swapped), down) {
            (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (Button::Left, false) => MOUSEEVENTF_LEFTUP,
            (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
            (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        let press = mouse(0, 0, 0, flags);
        match at {
            Some((x, y)) => send(&[moved_to(x, y)?, press]),
            None => send(&[press]),
        }
    }

    pub(super) fn on_the_mouse(button: Button, swapped: bool) -> Button {
        match (button, swapped) {
            (Button::Left, true) => Button::Right,
            (Button::Right, true) => Button::Left,
            (button, _) => button,
        }
    }

    /// Lets the pointer out of the window that keeps it to itself.
    pub fn let_loose() {
        // SAFETY: no rectangle: the pointer may go everywhere.
        let _ = unsafe { ClipCursor(None) };
    }

    pub fn on_a_screen(x: i32, y: i32) -> bool {
        // SAFETY: only asks which display a point is on (none: null).
        !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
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

    pub fn window_behind(above: isize, x: i32, y: i32) -> Option<(isize, u32)> {
        let mut window = HWND(above as *mut core::ffi::c_void);
        // SAFETY: plain queries; a window that goes away meanwhile just fails.
        unsafe {
            while let Ok(next) = GetWindow(window, GW_HWNDNEXT) {
                window = next;
                let mut rect = RECT::default();
                let through = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32).contains(WS_EX_TRANSPARENT);
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), size_of::<u32>() as u32);
                if through || cloaked != 0 || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() || GetWindowRect(window, &mut rect).is_err() {
                    continue;
                }
                if x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(window, Some(&mut pid));
                    return Some((window.0 as isize, pid));
                }
            }
        }
        None
    }

    pub fn stays_on_top(window: isize) -> bool {
        // SAFETY: a plain query; a window that has gone away has no style.
        WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(HWND(window as *mut core::ffi::c_void), GWL_EXSTYLE) } as u32).contains(WS_EX_TOPMOST)
    }

    pub fn owner_of(window: isize) -> isize {
        // SAFETY: a plain query; a window that has gone away has none.
        let owner = unsafe { GetAncestor(HWND(window as *mut core::ffi::c_void), GA_ROOTOWNER) };
        if owner.0.is_null() { window } else { owner.0 as isize }
    }

    pub fn foreground() -> Option<isize> {
        // SAFETY: plain query.
        let window = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        (!window.0.is_null()).then_some(window.0 as isize)
    }

    /// Where the user's own last move put the pointer.
    static PUT: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);

    /// How far this move of the user's goes. The pointer is still where it was, `to` is where the
    /// move would put it.
    fn own_way(to: (i32, i32)) -> f64 {
        let from = [cursor(), *super::lock(&PUT)];
        super::went(to, from, &super::lock(&super::SENT_TO), super::since_start_ms())
    }

    /// The user's button whose way up belongs to a press that went nowhere (0: none).
    static LETTING_GO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let ours = info.flags & LLMHF_INJECTED != 0 && info.dwExtraInfo == NOVA_INPUT;
            if ours {
                super::OURS_SEEN.fetch_add(1, Ordering::Relaxed);
            } else {
                let message = wparam.0 as u32;
                if matches!(message, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP) && LETTING_GO.compare_exchange(message, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                    return LRESULT(1);
                }
                let event = match message {
                    WM_MOUSEMOVE => Some(UserInput::Move { by: own_way((info.pt.x, info.pt.y)) }),
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => Some(UserInput::Press { x: info.pt.x, y: info.pt.y }),
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(UserInput::Wheel),
                    _ => None,
                };
                if let Some(event) = event {
                    let pressed = matches!(event, UserInput::Press { .. });
                    if pressed {
                        LETTING_GO.store(0, Ordering::Relaxed);
                    }
                    // In Live the pointer was NOVA's a moment ago and the user couldn't aim: their
                    // click means "stop", not another dot in the picture or a poured colour.
                    let aimless = pressed && super::in_takeover() && super::QUICK.load(Ordering::SeqCst) && !super::in_relaxed_takeover();
                    match super::judge(event, super::since_start_ms()) {
                        super::Verdict::Pass => *super::lock(&PUT) = Some((info.pt.x, info.pt.y)),
                        super::Verdict::Hold => return LRESULT(1),
                        super::Verdict::Stop => {
                            *super::lock(&super::TRIGGER) = format!("mouse {:#x} flags {:#x} extra {:#x}", wparam.0, info.flags, info.dwExtraInfo);
                            super::user_took_over();
                            if aimless {
                                // Down and up are neighbours for each button (WM_LBUTTONDOWN + 1 …).
                                LETTING_GO.store(message + 1, Ordering::Relaxed);
                                return LRESULT(1);
                            }
                        }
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
            if !ours && super::judge(UserInput::Key { vk: info.vkCode }, super::since_start_ms()) == super::Verdict::Stop {
                *super::lock(&super::TRIGGER) = format!("key {:#x} flags {:#x} extra {:#x}", info.vkCode, info.flags.0, info.dwExtraInfo);
                super::user_took_over();
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// A quit was posted to the hook thread and it hasn't ended yet.
    static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// One at a time: a request may end while the next one begins, and the watch must neither be
    /// taken away from that one nor run twice (every move of the user would count double).
    static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Starts the watch thread if it isn't running. Low-level hooks only while needed:
    /// they sit in the path of every key press on the PC.
    pub fn ensure_hook() {
        let _one = super::lock(&CHANGING);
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
                // Every move of the mouse waits for this thread, the user's and NOVA's, and Windows
                // drops a watch that is slow to answer: busy cores (speech recognition) must not
                // keep it waiting.
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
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
        let _one = super::lock(&CHANGING);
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
    const NO: &str = "Maus und Tastatur steuern geht nur unter Windows";
    pub fn cursor() -> Option<(i32, i32)> {
        None
    }
    pub fn move_absolute(_: i32, _: i32) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn move_relative(_: i32, _: i32) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn button(_: Button, _: bool, _: Option<(i32, i32)>) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn let_loose() {}
    pub fn on_a_screen(_: i32, _: i32) -> bool {
        true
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
    pub fn window_behind(_: isize, _: i32, _: i32) -> Option<(isize, u32)> {
        None
    }
    pub fn stays_on_top(_: isize) -> bool {
        false
    }
    pub fn owner_of(window: isize) -> isize {
        window
    }
    pub fn foreground() -> Option<isize> {
        None
    }
    pub fn ensure_hook() {}
    pub fn release_hook_if_idle() {}
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Held by every test that touches the global flags, so they don't race each other.
    pub(crate) static FLAGS: Mutex<()> = Mutex::new(());

    #[test]
    fn a_stroke_reaches_its_corners_and_stays_round() {
        let square = [(0, 0), (100, 0), (100, 50), (0, 50), (0, 0)];
        let way = beats(&square, 16.0);
        assert!(square[1..].iter().all(|corner| way.contains(&(*corner, true))), "{way:?}");
        assert_eq!(way.iter().filter(|(_, turns)| *turns).count(), 4);
        assert!((18..=26).contains(&way.len()), "quick: {}", way.len());
        // There and back on the same line is a turn too, and every few pixels on a slope are none.
        assert_eq!(beats(&[(0, 0), (50, 0), (20, 0)], 500.0), [((50, 0), true), ((20, 0), true)]);
        let slope: Vec<(i32, i32)> = (0..=100).map(|i| (i * 3, i * 2)).collect();
        assert_eq!(beats(&slope, 500.0), [((300, 200), true)]);
        // A circle stays round without a point for every degree.
        for radius in [8.0, 20.0, 60.0, 200.0] {
            let round: Vec<(i32, i32)> = (0..=90).map(|i| f64::from(i) / 90.0 * std::f64::consts::TAU).map(|a| ((400.0 + radius * a.cos()).round() as i32, (400.0 + radius * a.sin()).round() as i32)).collect();
            let way = beats(&round, 500.0);
            assert!((8..=64).contains(&way.len()) && way.last().map(|w| w.0) == round.last().copied(), "{radius}: {}", way.len());
            for pair in way.windows(2) {
                let middle = (f64::from(pair[0].0.0 + pair[1].0.0) / 2.0, f64::from(pair[0].0.1 + pair[1].0.1) / 2.0);
                assert!((radius - (middle.0 - 400.0).hypot(middle.1 - 400.0)).abs() < 2.0, "{radius}: {middle:?}");
            }
        }
        assert!(beats(&[(5, 5)], 16.0).is_empty());
    }

    #[test]
    fn a_pen_waits_at_corners_and_hurries_round_a_curve() {
        let waits = |points: &[(i32, i32)]| {
            let way = beats(points, 70.0);
            (0..way.len()).filter(|i| way[*i].1).map(|i| sharp(points[0], &way, i)).collect::<Vec<f64>>()
        };
        // Corners, the end of a line, a line back on itself, and a small step: all of the time.
        for corners in [&[(0, 0), (300, 0), (300, 200), (0, 200), (0, 0)][..], &[(0, 0), (50, 0), (20, 0)], &[(0, 0), (4, 0), (4, 4), (0, 4)], &[(0, 0), (200, 0), (300, 100)]] {
            assert!(waits(corners).iter().all(|share| *share == 1.0), "{corners:?}: {:?}", waits(corners));
        }
        // Of a curve that crosses itself each piece goes on from where the last one ended.
        let eight: Vec<(i32, i32)> = (0..=90).map(|i| f64::from(i) / 90.0 * std::f64::consts::TAU).map(|a| ((400.0 + 200.0 * a.sin()).round() as i32, (300.0 + 150.0 * (2.0 * a).sin()).round() as i32)).collect();
        let (mut at, mut went) = (0, vec![eight[0]]);
        for (turn, _) in beats(&eight, 500.0) {
            let (along, there) = between(&eight, at, turn);
            assert!(there > at, "{turn:?}");
            went.extend(along.into_iter().chain([turn]));
            at = there;
        }
        let far = |way: &[(i32, i32)]| way.windows(2).map(|p| f64::from(p[1].0 - p[0].0).hypot(f64::from(p[1].1 - p[0].1))).sum::<f64>();
        assert!(at == 90 && (far(&went) - far(&eight)).abs() < 8.0 && went.windows(2).all(|p| far(p) < 60.0), "{went:?}");
        // Round a cat's head what lies between two pictures is about a pixel off at most, and it takes a
        // third less.
        let (rx, ry) = (173.0, 138.0);
        let head: Vec<(i32, i32)> = (0..=72).map(|i| f64::from(i) / 72.0 * std::f64::consts::TAU).map(|a| ((600.0 + rx * a.cos()).round() as i32, (400.0 + ry * a.sin()).round() as i32)).collect();
        let shares = waits(&head);
        let all: f64 = shares.iter().sum();
        assert!(all < shares.len() as f64 * 0.75 && all > std::f64::consts::TAU / (2.0 * (1.0 - 1.25 / rx).acos()), "{all} of {}", shares.len());
    }

    #[test]
    fn in_live_only_what_is_meant_takes_over() {
        let moves = |own: &mut Own, count: u64, by: f64, every: u64| (0..count).map(|i| in_live(own, UserInput::Move { by }, true, 5_000 + i * every)).collect::<Vec<_>>();
        // A hand on a gaming mouse: a thousand reports a second, a pixel or two each.
        assert!(moves(&mut Own::default(), 1500, 1.5, 1).iter().all(|v| *v == Verdict::Hold));
        // Shaken hard.
        assert!(moves(&mut Own::default(), 400, 12.0, 2).contains(&Verdict::Stop));
        // Between two steps the mouse is the user's, and it takes nothing over.
        let mut own = Own::default();
        assert_eq!(in_live(&mut own, UserInput::Move { by: 900.0 }, false, 1), Verdict::Pass);
        assert_eq!(in_live(&mut own, UserInput::Press { x: 1, y: 1 }, false, 1), Verdict::Pass);
        assert_eq!(in_live(&mut own, UserInput::Press { x: 1, y: 1 }, true, 1), Verdict::Stop);
        assert_eq!(in_live(&mut own, UserInput::Key { vk: 0x1B }, false, 1), Verdict::Stop);
        // W held in a game, push-to-talk and a single key: no. Typing: yes.
        let mut key = |vk: u32, at: u64| in_live(&mut own, UserInput::Key { vk }, true, at);
        assert!((0..40).all(|i| key(0x57, 10_000 + i * 33) == Verdict::Pass) && key(0x74, 11_400) == Verdict::Pass && key(0xA0, 11_410) == Verdict::Pass);
        assert_eq!([key(0x41, 20_000), key(0x42, 20_150), key(0x43, 20_300)], [Verdict::Pass, Verdict::Pass, Verdict::Stop]);
    }

    #[test]
    fn a_bot_lets_the_user_look_around() {
        // Baritone plays: looking around, scrolling, chat and other keys are fine.
        assert!(!stops(UserInput::Move { by: 20.0 }, true, 0));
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
        let _one = lock(&FLAGS);
        reset();
        TAKEOVER.store(false, Ordering::SeqCst);
        assert!(!on_user_input(UserInput::Key { vk: 0x41 }, 0));
        assert!(!on_user_input(UserInput::Press { x: 1, y: 1 }, 0));

        TAKEOVER.store(true, Ordering::SeqCst);
        MOVE_BURST.store(0, Ordering::SeqCst);
        MOVE_BURST_START.store(0, Ordering::SeqCst);
        // A nudge of the desk: a few moves, then a pause.
        let base = 10_000;
        assert!(!(0..3).any(|i| on_user_input(UserInput::Move { by: 20.0 }, base + i * 10)));
        // A hand on the mouse: many moves within a moment.
        let later = base + 2_000;
        let took_over = (0..MOVES_TO_TAKE_OVER as u64).map(|i| on_user_input(UserInput::Move { by: 20.0 }, later + i * 8)).any(|stop| stop);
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

    #[test]
    fn stopped_work_stays_stopped_when_the_next_request_begins() {
        let _one = lock(&FLAGS);
        reset();
        // An app holds the thread for a while; meanwhile comes "Stopp", and then the next wish.
        let old = errand();
        assert!(old.run(check).is_ok());
        stop("Stopped by test");
        assert_eq!(old.run(called_off), Err("Stopped by test".into()));
        reset();
        assert!(old.run(check).is_err() && old.run(|| pause(Duration::from_secs(5))).is_err(), "the old picture must not go on");
        assert!(errand().run(check).is_ok(), "the new one may");
        // "Stopp" twice, and typing in between: the second one counts as well.
        assert!(stopped_at().is_none(), "the old stop is over");
        stop("Stopped by test");
        assert!(stopped_at().is_some_and(|at| at.elapsed() < Duration::from_secs(60)));
        let typing = errand();
        assert!(typing.run(called_off).is_ok());
        stop("Stopped by test");
        assert!(typing.run(called_off).is_err());
        reset();
        assert!(check().is_ok() && called_off().is_ok(), "so may what nobody's request is behind");
        // An answer that broke off ends what it began, and the hands stay free.
        let begun = errand();
        call_off();
        assert!(begun.run(check).is_err() && !stopped() && errand().run(check).is_ok());
    }

    #[test]
    fn the_hand_that_just_said_yes_may_leave_the_mouse() {
        let _one = lock(&FLAGS);
        TAKEOVER.store(true, Ordering::SeqCst);
        ANSWERED.store(50_000, Ordering::Relaxed);
        let moves = |from: u64| (0..20).any(|i| on_user_input(UserInput::Move { by: 20.0 }, from + i * 8));
        assert!(!moves(50_100), "the way back from the button");
        assert!(on_user_input(UserInput::Press { x: 1, y: 1 }, 50_300), "a click is meant");
        assert!(moves(50_000 + HAND_LEAVES_MS), "and later the hand is too");
        ANSWERED.store(0, Ordering::Relaxed);
        TAKEOVER.store(false, Ordering::SeqCst);
    }

    #[test]
    fn the_island_can_be_clicked_while_the_ai_thinks() {
        let _one = lock(&FLAGS);
        TAKEOVER.store(false, Ordering::SeqCst);
        assert!(!has_the_mouse());
        assert!(by_itself(has_the_mouse), "Live's own click goes past it");
        assert!(!has_the_mouse());
        TAKEOVER.store(true, Ordering::SeqCst);
        let sent = LAST_SENT.swap(0, Ordering::Relaxed);
        lock(&SENT_TO).clear();
        assert!(!has_the_mouse(), "Live, and the hands rest");
        LAST_SENT.store(since_start_ms(), Ordering::Relaxed);
        assert!(has_the_mouse());
        LAST_SENT.store(0, Ordering::Relaxed);
        // Between two strokes of a shape NOVA looks, and that may take a while.
        let click = || judge(UserInput::Press { x: 1, y: 1 }, since_start_ms());
        assert_eq!((at_it(click), click()), (Verdict::Stop, Verdict::Pass));
        LAST_SENT.store(sent, Ordering::Relaxed);
        set_quick(false);
        assert!(has_the_mouse(), "outside Live it is NOVA's until the request ends");
        TAKEOVER.store(false, Ordering::SeqCst);
        // Nothing was done yet: the first moments after the start don't count as busy.
        assert!(since_start_ms() > HANDS_BUSY_MS);
    }

    #[test]
    fn novas_own_jump_is_not_the_users() {
        let mut way = Vec::new();
        for (to, at) in [((0, 700), 100), ((100, 100), 900), ((600, 400), 1_000), ((620, 400), 1_010), ((620, 400), 1_020)] {
            sent(&mut way, to, at);
        }
        assert_eq!(way, [((100, 100), 900), ((600, 400), 1_000), ((620, 400), 1_010)]);
        // The hand moved two pixels, just before NOVA sent the pointer on.
        assert_eq!(went((102, 100), [Some((620, 400)), None], &way, 1_015), 2.0);
        assert_eq!(went((600, 402), [Some((620, 400)), None], &way, 1_015), 2.0);
        assert_eq!(went((620, 402), [Some((600, 400)), None], &way, 1_015), 2.0);
        // Nobody is that late: the user moves the pointer from where NOVA left it.
        assert_eq!(went((600, 400), [Some((620, 400)), None], &way, 2_000), 20.0);
        // Far from where NOVA was, the user's way counts whole.
        assert_eq!(went((900, 900), [Some((900, 860)), None], &way, 1_015), 40.0);
        assert_eq!(went((900, 900), [Some((620, 400)), Some((900, 890))], &way, 1_015), 10.0, "and from where they put it last");
        assert_eq!(went((5, 5), [None, None], &[], 0), 0.0);
    }

    #[test]
    #[cfg(windows)]
    fn a_left_click_is_one_for_the_left_handed_too() {
        assert_eq!((win::on_the_mouse(Button::Left, true), win::on_the_mouse(Button::Right, true)), (Button::Right, Button::Left));
        for button in [Button::Left, Button::Right, Button::Middle] {
            assert_eq!(win::on_the_mouse(button, false), button);
        }
        assert_eq!(win::on_the_mouse(Button::Middle, true), Button::Middle);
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
