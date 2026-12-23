//! "Hey NOVA" with NOVA's own recognizer, for PCs where Windows' stays silent:
//! Silero VAD finds short phrases on the PC, Parakeet reads each one, and the
//! text is compared with the wake phrase. Nothing is stored or sent. It costs
//! the recognizer's memory while on; Parakeet only runs when someone speaks.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use tauri::{AppHandle, Runtime};

use super::word::Heard;
use super::{mic, Confidence, Listener, WAKE_PHRASE};
use crate::nova_live::command;
use crate::speech::stt::dictation::{Downsampler, Failure, Sink};
use crate::speech::stt::vad::{Edge, Segmenter, FRAME};
use crate::speech::stt::{self, Recognizer};
use crate::voice::{Trouble, VoiceError};

/// Silence that ends a phrase.
const PHRASE_END_MS: u32 = 300;
/// Generous: the "Hey" before the name is quiet and often starts before the VAD notices.
const PRE_ROLL: Duration = Duration::from_millis(400);
const SHORTEST_PHRASE: Duration = Duration::from_millis(250);
/// Longer talk is hardly ever for NOVA: only its beginning is read, and the rest of it if that
/// calls NOVA ("Hey NOVA, schreib meiner Mutter, dass ich …").
const LONGEST_PHRASE: Duration = Duration::from_secs(8);
const BEGINNING: Duration = Duration::from_secs(3);
/// Of talk that goes on and on no more than this is kept.
const LONGEST_KEPT: Duration = Duration::from_secs(20);
/// So many phrases may wait to be read; on a slow PC the oldest of them go.
const MOST_WAITING: usize = 3;

/// So much quiet after the bare name, and NOVA was called without a request. Whoever goes on
/// sooner ("Hey NOVA … live") said it in one go: once NOVA greets, those words would be lost.
const CALL_PAUSE: Duration = Duration::from_millis(550);
/// The same after a request ("Hey NOVA, öffne Paint … und mal ein Haus") …
const REQUEST_PAUSE: Duration = Duration::from_millis(750);
/// … and after one that can't end like this ("Hey NOVA, such nach …").
const UNFINISHED_PAUSE: Duration = Duration::from_millis(1500);
/// Nobody goes on for longer than this after what was read last: then it is other talk in the
/// room, and NOVA answers.
const LONGEST_WAIT: Duration = Duration::from_secs(12);
const LONGEST_WAIT_BARE: Duration = Duration::from_secs(5);
/// And a whole request takes no longer than this.
const LONGEST_REQUEST: Duration = Duration::from_secs(40);

/// How Parakeet writes the "Hey" when it hears it clearly, or loses it.
const CLEAR_STARTS: &[&str] = &["", "hey", "hei", "hai", "hay", "he", "ey", "eh", "hi", "e", "a", "i", "hallo", "hello", "okay", "ok"];
/// What the quiet "Hey" also becomes ("Herr Inova", "Keinova", "Ain Ova"). More
/// wake-ups by mistake are possible, so these count only on "More forgiving".
const LOOSE_STARTS: &[&str] = &["herr", "her", "ai", "ei", "ein", "kei", "kein", "ge", "ha", "high", "hy", "hee", "yeah"];

/// What people say before they call ("Ähm, hey NOVA", "So, hey NOVA, öffne Paint"). Only before
/// a "Hey" that is really there: "Ja, Nova" is talk about it.
const BEFORE_A_CALL: &[&str] = &["äh", "ähm", "hm", "also", "so", "ja", "na", "und", "oh", "ach", "gut", "okay", "ok", "hey", "hallo", "hi", "moment", "warte", "jetzt"];
const HEYS: &[&str] = &["hey", "hei", "hai", "hay", "hi", "hallo", "hello", "ey"];

/// How sure a phrase is a call for NOVA.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Call {
    Sure,
    Near,
    No,
}

/// The sounds of "Nova", as Parakeet spells them: "Nova", "Nowa", "Nofa",
/// "Nuba", "Nuova". The letter after the "o" decides: "Noah", "Nora" and
/// "Nover" (Hannover) are other words.
fn sounds_like_name(letters: &str) -> bool {
    let rest = letters.strip_prefix('n').unwrap_or("");
    let rest = rest.strip_prefix("uo").or_else(|| rest.strip_prefix('o')).or_else(|| rest.strip_prefix('u')).unwrap_or("");
    let rest = rest.strip_prefix('r').unwrap_or(rest);
    matches!(rest, "va" | "wa" | "fa" | "ba" | "vah" | "vo" | "wo")
}

/// Whether `letters` is a start from `starts` and then the name, also with the
/// "in" that the end of "Hey" turns into ("Hey Innova"). `"inova"` is one word
/// when the "Hey" is lost altogether.
fn is_call(letters: &str, starts: &[&str]) -> bool {
    starts.iter().filter_map(|start| letters.strip_prefix(start)).any(|rest| {
        let rest = ["inn", "in", "nn"].iter().find_map(|sound| rest.strip_prefix(sound)).map_or_else(|| rest.to_string(), |tail| format!("n{tail}"));
        sounds_like_name(&rest)
    })
}

/// Whether a transcribed phrase calls NOVA, and what was said after the call.
/// Only the first words can be the call, ending at a word's end: "Casanova",
/// "Supernova" and "Die Nova ist ein Stern" aren't calls.
pub fn read_call(text: &str) -> (Call, Option<String>) {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    let plain = |word: &str| word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let before = words.iter().take(2).take_while(|word| BEFORE_A_CALL.contains(&plain(word).as_str())).count();
    if let Some(from) = (1..=before).find(|&at| words.get(at).is_some_and(|word| HEYS.contains(&plain(word).as_str()) || (plain(word).starts_with('h') && is_call(&plain(word), HEYS)))) {
        words.drain(..from);
    }
    let mut joined = String::new();
    let mut best = (Call::No, 0);
    for (count, word) in words.iter().take(3).enumerate() {
        joined.extend(word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase));
        // The bare name running on is talk about NOVA ("Nova kann das"), not to it ("Nova, wie spät ist es?"),
        // unless it is told to do something NOVA knows ("Nova öffne Paint", "Nova stopp").
        if count == 0 && words.len() > 1 && sounds_like_name(&joined) && word.ends_with(|c: char| c.is_alphanumeric()) && !knows(&words[1..].join(" ")) {
            break;
        }
        // "In Nova ist noch nichts eingerichtet": in it, while "Inova" is what is left of "Hey Nova".
        if count == 1 && plain(words[0]) == "in" && words.len() > 2 && word.ends_with(|c: char| c.is_alphanumeric()) {
            break;
        }
        if is_call(&joined, CLEAR_STARTS) {
            best = (Call::Sure, count + 1);
            break;
        }
        if best.0 == Call::No && is_call(&joined, LOOSE_STARTS) {
            best = (Call::Near, count + 1);
        }
    }
    let request = words[best.1..].join(" ");
    let request = request.trim_start_matches([',', '.', '!', '?', ';', ':', ' ']).trim();
    if best.0 == Call::No || request.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
        return (best.0, None);
    }
    // "Hey NOVA! Hey NOVA!": called twice, which is no request.
    match read_call(request) {
        (Call::Sure, after) => (best.0, after),
        _ => (best.0, Some(request.to_string())),
    }
}

/// Something NOVA does at once, without the AI: said right after the name it is meant for NOVA.
fn knows(said: &str) -> bool {
    // "Nova sucht nach Katzen", "Nova öffnet Paint", "Nova darf alles anklicken" tell what it does.
    let first = said.split(' ').next().unwrap_or_default().to_lowercase();
    let told = (!first.ends_with('t') || first == "start") && !matches!(first.as_str(), "darf" | "kann" | "soll" | "will" | "muss" | "würde" | "konnte" | "wollte");
    // Live isn't on while this listens, so there is nothing to end.
    told && (command::is_halt(said) || command::parse_all(said).iter().all(|part| matches!(part, command::Parsed::Fast(what) if *what != command::Command::Stop)))
}

/// "NOVA Live", "Öffne NOVA Live": says what it wants and the name, so it needs no "Hey".
fn asks_for_live(text: &str) -> bool {
    let lower = text.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    // "Öffne nur live": the name was misheard, but it is told to open something.
    let told = words.next().is_some_and(|word| matches!(word, "öffne" | "öffnen" | "starte" | "start"));
    let named = lower.split(|c: char| !c.is_alphanumeric()).any(|word| sounds_like_name(word) || ["nova", "nowa", "nofa"].iter().any(|name| word.strip_prefix(name).is_some_and(|live| live.starts_with('l'))));
    // Everything said near the microphone comes by here, so at most a few words. With the name
    // it may be a whole question: "Kannst du mir bitte NOVA Live öffnen?"
    (named || told) && lower.split_whitespace().count() <= if named { 8 } else { 5 } && command::is_live_start(&lower)
}

/// What a phrase means for NOVA: a call with what follows it, or NOVA Live by its name.
pub fn read(text: &str) -> (Call, Option<String>) {
    match read_call(text) {
        (Call::No, _) if asks_for_live(text) => (Call::Sure, Some("live".into())),
        // "Herr Innova, live", "Keinova, öffne Paint": the "Hey" got lost, but something NOVA knows
        // right after the name settles it.
        (Call::Near, Some(request)) if command::is_live_start(&request) || knows(&request) => (Call::Sure, Some(request)),
        call => call,
    }
}

/// The words after the call, or everything where there is none.
pub fn without_call(text: String) -> String {
    match read_call(&text) {
        (Call::Sure, Some(request)) => request,
        // "Nova, ja": too short for a request of its own, but it was said.
        (Call::Sure, None) if text.split_whitespace().last().is_some_and(|last| is_call(&last.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>(), CLEAR_STARTS)) => String::new(),
        _ => text,
    }
}

/// A phrase as Parakeet reads it best: at a steady level whatever the microphone
/// gives, with a moment of silence around it so the first and last sound count.
fn prepared(audio: &[f32]) -> Vec<f32> {
    let peak = audio.iter().fold(0f32, |most, sample| most.max(sample.abs())).max(0.001);
    // Limited: amplifying near-silence only makes noise.
    let gain = (0.5 / peak).min(12.0);
    let pad = std::iter::repeat_n(0.0, 16_000 / 5);
    pad.clone().chain(audio.iter().map(|sample| sample * gain)).chain(pad).collect()
}

/// Puts together what belongs to one call: the name, and what was said after it over one or two breaths.
#[derive(Default)]
struct Attention {
    /// A call that may still go on.
    open: Option<Open>,
}

struct Open {
    call: Call,
    request: Option<String>,
    /// When it was read, and when what was read last, in the microphone's time.
    since: Duration,
    last: Duration,
}

fn call(sure: Call, request: Option<String>) -> Heard {
    // Longer calls ("Hey NOVA, wie spät ist es") count, so the duration doesn't decide here.
    // Near passes only on "More forgiving": see `accepts`.
    let (confidence, raw) = if sure == Call::Sure { (Confidence::High, 1.0) } else { (Confidence::Medium, 0.6) };
    Heard { text: WAKE_PHRASE.to_string(), confidence, raw, duration_ms: 0, request }
}

/// What was said after a pause, put behind what was asked before it.
fn with_more(begun: Option<String>, more: &str) -> Option<String> {
    let more = more.trim();
    if !more.chars().any(char::is_alphanumeric) {
        return begun;
    }
    let Some(begun) = begun else { return Some(more.to_string()) };
    // "Öffne … nein, stopp", "Such nach … öffne YouTube": thought better of it.
    if command::is_halt(more) || (goes_on(&begun) && command::starts_anew(&begun, more)) {
        return Some(more.to_string());
    }
    let more_of_it = goes_on(&begun) || more.split(|c: char| !c.is_alphanumeric()).next().is_some_and(|word| matches!(word.to_lowercase().as_str(), "und" | "oder"));
    Some(if more_of_it { command::joined(&begun, more) } else { format!("{}, {more}", begun.trim_end_matches(['.', ',', '!', '?', '…', ':'])) })
}

/// Whether what comes after a pause can belong to a request. "Öffne Paint" is complete, so
/// it takes a wish or a "und" ("Mal ein Haus"), not what the television says next.
fn belongs(begun: &str, more: &str) -> bool {
    const ON: &[&str] = &["und", "oder", "aber", "dann", "danach", "auf", "in", "im", "bei", "nach", "mit", "für", "von", "vom", "bitte", "nein", "doch"];
    let first = more.split(|c: char| !c.is_alphanumeric()).find(|word| !word.is_empty()).unwrap_or_default().to_lowercase();
    // What is written or looked for can always go on ("Schreib Tom … dass ich später komme").
    let whole = knows(begun) && command::parse_all(begun).iter().all(|part| !matches!(part, command::Parsed::Fast(command::Command::Type(_) | command::Command::Dictation | command::Command::Search { .. })));
    goes_on(begun) || !whole || ON.contains(&first.as_str()) || knows(more) || command::meanwhile(more) != command::Meanwhile::Nothing
}

/// Whether a request can't end like this ("such nach").
fn goes_on(request: &str) -> bool {
    command::unfinished(request) || crate::voice::end_pause(request) > Duration::from_secs(1)
}

impl Attention {
    /// A phrase that has been read, at `now`: what it says at once, if anything.
    fn read(&mut self, words: Words, now: Duration) -> Option<Heard> {
        let Words { text, seconds, whole } = words;
        // Only its beginning, which didn't call: "NOVA Live ist ein …" isn't asking for it.
        let said = if whole { read(&text) } else { (Call::No, None) };
        let mut over = false;
        let (mut sure, request, since) = match (said, self.open.take()) {
            // Also reported without words: the test in Settings shows that something was heard.
            ((Call::No, _), None) => return Some(Heard { text, confidence: Confidence::Rejected, raw: 0.0, duration_ms: (seconds * 1000.0) as i64, request: None }),
            // What comes right after a call belongs to it.
            ((Call::No, _), Some(open)) => {
                over = open.request.as_deref().is_some_and(|begun| text.chars().any(char::is_alphanumeric) && !belongs(begun, &text));
                (open.call, if over { open.request } else { with_more(open.request, &text) }, open.since)
            }
            // Called again; what was asked before still counts.
            ((sure, request), before) => (sure, request.or_else(|| before.and_then(|open| open.request)), now),
        };
        let live = request.as_deref().is_some_and(command::is_live_start);
        // As in `read`: "live" right after the name settles it.
        if live {
            sure = Call::Sure;
        }
        // Nothing can follow these, and they are wanted at once.
        if live || over || request.as_deref().is_some_and(command::is_halt) {
            return Some(call(sure, request));
        }
        self.open = Some(Open { call: sure, request, since, last: now });
        None
    }

    /// The call that is complete now. `quiet`: how long nobody has spoken; None while someone
    /// speaks or what was said is still being read.
    fn complete(&mut self, quiet: Option<Duration>, now: Duration) -> Option<Heard> {
        let open = self.open.as_ref()?;
        let (enough, longest) = match open.request.as_deref() {
            None => (CALL_PAUSE, LONGEST_WAIT_BARE),
            Some(request) if goes_on(request) => (UNFINISHED_PAUSE, LONGEST_WAIT),
            Some(_) => (REQUEST_PAUSE, LONGEST_WAIT),
        };
        if quiet.is_none_or(|quiet| quiet < enough) && now.saturating_sub(open.last) < longest && now.saturating_sub(open.since) < LONGEST_REQUEST {
            return None;
        }
        self.open.take().map(|open| call(open.call, open.request))
    }
}

/// Phrases that wait to be read.
#[derive(Default)]
struct Waiting {
    phrases: VecDeque<Phrase>,
    closed: bool,
}

struct Phrase {
    audio: Vec<f32>,
    rate: u32,
    /// It goes on after a call: read all of it, however long.
    whole: bool,
}

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn samples(rate: u32, length: Duration) -> usize {
    (rate as f64 * length.as_secs_f64()) as usize
}

/// What a phrase says.
struct Words {
    text: String,
    /// How long it was.
    seconds: f64,
    /// Not only its beginning.
    whole: bool,
}

/// What a phrase says; of long talk only the beginning, unless that calls NOVA.
fn transcribed(asr: &mut dyn stt::Transcriber, phrase: &Phrase) -> Result<Words, String> {
    let seconds = phrase.audio.len() as f64 / phrase.rate.max(1) as f64;
    let mut words = |audio: &[f32]| asr.transcribe(&prepared(&crate::speech::wav::resample(audio, phrase.rate, 16_000)));
    if !phrase.whole && phrase.audio.len() > samples(phrase.rate, LONGEST_PHRASE) {
        let beginning = words(&phrase.audio[..samples(phrase.rate, BEGINNING)])?;
        if read_call(&beginning).0 == Call::No {
            return Ok(Words { text: beginning, seconds, whole: false });
        }
    }
    Ok(Words { text: words(&phrase.audio)?, seconds, whole: true })
}

/// Listens on the calling thread until `stop` is set, or the source or the recognizer fails.
/// Phrases are read on a thread of their own: reading takes a tenth of a second to a second, and
/// the microphone keeps only a fifth of a second for whoever doesn't collect it. "Ähm … hey NOVA"
/// lost its "Hey" that way, and "Hey NOVA … live" its "live".
pub fn listen_to(source: &mut dyn FnMut(&AtomicBool, Sink) -> Result<(), mic::MicError>, recognizer: &mut Recognizer, stop: &AtomicBool, on_heard: &dyn Fn(Heard)) -> Result<(), Failure> {
    let Recognizer { asr, vad, .. } = recognizer;
    let waiting = (Mutex::new(Waiting::default()), Condvar::new());
    let waiting = &waiting;
    let (to_listener, read) = std::sync::mpsc::channel::<Result<Words, String>>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let (mutex, ready) = waiting;
            loop {
                let phrase = {
                    let mut waiting = lock(mutex);
                    loop {
                        if waiting.closed {
                            return;
                        }
                        if let Some(phrase) = waiting.phrases.pop_front() {
                            break phrase;
                        }
                        waiting = ready.wait(waiting).unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                };
                if to_listener.send(transcribed(asr.as_mut(), &phrase)).is_err() {
                    return;
                }
            }
        });
        let mut segmenter = Segmenter::new(PHRASE_END_MS);
        let mut downsampler: Option<Downsampler> = None;
        let mut frames: Vec<f32> = Vec::new();
        let mut pre_roll: VecDeque<f32> = VecDeque::new();
        let mut phrase: Vec<f32> = Vec::new();
        let mut attention = Attention::default();
        // The microphone's time, when the last phrase ended in it, and how many are not read yet.
        let mut now = Duration::ZERO;
        let mut spoken = Duration::ZERO;
        let mut unread = 0usize;
        let mut failure = None;
        let captured = source(stop, &mut |chunk, rate| {
            now += Duration::from_secs_f64(chunk.len() as f64 / rate.max(1) as f64);
            if segmenter.speaking() {
                if phrase.len() < samples(rate, LONGEST_KEPT) {
                    phrase.extend_from_slice(chunk);
                }
            } else {
                pre_roll.extend(chunk);
                let keep = samples(rate, PRE_ROLL);
                while pre_roll.len() > keep {
                    pre_roll.pop_front();
                }
            }
            downsampler.get_or_insert_with(|| Downsampler::new(rate)).push(chunk, &mut frames);
            while frames.len() >= FRAME {
                let frame: Vec<f32> = frames.drain(..FRAME).collect();
                let probability = match vad.probability(&frame) {
                    Ok(p) => p,
                    Err(error) => {
                        // The recognizer is gone (its speech process ended): listening ends
                        // here, and the supervisor starts over with a new one.
                        failure = Some(error);
                        stop.store(true, Ordering::SeqCst);
                        return;
                    }
                };
                match segmenter.push(probability) {
                    Some(Edge::Start) => phrase = pre_roll.drain(..).collect(),
                    Some(Edge::End) => {
                        spoken = now.saturating_sub(Duration::from_millis(PHRASE_END_MS as u64));
                        let audio = std::mem::take(&mut phrase);
                        if audio.len() < samples(rate, SHORTEST_PHRASE) {
                            continue;
                        }
                        let (mutex, ready) = waiting;
                        let mut waiting = lock(mutex);
                        waiting.phrases.push_back(Phrase { audio, rate, whole: attention.open.is_some() });
                        unread += 1;
                        if waiting.phrases.len() > MOST_WAITING {
                            waiting.phrases.pop_front();
                            unread -= 1;
                        }
                        ready.notify_one();
                    }
                    None => {}
                }
            }
            while let Ok(words) = read.try_recv() {
                unread = unread.saturating_sub(1);
                match words {
                    Ok(words) => {
                        if let Some(heard) = attention.read(words, now) {
                            on_heard(heard);
                        }
                    }
                    // One that can't read any more would seem to listen and never hear a call.
                    Err(error) => {
                        failure = Some(error);
                        stop.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
            let quiet = (!segmenter.speaking() && unread == 0).then(|| now.saturating_sub(spoken));
            if let Some(heard) = attention.complete(quiet, now) {
                on_heard(heard);
            }
        });
        let (mutex, ready) = waiting;
        lock(mutex).closed = true;
        ready.notify_all();
        match failure {
            Some(error) => Err(Failure::Recognizer(error)),
            None => captured.map_err(Failure::Microphone),
        }
    })
}

/// Listens to the microphone on the calling thread (COM must be initialized there) until `stop` is set.
/// `opened` runs once it is really open.
pub fn listen(recognizer: &mut Recognizer, stop: &AtomicBool, opened: &mut dyn FnMut(), on_heard: &dyn Fn(Heard)) -> Result<(), Failure> {
    let mut told = false;
    let mut microphone = |stop: &AtomicBool, sink: Sink| {
        mic::capture_with(stop, false, |chunk, rate| {
            if !std::mem::replace(&mut told, true) {
                opened();
            }
            sink(chunk, rate);
        })
    };
    listen_to(&mut microphone, recognizer, stop, on_heard)
}

/// Why the listener can't run, as Settings says it, and how long to wait before the next try.
#[derive(Clone)]
pub struct Stopped {
    pub shown: Listener,
    pub again: Duration,
}

impl From<&Failure> for Stopped {
    fn from(failure: &Failure) -> Self {
        match failure {
            // Plugged in again it is there at once, and looking for it costs nothing.
            Failure::Microphone(error @ (mic::MicError::Lost | mic::MicError::Missing)) => Self { shown: super::mic_problem(error), again: Duration::from_secs(3) },
            Failure::Microphone(error) => Self { shown: super::mic_problem(error), again: Duration::from_secs(30) },
            Failure::Recognizer(error) => {
                eprintln!("[wake] the offline recognizer failed: {error}");
                let error = VoiceError::new(Trouble::OfflineFailed, error.clone());
                Self { shown: Listener::Unavailable { message: error.message, settings: error.settings }, again: Duration::from_secs(30) }
            }
        }
    }
}

/// The microphone should be open by then; if it takes longer, whoever waits goes on without knowing.
const OPENS_WITHIN: Duration = Duration::from_secs(4);

/// A running listener with the recognizer it borrowed. Stops when dropped, and
/// hands the recognizer back (dictation takes it right after).
pub struct Spotter {
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    /// Why it stopped by itself.
    failed: Arc<Mutex<Option<Stopped>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Spotter {
    /// Returns once the microphone is open. If it can't be opened, says why.
    pub fn start<R: Runtime>(app: &AppHandle<R>, on_heard: impl Fn(Heard) + Send + 'static) -> Result<Self, Stopped> {
        // First, because it is cheap: without a microphone there is no need to load a model.
        if !mic::microphone_there() {
            return Err(Stopped::from(&Failure::Microphone(mic::MicError::Missing)));
        }
        let mut recognizer = stt::take(app).map_err(|e| Stopped::from(&Failure::Recognizer(e)))?;
        stt::WITH_SPOTTER.store(true, Ordering::SeqCst);
        let (stop, ended, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (stop_flag, ended_flag, failed_with, app) = (stop.clone(), ended.clone(), failed.clone(), app.clone());
        let (to_starter, open) = std::sync::mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            let mut outcome = Ok(());
            let mut opened = || {
                let _ = to_starter.send(());
            };
            let _ = crate::shell::with_com(false, || {
                outcome = listen(&mut recognizer, &stop_flag, &mut opened, &on_heard);
                Ok(())
            });
            match outcome {
                // One that failed isn't kept: the next start gets a fresh one.
                Err(Failure::Recognizer(_)) => stt::discard(&app, recognizer),
                _ => stt::give_back(&app, recognizer),
            }
            stt::WITH_SPOTTER.store(false, Ordering::SeqCst);
            *failed_with.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = outcome.err().map(|failure| Stopped::from(&failure));
            ended_flag.store(true, Ordering::SeqCst);
            // Whoever waits for the microphone learns it from this.
            drop(to_starter);
        });
        let spotter = Self { stop, ended, failed, handle: Some(handle) };
        match open.recv_timeout(OPENS_WITHIN) {
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(spotter.problem().unwrap_or_else(|| Stopped::from(&Failure::Recognizer("listening ended at once".into())))),
            _ => Ok(spotter),
        }
    }

    /// It stopped by itself (the microphone went away); start a new one.
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// Why it stopped by itself, for Settings.
    pub fn problem(&self) -> Option<Stopped> {
        self.failed.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }
}

impl Drop for Spotter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_wav(path: &std::path::Path) -> (Vec<f32>, u32) {
        let bytes = std::fs::read(path).unwrap();
        let find = |tag: &[u8]| bytes.windows(4).position(|w| w == tag).unwrap();
        let fmt = find(b"fmt ") + 8;
        let channels = u16::from_le_bytes([bytes[fmt + 2], bytes[fmt + 3]]) as usize;
        let rate = u32::from_le_bytes([bytes[fmt + 4], bytes[fmt + 5], bytes[fmt + 6], bytes[fmt + 7]]);
        let data = find(b"data");
        let size = u32::from_le_bytes([bytes[data + 4], bytes[data + 5], bytes[data + 6], bytes[data + 7]]) as usize;
        let samples: Vec<f32> = bytes[data + 8..(data + 8 + size).min(bytes.len())].as_chunks::<2>().0.iter().map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0).collect();
        (samples.chunks(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect(), rate)
    }

    /// What Parakeet writes for the clips in NOVA_CLIPS, as they are and in worse
    /// conditions: `cargo test --lib -- --ignored wake_clips --nocapture`, with
    /// NOVA_RUNTIME and NOVA_PARAKEET set.
    #[test]
    #[ignore]
    fn wake_clips() {
        let runtime = crate::speech::runtime::get(std::path::Path::new(&std::env::var("NOVA_RUNTIME").unwrap())).unwrap();
        let dir = std::path::PathBuf::from(std::env::var("NOVA_PARAKEET").unwrap());
        let device = crate::speech::runtime::Device::Cpu { threads: 2 };
        let mut asr = crate::speech::stt::parakeet::Parakeet::open(runtime, &dir, &device).unwrap();
        let clips = std::path::PathBuf::from(std::env::var("NOVA_CLIPS").unwrap());
        let mut noise = 12345u32;
        for folder in ["call", "other"] {
            let mut files: Vec<_> = std::fs::read_dir(clips.join(folder)).unwrap().flatten().map(|e| e.path()).collect();
            files.sort();
            let (mut total, mut sure, mut near) = (0, 0, 0);
            for file in files {
                let (samples, rate) = read_wav(&file);
                let clean = crate::speech::wav::resample(&samples, rate, 16_000);
                let peak = clean.iter().fold(0f32, |m, s| m.max(s.abs())).max(0.001);
                let normal: Vec<f32> = clean.iter().map(|s| s / peak * 0.5).collect();
                let quiet: Vec<f32> = normal.iter().map(|s| s * 0.08).collect();
                let noisy: Vec<f32> = normal
                    .iter()
                    .map(|s| {
                        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        s + (noise as f32 / u32::MAX as f32 - 0.5) * 0.05
                    })
                    .collect();
                // What the microphone's cut leaves: the "Hey" starts too late.
                let cut: Vec<f32> = normal.iter().skip(1600).copied().collect();
                for (condition, audio) in [("clean", &normal), ("quiet", &quiet), ("noisy", &noisy), ("cut", &cut)] {
                    let text = asr.transcribe(&prepared(audio)).unwrap_or_default();
                    let (verdict, request) = read_call(&text);
                    total += 1;
                    match verdict {
                        Call::Sure => sure += 1,
                        Call::Near => near += 1,
                        Call::No => {}
                    }
                    println!("{folder} {verdict:?} {condition} {} | {text} | {request:?}", file.file_stem().unwrap().to_string_lossy());
                }
            }
            println!("=== {folder}: {sure} sure, {near} near, of {total}");
        }
    }

    fn env_path(name: &str) -> std::path::PathBuf {
        std::env::var_os(name).map(std::path::PathBuf::from).unwrap_or_else(|| panic!("set {name}"))
    }

    /// "Hey Nova" as the microphone delivers it: spoken by NOVA's own voice, at 48 kHz,
    /// with the pre-roll before it and the silence that ends the phrase after it.
    fn spoken_call(runtime: &'static crate::speech::runtime::Runtime) -> Vec<f32> {
        let voice = env_path("NOVA_VOICE_DIR");
        let cpu = crate::speech::runtime::Device::Cpu { threads: 2 };
        let mut piper = crate::speech::piper::Piper::open(runtime, &voice.join("thorsten.onnx"), &voice.join("thorsten.onnx.json"), &cpu, None, &voice.join("piper")).unwrap();
        let speech = piper.synthesize("Hey Nova", 1.0).unwrap();
        crate::speech::phonemize::stop();
        let quiet = |duration: Duration| std::iter::repeat_n(0.0, (48_000.0 * duration.as_secs_f64()) as usize);
        quiet(PRE_ROLL).chain(crate::speech::wav::resample(&speech.samples, speech.rate, 48_000)).chain(quiet(Duration::from_millis(PHRASE_END_MS as u64))).collect()
    }

    fn summary(label: &str, unit: &str, mut values: Vec<f64>) {
        values.sort_by(f64::total_cmp);
        let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
        println!("{label:<34} median {:>8.2} {unit}   p95 {:>8.2} {unit}   min {:>8.2} {unit}   ({} runs)", at(0.5), at(0.95), values[0], values.len());
    }

    /// Times what `listen` does with a phrase and with each frame, on `recognizer`.
    fn measure(label: &str, recognizer: &mut Recognizer, call: &[f32]) {
        use std::time::Instant;
        let Recognizer { asr, vad, .. } = recognizer;
        let text = asr.transcribe(&prepared(&crate::speech::wav::resample(call, 48_000, 16_000))).unwrap();
        println!("{label}: heard {text:?} → {:?}", read_call(&text).0);
        let decodes = (0..20)
            .map(|_| {
                let started = Instant::now();
                asr.transcribe(&prepared(&crate::speech::wav::resample(call, 48_000, 16_000))).unwrap();
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        summary(&format!("{label}: phrase end → wake-up"), "ms", decodes);
        let frames: Vec<f32> = crate::speech::wav::resample(call, 48_000, 16_000);
        let per_frame = frames
            .chunks_exact(FRAME)
            .cycle()
            .take(600)
            .map(|frame| {
                let started = Instant::now();
                vad.probability(frame).unwrap();
                started.elapsed().as_secs_f64() * 1_000_000.0
            })
            .collect();
        summary(&format!("{label}: one 32 ms VAD frame"), "µs", per_frame);
    }

    /// What "Hey NOVA" costs between the end of the phrase and the wake-up, and what
    /// each 32 ms of listening costs — with the models in this process, as before
    /// 1.12, and in NOVA's speech process, as now. By hand, after `cargo build`:
    /// `cargo test --lib -- --ignored wake_latency --nocapture`, with NOVA_RUNTIME,
    /// NOVA_PARAKEET and NOVA_VOICE_DIR set (NOVA_THREADS: processor threads, 4
    /// unless set; NOVA_EXE: the nova.exe to start, the built one unless set).
    #[test]
    #[ignore]
    fn wake_latency() {
        use std::time::Instant;
        let runtime_dir = env_path("NOVA_RUNTIME");
        let runtime = crate::speech::runtime::get(&runtime_dir).unwrap();
        let dir = env_path("NOVA_PARAKEET");
        let threads = std::env::var("NOVA_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(4);
        let device = crate::speech::runtime::Device::Cpu { threads };
        let call = spoken_call(runtime);
        println!("clip: {:.2} s at 48 kHz, recognizer on {}", call.len() as f64 / 48_000.0, device.label());

        let opened = Instant::now();
        let asr = crate::speech::stt::parakeet::Parakeet::open(runtime, &dir, &device).unwrap();
        let vad = crate::speech::stt::vad::Vad::open(runtime, &dir.join("silero_vad.onnx")).unwrap();
        println!("{:<34} {:>8.0} ms", "in-process: recognizer loaded in", opened.elapsed().as_secs_f64() * 1000.0);
        let mut here = Recognizer::in_process(asr, vad, device.clone());
        measure("in-process", &mut here, &call);
        drop(here);

        // The test runs from target/debug/deps; the app's exe is one folder up.
        let exe = std::env::var_os("NOVA_EXE").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("nova.exe"));
        let helper = Arc::new(crate::speech::helper::Helper::with_program("recognizer", exe));
        let spec = crate::speech::helper::RecognizerSpec { runtime: runtime_dir, dir, device: device.clone() };
        let opened = Instant::now();
        let session = helper.open_recognizer(&spec).unwrap();
        println!("{:<34} {:>8.0} ms", "helper: started and loaded in", opened.elapsed().as_secs_f64() * 1000.0);
        let mut there = Recognizer::remote(session, device);
        measure("helper", &mut there, &call);
        drop(there);
        let stopping = Instant::now();
        helper.stop();
        println!("{:<34} {:>8.0} ms", "helper: ended in", stopping.elapsed().as_secs_f64() * 1000.0);
    }

    /// All from what Parakeet really wrote for spoken "Hey Nova"s and other phrases.
    #[test]
    fn knows_how_the_call_gets_written() {
        for text in ["Hey Nova", "Hey, Nova!", "hey nova.", "Hei Nova", "Hai, Nova", "He Nova", "Hey Nowa", "HEY NOVA, wie spät ist es?", "Nova.", "Eh, Nova", "Hey Innova", "Hey. Nuba.", "Hey, Nuba.", "Hi Nuba.", "Nuba.", "Nuova.", "Hi, no fa.", "Hi, Norfa.", "Inova, wie spät ist es?", "Hallo Nova", "Okay, Nova", "Nova, wie spät ist es?", "Ainova, mach Musik an.", "Einova machmusik an."] {
            assert_eq!(read_call(text).0, Call::Sure, "{text}");
        }
        for text in ["Herr Innova, mach Musik an.", "Herr Inova, wie spät ist es?", "Keinova, wie spät ist es?", "Genova", "Hanova.", "Hannova, wie spät ist es?"] {
            assert_eq!(read_call(text).0, Call::Near, "{text}");
        }
    }

    #[test]
    fn other_words_are_no_call() {
        for text in [
            "", "Hey", "Hey Nora", "Hey Noah", "Hi Noah.", "Hi Nora", "Heinora?", "Hey du", "Hey Laura.", "Hi Leute.", "Hey man", "No.", "No way.", "Nora.", "Die Nova ist ein Stern", "Gino ist ein Stern.", "Ich hab Hunger", "Supernova", "Eine Supernova.", "Casanova", "Cazanova",
            "Hasanova.", "Hannover.", "Hand over.", "Highover.", "Hain over.", "Ain't over.", "Nochmal.", "Na klar.", "Nein, danke.", "Neue Version", "Hi noch was.", "Hey noch was?", "I know that.", "I know.", "High.", "Nova kann das", "Nova ist cool",
        ] {
            assert_eq!(read_call(text).0, Call::No, "{text}");
        }
    }

    #[test]
    fn what_follows_the_call_is_the_request() {
        assert_eq!(read_call("Hey Nova, wie spät ist es?").1.as_deref(), Some("wie spät ist es?"));
        assert_eq!(read_call("Herr Innova, mach Musik an.").1.as_deref(), Some("mach Musik an."));
        assert_eq!(read_call("Hey, Nova! Spiel Blinding Lights").1.as_deref(), Some("Spiel Blinding Lights"));
        assert_eq!(read_call("Hey Nova.").1, None);
        assert_eq!(read_call("Nova").1, None);
        // A stray sound is no request.
        assert_eq!(read_call("Hey Nova, äh").1, None);
        assert_eq!(read_call("Die Nova ist ein Stern").1, None);
    }

    #[test]
    fn nova_live_by_its_name_needs_no_hey() {
        for text in ["Nova Live.", "Nova Life", "Öffne Nova Live.", "Starte Nova Live!", "Mach mal Nova Live an", "Nowa live", "Öffne nur live.", "Öffne Nova Leibe."] {
            assert_eq!(read(text), (Call::Sure, Some("live".into())), "{text}");
        }
        for text in ["Kannst du mir bitte Nova Live öffnen?", "Könntest du bitte mal Nova Live starten?", "NovaLive.", "Hey, Novalive", "Schalt Nova Live ein"] {
            assert_eq!(read(text), (Call::Sure, Some("live".into())), "{text}");
        }
        // The "Hey" got lost or became something else; "live" right after the name settles it.
        for text in ["Herr Nova, live.", "Keinova, live", "Kein Nova Live."] {
            let (call, request) = read(text);
            assert_eq!(call, Call::Sure, "{text}");
            assert!(crate::nova_live::command::is_live_start(&request.unwrap()), "{text}");
        }
        assert_eq!(read("Herr Inova, öffne Paint.").0, Call::Sure);
        assert_eq!(read("Herr Inova, wo warst du?").0, Call::Near);
        // With the call before it, the words after it say the same.
        assert!(crate::nova_live::command::is_live_start(&read("Nova, live.").1.unwrap()));
        assert!(crate::nova_live::command::is_live_start(&read("Hey Nova, live").1.unwrap()));
        assert!(crate::nova_live::command::is_live_start(&read("Hey Nova, starte Live").1.unwrap()));
        for text in ["Nova Live aus", "Nova Live beenden", "Schalt Nova Live aus", "Hannover live", "Live", "Wir sind live", "Die Nova ist live im Fernsehen", "Nova kann live", "Öffne YouTube", "Nur live.", "Was ist Nova Live?", "Mach Nova Live aus"] {
            assert_eq!(read(text).0, Call::No, "{text}");
        }
    }

    #[test]
    fn a_word_before_the_call_is_no_obstacle() {
        for text in ["Ähm, hey Nova.", "Ja, hey Nova", "Okay, hey Nova", "Hey, hey Nova!", "Hallo, hey Nova.", "Hey Nova! Hey Nova!", "Nova? Hey Nova."] {
            assert_eq!(read_call(text), (Call::Sure, None), "{text}");
        }
        assert_eq!(read_call("Also hey Nova, wie spät ist es?"), (Call::Sure, Some("wie spät ist es?".into())));
        assert_eq!(read_call("So, hey Nova, öffne Paint."), (Call::Sure, Some("öffne Paint.".into())));
        for text in ["Ja, Nova", "Und Nova", "Ja, hallo", "Hallo, hallo", "Also hey, hör mal", "Ich sag hey Nova"] {
            assert_eq!(read_call(text).0, Call::No, "{text}");
        }
    }

    #[test]
    fn the_name_and_something_to_do_is_a_call_without_a_comma_too() {
        for (text, request) in [("Nova öffne Paint", "öffne Paint"), ("Nova stopp", "stopp"), ("Nova wie spät ist es", "wie spät ist es"), ("Nova such nach Katzen", "such nach Katzen")] {
            assert_eq!(read_call(text), (Call::Sure, Some(request.into())), "{text}");
        }
        for text in ["Nova öffnet Paint", "Nova sucht nach Katzen", "Nova macht das schon", "Nova darf alles anklicken", "Nova soll Paint öffnen", "In Nova ist noch nichts eingerichtet", "Nova danke", "Nova Scotia"] {
            assert_eq!(read_call(text).0, Call::No, "{text}");
        }
    }

    #[test]
    fn live_takes_the_words_without_the_name_however_it_is_spelled() {
        for (said, left) in [
            ("Hey Nuba, öffne Paint.", "öffne Paint."), ("Hey Nowa öffne YouTube", "öffne YouTube"), ("Nova, stopp!", "stopp!"), ("Hey Nova.", ""), ("Hey Nowa.", ""), ("Nuba!", ""), ("Nova, ja", "Nova, ja"),
            ("Öffne Paint", "Öffne Paint"), ("Die Nova ist ein Stern", "Die Nova ist ein Stern"), ("Schreib hey Nova", "Schreib hey Nova"), ("", ""),
        ] {
            assert_eq!(without_call(said.into()), left, "{said}");
        }
    }

    const NOTHING_MORE: Option<Duration> = Some(Duration::from_secs(20));

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Reads whole phrases one after the other, a second apart: what NOVA is told in the end.
    fn told(phrases: &[&str]) -> (Confidence, Option<String>) {
        let mut attention = Attention::default();
        for (at, text) in phrases.iter().enumerate() {
            let now = Duration::from_secs(at as u64);
            if let Some(heard) = attention.read(Words { text: text.to_string(), seconds: 1.0, whole: true }, now) {
                assert_eq!(at + 1, phrases.len(), "told before everything was said: {phrases:?}");
                return (heard.confidence, heard.request);
            }
            assert!(attention.complete(Some(ms(300)), now).is_none(), "{phrases:?}: a breath ends nothing");
        }
        let heard = attention.complete(NOTHING_MORE, Duration::from_secs(phrases.len() as u64)).expect("a call");
        assert!(attention.complete(NOTHING_MORE, Duration::from_secs(60)).is_none(), "one call is one");
        (heard.confidence, heard.request)
    }

    #[test]
    fn a_request_goes_on_over_a_breath() {
        let request = |phrases: &[&str]| told(phrases).1;
        assert_eq!(request(&["Hey Nova."]), None);
        assert_eq!(request(&["Hey Nova.", "Öffne Paint."]).as_deref(), Some("Öffne Paint."));
        assert_eq!(request(&["Hey Nova, öffne Paint.", "Und mal ein Haus."]).as_deref(), Some("öffne Paint Und mal ein Haus."));
        assert_eq!(request(&["Hey Nova, such auf YouTube nach", "Lofi Musik."]).as_deref(), Some("such auf YouTube nach Lofi Musik."));
        assert_eq!(request(&["Hey Nova, schreib Tom,", "dass ich später komme."]).as_deref(), Some("schreib Tom, dass ich später komme."));
        assert_eq!(request(&["Hey Nova.", "Hey Nova!"]), None);
        assert_eq!(request(&["Hey Nova, wie spät ist es?", ""]).as_deref(), Some("wie spät ist es?"));
        assert_eq!(request(&["Hey Nova, öffne Paint.", "Mal ein Haus."]).as_deref(), Some("öffne Paint, Mal ein Haus."));
        assert_eq!(request(&["Hey Nova, wie wird das Wetter", "morgen in Köln?"]).as_deref(), Some("wie wird das Wetter, morgen in Köln?"));
        // Complete as it is: what the television says next isn't part of it.
        assert_eq!(request(&["Hey Nova, öffne Paint.", "Guten Abend, meine Damen und Herren."]).as_deref(), Some("öffne Paint."));
        // Thought better of it.
        assert_eq!(request(&["Hey Nova, öffne Paint.", "Stopp!"]).as_deref(), Some("Stopp!"));
        assert_eq!(request(&["Hey Nova, such nach", "Öffne YouTube."]).as_deref(), Some("Öffne YouTube."));
    }

    #[test]
    fn live_after_a_breath_starts_at_once() {
        for phrases in [&["Hey Nova.", "Live."][..], &["Hey Nova,", "starte", "Live."], &["Hey Nova, live."], &["Herr Inova.", "Live!"]] {
            let (confidence, request) = told(phrases);
            assert_eq!(confidence, Confidence::High, "{phrases:?}");
            assert!(command::is_live_start(&request.unwrap()), "{phrases:?}");
        }
        assert_eq!(told(&["Herr Inova.", "Mach Musik an."]).0, Confidence::Medium, "still not sure it was a call");
    }

    #[test]
    fn waits_only_as_long_as_somebody_may_go_on() {
        let after = |text: &str| {
            let mut attention = Attention::default();
            assert!(attention.read(Words { text: text.into(), seconds: 1.0, whole: true }, Duration::ZERO).is_none());
            assert!(attention.complete(None, ms(4_900)).is_none(), "somebody speaks");
            (0..200).map(|step| ms(step * 10)).find(|quiet| attention.complete(Some(*quiet), *quiet).is_some()).unwrap()
        };
        assert_eq!(after("Hey Nova."), CALL_PAUSE);
        assert_eq!(after("Hey Nova, öffne Paint."), REQUEST_PAUSE);
        assert_eq!(after("Hey Nova, such nach"), UNFINISHED_PAUSE);
        // The television goes on talking: NOVA comes all the same.
        let mut attention = Attention::default();
        attention.read(Words { text: "Hey Nova.".into(), seconds: 1.0, whole: true }, Duration::ZERO);
        assert!(attention.complete(None, LONGEST_WAIT_BARE).is_some());
        // A long wish with many breaths isn't cut off while there is more of it.
        let mut attention = Attention::default();
        attention.read(Words { text: "Hey Nova, schreib Tom".into(), seconds: 1.0, whole: true }, Duration::ZERO);
        for second in [6, 14, 22] {
            assert!(attention.complete(None, Duration::from_secs(second)).is_none(), "{second} s");
            attention.read(Words { text: "dass ich später komme".into(), seconds: 5.0, whole: true }, Duration::from_secs(second));
        }
        assert!(attention.complete(None, LONGEST_REQUEST).is_some());
    }

    #[test]
    fn talk_that_only_began_like_a_name_is_no_call() {
        let mut attention = Attention::default();
        let heard = attention.read(Words { text: "Nova Live".into(), seconds: 12.0, whole: false }, Duration::ZERO).unwrap();
        assert_eq!((heard.confidence, heard.request), (Confidence::Rejected, None));
    }

    /// Reads whatever it gets as the next text, and takes its time for it.
    struct Reads {
        texts: VecDeque<Result<&'static str, String>>,
        takes: Duration,
        lengths: Arc<Mutex<Vec<f64>>>,
    }

    impl stt::Transcriber for Reads {
        fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
            std::thread::sleep(self.takes);
            // Without the silence `prepared` puts around it.
            self.lengths.lock().unwrap().push(audio.len() as f64 / 16_000.0 - 0.4);
            self.texts.pop_front().unwrap_or(Ok("")).map(str::to_string)
        }
    }

    fn reads(texts: &[Result<&'static str, &str>], takes: u64) -> (Reads, Arc<Mutex<Vec<f64>>>) {
        let lengths = Arc::new(Mutex::new(Vec::new()));
        (Reads { texts: texts.iter().map(|text| text.map_err(str::to_string)).collect(), takes: ms(takes), lengths: lengths.clone() }, lengths)
    }

    struct Loud;
    impl stt::SpeechDetector for Loud {
        fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
            Ok(if frame.iter().any(|s| s.abs() > 0.1) { 0.95 } else { 0.01 })
        }
        fn reset(&mut self) {}
    }

    /// Listens to a microphone that is spoken into in the given (from, to) ms. Like the real one
    /// it doesn't wait: of what isn't collected only the last 200 ms are kept.
    fn listened(asr: Reads, speech: &[(u64, u64)], until: u64) -> (Vec<Heard>, Result<(), Failure>) {
        let mut recognizer = Recognizer::of(asr, Loud);
        let stop = AtomicBool::new(false);
        let heard = std::cell::RefCell::new(Vec::new());
        let begun = std::time::Instant::now();
        let mut at = 0u64;
        let mut microphone = |halt: &AtomicBool, sink: Sink| {
            while !halt.load(Ordering::Relaxed) && at < until {
                let now = begun.elapsed().as_millis() as u64;
                at = at.max(now.saturating_sub(200) / 20 * 20);
                if at + 20 > now {
                    std::thread::sleep(ms(5));
                    continue;
                }
                let loud = speech.iter().any(|(from, to)| (*from..*to).contains(&at));
                sink(&[if loud { 0.4 } else { 0.0 }; 320], 16_000);
                at += 20;
            }
            Ok(())
        };
        let outcome = listen_to(&mut microphone, &mut recognizer, &stop, &|call| heard.borrow_mut().push(call));
        (heard.into_inner(), outcome)
    }

    #[test]
    fn hears_what_is_said_while_it_still_reads_the_last_phrase() {
        // Reading takes 700 ms, and the call begins right after an "Ähm".
        let (asr, lengths) = reads(&[Ok("Ähm."), Ok("Hey Nova."), Ok("Live.")], 700);
        let (heard, outcome) = listened(asr, &[(200, 600), (1_000, 1_600), (2_000, 2_400)], 5_000);
        assert!(outcome.is_ok());
        let calls: Vec<_> = heard.iter().filter(|heard| heard.confidence == Confidence::High).map(|heard| heard.request.clone()).collect();
        assert_eq!(calls, vec![Some("Live.".to_string())]);
        let lengths = lengths.lock().unwrap();
        assert!(lengths[1] >= 0.85 && lengths[2] >= 0.65, "nothing of them is missing: {lengths:?}");
    }

    #[test]
    fn reads_the_rest_of_long_talk_only_if_it_calls() {
        let long = |whole| Phrase { audio: vec![0.2; 12 * 16_000], rate: 16_000, whole };
        let read_from = |phrase: &Phrase, texts: &[Result<&'static str, &str>]| {
            let (mut asr, lengths) = reads(texts, 0);
            let words = transcribed(&mut asr, phrase).unwrap();
            let lengths: Vec<u64> = lengths.lock().unwrap().iter().map(|seconds| seconds.round() as u64).collect();
            (words.text, words.whole, lengths)
        };
        assert_eq!(read_from(&long(false), &[Ok("Und dann hat er"), Ok("nie")]), ("Und dann hat er".into(), false, vec![3]));
        assert_eq!(read_from(&long(false), &[Ok("Hey Nova, schreib"), Ok("Hey Nova, schreib Tom, dass")]), ("Hey Nova, schreib Tom, dass".into(), true, vec![3, 12]));
        assert_eq!(read_from(&long(true), &[Ok("schreib Tom")]), ("schreib Tom".into(), true, vec![12]));
        assert_eq!(read_from(&Phrase { audio: vec![0.2; 2 * 16_000], rate: 16_000, whole: false }, &[Ok("Hey Nova")]), ("Hey Nova".into(), true, vec![2]));
    }

    #[test]
    fn a_recognizer_that_cannot_read_ends_it_instead_of_seeming_to_listen() {
        let (asr, _) = reads(&[Err("gone")], 0);
        let (heard, outcome) = listened(asr, &[(100, 600)], 4_000);
        assert!(heard.is_empty());
        assert!(matches!(outcome, Err(Failure::Recognizer(_))));
    }

    #[test]
    fn says_why_it_cannot_listen() {
        let stopped = |error| Stopped::from(&Failure::Microphone(error));
        assert!(matches!(stopped(mic::MicError::Denied).shown, Listener::Unavailable { settings: Some("privacy-microphone"), .. }));
        assert!(stopped(mic::MicError::Lost).again < stopped(mic::MicError::Denied).again, "plugged in again it goes on at once");
        assert!(matches!(Stopped::from(&Failure::Recognizer("broken".into())).shown, Listener::Unavailable { .. }));
    }

    #[test]
    fn prepares_any_level_for_reading() {
        let audio = prepared(&[0.01, -0.02]);
        assert_eq!(audio.len(), 2 + 2 * 3200);
        assert!((audio[3201] - -0.24).abs() < 0.001, "amplified, but limited");
        assert!((prepared(&[0.8, -0.2])[3200] - 0.5).abs() < 0.001, "brought down too");
        assert_eq!(prepared(&[]).len(), 2 * 3200);
    }
}
