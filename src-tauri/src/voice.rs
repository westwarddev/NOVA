//! Voice input for NOVA AI: one spoken turn at a time, which ends after a
//! pause. Who listens, Windows' speech recognition or NOVA's own offline one,
//! is decided before each turn (`speech::stt`); when one can't, the other
//! does in the same turn.
//!
//! The microphone is opened only after the user woke NOVA or pressed the mic
//! button, and closes as soon as they stop speaking (or press it again).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime};

use crate::speech::stt;

type CommandResult<T> = Result<T, String>;

/// How long a new turn waits for the one before it to let go of the microphone.
const WIND_DOWN: Duration = Duration::from_secs(5);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// One spoken turn's own switches: ending one turn never touches the next.
#[derive(Debug, Default)]
pub(crate) struct Turn {
    /// Finish now, with what was said so far.
    stop: AtomicBool,
    /// The user cancelled: what was said so far counts for nothing.
    discard: AtomicBool,
}

impl Turn {
    fn end(&self, discard: bool) {
        if discard {
            self.discard.store(true, Ordering::SeqCst);
        }
        self.stop.store(true, Ordering::SeqCst);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn discarded(&self) -> bool {
        self.discard.load(Ordering::SeqCst)
    }
}

/// The turns by the numbers the page gives them (they only go up).
#[derive(Debug, Default)]
struct Turns {
    current: Option<(u64, Arc<Turn>)>,
    /// A stop that overtook the turn it belongs to on the way here.
    early: Option<(u64, bool)>,
}

impl Turns {
    /// The newest turn counts: one that still runs is called off.
    fn begin(&mut self, number: u64) -> Arc<Turn> {
        if let Some((_, before)) = self.current.take() {
            before.end(true);
        }
        let turn = Arc::new(Turn::default());
        if let Some((_, discard)) = self.early.take().filter(|(early, _)| *early == number) {
            turn.end(discard);
        }
        self.current = Some((number, turn.clone()));
        turn
    }

    /// Ends turn `number` (none: whichever runs). A turn that is over already stays over.
    fn stop(&mut self, number: Option<u64>, discard: bool) {
        match (&self.current, number) {
            (Some((_, turn)), None) => turn.end(discard),
            (Some((current, turn)), Some(number)) if number == *current => turn.end(discard),
            (Some((current, _)), Some(number)) if number < *current => {}
            (_, Some(number)) => self.early = Some((number, discard)),
            (None, None) => {}
        }
    }

    fn finish(&mut self, number: u64) {
        if self.current.as_ref().is_some_and(|(current, _)| *current == number) {
            self.current = None;
        }
    }
}

#[derive(Default)]
pub struct VoiceState {
    turns: Mutex<Turns>,
    /// Held by the turn that has the microphone.
    microphone: tokio::sync::Mutex<()>,
    /// A recognizer made ready while NOVA greets, so listening starts at once.
    #[cfg(windows)]
    prepared: Mutex<Option<win::Prepared>>,
}

impl VoiceState {
    /// The turn that runs ends without a word; waits until its microphone is closed, or `stop`.
    fn make_way(&self, stop: &AtomicBool) {
        // Ended again already, by a turn that began just now: that one goes on.
        if stop.load(Ordering::SeqCst) {
            return;
        }
        lock(&self.turns).stop(None, true);
        let deadline = Instant::now() + WIND_DOWN;
        while self.microphone.try_lock().is_err() && !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// NOVA Live begins, perhaps by a click while NOVA still listens after a reply: with both
/// microphones open, everything said would be taken in twice.
pub fn end_for_live<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool) {
    app.state::<VoiceState>().make_way(stop);
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VoiceEvent {
    /// The microphone is open.
    Listening { language: String },
    /// Input level 0–1 as the ear takes it, about 20 times a second.
    Level { value: f32 },
    /// Somebody began to speak; the words follow.
    Speech,
    /// What has been understood so far.
    Hypothesis { text: String },
    /// Speech ended; the final text is being worked out.
    Processing,
    Result { text: String },
    /// No words came back. `heard`: sound or speech was heard. `switching`:
    /// Windows hears speech without words, so NOVA's offline recognizer listens from now on.
    /// `microphone`: the device that was listening.
    NoSpeech { heard: bool, switching: bool, microphone: Option<String> },
    /// `message` is for the user as it is. `settings`: the Windows settings page that
    /// fixes it, if any. `offline_bytes`: NOVA's offline recognizer would get around it
    /// and isn't here yet; this much to download.
    Error { kind: Trouble, message: String, settings: Option<&'static str>, offline_bytes: Option<u64> },
}

/// The microphone's level as the island draws it: by ear, so a quiet voice already moves it
/// and a shout stays on the scale; quick to rise, slower to fall.
#[derive(Default)]
struct Loudness {
    shown: f32,
    loudest: f32,
    sent: Option<Instant>,
}

impl Loudness {
    const EVERY: Duration = Duration::from_millis(45);
    /// Below this a room is quiet; this much above it is as loud as it gets (dB).
    const QUIET: f32 = -48.0;
    const RANGE: f32 = 40.0;

    /// Takes a peak (0–1); the level to show, when it is time for the next one.
    fn push(&mut self, peak: f32, now: Instant) -> Option<f32> {
        self.loudest = self.loudest.max(peak);
        if self.sent.is_some_and(|sent| now.duration_since(sent) < Self::EVERY) {
            return None;
        }
        let level = ((20.0 * self.loudest.max(1e-5).log10() - Self::QUIET) / Self::RANGE).clamp(0.0, 1.0);
        self.shown = level.max(self.shown * 0.78);
        self.loudest = 0.0;
        self.sent = Some(now);
        Some(self.shown)
    }
}

/// Windows settings pages the panel may open to fix a voice problem.
const SETTINGS_PAGES: &[&str] = &["privacy-speech", "privacy-microphone", "speech", "sound"];

/// What can go wrong while NOVA listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trouble {
    /// Windows' online speech recognition is switched off.
    WindowsOff,
    /// Windows has no recognizer for the language.
    NoLanguage,
    /// Windows can't reach its online service.
    Unreachable,
    /// Windows hears speech and understands not one word of it.
    WindowsDeaf,
    /// Windows doesn't let NOVA use the microphone.
    MicrophoneDenied,
    NoMicrophone,
    /// The microphone went away while NOVA listened.
    MicrophoneLost,
    /// It is there and delivers nothing at all: muted, or its volume is at zero.
    MicrophoneSilent,
    /// Too quiet or too noisy.
    Unclear,
    /// NOVA's offline recognizer doesn't start or stopped working.
    OfflineFailed,
    /// The turn before this one still has the microphone.
    Busy,
    Other,
}

impl Trouble {
    /// What the island says: what is wrong and what helps, short and without codes.
    fn message(self) -> &'static str {
        match self {
            Trouble::WindowsOff => "Ich kann dich noch nicht hören: Die Spracherkennung von Windows ist aus.",
            Trouble::NoLanguage => "Ich kann dich noch nicht hören: Windows hat für deine Sprache keine Spracherkennung.",
            Trouble::Unreachable => "Die Spracherkennung von Windows ist gerade nicht erreichbar. Bist du online?",
            Trouble::WindowsDeaf => "Windows hört dich, versteht aber kein Wort. Mit meinem eigenen Gehör klappt es.",
            Trouble::MicrophoneDenied => "Windows lässt mich nicht ans Mikrofon. Erlaub es in den Einstellungen.",
            Trouble::NoMicrophone => "Ich finde kein Mikrofon. Schließ eins an und sprich mich noch mal an.",
            Trouble::MicrophoneLost => "Das Mikrofon war plötzlich weg. Schließ es wieder an und sprich mich noch mal an.",
            Trouble::MicrophoneSilent => "Von deinem Mikrofon kommt kein Ton. Ist es stumm geschaltet?",
            Trouble::Unclear => "Das war zu leise oder zu laut drumherum. Sag es noch mal, näher am Mikrofon.",
            Trouble::OfflineFailed => "Mein Gehör kommt gerade nicht in Gang. Versuch es gleich noch mal.",
            Trouble::Busy => "Einen Moment, ich bin noch beim letzten Satz. Versuch es gleich noch mal.",
            Trouble::Other => "Das Zuhören hat nicht geklappt. Versuch es noch mal.",
        }
    }

    /// The Windows settings page that fixes it.
    fn settings(self) -> Option<&'static str> {
        match self {
            Trouble::WindowsOff => Some("privacy-speech"),
            Trouble::NoLanguage => Some("speech"),
            Trouble::MicrophoneDenied => Some("privacy-microphone"),
            Trouble::NoMicrophone | Trouble::MicrophoneSilent => Some("sound"),
            _ => None,
        }
    }

    /// NOVA's offline recognizer gets around it.
    fn offline_helps(self) -> bool {
        matches!(self, Trouble::WindowsOff | Trouble::NoLanguage | Trouble::Unreachable | Trouble::WindowsDeaf)
    }
}

/// A voice failure: what the user is told, and what the turn log keeps.
#[derive(Debug)]
pub struct VoiceError {
    pub(crate) trouble: Trouble,
    pub(crate) message: String,
    pub(crate) settings: Option<&'static str>,
    /// For the log: the code or message behind it.
    detail: String,
}

impl VoiceError {
    pub(crate) fn new(trouble: Trouble, detail: impl Into<String>) -> Self {
        Self { trouble, message: trouble.message().into(), settings: trouble.settings(), detail: detail.into() }
    }

    fn log(&self) -> String {
        format!("{:?} ({})", self.trouble, self.detail)
    }
}

impl From<crate::wake::mic::MicError> for VoiceError {
    fn from(error: crate::wake::mic::MicError) -> Self {
        use crate::wake::mic::MicError;
        let trouble = match error {
            MicError::Denied => Trouble::MicrophoneDenied,
            MicError::Missing => Trouble::NoMicrophone,
            MicError::Lost => Trouble::MicrophoneLost,
            MicError::Other(_) => Trouble::Other,
        };
        Self::new(trouble, format!("microphone: {error:?}"))
    }
}

/// What a failure of Windows' speech recognition means.
pub(crate) fn describe(code: i32, language: &str) -> VoiceError {
    let trouble = match code as u32 {
        0x8004_5509 => Trouble::WindowsOff,
        0x8007_0005 => Trouble::MicrophoneDenied,
        0x8004_503A | 0x8004_5090 => Trouble::NoLanguage,
        0x8007_0490 | 0x8889_0010 => Trouble::NoMicrophone,
        0x8889_0004 => Trouble::MicrophoneLost,
        _ => Trouble::Other,
    };
    VoiceError::new(trouble, format!("0x{code:08X} for {language}"))
}

/// What happened in the last spoken turn, written to `voice-last-turn.txt`
/// in NOVA's local data folder so a failed turn can be explained. It holds
/// timings and counts only, never what was said.
#[derive(Debug, Default)]
pub(crate) struct TurnReport {
    language: String,
    /// The recognizer was made ready ahead of time.
    prepared: bool,
    /// When the recognizer was ready, after the request (ms).
    ready_ms: Option<u128>,
    /// When Windows first heard sound / speech, after it was ready (ms).
    sound_ms: Option<u128>,
    speech_ms: Option<u128>,
    hypotheses: u32,
    phrases: u32,
    unsure: u32,
    /// When the words last changed, and when NOVA decided the turn was over (ms after ready).
    last_change_ms: Option<u128>,
    stop_ms: Option<u128>,
    /// The pause that ended the turn (ms).
    end_pause_ms: Option<u128>,
    /// Offline recognizer: time per phrase, and the wait for the last one after the turn ended.
    decode_ms: Vec<u128>,
    final_wait_ms: Option<u128>,
    /// Windows couldn't listen, so the offline recognizer did.
    fell_back: bool,
    /// The loudest the microphone got, 0–1: tells a quiet voice from a dead end.
    peak: f32,
    ended: String,
    outcome: String,
}

impl TurnReport {
    /// The same timings for `voice-turns.jsonl`.
    fn record(&self) -> serde_json::Value {
        serde_json::json!({
            "source": "dictation",
            "language": self.language,
            "prepared": self.prepared,
            "readyMs": self.ready_ms,
            "soundMs": self.sound_ms,
            "speechMs": self.speech_ms,
            "hypotheses": self.hypotheses,
            "phrases": self.phrases,
            "unsure": self.unsure,
            "lastChangeMs": self.last_change_ms,
            "stopMs": self.stop_ms,
            "endPauseMs": self.end_pause_ms,
            "decodeMs": self.decode_ms,
            "finalWaitMs": self.final_wait_ms,
            "fellBack": self.fell_back,
            "peak": self.peak,
            "ended": self.ended,
            "outcome": self.outcome,
        })
    }

    fn render(&self, at: &str) -> String {
        let ms = |v: Option<u128>| v.map_or("never".to_string(), |v| format!("{v} ms"));
        format!(
            "NOVA voice turn ({at})\nmicrophone peak: {:.3}\nlanguage: {}\nprepared ahead: {}\nready after: {}\nsound heard after: {}\nspeech detected after: {}\nlive hypotheses: {}\nphrases: {}\nunsure phrases: {}\nwords last changed after: {}\nturn ended after: {} (pause {})\nsession ended: {}\noutcome: {}\n",
            self.peak,
            self.language,
            self.prepared,
            ms(self.ready_ms),
            ms(self.sound_ms),
            ms(self.speech_ms),
            self.hypotheses,
            self.phrases,
            self.unsure,
            ms(self.last_change_ms),
            ms(self.stop_ms),
            ms(self.end_pause_ms),
            self.ended,
            self.outcome
        )
    }
}

/// Words after which people usually go on ("und", "weil", "the"…): the turn
/// waits longer before it ends.
const GOES_ON: &[&str] = &[
    "und", "oder", "aber", "weil", "dass", "denn", "sondern", "also", "wenn", "ob", "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "mit", "für",
    "von", "zu", "zum", "zur", "in", "im", "auf", "an", "am", "bei", "nach", "über", "unter", "vor", "ähm", "äh", "hm", "mein", "meine", "meinen", "dein", "deine", "and", "or",
    "but", "because", "the", "a", "an", "to", "of", "with", "for", "in", "on", "my", "your", "um", "uh",
];

/// How long a pause after the last change in the words ends the turn.
pub(crate) fn end_pause(text: &str) -> std::time::Duration {
    let last = text.split_whitespace().last().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).unwrap_or_default();
    std::time::Duration::from_millis(if GOES_ON.contains(&last.as_str()) { 1500 } else { 900 })
}

/// Once Windows has closed the phrase (it waited for silence itself), this
/// little more is enough — unless the last word says the user goes on.
pub(crate) const AFTER_FINAL_PHRASE: std::time::Duration = std::time::Duration::from_millis(300);

/// Letters and digits only, for telling whether the words really changed.
pub(crate) fn words_key(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The finished phrases of a turn plus the one still being spoken.
fn transcript(phrases: &[String], current: &str) -> String {
    phrases.iter().map(String::as_str).chain(std::iter::once(current)).map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(windows)]
mod win {
    use std::time::{Duration, Instant};

    use windows::core::HSTRING;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Globalization::Language;
    use windows::Media::SpeechRecognition::{
        SpeechContinuousRecognitionCompletedEventArgs, SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
        SpeechRecognitionConfidence, SpeechRecognitionHypothesisGeneratedEventArgs, SpeechRecognitionResultStatus, SpeechRecognizer, SpeechRecognizerState,
        SpeechRecognizerStateChangedEventArgs,
    };
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::{eCapture, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    use super::{describe, end_pause, transcript, words_key, Deaf, Trouble, Turn, TurnReport, VoiceError, VoiceEvent, VoiceState, AFTER_FINAL_PHRASE, DEAD_MICROPHONE};

    /// A recognizer compiled ahead of time (this doesn't open the microphone).
    pub struct Prepared {
        recognizer: SpeechRecognizer,
        language: String,
        used: String,
        at: Instant,
    }

    /// A prepared recognizer is used only this soon after it was made.
    const PREPARED_FOR: Duration = Duration::from_secs(60);

    /// Makes and compiles a recognizer for `language` ("auto" = Windows' speech language).
    fn create(language: &str) -> Result<(SpeechRecognizer, String), VoiceError> {
        let fail = |e: windows::core::Error| describe(e.code().0, language);
        let recognizer = if language == "auto" {
            SpeechRecognizer::new().map_err(fail)?
        } else {
            let tag = Language::CreateLanguage(&HSTRING::from(language)).map_err(|_| VoiceError::new(Trouble::NoLanguage, format!("{language} isn't a language Windows knows")))?;
            SpeechRecognizer::Create(&tag).map_err(fail)?
        };
        let used = recognizer.CurrentLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string()).unwrap_or_else(|_| language.to_string());
        let timeouts = recognizer.Timeouts().map_err(fail)?;
        // Phrases end at short pauses; NOVA decides when the whole turn is over.
        let _ = timeouts.SetInitialSilenceTimeout(span(NOTHING_SAID.as_millis() as i64 + 2000));
        let _ = timeouts.SetEndSilenceTimeout(span(600));
        let compiled = recognizer.CompileConstraintsAsync().map_err(fail)?.join().map_err(fail)?;
        if compiled.Status().map_err(fail)? != SpeechRecognitionResultStatus::Success {
            return Err(VoiceError::new(Trouble::Other, format!("couldn't prepare recognition for {used}")));
        }
        Ok((recognizer, used))
    }

    /// Gets a recognizer ready for the next turn (while NOVA greets).
    pub fn prepare(language: &str, state: &VoiceState) -> Result<(), VoiceError> {
        if state.prepared.lock().map(|p| p.as_ref().is_some_and(|p| p.language == language && p.at.elapsed() < PREPARED_FOR / 2)).unwrap_or(false) {
            return Ok(());
        }
        let (recognizer, used) = create(language)?;
        if let Ok(mut slot) = state.prepared.lock() {
            if let Some(old) = slot.replace(Prepared { recognizer, language: language.to_string(), used, at: Instant::now() }) {
                let _ = old.recognizer.Close();
            }
        }
        Ok(())
    }

    /// The prepared recognizer, if it fits and is fresh.
    fn take_prepared(language: &str, state: &VoiceState) -> Option<(SpeechRecognizer, String)> {
        let prepared = state.prepared.lock().ok()?.take()?;
        if prepared.language == language && prepared.at.elapsed() < PREPARED_FOR {
            Some((prepared.recognizer, prepared.used))
        } else {
            let _ = prepared.recognizer.Close();
            None
        }
    }

    /// Peak level of the default microphone (it only moves while something records).
    fn meter() -> Option<IAudioMeterInformation> {
        // SAFETY: standard COM activation on a thread with COM initialized.
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
            device.Activate(CLSCTX_ALL, None).ok()
        }
    }

    /// Turns the microphone all the way up for one turn, so quiet voices are
    /// understood too, and back to where it was afterwards.
    struct FullMicrophone {
        volume: IAudioEndpointVolume,
        before: f32,
    }

    impl FullMicrophone {
        fn raise() -> Option<Self> {
            // SAFETY: standard COM activation and plain property calls on a thread with COM initialized.
            unsafe {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
                let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
                let before = volume.GetMasterVolumeLevelScalar().ok()?;
                if before >= 0.99 {
                    return None;
                }
                volume.SetMasterVolumeLevelScalar(1.0, std::ptr::null()).ok()?;
                Some(Self { volume, before })
            }
        }
    }

    impl Drop for FullMicrophone {
        fn drop(&mut self) {
            // SAFETY: plain property call on a live endpoint interface.
            let _ = unsafe { self.volume.SetMasterVolumeLevelScalar(self.before, std::ptr::null()) };
        }
    }

    fn span(ms: i64) -> TimeSpan {
        TimeSpan { Duration: ms * 10_000 }
    }

    /// What the recognizer reports from its own threads.
    enum Heard {
        /// The phrase being spoken right now, as understood so far.
        Hypothesis(String),
        /// A finished phrase (the user paused briefly).
        Phrase(String),
        /// A phrase Windows wasn't sure about (kept in case nothing else comes).
        Unsure(String),
        /// Windows hears sound above the background noise.
        Sound,
        /// Windows hears speech.
        Speech,
        /// The session ended; Success unless something went wrong.
        Ended(SpeechRecognitionResultStatus),
    }

    /// Nobody said anything for this long: give up.
    const NOTHING_SAID: Duration = Duration::from_secs(8);
    /// Windows hears speech but no words have come back yet (online dictation
    /// can lag): wait this long before giving up.
    const NO_WORDS_YET: Duration = Duration::from_secs(14);
    const LONGEST_TURN: Duration = Duration::from_secs(90);

    fn ended_with(status: SpeechRecognitionResultStatus, used: &str) -> Option<VoiceError> {
        match status {
            SpeechRecognitionResultStatus::Success
            | SpeechRecognitionResultStatus::TimeoutExceeded
            | SpeechRecognitionResultStatus::UserCanceled
            | SpeechRecognitionResultStatus::PauseLimitExceeded => None,
            other => {
                let trouble = match other {
                    SpeechRecognitionResultStatus::NetworkFailure => Trouble::Unreachable,
                    SpeechRecognitionResultStatus::MicrophoneUnavailable => Trouble::NoMicrophone,
                    SpeechRecognitionResultStatus::AudioQualityFailure => Trouble::Unclear,
                    SpeechRecognitionResultStatus::TopicLanguageNotSupported => Trouble::NoLanguage,
                    _ => Trouble::Other,
                };
                Some(VoiceError::new(trouble, format!("status {} for {used}", other.0)))
            }
        }
    }

    /// One spoken turn: listens continuously, waits out short pauses, and ends
    /// once the words have stopped changing for a moment (see `end_pause`),
    /// or when the user presses stop.
    pub fn listen(language: &str, state: &VoiceState, turn: &Turn, send: &dyn Fn(VoiceEvent), report: &mut TurnReport, no_words: &dyn Fn(bool) -> Deaf) -> Result<(), VoiceError> {
        let requested = Instant::now();
        let fail = |e: windows::core::Error| describe(e.code().0, language);
        let (recognizer, used) = match take_prepared(language, state) {
            Some(ready) => {
                report.prepared = true;
                ready
            }
            None => create(language)?,
        };
        report.language = used.clone();
        // Cancelled while the recognizer got ready: the microphone stays closed.
        if turn.discarded() {
            let _ = recognizer.Close();
            report.outcome = "cancelled".into();
            return Ok(());
        }

        let (tx, heard) = std::sync::mpsc::channel::<Heard>();
        let hypothesis_tx = tx.clone();
        let hypothesis_token = recognizer
            .HypothesisGenerated(&TypedEventHandler::<SpeechRecognizer, SpeechRecognitionHypothesisGeneratedEventArgs>::new(move |_, args| {
                if let Some(text) = args.as_ref().and_then(|a| a.Hypothesis().and_then(|h| h.Text()).ok()) {
                    let _ = hypothesis_tx.send(Heard::Hypothesis(text.to_string()));
                }
                Ok(())
            }))
            .map_err(fail)?;
        let state_tx = tx.clone();
        let state_token = recognizer
            .StateChanged(&TypedEventHandler::<SpeechRecognizer, SpeechRecognizerStateChangedEventArgs>::new(move |_, args| {
                match args.as_ref().and_then(|a| a.State().ok()) {
                    Some(SpeechRecognizerState::SoundStarted) => {
                        let _ = state_tx.send(Heard::Sound);
                    }
                    Some(SpeechRecognizerState::SpeechDetected) => {
                        let _ = state_tx.send(Heard::Speech);
                    }
                    _ => {}
                }
                Ok(())
            }))
            .map_err(fail)?;
        let session = recognizer.ContinuousRecognitionSession().map_err(fail)?;
        let _ = session.SetAutoStopSilenceTimeout(span(LONGEST_TURN.as_millis() as i64));
        let phrase_tx = tx.clone();
        let result_token = session
            .ResultGenerated(&TypedEventHandler::<SpeechContinuousRecognitionSession, SpeechContinuousRecognitionResultGeneratedEventArgs>::new(move |_, args| {
                if let Some(result) = args.as_ref().and_then(|a| a.Result().ok()) {
                    let rejected = result.Confidence().is_ok_and(|c| c == SpeechRecognitionConfidence::Rejected);
                    if result.Status()? == SpeechRecognitionResultStatus::Success {
                        let text = result.Text()?.to_string();
                        let _ = phrase_tx.send(if rejected { Heard::Unsure(text) } else { Heard::Phrase(text) });
                    }
                }
                Ok(())
            }))
            .map_err(fail)?;
        let completed_token = session
            .Completed(&TypedEventHandler::<SpeechContinuousRecognitionSession, SpeechContinuousRecognitionCompletedEventArgs>::new(move |_, args| {
                let status = args.as_ref().and_then(|a| a.Status().ok()).unwrap_or(SpeechRecognitionResultStatus::Unknown);
                let _ = tx.send(Heard::Ended(status));
                Ok(())
            }))
            .map_err(fail)?;
        let cleanup = || {
            let _ = recognizer.RemoveHypothesisGenerated(hypothesis_token);
            let _ = recognizer.RemoveStateChanged(state_token);
            let _ = session.RemoveResultGenerated(result_token);
            let _ = session.RemoveCompleted(completed_token);
            let _ = recognizer.Close();
        };
        let _full = FullMicrophone::raise();
        if let Err(error) = session.StartAsync().and_then(|start| start.join()) {
            cleanup();
            return Err(fail(error));
        }
        send(VoiceEvent::Listening { language: used.clone() });

        let meter = meter();
        let mut loudness = super::Loudness::default();
        let started = Instant::now();
        report.ready_ms = Some(started.duration_since(requested).as_millis());
        let mut phrases: Vec<String> = Vec::new();
        let mut unsure: Vec<String> = Vec::new();
        let mut heard_speech = false;
        let mut current = String::new();
        // When the words last really changed, and when Windows last closed a phrase.
        let mut last_words: Option<Instant> = None;
        let mut words = String::new();
        let mut settled: Option<Instant> = None;
        let mut stopping: Option<Instant> = None;
        let mut ended = None;
        let changed = |text: String, words: &mut String, last_words: &mut Option<Instant>| {
            let key = words_key(&text);
            if key != *words || last_words.is_none() {
                *words = key;
                *last_words = Some(Instant::now());
            }
        };
        loop {
            while let Ok(event) = heard.try_recv() {
                match event {
                    Heard::Hypothesis(text) => {
                        report.hypotheses += 1;
                        current = text;
                        settled = None;
                        changed(transcript(&phrases, &current), &mut words, &mut last_words);
                    }
                    Heard::Phrase(text) => {
                        report.phrases += 1;
                        if !text.trim().is_empty() {
                            phrases.push(text.trim().to_string());
                        }
                        current.clear();
                        settled = Some(Instant::now());
                        changed(transcript(&phrases, ""), &mut words, &mut last_words);
                    }
                    Heard::Unsure(text) => {
                        report.unsure += 1;
                        if !text.trim().is_empty() {
                            unsure.push(text.trim().to_string());
                        }
                        current.clear();
                        settled = Some(Instant::now());
                        if last_words.is_none() {
                            last_words = Some(Instant::now());
                        }
                    }
                    Heard::Sound => {
                        report.sound_ms.get_or_insert(started.elapsed().as_millis());
                        continue;
                    }
                    Heard::Speech => {
                        if !heard_speech {
                            send(VoiceEvent::Speech);
                        }
                        report.speech_ms.get_or_insert(started.elapsed().as_millis());
                        heard_speech = true;
                        continue;
                    }
                    Heard::Ended(status) => ended = Some(status),
                }
                send(VoiceEvent::Hypothesis { text: transcript(&phrases, &current) });
            }
            if ended.is_some() {
                break;
            }
            // Cancelled: nothing to wait for, the microphone closes now.
            if turn.discarded() {
                let _ = session.CancelAsync();
                break;
            }
            if let Some(meter) = &meter {
                // SAFETY: plain COM call returning a float.
                let level = unsafe { meter.GetPeakValue() }.unwrap_or(0.0);
                report.peak = report.peak.max(level);
                if let Some(value) = loudness.push(level, Instant::now()) {
                    send(VoiceEvent::Level { value });
                }
            }
            let text = transcript(&phrases, &current);
            let pause = end_pause(&text);
            let goes_on = pause > Duration::from_millis(1000);
            let quiet = last_words.is_some_and(|t| t.elapsed() >= pause)
                // Windows closed the phrase after its own silence: a little more is enough.
                || (!goes_on && current.is_empty() && settled.is_some_and(|t| t.elapsed() >= AFTER_FINAL_PHRASE) && text.split_whitespace().count() >= 2);
            let wants_stop = turn.stopped()
                || quiet
                || (last_words.is_none() && started.elapsed() >= if heard_speech { NO_WORDS_YET } else { NOTHING_SAID })
                || started.elapsed() >= LONGEST_TURN;
            match stopping {
                None if wants_stop => {
                    report.stop_ms = Some(started.elapsed().as_millis());
                    report.last_change_ms = last_words.map(|t| t.duration_since(started).as_millis());
                    report.end_pause_ms = Some(pause.as_millis());
                    // All words are in finished phrases: nothing left to wait for.
                    if current.is_empty() && !phrases.is_empty() {
                        send(VoiceEvent::Processing);
                        let _ = session.CancelAsync();
                        break;
                    }
                    // Finish politely: Windows delivers the phrase in progress, then ends.
                    send(VoiceEvent::Processing);
                    let _ = session.StopAsync();
                    stopping = Some(Instant::now());
                }
                // With words in hand, the final version isn't worth a long wait.
                Some(since) if since.elapsed() > if text.is_empty() { Duration::from_secs(3) } else { Duration::from_millis(700) } => {
                    let _ = session.CancelAsync();
                    break;
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        cleanup();
        if stopping.is_none() && report.stop_ms.is_none() {
            send(VoiceEvent::Processing);
        }
        report.ended = ended.map_or_else(|| "stopped by NOVA".to_string(), |status| format!("status {}", status.0));
        // Words still in progress when the turn ended count too; phrases
        // Windows wasn't sure about only when nothing else was understood.
        let mut text = transcript(&phrases, &current);
        if text.is_empty() {
            text = transcript(&unsure, "");
        }
        if turn.discarded() {
            report.outcome = "cancelled".into();
            return Ok(());
        }
        if let Some(error) = ended.and_then(|status| ended_with(status, &used)).filter(|_| text.is_empty()) {
            return Err(error);
        }
        if text.is_empty() {
            let heard = report.sound_ms.is_some() || heard_speech;
            report.outcome = format!("no words (sound heard: {heard})");
            if !heard && !turn.stopped() && meter.is_some() && report.peak < DEAD_MICROPHONE {
                return Err(VoiceError::new(Trouble::MicrophoneSilent, "not a sound from the microphone"));
            }
            // Silence says nothing about Windows' recognizer either way.
            let deaf = if heard_speech { no_words(true) } else { Deaf::No };
            if deaf == Deaf::Alone {
                return Err(VoiceError::new(Trouble::WindowsDeaf, "speech without words"));
            }
            send(VoiceEvent::NoSpeech { heard, switching: deaf == Deaf::OfflineNext, microphone: crate::wake::mic::microphone_name() });
        } else {
            no_words(false);
            report.outcome = format!("{} words", text.split_whitespace().count());
            send(VoiceEvent::Result { text });
        }
        Ok(())
    }
}

/// What it means that Windows heard speech without understanding a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deaf {
    /// Nothing yet.
    No,
    /// Windows' recognizer doesn't work here: NOVA's own listens from the next turn on.
    OfflineNext,
    /// The same, but NOVA's own isn't here.
    Alone,
}

/// Below this, a whole turn long, the microphone delivers nothing at all (a quiet room is louder).
pub(crate) const DEAD_MICROPHONE: f32 = 0.0002;

/// One spoken turn. `turn`: the page's number for it, which only goes up and which
/// `voice_stop` names; `quiet`: the microphone opened by itself.
#[tauri::command]
pub async fn voice_listen<R: Runtime>(app: AppHandle<R>, on_event: Channel<VoiceEvent>, quiet: Option<bool>, turn: Option<u64>) -> CommandResult<()> {
    // The microphone opened by itself, or the user stopped it: a TV or a cough
    // without words then says nothing about whether Windows' dictation works.
    let quiet = quiet.unwrap_or(false);
    let state = app.state::<VoiceState>();
    let (number, turn) = {
        let mut turns = lock(&state.turns);
        let number = turn.unwrap_or_else(|| turns.current.as_ref().map_or(0, |(current, _)| current + 1));
        (number, turns.begin(number))
    };
    // The turn before may still be letting go of the microphone.
    let Ok(_microphone) = tokio::time::timeout(WIND_DOWN, state.microphone.lock()).await else {
        lock(&state.turns).finish(number);
        send_error(&app, &on_event, VoiceError::new(Trouble::Busy, "the turn before didn't end"));
        return Ok(());
    };
    if turn.discarded() {
        lock(&state.turns).finish(number);
        return Ok(());
    }
    let language = crate::agent::prefs(&app).language;
    let app2 = app.clone();
    let channel = on_event.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        // A click on the island while NOVA Live listens: Live ends first and hands
        // back the recognizer, instead of a second one loading (about a gigabyte).
        crate::nova_live::end_for_a_turn(&app2);
        // "Hey NOVA" listens with its own recognizer; it waits until dictation is done.
        crate::wake::pause_for_dictation(&app2, true);
        let state = app2.state::<VoiceState>();
        let send = |event: VoiceEvent| {
            let _ = channel.send(event);
        };
        let mut report = TurnReport::default();
        #[cfg(windows)]
        let result = {
            let mut failure = None;
            let _ = crate::shell::with_com(false, || {
                let deaf = |deaf: bool| {
                    if (deaf && (quiet || turn.stopped())) || !stt::note_windows_turn(&app2, deaf) {
                        Deaf::No
                    } else if stt::ready(&app2) {
                        Deaf::OfflineNext
                    } else {
                        Deaf::Alone
                    }
                };
                failure = if stt::use_local(&app2) {
                    match listen_offline(&app2, &turn, &send, &mut report) {
                        // Its model or graphics card doesn't load right now: Windows can still listen.
                        Err(Offline::WontStart(error)) if !turn.stopped() && stt::windows_listens(&app2) => {
                            eprintln!("[voice] the offline recognizer doesn't start, Windows listens: {}", error.log());
                            report = TurnReport { fell_back: true, ..TurnReport::default() };
                            win::listen(&language, &state, &turn, &send, &mut report, &|_| Deaf::No).err()
                        }
                        other => other.err().map(Offline::into),
                    }
                } else {
                    match win::listen(&language, &state, &turn, &send, &mut report, &deaf) {
                        // Windows can't listen (online recognition off, offline, no recognizer): NOVA's own recognizer can.
                        Err(error) if error.trouble.offline_helps() && !turn.stopped() && stt::ready(&app2) => {
                            report = TurnReport { fell_back: true, ..TurnReport::default() };
                            listen_offline(&app2, &turn, &send, &mut report).err().map(Offline::into)
                        }
                        other => other.err(),
                    }
                };
                Ok(())
            });
            // Cancelled: nobody waits for an answer any more, whatever went wrong.
            failure.filter(|_| !turn.discarded()).map_or(Ok(()), Err)
        };
        #[cfg(not(windows))]
        let result: Result<(), VoiceError> = Err(VoiceError::new(Trouble::Other, "voice input requires Windows"));
        let _ = (&state, &send, &language);
        if let Some(error) = result.as_ref().err().filter(|_| report.outcome.is_empty()) {
            report.outcome = format!("error: {}", error.log());
        }
        write_report(&app2, &report);
        result
    })
    .await
    .map_err(|e| e.to_string());
    crate::wake::pause_for_dictation(&app, false);
    lock(&state.turns).finish(number);
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(error)) => send_error(&app, &on_event, error),
        // A turn that broke down must not leave the page waiting.
        Err(error) => send_error(&app, &on_event, VoiceError::new(Trouble::Other, error)),
    }
    Ok(())
}

fn send_error<R: Runtime>(app: &AppHandle<R>, on_event: &Channel<VoiceEvent>, error: VoiceError) {
    eprintln!("[voice] {}", error.log());
    let offline_bytes = Some(crate::speech::setup::hearing_bytes(app)).filter(|bytes| *bytes > 0 && error.trouble.offline_helps());
    let _ = on_event.send(VoiceEvent::Error { kind: error.trouble, message: error.message, settings: error.settings, offline_bytes });
}

/// Whether a turn can work out as far as NOVA can tell without opening the microphone:
/// there is one, and something to understand it with.
pub fn can_listen<R: Runtime>(app: &AppHandle<R>) -> bool {
    (stt::ready(app) || stt::windows_listens(app)) && has_microphone()
}

#[cfg(windows)]
fn has_microphone() -> bool {
    // Windows not saying is no reason to doubt it: the turn itself finds out.
    let mut there = true;
    let _ = crate::shell::with_com(false, || {
        there = crate::wake::mic::microphone_there();
        Ok(())
    });
    there
}

#[cfg(not(windows))]
fn has_microphone() -> bool {
    false
}

/// Gets speech recognition ready for the next turn, without opening the
/// microphone (called when NOVA wakes, while it greets).
pub fn prepare<R: Runtime>(app: &AppHandle<R>) {
    if lock(&app.state::<VoiceState>().turns).current.is_some() {
        return;
    }
    let language = crate::agent::prefs(app).language;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Whoever will listen gets ready; Windows' recognizer isn't needed when NOVA's own does.
        if stt::use_local(&app) {
            return stt::warm(&app);
        }
        #[cfg(windows)]
        {
            let state = app.state::<VoiceState>();
            let _ = crate::shell::with_com(false, || win::prepare(&language, &state).map_err(|e| e.message));
        }
        #[cfg(not(windows))]
        let _ = (&app, &language);
    });
}

#[tauri::command]
pub async fn voice_prepare<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    prepare(&app);
    Ok(())
}

/// How a turn with the offline recognizer failed.
#[cfg(windows)]
enum Offline {
    /// It never listened: another recognizer can still take the turn.
    WontStart(VoiceError),
    Failed(VoiceError),
}

#[cfg(windows)]
impl Offline {
    fn into(self) -> VoiceError {
        match self {
            Offline::WontStart(error) | Offline::Failed(error) => error,
        }
    }
}

/// Waits for what another thread makes ready, or gives up once `turn` is over (None).
/// What comes too late goes to `leftover`.
fn wait_unless_over<T: Send + 'static>(turn: &Turn, make: impl FnOnce() -> T + Send + 'static, leftover: impl Fn(T) + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    std::thread::spawn(move || {
        let made = make();
        // Without a buffer, it is either taken or comes back as an error: never lost in between.
        if let Err(std::sync::mpsc::SendError(made)) = tx.send(made) {
            leftover(made);
        }
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(made) => return Some(made),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !turn.stopped() => {}
            Err(_) => return None,
        }
    }
}

/// One spoken turn with NOVA's offline recognizer (Silero VAD + Parakeet).
#[cfg(windows)]
fn listen_offline<R: Runtime>(app: &AppHandle<R>, turn: &Turn, send: &dyn Fn(VoiceEvent), report: &mut TurnReport) -> Result<(), Offline> {
    use crate::speech::stt::dictation;
    let requested = Instant::now();
    // The first turn in a while loads the model, which can take seconds. Cancelled
    // meanwhile, the turn is over at once and the model stays for the next one.
    let (loading, keeping) = (app.clone(), app.clone());
    let taken = wait_unless_over(turn, move || stt::take(&loading), move |late| {
        if let Ok(recognizer) = late {
            stt::give_back(&keeping, recognizer);
        }
    });
    let Some(taken) = taken else {
        report.outcome = "over before the recognizer was ready".into();
        if !turn.discarded() {
            send(VoiceEvent::NoSpeech { heard: false, switching: false, microphone: None });
        }
        return Ok(());
    };
    let mut recognizer = taken.map_err(|error| Offline::WontStart(VoiceError::new(Trouble::OfflineFailed, error)))?;
    report.language = format!("offline · {}", recognizer.device.label());
    report.prepared = true;
    let mut ready = None;
    let mut loudness = Loudness::default();
    let outcome = dictation::listen(
        &mut recognizer,
        &turn.stop,
        &mut |event| match event {
            dictation::Event::Listening => {
                ready = Some(requested.elapsed().as_millis());
                send(VoiceEvent::Listening { language: "offline".into() });
            }
            dictation::Event::Level(peak) => {
                if let Some(value) = loudness.push(peak, Instant::now()) {
                    send(VoiceEvent::Level { value });
                }
            }
            dictation::Event::Speech => send(VoiceEvent::Speech),
            dictation::Event::Hypothesis(text) => send(VoiceEvent::Hypothesis { text }),
            dictation::Event::Processing => send(VoiceEvent::Processing),
        },
        &end_pause,
    );
    // A recognizer that failed isn't kept: the next turn loads a fresh one.
    if outcome.is_ok() {
        stt::give_back(app, recognizer);
    } else {
        stt::discard(app, recognizer);
    }
    let said = outcome.map_err(|failure| {
        Offline::Failed(match failure {
            dictation::Failure::Microphone(error) => error.into(),
            dictation::Failure::Recognizer(error) => VoiceError::new(Trouble::OfflineFailed, error),
        })
    })?;
    report.ready_ms = ready;
    report.speech_ms = said.speech_ms;
    report.peak = said.peak;
    report.phrases = said.phrases;
    report.stop_ms = said.stop_ms;
    report.last_change_ms = said.last_change_ms;
    report.end_pause_ms = Some(said.end_pause_ms);
    report.decode_ms = said.decode_ms.clone();
    report.final_wait_ms = Some(said.final_wait_ms);
    report.ended = "offline turn".into();
    if turn.discarded() {
        report.outcome = "cancelled".into();
    } else if said.text.is_empty() {
        if !said.heard_speech && !turn.stopped() && said.peak < DEAD_MICROPHONE {
            return Err(Offline::Failed(VoiceError::new(Trouble::MicrophoneSilent, "not a sound from the microphone")));
        }
        report.outcome = format!("no words (speech heard: {})", said.heard_speech);
        send(VoiceEvent::NoSpeech { heard: said.heard_speech, switching: false, microphone: crate::wake::mic::microphone_name() });
    } else {
        report.outcome = format!("{} words", said.text.split_whitespace().count());
        send(VoiceEvent::Result { text: said.text });
    }
    Ok(())
}

fn write_report<R: Runtime>(app: &AppHandle<R>, report: &TurnReport) {
    crate::turnlog::append(app, report.record());
    let Ok(dir) = app.path().app_local_data_dir() else { return };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("voice-last-turn.txt"), report.render(&format!("unix time {at}")));
}

/// Opens a Windows settings page that fixes a voice problem (fixed list, no input passes through).
#[tauri::command]
pub async fn voice_open_settings(page: String) -> CommandResult<()> {
    let page = SETTINGS_PAGES.iter().find(|p| **p == page).ok_or("Diese Seite der Windows-Einstellungen gibt es nicht")?;
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let uri = HSTRING::from(format!("ms-settings:{page}"));
        crate::shell::with_com(true, || {
            // SAFETY: valid NUL-terminated wide strings for the duration of the call.
            let result = unsafe { ShellExecuteW(None, w!("open"), &uri, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
            if result.0 as isize > 32 { Ok(()) } else { Err("Die Windows-Einstellungen ließen sich nicht öffnen".into()) }
        })
    }
    #[cfg(not(windows))]
    {
        let _ = page;
        Err("Die Windows-Einstellungen gibt es nur unter Windows".into())
    }
}

/// Ends listening early, keeping what was said unless `discard` (cancelled, panel closed).
/// `turn`: which turn is meant, so a late stop never ends the next one.
#[tauri::command]
pub async fn voice_stop<R: Runtime>(app: AppHandle<R>, discard: Option<bool>, turn: Option<u64>) -> CommandResult<()> {
    lock(&app.state::<VoiceState>().turns).stop(turn, discard.unwrap_or(false));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_level_as_the_ear_takes_it_and_not_too_often() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let shown = |peak: f32| Loudness::default().push(peak, start).unwrap();
        assert!(shown(0.003) < 0.05, "a quiet room rests");
        assert!((0.5..0.85).contains(&shown(0.1)), "a normal voice moves it well");
        assert_eq!(shown(1.0), 1.0);
        let mut level = Loudness::default();
        assert!(level.push(0.0, at(0)).is_some());
        assert_eq!(level.push(0.2, at(10)), None);
        // What was loud in between isn't lost, and it falls slower than it rose.
        let loud = level.push(0.001, at(50)).unwrap();
        let after = level.push(0.0, at(100)).unwrap();
        assert!(loud > 0.7 && after < loud && after > loud * 0.7);
    }

    #[test]
    fn a_turn_makes_way_for_live_and_live_waits_for_its_microphone() {
        let state = VoiceState::default();
        let turn = lock(&state.turns).begin(1);
        let closed = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let microphone = state.microphone.try_lock().unwrap();
            let (turn, closed) = (&turn, &closed);
            scope.spawn(move || {
                while !turn.discarded() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(100));
                closed.store(true, Ordering::SeqCst);
                drop(microphone);
            });
            state.make_way(&AtomicBool::new(false));
            assert!(closed.load(Ordering::SeqCst), "the microphone is still open");
        });
        // Ended again by a turn that began meanwhile: that one stays.
        let next = lock(&state.turns).begin(2);
        state.make_way(&AtomicBool::new(true));
        assert!(!next.stopped());
    }

    #[test]
    fn joins_phrases_of_a_turn() {
        let phrases = vec!["Öffne bitte".to_string(), " meine Downloads ".to_string()];
        assert_eq!(transcript(&phrases, "und die neueste"), "Öffne bitte meine Downloads und die neueste");
        assert_eq!(transcript(&phrases, "  "), "Öffne bitte meine Downloads");
        assert_eq!(transcript(&[], ""), "");
    }

    #[test]
    fn waits_longer_when_the_last_word_says_more_is_coming() {
        assert_eq!(end_pause("Öffne bitte meine Downloads").as_millis(), 900);
        assert_eq!(end_pause("Such mir die Rechnung und").as_millis(), 1500);
        assert_eq!(end_pause("Wie spät ist es in ähm…").as_millis(), 1500);
        assert_eq!(end_pause("").as_millis(), 900);
        assert_eq!(words_key("Öffne bitte, meine Downloads."), words_key("öffne bitte meine downloads"));
        assert_ne!(words_key("öffne bitte"), words_key("öffne bitte meine"));
    }

    #[test]
    fn turn_report_holds_no_words() {
        let report = TurnReport { language: "de-DE".into(), ready_ms: Some(420), speech_ms: Some(900), hypotheses: 0, outcome: "no words (sound heard: true)".into(), ..TurnReport::default() };
        let text = report.render("now");
        assert!(text.contains("ready after: 420 ms") && text.contains("sound heard after: never") && text.contains("speech detected after: 900 ms"));
    }

    const TROUBLES: [Trouble; 12] = [
        Trouble::WindowsOff,
        Trouble::NoLanguage,
        Trouble::Unreachable,
        Trouble::WindowsDeaf,
        Trouble::MicrophoneDenied,
        Trouble::NoMicrophone,
        Trouble::MicrophoneLost,
        Trouble::MicrophoneSilent,
        Trouble::Unclear,
        Trouble::OfflineFailed,
        Trouble::Busy,
        Trouble::Other,
    ];

    #[test]
    fn explains_common_failures() {
        let off = describe(0x8004_5509u32 as i32, "de-DE");
        assert_eq!((off.trouble, off.settings), (Trouble::WindowsOff, Some("privacy-speech")));
        assert!(off.trouble.offline_helps());
        assert_eq!(describe(0x8007_0005u32 as i32, "de-DE").settings, Some("privacy-microphone"));
        assert_eq!(describe(0x8004_503Au32 as i32, "de-DE").trouble, Trouble::NoLanguage);
        assert_eq!(describe(0x8889_0004u32 as i32, "de-DE").trouble, Trouble::MicrophoneLost);
        // The code is for the log, never for the user.
        let unknown = describe(0x1234, "en-US");
        assert!(unknown.log().contains("0x00001234") && !unknown.message.contains("0x"));
        assert_eq!(VoiceError::from(crate::wake::mic::MicError::Missing).trouble, Trouble::NoMicrophone);
    }

    #[test]
    fn says_what_is_wrong_in_short_german_without_codes() {
        for trouble in TROUBLES {
            let message = trouble.message();
            // Two lines in the island.
            assert!(message.chars().count() <= 88, "{message}");
            assert!(!message.chars().any(|c| c.is_ascii_digit()), "{message}");
            assert!(message.ends_with(['.', '?']), "{message}");
            assert!(!["Error", "failed", "speech", "microphone"].iter().any(|word| message.contains(word)), "{message}");
            assert!(trouble.settings().is_none_or(|page| SETTINGS_PAGES.contains(&page)), "{trouble:?}");
        }
    }

    #[test]
    fn a_stop_ends_only_the_turn_it_was_for() {
        let mut turns = Turns::default();
        let first = turns.begin(1);
        turns.stop(Some(1), false);
        assert!(first.stopped() && !first.discarded());
        turns.finish(1);
        // The user is already speaking again when a late stop for the old turn arrives.
        let second = turns.begin(2);
        turns.stop(Some(1), true);
        assert!(!second.stopped());
        turns.stop(None, true);
        assert!(second.discarded());
    }

    #[test]
    fn a_stop_that_overtakes_its_turn_still_counts() {
        let mut turns = Turns::default();
        turns.stop(Some(5), true);
        assert!(turns.begin(5).discarded(), "the microphone never opens");
        turns.finish(5);
        // But not for a turn it wasn't for.
        turns.stop(Some(6), true);
        assert!(!turns.begin(7).stopped());
        assert!(turns.early.is_none());
    }

    #[test]
    fn the_newest_turn_gets_the_microphone() {
        let mut turns = Turns::default();
        let first = turns.begin(1);
        let second = turns.begin(2);
        assert!(first.discarded() && !second.stopped());
        // The old one winding down doesn't clear the new one.
        turns.finish(1);
        assert!(turns.current.is_some());
        turns.finish(2);
        assert!(turns.current.is_none());
    }

    #[test]
    fn a_cancelled_turn_does_not_wait_for_the_model() {
        let (turn, kept) = (Arc::new(Turn::default()), Arc::new(Mutex::new(None)));
        let (ending, keeping) = (turn.clone(), kept.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            ending.end(true);
        });
        let asked = Instant::now();
        let load = || {
            std::thread::sleep(Duration::from_millis(600));
            "model"
        };
        assert_eq!(wait_unless_over(&turn, load, move |late| *lock(&keeping) = Some(late)), None);
        assert!(asked.elapsed() < Duration::from_millis(400), "{:?}", asked.elapsed());
        // What was loaded isn't thrown away.
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(*lock(&kept), Some("model"));
        assert_eq!(wait_unless_over(&Turn::default(), || 7, |_| ()), Some(7));
    }

    #[test]
    fn events_serialize_for_the_panel() {
        let json = serde_json::to_value(VoiceEvent::Hypothesis { text: "hallo".into() }).unwrap();
        assert_eq!(json, serde_json::json!({ "type": "hypothesis", "text": "hallo" }));
        assert_eq!(
            serde_json::to_value(VoiceEvent::NoSpeech { heard: true, switching: false, microphone: Some("USB".into()) }).unwrap(),
            serde_json::json!({ "type": "noSpeech", "heard": true, "switching": false, "microphone": "USB" })
        );
        assert_eq!(
            serde_json::to_value(VoiceEvent::Error { kind: Trouble::WindowsOff, message: "Aus.".into(), settings: Some("privacy-speech"), offline_bytes: Some(7) }).unwrap(),
            serde_json::json!({ "type": "error", "kind": "windowsOff", "message": "Aus.", "settings": "privacy-speech", "offlineBytes": 7 })
        );
    }
}
