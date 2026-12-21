//! NOVA's start: the dock, the island and the desktop widgets appear together, not one after
//! another as each page happens to finish. Every surface NOVA expects is held back until its page
//! has drawn (`ready`); once all have, or after `MOST_WAIT` at the latest, all are shown in the
//! same moment, and only then does Windows' taskbar make way for the dock (`wait`).
//!
//! The gate is closed once, at the start (`arm`). Once open it stays open: what happens while
//! NOVA runs (a surface switched on later, a reload, a game ending) shows at once, as before.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// The dock's window has drawn its bar (`dock_bounds`).
pub const DOCK: &str = "dock";
/// The island's page has loaded (`island_ready`).
pub const ISLAND: &str = "island";
/// A desktop widget window has drawn (`desktop_layer_bounds`).
pub const DESKTOP: &str = "desktop";

/// Nothing stays hidden longer than this, whatever a page does.
pub const MOST_WAIT: Duration = Duration::from_secs(4);

type Show = Box<dyn FnOnce() + Send>;

/// Which surfaces are still awaited, and what waits for them. `T` is a show (a test uses plain
/// values).
#[derive(Debug)]
struct Gate<T> {
    armed: bool,
    closed: bool,
    waiting: BTreeSet<&'static str>,
    held: Vec<T>,
}

impl<T> Gate<T> {
    const fn new() -> Self {
        Self { armed: false, closed: false, waiting: BTreeSet::new(), held: Vec::new() }
    }

    /// Closes the gate for these surfaces; none expected: it stays open. Only once.
    fn arm(&mut self, expected: &[&'static str]) -> bool {
        if self.armed || expected.is_empty() {
            return false;
        }
        self.armed = true;
        self.closed = true;
        self.waiting = expected.iter().copied().collect();
        true
    }

    /// The show to do now (the gate is open), or nothing: it waits for the others.
    fn hold(&mut self, show: T) -> Option<T> {
        if self.closed {
            self.held.push(show);
            None
        } else {
            Some(show)
        }
    }

    /// A surface has drawn: the shows to do now if it was the last one awaited.
    fn ready(&mut self, surface: &str) -> Vec<T> {
        if !self.closed {
            return Vec::new();
        }
        self.waiting.remove(surface);
        if self.waiting.is_empty() { self.open() } else { Vec::new() }
    }

    /// Opens the gate (all are there, or the time is up): everything held, in order.
    fn open(&mut self) -> Vec<T> {
        self.closed = false;
        self.waiting.clear();
        std::mem::take(&mut self.held)
    }
}

static GATE: Mutex<Gate<Show>> = Mutex::new(Gate::new());
/// When the gate was armed, and the surfaces that missed `MOST_WAIT`: how long a start really takes
/// goes to the console, so the limit can be tuned from real starts.
static ARMED: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
static OPENED: Condvar = Condvar::new();

fn gate() -> std::sync::MutexGuard<'static, Gate<Show>> {
    GATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Everything held is shown, in one go, and whoever waits (the taskbar) goes on.
fn run(shows: Vec<Show>) {
    OPENED.notify_all();
    for show in shows {
        show();
    }
}

/// At the start, before any surface is built: these surfaces appear together. Opens by itself
/// after `MOST_WAIT`.
pub fn arm(expected: &[&'static str]) {
    if !gate().arm(expected) {
        return;
    }
    *ARMED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((Instant::now(), Vec::new()));
    std::thread::spawn(|| {
        std::thread::sleep(MOST_WAIT);
        let shows = {
            let mut gate = gate();
            if !gate.closed {
                return;
            }
            eprintln!("[NOVA] Not every surface drew in time ({:?}): all are shown now.", gate.waiting);
            if let Some((_, missed)) = ARMED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_mut() {
                missed.extend(gate.waiting.iter().map(|surface| surface.to_string()));
            }
            gate.open()
        };
        run(shows);
    });
}

/// Shows a surface: now, or with the others once all have drawn. `show` checks again whether it
/// is still wanted then (a game may have come up meanwhile). Call it with no lock held that
/// `show` takes.
pub fn show(show: impl FnOnce() + Send + 'static) {
    let now = gate().hold(Box::new(show));
    if let Some(show) = now {
        show();
    }
}

/// `surface` has drawn. The last one awaited shows them all. Call it with no lock held that a
/// show takes.
pub fn ready(surface: &str) {
    let (shows, all) = {
        let mut gate = gate();
        let was = gate.closed;
        let shows = gate.ready(surface);
        (shows, was && !gate.closed)
    };
    if let Some((armed, missed)) = ARMED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_mut() {
        if all {
            eprintln!("[NOVA] Every surface drew after {} ms: all are shown now.", armed.elapsed().as_millis());
        } else if let Some(at) = missed.iter().position(|late| late == surface) {
            missed.remove(at);
            eprintln!("[NOVA] {surface} drew after {} ms.", armed.elapsed().as_millis());
        }
    }
    run(shows);
}

/// NOVA is starting and its surfaces are still held back.
pub fn holding() -> bool {
    gate().closed
}

/// Waits (at most `MOST_WAIT`) until the surfaces are shown: Windows' taskbar goes only when the
/// dock appears, not earlier. Returns at once while NOVA runs.
pub fn wait() {
    let mut gate = gate();
    let mut left = MOST_WAIT + Duration::from_millis(250);
    while gate.closed && !left.is_zero() {
        let started = std::time::Instant::now();
        gate = match OPENED.wait_timeout(gate, left) {
            Ok((gate, _)) => gate,
            Err(poisoned) => poisoned.into_inner().0,
        };
        left = left.saturating_sub(started.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unarmed_gate_shows_at_once() {
        let mut gate = Gate::new();
        assert_eq!(gate.hold(1), Some(1));
        assert!(gate.ready(DOCK).is_empty());
    }

    #[test]
    fn nothing_expected_keeps_it_open() {
        let mut gate = Gate::new();
        assert!(!gate.arm(&[]));
        assert_eq!(gate.hold("dock"), Some("dock"));
    }

    #[test]
    fn all_appear_when_the_last_one_has_drawn() {
        let mut gate = Gate::new();
        assert!(gate.arm(&[DOCK, ISLAND, DESKTOP]));
        assert_eq!(gate.hold("dock"), None);
        assert!(gate.ready(DOCK).is_empty());
        assert_eq!(gate.hold("island"), None);
        assert!(gate.ready(ISLAND).is_empty());
        // A second desktop window, still held.
        assert_eq!(gate.hold("desktop 1"), None);
        assert_eq!(gate.hold("desktop 2"), None);
        assert_eq!(gate.ready(DESKTOP), vec!["dock", "island", "desktop 1", "desktop 2"]);
        // Open from now on: later shows happen at once.
        assert_eq!(gate.hold("dock again"), Some("dock again"));
        assert!(gate.ready(DOCK).is_empty());
    }

    #[test]
    fn a_surface_ready_twice_or_unexpected_does_not_open_early() {
        let mut gate = Gate::new();
        gate.arm(&[DOCK, ISLAND]);
        assert_eq!(gate.hold(1), None);
        assert!(gate.ready(DOCK).is_empty());
        assert!(gate.ready(DOCK).is_empty());
        assert!(gate.ready(DESKTOP).is_empty());
        assert!(gate.closed);
        assert_eq!(gate.ready(ISLAND), vec![1]);
    }

    #[test]
    fn the_timeout_opens_with_surfaces_missing() {
        let mut gate = Gate::new();
        gate.arm(&[DOCK, ISLAND]);
        assert_eq!(gate.hold(1), None);
        assert!(gate.ready(DOCK).is_empty());
        assert_eq!(gate.open(), vec![1]);
        assert!(!gate.closed);
        assert!(gate.ready(ISLAND).is_empty());
        assert_eq!(gate.hold(2), Some(2));
    }

    #[test]
    fn armed_only_once() {
        let mut gate: Gate<u8> = Gate::new();
        assert!(gate.arm(&[DOCK]));
        assert!(!gate.arm(&[ISLAND]));
        assert!(gate.waiting.contains(DOCK) && !gate.waiting.contains(ISLAND));
        gate.open();
        // Opened at the start: nothing is held again while NOVA runs.
        assert!(!gate.arm(&[ISLAND]));
        assert_eq!(gate.hold(3), Some(3));
    }
}
