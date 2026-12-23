//! Cutting in: while NOVA reads a reply aloud, the user just starts talking and NOVA
//! falls silent and listens. The microphone runs only while NOVA speaks; its level is
//! looked at in memory, ~20 ms at a time, and never recorded, stored or sent.
//!
//! With headphones NOVA can't hear itself, so a voice in the microphone is the user's.
//! Through speakers it would hear its own voice: there, by default, it doesn't listen
//! at all, and when the user wants it anyway only a voice clearly louder than what the
//! speakers play counts.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::assistant::PANEL_LABEL;

/// → NOVA's engine page: the user started talking over NOVA; stop and listen.
const EVENT_BARGE: &str = "assistant://barge";

/// NOVA says it is still speaking every 30 seconds. Nothing for this long: whoever spoke is
/// gone (the page ended, or hangs), and the microphone closes.
const LEASE: Duration = Duration::from_secs(90);

/// When NOVA may be cut in on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BargeIn {
    /// Only while the sound goes to headphones or a headset.
    #[default]
    Headphones,
    /// Through speakers too, with a stricter ear.
    Always,
    Off,
}

/// The first ~240 ms after NOVA starts: the room's own noise is learned, nothing counts.
const WARMUP_FRAMES: usize = 12;
/// How far above the room's noise a frame must be to count as a voice (dB).
const MARGIN_DB: f32 = 14.0;
/// Through speakers: further above, and loud in itself (dBFS).
const STRICT_MARGIN_DB: f32 = 22.0;
const STRICT_LOUD_DB: f32 = -30.0;
/// Quieter than this is never a voice talking to the PC (dBFS).
const QUIETEST_DB: f32 = -50.0;
/// Of the last 24 frames (~480 ms), this many must be voice: ~300 ms of talking. A key
/// press, a click or a cough is shorter.
const WINDOW_FRAMES: usize = 24;
const VOICED_FRAMES: usize = 15;
/// How fast the noise floor may rise (dB per frame): a fan getting louder is followed,
/// a voice is far too quick for it.
const FLOOR_RISE_DB: f32 = 0.04;

/// Tells a voice in the microphone from the room, one ~20 ms frame at a time.
#[derive(Debug, Clone)]
pub struct BargeDetector {
    strict: bool,
    frames: usize,
    floor_db: f32,
    recent: VecDeque<bool>,
}

impl BargeDetector {
    /// `strict`: the sound comes out of speakers, so NOVA's own voice reaches the microphone.
    pub fn new(strict: bool) -> Self {
        Self { strict, frames: 0, floor_db: 0.0, recent: VecDeque::with_capacity(WINDOW_FRAMES) }
    }

    /// One frame's level (dBFS); true once the user has been talking long enough.
    pub fn push(&mut self, level_db: f32) -> bool {
        let level_db = level_db.max(-100.0);
        self.frames += 1;
        if self.frames == 1 {
            self.floor_db = level_db;
        }
        if self.frames <= WARMUP_FRAMES {
            // Learn the room: the quietest moment so far is its floor.
            self.floor_db = self.floor_db.min(level_db);
            return false;
        }
        let margin = if self.strict { STRICT_MARGIN_DB } else { MARGIN_DB };
        let loud_enough = if self.strict { STRICT_LOUD_DB } else { QUIETEST_DB };
        let voiced = level_db > self.floor_db + margin && level_db > loud_enough;
        // The floor follows the room down at once and up only slowly.
        self.floor_db = if level_db < self.floor_db { level_db } else { self.floor_db + FLOOR_RISE_DB };
        if self.recent.len() == WINDOW_FRAMES {
            self.recent.pop_front();
        }
        self.recent.push_back(voiced);
        self.recent.iter().filter(|&&v| v).count() >= VOICED_FRAMES
    }
}

/// A frame's loudness in dBFS.
pub fn level_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return -100.0;
    }
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    10.0 * power.max(1e-10).log10()
}

/// Whether NOVA listens for the user while it speaks, given where the sound goes.
pub fn listens(mode: BargeIn, headphones: Option<bool>) -> Option<BargeDetector> {
    match (mode, headphones) {
        (BargeIn::Off, _) => None,
        (BargeIn::Headphones, Some(true)) => Some(BargeDetector::new(false)),
        (BargeIn::Headphones, _) => None,
        (BargeIn::Always, Some(true)) => Some(BargeDetector::new(false)),
        (BargeIn::Always, _) => Some(BargeDetector::new(true)),
    }
}

/// Where NOVA's voice goes, for Settings: the device's name, and whether it is worn.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    pub name: String,
    pub headphones: bool,
}

#[cfg(windows)]
pub fn output_device() -> Option<OutputDevice> {
    crate::shell::with_com(false, || super::mic::output_device().ok_or_else(String::new)).ok().map(|(name, headphones)| OutputDevice { name, headphones })
}

#[cfg(not(windows))]
pub fn output_device() -> Option<OutputDevice> {
    None
}

/// NOVA's voice goes into headphones: what a microphone hears meanwhile is the user.
pub fn only_the_user_hears<R: Runtime>(app: &AppHandle<R>) -> bool {
    output_device().is_some_and(|device| device.headphones || crate::agent::prefs(app).worn_outputs.contains(&device.name))
}

/// The one listener at a time, and whether NOVA is speaking right now.
#[derive(Default)]
pub struct BargeState {
    running: AtomicBool,
    speaking: Arc<Speaking>,
}

/// Until when NOVA counts as speaking; None while it doesn't.
#[derive(Default)]
struct Speaking(Mutex<Option<Instant>>);

impl Speaking {
    fn set(&self, speaking: bool, now: Instant) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = speaking.then(|| now + LEASE);
    }

    fn at(&self, now: Instant) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|until| now < until)
    }
}

/// "Stopp" in NOVA Live: a reply being read aloud ends.
pub fn hush<R: Runtime>(app: &AppHandle<R>) {
    if super::nova_speaks(app) {
        let _ = app.emit_to(PANEL_LABEL, EVENT_BARGE, ());
    }
}

/// NOVA started or stopped speaking: listen for the user meanwhile, if wanted here.
pub fn speaking<R: Runtime>(app: &AppHandle<R>, speaking: bool) {
    let state = app.state::<BargeState>();
    state.speaking.set(speaking, Instant::now());
    // NOVA Live has the microphone open: a second stream could leave it without sound.
    if !speaking || crate::nova_live::on() || state.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        listen_while_speaking(&app);
        app.state::<BargeState>().running.store(false, Ordering::SeqCst);
    });
}

#[cfg(windows)]
fn listen_while_speaking<R: Runtime>(app: &AppHandle<R>) {
    let prefs = crate::agent::prefs(app);
    let mode = prefs.barge_in;
    if mode == BargeIn::Off {
        return;
    }
    let speaking = app.state::<BargeState>().speaking.clone();
    let stop = AtomicBool::new(false);
    let _ = crate::shell::with_com(false, || {
        let headphones = super::mic::output_device().map(|(name, worn)| worn || prefs.worn_outputs.contains(&name));
        let Some(mut detector) = listens(mode, headphones) else { return Ok(()) };
        // Windows' noise suppression on: it keeps fans and keys out of the level.
        super::mic::capture_with(&stop, false, |samples, _rate| {
            if !speaking.at(Instant::now()) {
                stop.store(true, Ordering::SeqCst);
            } else if !samples.is_empty() && detector.push(level_db(samples)) {
                let _ = app.emit_to(PANEL_LABEL, EVENT_BARGE, ());
                stop.store(true, Ordering::SeqCst);
            }
        })
        .map_err(|e| format!("{e:?}"))
    });
}

#[cfg(not(windows))]
fn listen_while_speaking<R: Runtime>(_app: &AppHandle<R>) {}

/// Where NOVA's voice goes right now (Settings → "Ins Wort fallen").
#[tauri::command]
pub async fn wake_output_device() -> Result<Option<OutputDevice>, String> {
    tauri::async_runtime::spawn_blocking(output_device).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames of a room at `floor` dBFS with `talk` ranges (frame indices) at `voice` dBFS.
    fn run(detector: &mut BargeDetector, frames: usize, floor: f32, voice: f32, talk: &[std::ops::Range<usize>]) -> Option<usize> {
        (0..frames).find(|i| detector.push(if talk.iter().any(|r| r.contains(i)) { voice } else { floor + (*i % 3) as f32 }))
    }

    #[test]
    fn talking_over_nova_is_heard_after_about_300_ms() {
        let mut detector = BargeDetector::new(false);
        let heard = run(&mut detector, 100, -62.0, -32.0, &[40..80]);
        assert_eq!(heard, Some(40 + VOICED_FRAMES - 1), "after ~300 ms of talking");
    }

    #[test]
    fn keys_clicks_and_a_short_cough_are_not_a_voice() {
        let mut detector = BargeDetector::new(false);
        // A key every 150 ms (one frame each), and a 200 ms cough.
        let keys: Vec<_> = (20..90).step_by(7).map(|i| i..i + 1).chain([95..105]).collect();
        assert_eq!(run(&mut detector, 140, -60.0, -28.0, &keys), None);
    }

    #[test]
    fn nothing_counts_while_the_room_is_being_learned() {
        let mut detector = BargeDetector::new(false);
        assert_eq!(run(&mut detector, WARMUP_FRAMES, -60.0, -25.0, &[0..WARMUP_FRAMES]), None);
    }

    #[test]
    fn a_fan_getting_louder_slowly_is_followed_not_heard() {
        let mut detector = BargeDetector::new(false);
        let heard = (0..600).find(|i| detector.push(-60.0 + *i as f32 * 0.03));
        assert_eq!(heard, None);
    }

    #[test]
    fn through_speakers_only_a_clearly_louder_voice_counts() {
        // NOVA's own voice in the microphone at -40 dBFS: not the user.
        let mut detector = BargeDetector::new(true);
        assert_eq!(run(&mut detector, 100, -62.0, -40.0, &[20..90]), None);
        // The user talking over it, loud and close.
        let mut detector = BargeDetector::new(true);
        assert!(run(&mut detector, 100, -62.0, -24.0, &[20..90]).is_some());
    }

    #[test]
    fn the_microphone_closes_when_nobody_says_anymore_that_nova_speaks() {
        let start = Instant::now();
        let speaking = Speaking::default();
        assert!(!speaking.at(start));
        speaking.set(true, start);
        assert!(speaking.at(start + Duration::from_secs(89)));
        // The page that spoke is gone: no "done" comes, and it ends by itself.
        assert!(!speaking.at(start + LEASE));
        // Still speaking, said again in time: it goes on.
        speaking.set(true, start + Duration::from_secs(60));
        assert!(speaking.at(start + LEASE));
        speaking.set(false, start + Duration::from_secs(100));
        assert!(!speaking.at(start + Duration::from_secs(100)));
    }

    #[test]
    fn headphones_decide_unless_the_user_said_otherwise() {
        assert!(listens(BargeIn::Headphones, Some(true)).is_some_and(|d| !d.strict));
        assert!(listens(BargeIn::Headphones, Some(false)).is_none());
        assert!(listens(BargeIn::Headphones, None).is_none());
        assert!(listens(BargeIn::Always, Some(false)).is_some_and(|d| d.strict));
        assert!(listens(BargeIn::Off, Some(true)).is_none());
    }

    /// Where the sound goes on this PC right now, by hand:
    /// `cargo test --lib -- --ignored prints_the_output_device --nocapture`.
    #[test]
    #[ignore]
    fn prints_the_output_device() {
        println!("{:?}", output_device());
    }

    #[test]
    fn levels_are_in_dbfs() {
        assert!((level_db(&[0.5; 320]) - (-6.02)).abs() < 0.1);
        assert_eq!(level_db(&[]), -100.0);
        assert!(level_db(&[0.0; 320]) <= -99.0);
    }
}
