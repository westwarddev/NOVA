//! Offline speech recognition: Silero VAD finds the phrases, Parakeet turns
//! each one into text as soon as it ends. Used when the user picks it, by
//! itself where it is fast enough, and whenever Windows' recognizer can't be
//! used.
//!
//! Everything outside knows only `Transcriber`, `SpeechDetector` and the
//! events of a turn (`dictation::Event`, whose `Hypothesis` may come as often
//! as it likes): a recognizer that writes along while someone speaks fits in
//! behind them.

pub mod dictation;
pub mod echo;
pub mod live;
pub mod parakeet;
pub mod vad;
pub mod words;

use std::sync::Arc;
use std::time::Instant;

use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{self, Database};

use super::helper::{RecognizerSpec, Session};
use super::runtime::Device;
use super::{bench, hardware, lock, state, SttPref};

/// Turns a phrase (16 kHz mono) into text.
pub trait Transcriber: Send {
    fn transcribe(&mut self, audio: &[f32]) -> Result<String, String>;
}

/// Says how likely each 32 ms of audio is speech.
pub trait SpeechDetector: Send {
    fn probability(&mut self, frame: &[f32]) -> Result<f32, String>;
    fn reset(&mut self);
}

impl Transcriber for parakeet::Parakeet {
    fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
        parakeet::Parakeet::transcribe(self, audio)
    }
}

impl SpeechDetector for vad::Vad {
    fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
        vad::Vad::probability(self, frame)
    }
    fn reset(&mut self) {
        vad::Vad::reset(self)
    }
}

/// Audio kept from before the detector was sure of speech. It needs up to a fifth of a second
/// for that, and an "Ö" or an "L" begins softly before it.
pub const PRE_ROLL_MS: u32 = 400;

/// A phrase as Parakeet reads it best: 16 kHz, at a steady level whatever the microphone gives,
/// with a moment of silence around it so the first and the last sound count.
pub fn prepared(audio: &[f32], rate: u32) -> Vec<f32> {
    let audio = crate::speech::wav::resample(audio, rate, 16_000);
    let peak = audio.iter().fold(0f32, |most, sample| most.max(sample.abs())).max(0.001);
    // Limited: amplifying near-silence only makes noise.
    let gain = (0.5 / peak).min(12.0);
    let quiet = std::iter::repeat_n(0.0, 16_000 / 5);
    quiet.clone().chain(audio.iter().map(|sample| sample * gain)).chain(quiet).collect()
}

/// The last `count` samples of a phrase: the quiet it ended with, in case the next one follows
/// at once. Only the quiet, or its last word would be read twice.
pub fn quiet_end(audio: &[f32], count: usize) -> std::collections::VecDeque<f32> {
    audio[audio.len().saturating_sub(count)..].iter().copied().collect()
}

/// Parakeet and the VAD in NOVA's speech process. Two handles on one session,
/// because a turn transcribes a finished phrase while it keeps listening.
struct Remote(Arc<Session>);

impl Transcriber for Remote {
    fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
        self.0.transcribe(audio).map_err(String::from)
    }
}

impl SpeechDetector for Remote {
    fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
        self.0.probability(frame).map_err(String::from)
    }
    fn reset(&mut self) {
        // A process that is gone has nothing left to reset.
        let _ = self.0.reset();
    }
}

pub struct Recognizer {
    pub asr: Box<dyn Transcriber>,
    pub vad: Box<dyn SpeechDetector>,
    pub device: Device,
    /// The speech process it lives in; none for models loaded right here (measurements).
    session: Option<Arc<Session>>,
}

impl Recognizer {
    /// Models loaded in this very process, as the speech process and the measurements do.
    pub fn in_process(asr: parakeet::Parakeet, vad: vad::Vad, device: Device) -> Self {
        Self { asr: Box::new(asr), vad: Box::new(vad), device, session: None }
    }

    /// Any two parts, for tests of what is built around them.
    #[cfg(test)]
    pub fn of(asr: impl Transcriber + 'static, vad: impl SpeechDetector + 'static) -> Self {
        Self { asr: Box::new(asr), vad: Box::new(vad), device: Device::Cpu { threads: 1 }, session: None }
    }

    pub fn remote(session: Session, device: Device) -> Self {
        let session = Arc::new(session);
        Self { asr: Box::new(Remote(session.clone())), vad: Box::new(Remote(session.clone())), device, session: Some(session) }
    }

    /// Its speech process still runs (always, for models loaded right here).
    pub fn alive(&self) -> bool {
        self.session.as_ref().is_none_or(|session| session.alive())
    }

    /// Its speech process went down by itself while the model ran on the graphics card.
    fn lost_to_directml(&self) -> bool {
        self.device.is_gpu() && self.session.as_ref().is_some_and(|session| session.crashed())
    }
}

/// The recognizer in memory; taken out while a turn uses it.
pub struct LoadedRecognizer {
    pub recognizer: Option<Recognizer>,
    pub device: Device,
    pub last_used: Instant,
}

/// Parakeet and the runtime are downloaded.
pub fn ready<R: Runtime>(app: &AppHandle<R>) -> bool {
    super::recognizer_dir(app).is_some() && super::runtime_dir_for(app).is_some()
}

/// Turns since the last understood one in which Windows heard speech but returned no words at all.
const DEAF_TURNS_KEY: &str = "nova.assistant.windowsDeafTurns";
/// This many, and Windows' dictation counts as not working on this PC (seen
/// when its online service stays silent, with nothing reported as wrong). Speech
/// without one word never happens where dictation works, so once is enough.
const DEAF_LIMIT: u32 = 1;
/// When that was last seen. A day later Windows gets another chance: an online
/// service comes back, and otherwise nothing would ever try it again.
const DEAF_AT_KEY: &str = "nova.assistant.windowsDeafAt";
const DEAF_FORGOTTEN_AFTER_MS: i64 = 24 * 3_600_000;

fn deaf_turns<R: Runtime>(app: &AppHandle<R>) -> u32 {
    app.state::<Database>().with(|c| storage::kv_get(c, DEAF_TURNS_KEY)).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn deaf_counts(at: Option<i64>, now: i64) -> bool {
    at.is_some_and(|at| now - at < DEAF_FORGOTTEN_AFTER_MS)
}

/// Starts over with Windows' recognizer (the user chose in Settings).
pub fn forget_deaf_turns<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.state::<Database>().with(|c| storage::kv_set(c, DEAF_TURNS_KEY, "0"));
}

/// Records how a Windows turn went (`deaf`: speech but no words; otherwise it
/// understood words). Once it counts as not working, NOVA's offline recognizer
/// takes over if it is there (and is offered otherwise). True from then on.
pub fn note_windows_turn<R: Runtime>(app: &AppHandle<R>, deaf: bool) -> bool {
    let turns = if deaf { deaf_turns(app).saturating_add(1) } else { 0 };
    let _ = app.state::<Database>().with(|c| {
        storage::kv_set(c, DEAF_AT_KEY, &storage::now_millis().to_string())?;
        storage::kv_set(c, DEAF_TURNS_KEY, &turns.to_string())
    });
    turns >= DEAF_LIMIT
}

/// Windows' recognizer heard speech lately without understanding one word.
fn windows_deaf<R: Runtime>(app: &AppHandle<R>) -> bool {
    if deaf_turns(app) < DEAF_LIMIT {
        return false;
    }
    let at = app.state::<Database>().with(|c| storage::kv_get(c, DEAF_AT_KEY)).ok().flatten().and_then(|v| v.parse().ok());
    if deaf_counts(at, storage::now_millis()) {
        return true;
    }
    forget_deaf_turns(app);
    false
}

/// Whether Windows can listen as far as NOVA can tell ahead of a turn: its
/// online recognition is on, and it wasn't deaf lately.
pub fn windows_listens<R: Runtime>(app: &AppHandle<R>) -> bool {
    windows_switched_on() && !windows_deaf(app)
}

#[cfg(windows)]
fn windows_switched_on() -> bool {
    crate::wake::mic::dictation_allowed()
}

#[cfg(not(windows))]
fn windows_switched_on() -> bool {
    false
}

/// Everything that decides who listens, looked at before each turn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Situation {
    pub pref: SttPref,
    pub mode: bench::Mode,
    /// Parakeet and the runtime are downloaded.
    pub downloaded: bool,
    /// It keeps up with speech on this PC.
    pub fast: bool,
    /// It is in memory already, or there is room for it.
    pub room: bool,
    pub windows_listens: bool,
}

/// Who listens: NOVA's offline recognizer, or Windows. What can't work never
/// gets the turn, whatever the preference says; otherwise the preference counts.
pub fn listens_offline(now: &Situation) -> bool {
    if !now.downloaded {
        return false;
    }
    if !now.windows_listens {
        return true;
    }
    match now.pref {
        SttPref::Windows => false,
        SttPref::Local => true,
        SttPref::Auto => now.fast && now.room && now.mode != bench::Mode::Low,
    }
}

/// Parakeet needs this much less time than the speech takes to feel immediate.
const FAST_ENOUGH: f64 = 0.5;

/// Whether the recognizer keeps up here: as measured, or else by what the
/// processor and the memory are. Four real cores with AVX2 decode several times
/// faster than people speak; the slow ones NOVA has seen were two-core laptops.
pub fn keeps_up(measured: Option<f64>, hardware: &hardware::Report) -> bool {
    match measured {
        Some(rtf) => rtf <= FAST_ENOUGH,
        None => hardware.avx2 && hardware.physical_cores >= 4 && hardware.memory_total >= 7 << 30,
    }
}

/// How fast Parakeet ran here at best, if it was ever measured.
pub fn measured<R: Runtime>(app: &AppHandle<R>) -> Option<f64> {
    let bench = lock(&state(app).bench);
    let cache = bench.as_ref()?;
    [cache.cpu("parakeet"), cache.gpu("parakeet", None)].into_iter().flatten().map(|run| run.rtf).min_by(f64::total_cmp)
}

/// Whether this turn uses the offline recognizer.
pub fn use_local<R: Runtime>(app: &AppHandle<R>) -> bool {
    // First, because it is the cheapest to rule out.
    if !ready(app) {
        return false;
    }
    let prefs = super::prefs(app);
    // Memory is looked up only when it decides. Once the recognizer is loaded it counts as
    // fitting: the gigabyte it took must not send the next turn back to Windows.
    let room = prefs.stt != SttPref::Auto || state(app).helpers.recognizer.running() || free_memory() >= 1536 << 20;
    listens_offline(&Situation { pref: prefs.stt, mode: prefs.mode, downloaded: true, fast: keeps_up(measured(app), super::hardware(app)), room, windows_listens: windows_listens(app) })
}

/// Whether "Hey NOVA" is spotted offline: on "auto" by NOVA's own recognizer as soon as it is
/// there and this PC keeps up. Windows' phrase list needs less memory, but on some PCs it runs
/// without ever hearing anything and without reporting a problem (2026-12-21: "Hey NOVA" did
/// nothing at all), and only NOVA's own hears what is said right after the call.
pub fn spots_offline<R: Runtime>(app: &AppHandle<R>, windows_failed: bool) -> bool {
    if !ready(app) {
        return false;
    }
    let prefs = super::prefs(app);
    let good = || prefs.mode != bench::Mode::Low && keeps_up(measured(app), super::hardware(app));
    windows_failed || calls_offline(prefs.stt, good) || windows_deaf(app)
}

/// Whether the setting alone puts "Hey NOVA" on NOVA's own recognizer. `good`: it runs well here.
fn calls_offline(pref: SttPref, good: impl FnOnce() -> bool) -> bool {
    match pref {
        SttPref::Local => true,
        SttPref::Windows => false,
        SttPref::Auto => good(),
    }
}

/// Memory free right now (the recognizer needs about a gigabyte).
fn free_memory() -> u64 {
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    System::new_with_specifics(RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram())).map_or(0, |s| s.available_memory())
}

fn open<R: Runtime>(app: &AppHandle<R>) -> Result<Recognizer, String> {
    let runtime = super::runtime_dir_for(app).ok_or("Die Sprach-Laufzeit ist nicht geladen")?;
    let dir = super::recognizer_dir(app).ok_or("Die Offline-Erkennung ist nicht geladen")?;
    let (device, _) = super::plan(app, "parakeet");
    let spec = RecognizerSpec { runtime, dir, device: device.clone() };
    let helper = &state(app).helpers.recognizer;
    let session = super::open_guarded(app, &device, || helper.open_recognizer(&spec))?;
    Ok(Recognizer::remote(session, device))
}

/// The recognizer for a turn (loaded if needed); give it back afterwards.
pub fn take<R: Runtime>(app: &AppHandle<R>) -> Result<Recognizer, String> {
    let wanted = super::plan(app, "parakeet").0;
    // Waits for a load in the background instead of loading a second copy (about a gigabyte).
    let _loading = lock(&LOADING);
    let mut slot = lock(&state(app).stt);
    if let Some(loaded) = slot.as_mut().filter(|l| l.device == wanted) {
        // One whose speech process ended meanwhile is dropped: a new process loads it again.
        if let Some(recognizer) = loaded.recognizer.take().filter(Recognizer::alive) {
            return Ok(recognizer);
        }
    }
    drop(slot);
    // Whoever asked may have given up by the time it is loaded: the idle check is there for that.
    super::ensure_unloader(app);
    open(app)
}

/// Held while the recognizer loads.
static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A turn failed: its recognizer isn't kept, the next turn loads a fresh one.
/// One that a graphics driver took down runs on the processor from then on.
pub fn discard<R: Runtime>(app: &AppHandle<R>, recognizer: Recognizer) {
    if recognizer.lost_to_directml() {
        super::directml_failed(app);
    }
    // With the last handle gone, the idle check ends the speech process.
    super::ensure_unloader(app);
}

pub fn give_back<R: Runtime>(app: &AppHandle<R>, mut recognizer: Recognizer) {
    // Its speech process crashed or was stopped for new settings: nothing to keep.
    if !recognizer.alive() {
        return discard(app, recognizer);
    }
    super::ensure_unloader(app);
    recognizer.vad.reset();
    let device = recognizer.device.clone();
    *lock(&state(app).stt) = Some(LoadedRecognizer { recognizer: Some(recognizer), device, last_used: Instant::now() });
}

/// "Hey NOVA" has the recognizer; dictation gets it from there, no need to load another.
pub static WITH_SPOTTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Loads the recognizer in the background (NOVA woke up and will listen).
pub fn warm<R: Runtime>(app: &AppHandle<R>) {
    // In memory, or a turn has it. A slot says neither: it stays behind, empty, when a turn's
    // recognizer broke down, and then nothing was loaded until the user spoke.
    fn there<R: Runtime>(app: &AppHandle<R>) -> bool {
        let helper = &state(app).helpers.recognizer;
        helper.running() && !helper.unused()
    }
    if !use_local(app) || there(app) || WITH_SPOTTER.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _loading = lock(&LOADING);
        if !there(&app) {
            if let Ok(recognizer) = open(&app) {
                give_back(&app, recognizer);
            }
        }
    });
}

/// "Parakeet · CPU · 2 Threads" while it is loaded.
pub fn active_label<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    if !state(app).helpers.recognizer.running() {
        return None;
    }
    lock(&state(app).stt).as_ref().map(|l| format!("Parakeet · {}", l.device.label()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::bench::Mode;

    /// A quick PC with both recognizers working and nothing chosen.
    const BOTH: Situation = Situation { pref: SttPref::Auto, mode: Mode::Auto, downloaded: true, fast: true, room: true, windows_listens: true };

    #[test]
    fn prepares_any_level_for_reading() {
        let audio = prepared(&[0.01, -0.02], 16_000);
        assert_eq!(audio.len(), 2 + 2 * 3200);
        assert!((audio[3201] - -0.24).abs() < 0.001, "amplified, but limited");
        assert!((prepared(&[0.8, -0.2], 16_000)[3200] - 0.5).abs() < 0.001, "brought down too");
        assert_eq!(prepared(&[], 16_000).len(), 2 * 3200);
    }

    #[test]
    fn auto_takes_the_offline_recognizer_where_it_keeps_up() {
        assert!(listens_offline(&BOTH));
        assert!(!listens_offline(&Situation { fast: false, ..BOTH }));
        assert!(!listens_offline(&Situation { room: false, ..BOTH }));
        assert!(!listens_offline(&Situation { mode: Mode::Low, ..BOTH }));
        assert!(!listens_offline(&Situation { downloaded: false, ..BOTH }));
    }

    #[test]
    fn an_explicit_choice_counts_while_both_work() {
        assert!(!listens_offline(&Situation { pref: SttPref::Windows, ..BOTH }));
        assert!(listens_offline(&Situation { pref: SttPref::Local, fast: false, room: false, mode: Mode::Low, ..BOTH }));
    }

    #[test]
    fn hey_nova_is_heard_by_novas_own_recognizer_where_it_runs_well() {
        assert!(calls_offline(SttPref::Auto, || true) && !calls_offline(SttPref::Auto, || false));
        assert!(calls_offline(SttPref::Local, || false));
        // Windows chosen by hand stays Windows (until it fails: see `spots_offline`).
        assert!(!calls_offline(SttPref::Windows, || true));
    }

    #[test]
    fn whoever_can_listen_does() {
        // Windows' switch is off (or it was deaf): offline in the same turn, also on a slow
        // PC and for someone who once chose Windows. Slow words beat no words.
        for pref in [SttPref::Auto, SttPref::Windows, SttPref::Local] {
            assert!(listens_offline(&Situation { pref, fast: false, room: false, windows_listens: false, ..BOTH }), "{pref:?}");
            // Nothing downloaded: Windows gets the turn and says itself what is wrong.
            assert!(!listens_offline(&Situation { pref, downloaded: false, windows_listens: false, ..BOTH }), "{pref:?}");
        }
    }

    #[test]
    fn an_unmeasured_pc_is_judged_by_its_processor() {
        let pc = |cores: usize, avx2: bool, gigabytes: u64| hardware::Report {
            cpu: "CPU".into(),
            physical_cores: cores,
            logical_cores: cores * 2,
            avx2,
            avx512: false,
            memory_total: gigabytes << 30,
            memory_available: 4 << 30,
            adapters: Vec::new(),
            cuda: false,
            rocm: false,
            vulkan: false,
        };
        assert!(keeps_up(None, &pc(6, true, 16)));
        assert!(!keeps_up(None, &pc(2, true, 8)), "a two-core laptop");
        assert!(!keeps_up(None, &pc(8, false, 16)), "no AVX2");
        assert!(!keeps_up(None, &pc(4, true, 4)), "little memory");
        // What was measured beats the guess, both ways.
        assert!(keeps_up(Some(0.3), &pc(2, true, 8)));
        assert!(!keeps_up(Some(0.8), &pc(8, true, 32)));
    }

    #[test]
    fn a_deaf_windows_gets_another_chance_a_day_later() {
        assert!(deaf_counts(Some(1_000), 1_000 + DEAF_FORGOTTEN_AFTER_MS - 1));
        assert!(!deaf_counts(Some(1_000), 1_000 + DEAF_FORGOTTEN_AFTER_MS));
        assert!(!deaf_counts(None, 1_000));
    }
}
