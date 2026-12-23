//! NOVA's own speech engines: voices and offline speech recognition running
//! on ONNX Runtime — on the processor or, where it is measurably faster, on
//! the graphics card through DirectML (NVIDIA, AMD and Intel alike).
//! Everything is downloaded on demand and checked before it runs.
//!
//! The models don't run inside NOVA itself but in speech processes of its
//! own (see `helper`), which end when they have been idle: that is the only
//! way the runtime's memory goes back to Windows.
//!
//! Every way of speaking has a fallback: NOVA's own engine falls back to
//! piper.exe (the 1.4 engine), and that to a Windows voice in the panel.
//! Speech recognition picks itself: NOVA's offline recognizer where it is
//! downloaded and fast enough, Windows' otherwise, and whichever of the two
//! works when the other can't (see `stt::listens_offline` and `setup`).

pub mod bench;
pub mod catalog;
pub mod download;
pub mod hardware;
pub mod helper;
pub mod kokoro;
pub mod lexicon;
pub mod phonemize;
pub mod piper;
pub mod probe;
pub mod runtime;
pub mod setup;
pub mod stt;
pub mod wav;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::storage::{self, Database};
use bench::{BackendPref, Cache, Mode};
use catalog::{Engine, Item, Kind};
use helper::{CallError, Helper, VoiceSpec};
use runtime::Device;
use wav::Pcm;

type CommandResult<T> = Result<T, String>;

const PREFS_KEY: &str = "nova.assistant.speech";
const EVENT_STATUS: &str = "speech://status";
const EVENT_BENCH: &str = "speech://bench";
/// Two failures in a row and NOVA's own engine rests until NOVA restarts.
const FAILURE_LIMIT: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SttPref {
    /// Windows speech recognition (online dictation).
    Windows,
    /// Parakeet on this PC, offline.
    Local,
    /// Offline when it is installed and fast enough here, else Windows.
    #[default]
    Auto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpeechPrefs {
    pub mode: Mode,
    pub backend: BackendPref,
    /// The DirectML adapter when `backend` is DirectML (DXGI index).
    pub adapter: Option<u32>,
    pub stt: SttPref,
}

impl Default for SpeechPrefs {
    fn default() -> Self {
        Self { mode: Mode::Auto, backend: BackendPref::Auto, adapter: None, stt: SttPref::Auto }
    }
}

/// What the user saved, or the defaults. Preferences are only ever written when the user
/// changes something, so a saved recognizer is their choice and stays, "windows" included:
/// up to 1.14 that was the default, and only those who never saved anything get "auto".
pub fn load_prefs(db: &Database) -> SpeechPrefs {
    db.with(|conn| storage::kv_get(conn, PREFS_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

/// A speech engine in memory.
pub trait TtsEngine: Send {
    fn synthesize(&mut self, text: &str, rate: f32) -> Result<Pcm, String>;
    /// The same, with the words of `lexicon` said the way the user taught NOVA.
    fn synthesize_with(&mut self, text: &str, rate: f32, lexicon: &[lexicon::Pronunciation]) -> Result<Pcm, String> {
        let _ = lexicon;
        self.synthesize(text, rate)
    }
    fn device(&self) -> Device;
}

impl TtsEngine for piper::Piper {
    fn synthesize(&mut self, text: &str, rate: f32) -> Result<Pcm, String> {
        piper::Piper::synthesize(self, text, rate)
    }
    fn synthesize_with(&mut self, text: &str, rate: f32, lexicon: &[lexicon::Pronunciation]) -> Result<Pcm, String> {
        piper::Piper::synthesize_with(self, text, rate, lexicon)
    }
    fn device(&self) -> Device {
        piper::Piper::device(self).clone()
    }
}

/// Symbols of `ipa` (as the pronunciation dictionary stores it) that the NOVA
/// voice `voice` has no sound for and leaves out. Empty when it can't be asked.
pub(crate) fn unknown_symbols<R: Runtime>(app: &AppHandle<R>, voice: Option<&str>, ipa: &str) -> Vec<char> {
    let preference = voice.filter(|v| v.starts_with("nova:")).unwrap_or("nova:thorsten");
    let Some(item) = catalog::voice(preference) else { return Vec::new() };
    if item.engine == Engine::Kokoro {
        return lexicon::unknown(ipa, kokoro::knows);
    }
    let config = voice_files(app, item).and_then(|(_, config)| std::fs::read_to_string(config).ok()).and_then(|json| piper::PiperConfig::parse(&json).ok());
    match config {
        Some(config) => lexicon::unknown(&lexicon::decomposed(ipa), |c| config.ids.contains_key(&c)),
        None => Vec::new(),
    }
}

/// The voice NOVA's speech process holds.
struct LoadedVoice {
    /// Which item on which device.
    key: (String, Device),
    last_used: Instant,
}

/// NOVA's speech processes: one for the voice, one for recognition, so each
/// ends after its own idle time and a crash of one leaves the other alone.
pub(crate) struct Helpers {
    pub(crate) voice: Arc<Helper>,
    pub(crate) recognizer: Arc<Helper>,
}

impl Default for Helpers {
    fn default() -> Self {
        Self { voice: Arc::new(Helper::new("voice")), recognizer: Arc::new(Helper::new("recognizer")) }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Install {
    Missing,
    Downloading { percent: u8 },
    Ready,
    Failed { message: String },
}

#[derive(Default)]
pub struct SpeechState {
    prefs: Mutex<SpeechPrefs>,
    pub(crate) helpers: Helpers,
    tts: Mutex<Option<LoadedVoice>>,
    pub(crate) stt: Mutex<Option<stt::LoadedRecognizer>>,
    installing: Mutex<HashMap<String, Install>>,
    /// The downloads under way, so one can be called off.
    downloads: Mutex<HashMap<&'static str, tauri::async_runtime::JoinHandle<()>>>,
    setup: setup::SetupState,
    failures: AtomicU32,
    hardware: OnceLock<hardware::Report>,
    bench: Mutex<Option<Cache>>,
    benchmarking: AtomicBool,
    /// NOVA's own voice is being loaded in the background.
    voice_loading: AtomicBool,
    /// DirectML took NOVA or its speech process down last time (the sentinel was left behind).
    directml_crashed: AtomicBool,
    /// DirectML took a speech process down in this run.
    directml_failed: AtomicBool,
    /// The last engine that spoke, for "now running on".
    last_voice: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn state<R: Runtime>(app: &AppHandle<R>) -> &SpeechState {
    app.state::<SpeechState>().inner()
}

pub fn prefs<R: Runtime>(app: &AppHandle<R>) -> SpeechPrefs {
    lock(&state(app).prefs).clone()
}

/// NOVA's speech folder (`%LOCALAPPDATA%\dev.nova.commandcenter\speech`).
pub fn speech_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map(|d| d.join("speech")).map_err(|e| format!("Der lokale Datenordner fehlt: {e}"))
}

fn item_dir(speech_dir: &Path, item: &Item) -> PathBuf {
    if item.kind == Kind::Runtime {
        runtime::folder(speech_dir)
    } else {
        speech_dir.join(item.id)
    }
}

const MARKER: &str = "ready.txt";

/// All files there, of the right size, and finished (marker written last).
fn installed_in(dir: &Path, item: &Item) -> bool {
    std::fs::read_to_string(dir.join(MARKER)).is_ok_and(|m| m.trim() == item.version)
        && item.files.iter().all(|f| std::fs::metadata(dir.join(f.name)).is_ok_and(|m| m.len() == f.size))
}

pub fn installed<R: Runtime>(app: &AppHandle<R>, item: &Item) -> bool {
    match item.id {
        // Thorsten (medium) comes with the Piper bundle.
        "thorsten" => crate::tts::bundled_voice(app).is_some(),
        _ => speech_dir(app).is_ok_and(|dir| installed_in(&item_dir(&dir, item), item)),
    }
}

/// Model and settings files of a voice.
fn voice_files<R: Runtime>(app: &AppHandle<R>, item: &Item) -> Option<(PathBuf, PathBuf)> {
    if item.id == "thorsten" {
        return crate::tts::bundled_voice(app).map(|v| (v.model, v.config));
    }
    let dir = item_dir(&speech_dir(app).ok()?, item);
    installed_in(&dir, item).then(|| (dir.join("model.onnx"), dir.join(if item.engine == Engine::Kokoro { "voice.npy" } else { "model.onnx.json" })))
}

pub fn hardware<R: Runtime>(app: &AppHandle<R>) -> &hardware::Report {
    state(app).hardware.get_or_init(hardware::detect)
}

fn runtime_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let item = catalog::item("runtime")?;
    let dir = item_dir(&speech_dir(app).ok()?, item);
    installed_in(&dir, item).then_some(dir)
}

fn sentinel<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    speech_dir(app).ok().map(|d| d.join("directml-pending"))
}

/// Why DirectML must not be used now, if it mustn't.
fn directml_blocked<R: Runtime>(app: &AppHandle<R>) -> Option<&'static str> {
    if state(app).directml_failed.load(Ordering::SeqCst) {
        Some("NOVAs Sprachprozess ist beim Rechnen auf der Grafikkarte abgestürzt")
    } else if state(app).directml_crashed.load(Ordering::SeqCst) {
        Some("NOVA ist beim letzten Rechnen auf der Grafikkarte abgestürzt")
    } else {
        None
    }
}

/// Where `item` runs now, and why.
pub fn plan<R: Runtime>(app: &AppHandle<R>, item: &str) -> (Device, String) {
    let prefs = prefs(app);
    let cache = lock(&state(app).bench).clone();
    bench::choose(prefs.mode, prefs.backend, prefs.adapter, cache.as_ref(), item, hardware(app), directml_blocked(app))
}

/// A speech process died while its model ran on the graphics card: the
/// processor takes over for the rest of this run.
pub(crate) fn directml_failed<R: Runtime>(app: &AppHandle<R>) {
    if !state(app).directml_failed.swap(true, Ordering::SeqCst) {
        eprintln!("[speech] the speech process stopped while using DirectML; using the processor from now on");
    }
}

/// Opens a model on `device` in a speech process. The use of DirectML is
/// guarded by a sentinel file: a driver that takes the process down leaves it
/// behind, so the processor is used from now on and after the next start.
fn open_guarded<R: Runtime, T>(app: &AppHandle<R>, device: &Device, open: impl FnOnce() -> Result<T, CallError>) -> Result<T, String> {
    let guard = device.is_gpu().then(|| sentinel(app)).flatten();
    if let Some(path) = &guard {
        let _ = std::fs::write(path, b"DirectML in use");
    }
    let result = open();
    if device.is_gpu() && result.as_ref().is_err_and(CallError::gone) {
        directml_failed(app);
    } else if let Some(path) = &guard {
        let _ = std::fs::remove_file(path);
    }
    result.map_err(String::from)
}

fn voice_spec<R: Runtime>(app: &AppHandle<R>, item: &Item, device: &Device) -> Result<VoiceSpec, String> {
    let runtime = runtime_dir(app).ok_or("Die Sprach-Laufzeit ist nicht geladen")?;
    let (model, config) = voice_files(app, item).ok_or("Diese Stimme ist nicht geladen")?;
    if !matches!(item.engine, Engine::Piper | Engine::Kokoro) {
        return Err("Das ist keine Stimme".into());
    }
    let espeak = crate::tts::bundle_dir(app).ok_or("eSpeak NG (kommt mit NOVAs Stimme) ist nicht geladen")?;
    if item.engine == Engine::Piper && phonemize::helper_path().is_none() {
        return Err("nova-phonemize.exe fehlt".into());
    }
    Ok(VoiceSpec { item: item.id.to_string(), engine: item.engine, runtime, model, config, espeak, speaker: item.speaker.map(str::to_string), device: device.clone() })
}

/// The voice in NOVA's speech process, used like the engines themselves.
struct RemoteVoice<'a> {
    helper: &'a Helper,
    spec: &'a VoiceSpec,
    /// Why the last sentence failed (and with it, whether the process went away).
    failure: Option<CallError>,
}

impl TtsEngine for RemoteVoice<'_> {
    fn synthesize(&mut self, text: &str, rate: f32) -> Result<Pcm, String> {
        self.synthesize_with(text, rate, &[])
    }
    fn synthesize_with(&mut self, text: &str, rate: f32, lexicon: &[lexicon::Pronunciation]) -> Result<Pcm, String> {
        self.helper.speak_with(self.spec, text, rate, lexicon).map_err(|error| {
            self.failure = Some(error.clone());
            String::from(error)
        })
    }
    fn device(&self) -> Device {
        self.spec.device.clone()
    }
}

/// NOVA's own engine for `item`, loaded in the speech process (or loaded again for another device).
fn with_voice<R: Runtime, T>(app: &AppHandle<R>, item: &Item, run: impl FnOnce(&mut dyn TtsEngine) -> Result<T, String>) -> Result<T, String> {
    let (device, _) = plan(app, item.id);
    let helper = &state(app).helpers.voice;
    let mut slot = lock(&state(app).tts);
    let key = (item.id.to_string(), device.clone());
    let spec = voice_spec(app, item, &device)?;
    if slot.as_ref().is_none_or(|s| s.key != key) || !helper.running() {
        *slot = None;
        // A process that held another voice ends first: what it used goes back to Windows.
        helper.stop();
        open_guarded(app, &device, || helper.open_voice(&spec))?;
        *slot = Some(LoadedVoice { key, last_used: Instant::now() });
        ensure_unloader(app);
        // piper.exe isn't needed while the voice runs in NOVA's speech process.
        crate::tts::stop_exe(app);
    }
    let loaded = slot.as_mut().ok_or("Es ist keine Stimme geladen")?;
    loaded.last_used = Instant::now();
    let mut voice = RemoteVoice { helper, spec: &spec, failure: None };
    let result = run(&mut voice);
    if result.is_err() {
        *slot = None;
        if device.is_gpu() && voice.failure.as_ref().is_some_and(CallError::gone) {
            directml_failed(app);
        }
        // Whatever state it is in, the next sentence gets a fresh process.
        helper.stop();
    }
    result
}

/// Whether NOVA's own engine can speak `item` at all.
fn own_voice_possible<R: Runtime>(app: &AppHandle<R>, item: &Item) -> bool {
    state(app).failures.load(Ordering::SeqCst) < FAILURE_LIMIT
        && runtime_dir(app).is_some()
        && voice_files(app, item).is_some()
        && (item.engine != Engine::Piper || phonemize::helper_path().is_some())
}

fn exe_voice<R: Runtime>(app: &AppHandle<R>, item: &Item) -> Option<crate::tts::ExeVoice> {
    if item.engine != Engine::Piper {
        return None;
    }
    let (model, config) = voice_files(app, item)?;
    let speaker = item.speaker.and_then(|name| piper::PiperConfig::parse(&std::fs::read_to_string(&config).ok()?).ok()?.speakers.get(name).copied());
    Some(crate::tts::ExeVoice { model, config, speaker })
}

/// NOVA's own engine for `item` is in memory (or busy speaking).
fn voice_loaded<R: Runtime>(app: &AppHandle<R>, item: &Item) -> bool {
    let speech = state(app);
    if speech.voice_loading.load(Ordering::SeqCst) {
        return false;
    }
    let (device, _) = plan(app, item.id);
    match speech.tts.try_lock() {
        Ok(slot) => slot.as_ref().is_some_and(|l| l.key == (item.id.to_string(), device)) && speech.helpers.voice.running(),
        // Someone is speaking with it right now.
        Err(_) => true,
    }
}

/// Loads NOVA's own voice in the background (once at a time).
fn load_in_background<R: Runtime>(app: &AppHandle<R>, item: &'static Item) {
    if state(app).voice_loading.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // A first sentence also starts the phoneme helper.
        let _ = with_voice(&app, item, |engine| engine.synthesize("Ja.", 1.0).map(|_| ()));
        state(&app).voice_loading.store(false, Ordering::SeqCst);
        publish(&app);
    });
}

/// Speaks `text` with the voice preference `voice` ("nova:…"; None = Thorsten): WAV audio.
/// Words in the user's pronunciation dictionary are said the way they taught NOVA.
pub fn speak<R: Runtime>(app: &AppHandle<R>, voice: Option<&str>, text: &str, rate: f32) -> Result<Vec<u8>, String> {
    let personal = crate::pronunciation::personal(app, text);
    speak_personal(app, voice, &personal, rate, true)
}

/// Speaks `personal`: its lexicon goes to NOVA's own engine, its respelled
/// text to piper.exe. `bridge`: piper.exe may speak while NOVA's own voice
/// loads (a preview waits for the own voice instead).
pub(crate) fn speak_personal<R: Runtime>(app: &AppHandle<R>, voice: Option<&str>, personal: &crate::pronunciation::Personal, rate: f32, bridge: bool) -> Result<Vec<u8>, String> {
    let preference = voice.filter(|v| v.starts_with("nova:")).unwrap_or("nova:thorsten");
    let item = catalog::voice(preference).ok_or("Diese Stimme gibt es nicht")?;
    // Loading NOVA's own voice takes a few seconds on a small PC; until
    // it is ready, piper.exe (which starts faster) says the first sentences.
    let bridge = bridge && own_voice_possible(app, item) && !voice_loaded(app, item) && exe_voice(app, item).is_some();
    if bridge {
        load_in_background(app, item);
    } else if own_voice_possible(app, item) {
        match with_voice(app, item, |engine| Ok((engine.synthesize_with(&personal.text, rate, &personal.lexicon)?, engine.device()))) {
            Ok((pcm, device)) => {
                state(app).failures.store(0, Ordering::SeqCst);
                *lock(&state(app).last_voice) = Some(format!("{} · {}", item.label, device.label()));
                return Ok(wav::to_wav(&pcm));
            }
            Err(error) => {
                let failures = state(app).failures.fetch_add(1, Ordering::SeqCst) + 1;
                eprintln!("[speech] NOVA's own voice failed ({failures}): {error}");
                if failures >= FAILURE_LIMIT {
                    publish(app);
                }
            }
        }
    }
    let voice = exe_voice(app, item).ok_or_else(|| format!("{} ist gerade nicht verfügbar", item.label))?;
    let wav = crate::tts::speak_with_exe(app, &voice, &personal.respelled, rate)?;
    *lock(&state(app).last_voice) = Some(format!("{} · piper.exe (CPU)", item.label));
    Ok(wav)
}

/// Gets the current voice ready (NOVA woke up).
pub fn warm_voice<R: Runtime>(app: &AppHandle<R>) {
    let preference = crate::agent::prefs(app).voice;
    // An online voice has nothing to load; NOVA's own only steps in if it fails.
    if crate::online_voice::is_online(&preference) {
        return;
    }
    let preference = if preference.starts_with("nova:") { preference } else { "nova:thorsten".into() };
    let Some(item) = catalog::voice(&preference) else { return };
    if prefs(app).mode == Mode::Low && lock(&state(app).tts).is_none() {
        // Low resource: load it when the first sentence comes.
        return;
    }
    let in_process = own_voice_possible(app, item);
    if in_process && voice_loaded(app, item) {
        return;
    }
    // piper.exe starts fast and covers the first sentences while NOVA's own voice loads.
    if let Some(voice) = exe_voice(app, item) {
        crate::tts::warm_exe(app, voice);
    }
    if in_process {
        load_in_background(app, item);
    }
}

fn keep_alive(mode: Mode) -> Option<Duration> {
    match mode {
        Mode::Max => None,
        Mode::Auto => Some(Duration::from_secs(20 * 60)),
        Mode::Low => Some(Duration::from_secs(2 * 60)),
    }
}

/// How long the recognizer stays after a turn: it is the big one (about a gigabyte).
fn recognizer_keep_alive(mode: Mode) -> Duration {
    if mode == Mode::Low {
        Duration::from_secs(20)
    } else {
        Duration::from_secs(5 * 60)
    }
}

/// Whether something last used `idle` ago has outstayed `limit` (none: it stays).
fn outstayed(idle: Duration, limit: Option<Duration>) -> bool {
    limit.is_some_and(|limit| idle >= limit)
}

/// Ends the speech processes whose models have been idle for too long (how
/// soon depends on the performance mode), and any that nothing uses any more.
fn retire_idle<R: Runtime>(app: &AppHandle<R>) {
    let mode = prefs(app).mode;
    let speech = state(app);
    {
        // Holding the slot keeps a sentence from starting while its process is ended.
        let mut tts = lock(&speech.tts);
        if tts.as_ref().is_some_and(|l| outstayed(l.last_used.elapsed(), keep_alive(mode))) {
            *tts = None;
        }
        if tts.is_none() && speech.helpers.voice.unused() {
            speech.helpers.voice.stop();
        }
    }
    let mut stt = lock(&speech.stt);
    if stt.as_ref().is_some_and(|l| outstayed(l.last_used.elapsed(), Some(recognizer_keep_alive(mode)))) {
        *stt = None;
    }
    // Not while a turn or "Hey NOVA" has the recognizer: that one counts as in use.
    if speech.helpers.recognizer.unused() {
        speech.helpers.recognizer.stop();
    }
}

static UNLOADER: AtomicBool = AtomicBool::new(false);

/// Checks every 15 seconds whether a speech process can go.
fn ensure_unloader<R: Runtime>(app: &AppHandle<R>) {
    if UNLOADER.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(15));
        retire_idle(&app);
    });
}

/// Ends both speech processes now: settings, measurements or downloads changed
/// what should be in memory. The next sentence or turn loads it afresh.
fn unload_all<R: Runtime>(app: &AppHandle<R>) {
    let speech = state(app);
    {
        // Waits for a sentence in progress instead of cutting it off.
        let mut tts = lock(&speech.tts);
        *tts = None;
        speech.helpers.voice.stop();
    }
    *lock(&speech.stt) = None;
    // "Hey NOVA" or a turn that is using it notices and starts over with a new process.
    speech.helpers.recognizer.stop();
}

/// The speech processes that run right now (for the memory readout in Settings).
pub fn helper_pids<R: Runtime>(app: &AppHandle<R>) -> Vec<u32> {
    let helpers = &state(app).helpers;
    [helpers.voice.pid(), helpers.recognizer.pid()].into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------
// Status for Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemStatus {
    id: &'static str,
    label: &'static str,
    kind: Kind,
    engine: Engine,
    size: u64,
    license: &'static str,
    gender: &'static str,
    quality: &'static str,
    experimental: bool,
    install: Install,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    label: &'static str,
    loaded: bool,
    error: Option<String>,
    /// Where DirectML.dll was loaded from (NOVA's own copy).
    directml: Option<String>,
    phonemizer: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    item: String,
    device: Device,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStatus {
    prefs: SpeechPrefs,
    hardware: hardware::Report,
    runtime: RuntimeStatus,
    items: Vec<ItemStatus>,
    bench: Option<Cache>,
    /// The cache was made for other hardware, drivers or models.
    bench_stale: bool,
    benchmarking: bool,
    directml_blocked: Option<String>,
    /// Where each installed engine runs now.
    placements: Vec<Placement>,
    /// What spoke last (engine · device).
    last_voice: Option<String>,
    recognizer: Option<String>,
}

fn install_state<R: Runtime>(app: &AppHandle<R>, item: &Item) -> Install {
    if let Some(running) = lock(&state(app).installing).get(item.id) {
        if !matches!(running, Install::Ready) {
            return running.clone();
        }
    }
    if installed(app, item) {
        Install::Ready
    } else {
        Install::Missing
    }
}

fn bench_key<R: Runtime>(app: &AppHandle<R>) -> String {
    let items: Vec<String> = catalog::ITEMS.iter().filter(|i| i.kind != Kind::Runtime && installed(app, i)).map(|i| format!("{}@{}", i.id, i.version)).collect();
    bench::key(hardware(app), &items)
}

pub fn status<R: Runtime>(app: &AppHandle<R>) -> SpeechStatus {
    let speech = state(app);
    let items: Vec<ItemStatus> = catalog::ITEMS
        .iter()
        .map(|i| ItemStatus {
            id: i.id,
            label: i.label,
            kind: i.kind,
            engine: i.engine,
            size: i.size(),
            license: i.license,
            gender: i.gender,
            quality: i.quality,
            experimental: i.experimental,
            install: install_state(app, i),
        })
        .collect();
    let bench = lock(&speech.bench).clone();
    let key = bench_key(app);
    let placements = catalog::ITEMS
        .iter()
        .filter(|i| i.kind != Kind::Runtime && installed(app, i))
        .map(|i| {
            let (device, reason) = plan(app, i.id);
            Placement { item: i.id.to_string(), device, reason }
        })
        .collect();
    SpeechStatus {
        prefs: prefs(app),
        hardware: hardware(app).clone(),
        runtime: {
            // What the speech processes report: NOVA itself never loads the runtime.
            let seen = speech.helpers.voice.runtime().or_else(|| speech.helpers.recognizer.runtime());
            RuntimeStatus {
                label: catalog::RUNTIME_VERSION,
                loaded: seen.is_some(),
                error: speech.helpers.voice.runtime_error().or_else(|| speech.helpers.recognizer.runtime_error()),
                directml: seen.and_then(|runtime| runtime.directml),
                phonemizer: phonemize::helper_path().is_some(),
            }
        },
        items,
        bench_stale: bench.as_ref().is_some_and(|b| b.key != key),
        bench,
        benchmarking: speech.benchmarking.load(Ordering::SeqCst),
        directml_blocked: directml_blocked(app).map(str::to_string),
        placements,
        last_voice: lock(&speech.last_voice).clone(),
        recognizer: stt::active_label(app),
    }
}

pub fn publish<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(EVENT_STATUS, status(app));
    setup::publish(app);
}

/// Loads preferences and the measurements, and notices a crash during DirectML use.
pub fn init<R: Runtime>(app: &AppHandle<R>, prefs: SpeechPrefs) {
    let speech = state(app);
    *lock(&speech.prefs) = prefs;
    if let Ok(dir) = speech_dir(app) {
        let _ = std::fs::create_dir_all(&dir);
        *lock(&speech.bench) = Cache::load(&dir.join("bench.json"));
        let pending = dir.join("directml-pending");
        if pending.exists() {
            speech.directml_crashed.store(true, Ordering::SeqCst);
            let _ = std::fs::remove_file(pending);
        }
        // Folders of older runtimes can go once nothing holds them.
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("runtime-") && name != catalog::RUNTIME_FOLDER {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

async fn install<R: Runtime>(app: &AppHandle<R>, item: &'static Item) -> Result<(), String> {
    let dir = item_dir(&speech_dir(app)?, item);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} ließ sich nicht anlegen: {e}", dir.display()))?;
    let _ = std::fs::remove_file(dir.join(MARKER));
    let total = item.size().max(1);
    let mut done = 0u64;
    let last = std::sync::atomic::AtomicU8::new(255);
    for file in item.files {
        let target = dir.join(file.name);
        // Already there from an earlier, interrupted attempt.
        if std::fs::metadata(&target).is_ok_and(|m| m.len() == file.size) && download::sha256_file(&target).is_ok_and(|h| h == file.sha256) {
            done += file.size;
            continue;
        }
        let before = done;
        download::fetch(file, &target, &|n| {
            let percent = ((before + n) * 100 / total).min(99) as u8;
            if last.swap(percent, Ordering::Relaxed) != percent {
                lock(&state(app).installing).insert(item.id.to_string(), Install::Downloading { percent });
                publish(app);
            }
        })
        .await?;
        done += file.size;
    }
    std::fs::write(dir.join(MARKER), item.version).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn speech_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<SpeechStatus> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || status(&handle)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn speech_configure<R: Runtime>(app: AppHandle<R>, prefs: SpeechPrefs) -> CommandResult<SpeechStatus> {
    let json = serde_json::to_string(&prefs).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, PREFS_KEY, &json))?;
    if prefs.stt != lock(&state(&app).prefs).stt {
        stt::forget_deaf_turns(&app);
    }
    *lock(&state(&app).prefs) = prefs;
    // The next sentence loads the voice where the new settings say.
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || unload_all(&handle)).await.map_err(|e| e.to_string())?;
    let status = status(&app);
    let _ = app.emit(EVENT_STATUS, status.clone());
    Ok(status)
}

/// Why a download stopped, for the user: what happened and what helps, without codes.
fn download_problem(error: &str) -> &'static str {
    let error = error.to_lowercase();
    // ERROR_DISK_FULL and ERROR_HANDLE_DISK_FULL.
    if error.contains("os error 112") || error.contains("os error 39") {
        "Auf deinem Laufwerk ist zu wenig Platz. Mach etwas frei und versuch es noch mal."
    } else if error.contains("nicht speichern") || error.contains("nicht anlegen") || error.contains("os error 5)") {
        "Der Download ließ sich nicht speichern. Versuch es noch mal."
    } else if error.contains("prüfsumme") || error.contains("größer als erwartet") || error.contains("falsche größe") || error.contains("entpacken") || error.contains("archiv") {
        "Der Download kam beschädigt an. Versuch es noch mal."
    } else if error.contains("server antwortet") || error.contains("schickt keine teile") {
        "Der Download-Server antwortet gerade nicht. Versuch es später noch mal."
    } else {
        "Der Download ist abgebrochen. Prüf deine Internetverbindung, dann geht es an derselben Stelle weiter."
    }
}

/// Starts downloading `item` in the background unless it is already coming.
fn begin_install<R: Runtime>(app: &AppHandle<R>, item: &'static Item) {
    {
        let mut installing = lock(&state(app).installing);
        if matches!(installing.get(item.id), Some(Install::Downloading { .. })) {
            return;
        }
        installing.insert(item.id.to_string(), Install::Downloading { percent: 0 });
    }
    publish(app);
    let handle = app.clone();
    // Held while the task is stored, so a very quick end finds its own entry to remove.
    let mut downloads = lock(&state(app).downloads);
    let task = tauri::async_runtime::spawn(async move {
        let next = match install(&handle, item).await {
            Ok(()) => Install::Ready,
            Err(error) => {
                eprintln!("[speech] {} couldn't be downloaded: {error}", item.label);
                Install::Failed { message: download_problem(&error).into() }
            }
        };
        lock(&state(&handle).installing).insert(item.id.to_string(), next);
        lock(&state(&handle).downloads).remove(item.id);
        publish(&handle);
    });
    downloads.insert(item.id, task);
}

/// Calls off the download of `item`; what has arrived stays for the next attempt.
fn cancel_install<R: Runtime>(app: &AppHandle<R>, item: &Item) {
    let Some(task) = lock(&state(app).downloads).remove(item.id) else { return };
    task.abort();
    lock(&state(app).installing).remove(item.id);
}

/// Downloads an item (a voice, the recognizer, the runtime) in the background.
#[tauri::command]
pub async fn speech_install<R: Runtime>(app: AppHandle<R>, id: String) -> CommandResult<SpeechStatus> {
    let item = catalog::item(&id).ok_or("Diesen Download gibt es nicht")?;
    if item.id == "thorsten" {
        crate::tts::tts_install(app.clone()).await?;
    } else {
        // Whoever loads the hearing here on a new PC wants NOVA to hear, and it hears nothing
        // without the runtime, which has a button of its own further down.
        if let Some(runtime) = catalog::item("runtime").filter(|_| needs_runtime(item) && runtime_dir(&app).is_none()) {
            begin_install(&app, runtime);
        }
        begin_install(&app, item);
    }
    Ok(status(&app))
}

/// Piper's voices also run with a program of their own.
fn needs_runtime(item: &Item) -> bool {
    matches!(item.engine, catalog::Engine::Parakeet | catalog::Engine::Kokoro)
}

/// Removes a downloaded item.
#[tauri::command]
pub async fn speech_remove<R: Runtime>(app: AppHandle<R>, id: String) -> CommandResult<SpeechStatus> {
    let item = catalog::item(&id).ok_or("Diesen Download gibt es nicht")?;
    if item.id == "thorsten" {
        return Err("Thorsten gehört zu NOVAs Stimme und bleibt".into());
    }
    let dir = item_dir(&speech_dir(&app)?, item);
    // The speech processes hold these files open; once they have ended nothing does.
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || unload_all(&handle)).await.map_err(|e| e.to_string())?;
    if item.kind == Kind::Runtime {
        // A measurement may still have the DLLs loaded: the marker goes now, the folder at the next start if need be.
        let _ = std::fs::remove_file(dir.join(MARKER));
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{} ließ sich nicht entfernen: {e}", item.label))?;
    }
    lock(&state(&app).installing).remove(item.id);
    let status = status(&app);
    let _ = app.emit(EVENT_STATUS, status.clone());
    Ok(status)
}

/// Gets the voice (and, for a spoken turn, the recognizer) ready.
#[tauri::command]
pub async fn speech_warm<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    warm_voice(&app);
    stt::warm(&app);
    Ok(())
}

/// Measures every installed model on every device, in separate processes.
#[tauri::command]
pub async fn speech_benchmark<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    if state(&app).benchmarking.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    publish(&app);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = probe::benchmark(&handle, &|progress| {
            let _ = handle.emit(EVENT_BENCH, progress);
        });
        if let Some(cache) = cache {
            if let Ok(dir) = speech_dir(&handle) {
                cache.save(&dir.join("bench.json"));
            }
            *lock(&state(&handle).bench) = Some(cache);
        }
        // Engines reload where the new measurements say.
        unload_all(&handle);
        state(&handle).benchmarking.store(false, Ordering::SeqCst);
        publish(&handle);
    });
    Ok(())
}

/// Everything the benchmark needs about installed items.
pub(crate) struct BenchTarget {
    pub item: &'static Item,
    pub model: PathBuf,
    pub config: PathBuf,
}

pub(crate) fn bench_targets<R: Runtime>(app: &AppHandle<R>) -> Vec<BenchTarget> {
    let mut out = Vec::new();
    for item in catalog::ITEMS.iter().filter(|i| i.kind == Kind::Voice) {
        if let Some((model, config)) = voice_files(app, item) {
            out.push(BenchTarget { item, model, config });
        }
    }
    if let Some(item) = catalog::item("parakeet") {
        if let Ok(dir) = speech_dir(app) {
            let dir = item_dir(&dir, item);
            if installed_in(&dir, item) {
                out.push(BenchTarget { item, model: dir.clone(), config: dir });
            }
        }
    }
    out
}

pub(crate) fn bench_key_for<R: Runtime>(app: &AppHandle<R>) -> String {
    bench_key(app)
}

pub(crate) fn runtime_dir_for<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    runtime_dir(app)
}

pub(crate) fn recognizer_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let item = catalog::item("parakeet")?;
    let dir = item_dir(&speech_dir(app).ok()?, item);
    installed_in(&dir, item).then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hearing_brings_along_what_it_runs_with() {
        let needs = |id: &str| needs_runtime(catalog::item(id).unwrap());
        assert!(needs("parakeet") && needs("martin"));
        assert!(!needs("runtime") && !needs("thorsten") && !needs("kerstin"));
    }

    #[test]
    fn prefs_default_to_auto_throughout() {
        let prefs: SpeechPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, SpeechPrefs::default());
        assert_eq!(serde_json::to_value(&prefs).unwrap(), serde_json::json!({ "mode": "auto", "backend": "auto", "adapter": null, "stt": "auto" }));
        let low: SpeechPrefs = serde_json::from_str(r#"{"mode":"low","backend":"directMl","adapter":1,"stt":"local"}"#).unwrap();
        assert_eq!((low.mode, low.backend, low.adapter, low.stt), (Mode::Low, BackendPref::DirectMl, Some(1), SttPref::Local));
    }

    #[test]
    fn a_saved_recognizer_stays_and_only_the_untouched_default_becomes_auto() {
        let dir = std::env::temp_dir().join(format!("nova-speech-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("nova.db"));
        assert_eq!(load_prefs(&db).stt, SttPref::Auto, "never saved anything");
        let save = |json: &str| db.with(|c| storage::kv_set(c, PREFS_KEY, json)).unwrap();
        // What 1.14 wrote when the user changed something on the page.
        save(r#"{"mode":"max","backend":"auto","adapter":null,"stt":"windows"}"#);
        assert_eq!((load_prefs(&db).mode, load_prefs(&db).stt), (Mode::Max, SttPref::Windows));
        save(r#"{"mode":"auto","backend":"cpu","adapter":null,"stt":"local"}"#);
        assert_eq!((load_prefs(&db).backend, load_prefs(&db).stt), (BackendPref::Cpu, SttPref::Local));
        // Saved without a word about the recognizer: the rest of it counts.
        save(r#"{"mode":"low"}"#);
        assert_eq!((load_prefs(&db).mode, load_prefs(&db).stt), (Mode::Low, SttPref::Auto));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_download_says_what_helps_without_codes() {
        let cases = [
            ("C:\\x.part ließ sich nicht speichern: Es steht nicht genug Speicherplatz auf dem Datenträger zur Verfügung. (os error 112)", "Platz"),
            ("encoder.onnx stimmt nicht (andere Prüfsumme)", "beschädigt"),
            ("Der Download-Server antwortet mit 503 Service Unavailable", "Server"),
            ("Keine Verbindung. Bist du online?", "Internetverbindung"),
            ("Das hat zu lange gedauert", "Internetverbindung"),
        ];
        for (error, wanted) in cases {
            let message = download_problem(error);
            assert!(message.contains(wanted), "{error}: {message}");
            assert!(!message.chars().any(|c| c.is_ascii_digit()) && !message.contains("os error"), "{message}");
        }
    }

    #[test]
    fn an_item_counts_only_when_complete() {
        let dir = std::env::temp_dir().join(format!("nova-speech-test-{}", std::process::id()));
        let item = catalog::item("eva").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!installed_in(&dir, item));
        for file in item.files {
            std::fs::write(dir.join(file.name), vec![0u8; file.size as usize]).unwrap();
        }
        assert!(!installed_in(&dir, item), "no marker yet");
        std::fs::write(dir.join(MARKER), item.version).unwrap();
        assert!(installed_in(&dir, item));
        std::fs::write(dir.join("model.onnx.json"), b"short").unwrap();
        assert!(!installed_in(&dir, item), "a file of the wrong size");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a sentence costs with the voice in this process, as before 1.12, and in
    /// NOVA's speech process, as now. By hand, after `cargo build`: `cargo test --lib --
    /// --ignored voice_latency --nocapture`, with NOVA_RUNTIME and NOVA_VOICE_DIR set.
    #[test]
    #[ignore]
    fn voice_latency() {
        let path = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| panic!("set {name}"));
        let (runtime_dir, voice) = (path("NOVA_RUNTIME"), path("NOVA_VOICE_DIR"));
        let spec = VoiceSpec {
            item: "thorsten".into(),
            engine: Engine::Piper,
            runtime: runtime_dir.clone(),
            model: voice.join("thorsten.onnx"),
            config: voice.join("thorsten.onnx.json"),
            espeak: voice.join("piper"),
            speaker: None,
            device: Device::Cpu { threads: 2 },
        };
        let sentence = "Ich habe drei Dateien gefunden, die zu deiner Suche passen.";
        let median = |mut runs: Vec<f64>| {
            runs.sort_by(f64::total_cmp);
            runs[runs.len() / 2]
        };
        let timed = |speak: &mut dyn FnMut() -> Pcm| median((0..10).map(|_| (Instant::now(), speak()).0.elapsed().as_secs_f64() * 1000.0).collect());

        let opened = Instant::now();
        let mut piper = piper::Piper::open(runtime::get(&runtime_dir).unwrap(), &spec.model, &spec.config, &spec.device, None, &spec.espeak).unwrap();
        piper.synthesize("Ja.", 1.0).unwrap();
        println!("in-process: ready after {:>6.0} ms", opened.elapsed().as_secs_f64() * 1000.0);
        println!("in-process: sentence in {:>6.1} ms (median of 10)", timed(&mut || piper.synthesize(sentence, 1.0).unwrap()));
        drop(piper);
        phonemize::stop();

        // The test runs from target/debug/deps; the app's exe is one folder up.
        let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("nova.exe");
        let helper = Helper::with_program("voice", exe);
        let opened = Instant::now();
        helper.open_voice(&spec).unwrap();
        helper.speak(&spec, "Ja.", 1.0).unwrap();
        println!("helper:     ready after {:>6.0} ms", opened.elapsed().as_secs_f64() * 1000.0);
        println!("helper:     sentence in {:>6.1} ms (median of 10)", timed(&mut || helper.speak(&spec, sentence, 1.0).unwrap()));
        assert!(helper.runtime().is_some());
        helper.stop();
        assert!(!helper.running());
    }

    /// A learned name goes over the pipe to NOVA's speech process and is spoken
    /// there. By hand, after `cargo build`: `cargo test --lib -- --ignored
    /// pronunciation_through_the_helper --nocapture` (folders of the installed NOVA
    /// unless NOVA_VOICE_DIR and NOVA_RUNTIME say otherwise).
    #[test]
    #[ignore]
    fn pronunciation_through_the_helper() {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("dev.nova.commandcenter");
        let path = |name: &str, fallback: PathBuf| std::env::var_os(name).map(PathBuf::from).unwrap_or(fallback);
        let voice = path("NOVA_VOICE_DIR", local.join("voice"));
        let spec = VoiceSpec {
            item: "thorsten".into(),
            engine: Engine::Piper,
            runtime: path("NOVA_RUNTIME", local.join("speech").join(catalog::RUNTIME_FOLDER)),
            model: voice.join("thorsten.onnx"),
            config: voice.join("thorsten.onnx.json"),
            espeak: voice.join("piper"),
            speaker: None,
            device: Device::Cpu { threads: 2 },
        };
        let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("nova.exe");
        let helper = Helper::with_program("voice", exe);
        let lexicon = vec![lexicon::Pronunciation { word: "Willow Ziraptor".into(), ipa: "vˈɪloː ziːrˈaptoːɾ".into() }];
        let plain = helper.speak(&spec, "Das ist Willow Ziraptor.", 1.0).unwrap();
        let learned = helper.speak_with(&spec, "Das ist Willow Ziraptor.", 1.0, &lexicon).unwrap();
        println!("plain {} samples, learned {} samples at {} Hz", plain.samples.len(), learned.samples.len(), learned.rate);
        assert!(!learned.samples.is_empty() && learned.rate == plain.rate);
        let out = std::env::temp_dir();
        std::fs::write(out.join("nova-helper-plain.wav"), wav::to_wav(&plain)).unwrap();
        std::fs::write(out.join("nova-helper-learned.wav"), wav::to_wav(&learned)).unwrap();
        helper.stop();
    }

    #[test]
    fn speech_processes_end_after_their_idle_time() {
        assert_eq!(keep_alive(Mode::Max), None);
        assert!(keep_alive(Mode::Low) < keep_alive(Mode::Auto));
        let minutes = |m: u64| Duration::from_secs(m * 60);
        // The voice: 20 minutes on automatic, 2 on low, never on maximum.
        assert!(!outstayed(minutes(19), keep_alive(Mode::Auto)));
        assert!(outstayed(minutes(20), keep_alive(Mode::Auto)));
        assert!(outstayed(minutes(2), keep_alive(Mode::Low)));
        assert!(!outstayed(minutes(600), keep_alive(Mode::Max)));
        // The recognizer goes sooner, in every mode.
        assert!(outstayed(Duration::from_secs(20), Some(recognizer_keep_alive(Mode::Low))));
        assert!(!outstayed(minutes(4), Some(recognizer_keep_alive(Mode::Max))));
        assert!(outstayed(minutes(5), Some(recognizer_keep_alive(Mode::Auto))));
    }
}
