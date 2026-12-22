//! NOVA Live's ear: the microphone stays open until it is told to stop. Every
//! phrase comes out twice: while it is still being spoken (the words so far,
//! a few times a second, so NOVA can type along) and once it has ended.
//!
//! Parakeet has no streaming mode, so the phrase in progress is simply
//! transcribed again as it grows. At most one of those runs at a time and a
//! finished phrase always goes first: on a slow PC the words in between come
//! less often, never later.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::dictation::{Downsampler, Failure, Sink};
use super::vad::{Edge, Segmenter, FRAME};
use super::Recognizer;

fn lock(mutex: &Mutex<Queue>) -> std::sync::MutexGuard<'_, Queue> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What the ear hears.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Listening,
    Level(f32),
    /// The phrase still being spoken, as far as it is understood.
    Partial(String),
    /// A phrase that has ended.
    Final(String),
    /// A phrase that has ended and was none: a cough, a door.
    Nothing,
}

/// Quiet that ends a phrase. Short: a command is done the moment the user stops.
pub const PHRASE_END_MS: u32 = 300;
/// The same while NOVA takes dictation: whoever thinks of the next word hasn't finished.
const DICTATED_END_MS: u32 = 900;
/// NOVA takes dictation (`nova_live::writing`).
pub static PATIENT: AtomicBool = AtomicBool::new(false);
/// Somebody is talking, or has just stopped and the words aren't understood yet. The words of a
/// phrase are always sent before this ends: whoever waits for the rest of a sentence knows.
pub static UNDER_WAY: AtomicBool = AtomicBool::new(false);
/// See `began`.
static BEGAN: Mutex<Option<Instant>> = Mutex::new(None);

/// When the phrase began whose words were sent last. The next one may be under way already.
pub fn began() -> Option<Instant> {
    *BEGAN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// How often the phrase in progress is transcribed again.
const PARTIAL_EVERY: Duration = Duration::from_millis(280);
/// Too short to say anything yet.
const PARTIAL_FROM: Duration = Duration::from_millis(380);
const PRE_ROLL: Duration = Duration::from_millis(200);
/// A monologue is cut here, so its words still arrive.
const LONGEST_PHRASE: Duration = Duration::from_secs(12);

enum Job {
    Partial(u64, Vec<f32>, u32),
    Final(u64, Vec<f32>, u32),
}

/// Finished phrases in order, and the newest look at the phrase in progress.
#[derive(Default)]
struct Queue {
    finals: std::collections::VecDeque<Job>,
    partial: Option<Job>,
    closed: bool,
}

fn under_way(speaking: bool, finished: Option<u64>, understood: Option<u64>) -> bool {
    speaking || finished > understood
}

/// Runs until `stop` is set (or the microphone or recognizer fails).
#[cfg(windows)]
pub fn listen(recognizer: &mut Recognizer, stop: &AtomicBool, send: &mut dyn FnMut(LiveEvent)) -> Result<(), Failure> {
    listen_to(&mut |halt, sink| super::dictation::capture(halt, sink), recognizer, stop, send)
}

/// The same for any source of audio (tests use their own).
pub fn listen_to(
    source: &mut dyn FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError>,
    recognizer: &mut Recognizer,
    stop: &AtomicBool,
    send: &mut dyn FnMut(LiveEvent),
) -> Result<(), Failure> {
    let Recognizer { asr, vad, .. } = recognizer;
    let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
    let (to_listener, results) = std::sync::mpsc::channel::<(u64, bool, String)>();
    let busy = AtomicBool::new(false);
    let capture_stop = AtomicBool::new(false);
    let decode_error = std::sync::OnceLock::<String>::new();
    std::thread::scope(|scope| {
        let (queue2, busy2, decode_error2) = (queue.clone(), &busy, &decode_error);
        scope.spawn(move || {
            let (mutex, ready) = &*queue2;
            loop {
                let job = {
                    let mut q = lock(mutex);
                    loop {
                        if let Some(job) = q.finals.pop_front().or_else(|| q.partial.take()) {
                            break Some(job);
                        }
                        if q.closed {
                            break None;
                        }
                        q = ready.wait(q).unwrap_or_else(|p| p.into_inner());
                    }
                };
                let Some(job) = job else { break };
                let (id, audio, rate, done) = match job {
                    Job::Partial(id, audio, rate) => (id, audio, rate, false),
                    Job::Final(id, audio, rate) => (id, audio, rate, true),
                };
                let audio = crate::speech::wav::resample(&audio, rate, 16_000);
                let text = asr.transcribe(&audio).unwrap_or_else(|error| {
                    decode_error2.get_or_init(|| error);
                    String::new()
                });
                if !done {
                    busy2.store(false, Ordering::SeqCst);
                }
                if to_listener.send((id, done, text.trim().to_string())).is_err() {
                    break;
                }
            }
        });
        let push = |job: Job| {
            let (mutex, ready) = &*queue;
            let mut q = lock(mutex);
            match job {
                Job::Partial(..) => q.partial = Some(job),
                Job::Final(..) => {
                    // A look at a phrase that has just ended is worth nothing now.
                    q.partial = None;
                    q.finals.push_back(job);
                }
            }
            ready.notify_one();
        };
        let mut segmenter = Segmenter::new(PHRASE_END_MS);
        let mut downsampler: Option<Downsampler> = None;
        let mut frames: Vec<f32> = Vec::new();
        let mut pre_roll: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
        let mut phrase: Vec<f32> = Vec::new();
        let mut started: Option<Instant> = None;
        let mut last_look = Instant::now();
        let mut id = 0u64;
        // The newest phrase that has been handed over as finished.
        let mut finished: Option<u64> = None;
        // The newest one whose words have come back.
        let mut understood: Option<u64> = None;
        // When each phrase began whose words may still come.
        let mut beginnings: std::collections::VecDeque<(u64, Instant)> = std::collections::VecDeque::new();
        let mut announced = false;
        let mut vad_error = None;
        let captured = source(&capture_stop, &mut |chunk, rate| {
            if !announced {
                announced = true;
                send(LiveEvent::Listening);
            }
            send(LiveEvent::Level(chunk.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0)));
            if started.is_some() {
                phrase.extend_from_slice(chunk);
            } else {
                pre_roll.extend(chunk);
                let keep = (rate as f64 * PRE_ROLL.as_secs_f64()) as usize;
                while pre_roll.len() > keep {
                    pre_roll.pop_front();
                }
            }
            downsampler.get_or_insert_with(|| Downsampler::new(rate)).push(chunk, &mut frames);
            segmenter.wait(if PATIENT.load(Ordering::Relaxed) { DICTATED_END_MS } else { PHRASE_END_MS });
            while frames.len() >= FRAME {
                let frame: Vec<f32> = frames.drain(..FRAME).collect();
                let probability = match vad.probability(&frame) {
                    Ok(p) => p,
                    Err(e) => {
                        vad_error = Some(e);
                        capture_stop.store(true, Ordering::SeqCst);
                        return;
                    }
                };
                match segmenter.push(probability) {
                    Some(Edge::Start) => {
                        id += 1;
                        started = Some(Instant::now());
                        beginnings.push_back((id, Instant::now()));
                        last_look = Instant::now();
                        phrase = pre_roll.drain(..).collect();
                    }
                    Some(Edge::End) => {
                        started = None;
                        finished = Some(id);
                        push(Job::Final(id, std::mem::take(&mut phrase), rate));
                    }
                    None => {}
                }
            }
            if let Some(begun) = started {
                if begun.elapsed() >= LONGEST_PHRASE {
                    // Cut: what follows is a new phrase of its own.
                    finished = Some(id);
                    push(Job::Final(id, std::mem::take(&mut phrase), rate));
                    id += 1;
                    started = Some(Instant::now());
                    beginnings.push_back((id, Instant::now()));
                } else if begun.elapsed() >= PARTIAL_FROM && last_look.elapsed() >= PARTIAL_EVERY && !busy.load(Ordering::SeqCst) {
                    last_look = Instant::now();
                    busy.store(true, Ordering::SeqCst);
                    push(Job::Partial(id, phrase.clone(), rate));
                }
            }
            while let Ok((of, done, text)) = results.try_recv() {
                while beginnings.front().is_some_and(|(id, _)| *id < of) {
                    beginnings.pop_front();
                }
                *BEGAN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = beginnings.front().map(|(_, at)| *at);
                if done {
                    understood = Some(of);
                    send(if text.is_empty() { LiveEvent::Nothing } else { LiveEvent::Final(text) });
                } else if finished.is_none_or(|f| of > f) && !text.is_empty() {
                    send(LiveEvent::Partial(text));
                }
            }
            UNDER_WAY.store(under_way(started.is_some(), finished, understood), Ordering::SeqCst);
            if decode_error.get().is_some() || stop.load(Ordering::SeqCst) {
                capture_stop.store(true, Ordering::SeqCst);
            }
        });
        UNDER_WAY.store(false, Ordering::SeqCst);
        {
            let (mutex, ready) = &*queue;
            lock(mutex).closed = true;
            ready.notify_all();
        }
        // Phrases that ended just before the stop still count; a stop never waits for more.
        if !stop.load(Ordering::SeqCst) {
            for (_, done, text) in results.iter() {
                if done && !text.is_empty() {
                    send(LiveEvent::Final(text));
                }
            }
        }
        if let Some(error) = vad_error {
            return Err(Failure::Recognizer(error));
        }
        if let Some(error) = decode_error.get() {
            return Err(Failure::Recognizer(error.clone()));
        }
        captured.map_err(Failure::Microphone)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Understands a phrase by its length: each 100 ms of loud audio is one more word.
    struct Counter(Vec<&'static str>);
    impl super::super::Transcriber for Counter {
        fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
            let loud = audio.iter().filter(|s| s.abs() > 0.1).count();
            let words = (loud / 1_600).min(self.0.len());
            Ok(self.0[..words].join(" "))
        }
    }

    struct Loud;
    impl super::super::SpeechDetector for Loud {
        fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
            Ok(if frame.iter().any(|s| s.abs() > 0.1) { 0.95 } else { 0.01 })
        }
        fn reset(&mut self) {}
    }

    /// A microphone speaking in the given (from, to) ms windows, then quiet until `stop_at`.
    fn microphone(speech: &'static [(u64, u64)], stop_at: u64, stop: Arc<AtomicBool>) -> impl FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError> {
        move |halt, sink| {
            let mut at = 0;
            while !halt.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
                let loud = speech.iter().any(|(a, b)| (*a..*b).contains(&at));
                sink(&[if loud { 0.4 } else { 0.0 }; 320], 16_000);
                at += 20;
                if at >= stop_at {
                    stop.store(true, Ordering::SeqCst);
                }
            }
            Ok(())
        }
    }

    fn run(speech: &'static [(u64, u64)], stop_at: u64) -> Vec<LiveEvent> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut recognizer = Recognizer::of(Counter(vec!["such", "nach", "einem", "Porsche", "in", "rot", "bitte", "jetzt", "gleich", "danke", "noch", "was", "und", "dann"]), Loud);
        let mut events = Vec::new();
        let mut source = microphone(speech, stop_at, stop.clone());
        listen_to(&mut source, &mut recognizer, &stop, &mut |e| {
            if !matches!(e, LiveEvent::Level(_)) {
                events.push(e);
            }
        })
        .unwrap();
        events
    }

    #[test]
    fn words_arrive_while_speaking_and_each_phrase_once_at_its_end() {
        // 1.4 s of speech, a pause, then a short phrase; the microphone stays open.
        let events = run(&[(200, 1_600), (2_400, 2_700)], 3_600);
        assert_eq!(events.first(), Some(&LiveEvent::Listening));
        let first_final = events.iter().position(|e| matches!(e, LiveEvent::Final(_))).expect("the first phrase ends");
        let partials_of = |range: &[LiveEvent]| -> Vec<String> { range.iter().filter_map(|e| if let LiveEvent::Partial(t) = e { Some(t.clone()) } else { None }).collect() };
        let first = partials_of(&events[..first_final]);
        assert!(first.len() >= 2, "{events:?}");
        assert!(first.windows(2).all(|w| w[1].len() >= w[0].len()), "the words so far only grow: {first:?}");
        let finals: Vec<&String> = events.iter().filter_map(|e| if let LiveEvent::Final(t) = e { Some(t) } else { None }).collect();
        assert_eq!(finals.len(), 2, "{events:?}");
        assert!(finals[0].starts_with("such nach einem Porsche"), "{finals:?}");
        assert!(finals[0].len() >= first.last().unwrap().len(), "the end of a phrase has all its words");
        // What comes after the first phrase ended is the second one, never the first again.
        assert!(partials_of(&events[first_final..]).iter().all(|t| t.len() <= finals[1].len()), "{events:?}");
    }

    #[test]
    fn a_phrase_is_under_way_until_its_words_are_there() {
        assert!(!under_way(false, None, None), "nothing said yet");
        assert!(under_way(true, None, None), "being said");
        assert!(under_way(false, Some(1), None), "said, not understood yet");
        assert!(!under_way(false, Some(1), Some(1)));
        assert!(under_way(true, Some(1), Some(1)), "the next one has begun");
        assert!(under_way(false, Some(2), Some(1)));
    }

    #[test]
    fn a_noise_without_words_ends_too() {
        // 80 ms are no word yet for the recognizer above.
        let events = run(&[(200, 280)], 1_200);
        assert_eq!(events, vec![LiveEvent::Listening, LiveEvent::Nothing]);
    }

    #[test]
    fn a_stop_ends_it_and_quiet_says_nothing() {
        let events = run(&[], 600);
        assert_eq!(events, vec![LiveEvent::Listening]);
    }

    /// The whole live chain with real speech and no microphone: NOVA's own voice says a
    /// few commands, in real time, and the words are timed from the end of the speech.
    /// By hand: `cargo test --lib -- --ignored hears_live_commands --nocapture`. Reads the
    /// installed models (or NOVA_SPEECH_DIR and NOVA_VOICE_DIR), writes only to a temporary folder.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn hears_live_commands() {
        use crate::speech::{catalog, hardware, phonemize, piper, runtime, wav};
        use std::path::PathBuf;
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("dev.nova.commandcenter");
        let path = |name: &str, fallback: PathBuf| std::env::var_os(name).map(PathBuf::from).unwrap_or(fallback);
        let (speech, voice) = (path("NOVA_SPEECH_DIR", local.join("speech")), path("NOVA_VOICE_DIR", local.join("voice")));
        let scratch = std::env::temp_dir().join(format!("nova-live-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        for file in ["thorsten.onnx", "thorsten.onnx.json"] {
            std::fs::copy(voice.join(file), scratch.join(file)).unwrap();
        }
        let runtime = runtime::get(&speech.join(catalog::RUNTIME_FOLDER)).unwrap();
        let device = runtime::Device::Cpu { threads: hardware::detect().physical_cores.min(4) };
        let mut thorsten = piper::Piper::open(runtime, &scratch.join("thorsten.onnx"), &scratch.join("thorsten.onnx.json"), &device, None, &voice.join("piper")).unwrap();
        // NOVA_LIVE_SAY="Satz eins|Satz zwei" says other sentences instead.
        let own = std::env::var("NOVA_LIVE_SAY").ok();
        let said: Vec<&str> = match &own {
            Some(own) => own.split('|').collect(),
            None => vec!["Öffne Pinterest.", "Such nach einem Porsche.", "Ganz nach oben.", "Öffne YouTube und such nach Lofi Musik.", "Nächster Tab.", "Stopp."],
        };
        let spoken: Vec<_> = said.iter().map(|text| wav::from_wav(&wav::to_wav(&thorsten.synthesize(text, 1.0).unwrap())).unwrap()).collect();
        drop(thorsten);
        phonemize::stop();
        let asr = super::super::parakeet::Parakeet::open(runtime, &speech.join("parakeet"), &device).unwrap();
        let vad = super::super::vad::Vad::open(runtime, &speech.join("parakeet").join("silero_vad.onnx")).unwrap();
        let mut recognizer = Recognizer::in_process(asr, vad, device);
        for (text, pcm) in said.iter().zip(&spoken) {
            let seconds = pcm.samples.len() as f64 / pcm.rate as f64;
            let stop = AtomicBool::new(false);
            let begun = Instant::now();
            let mut source = |halt: &AtomicBool, sink: Sink| {
                let chunk = (pcm.rate / 50) as usize;
                let mut parts = pcm.samples.chunks(chunk);
                let silence = vec![0.0; chunk];
                while !halt.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                    sink(parts.next().unwrap_or(&silence), pcm.rate);
                }
                Ok(())
            };
            let mut seen = Vec::new();
            listen_to(&mut source, &mut recognizer, &stop, &mut |event| {
                let at = begun.elapsed().as_secs_f64() - seconds;
                match event {
                    LiveEvent::Partial(t) => seen.push(format!("  {at:+.2} s  … {t}")),
                    LiveEvent::Final(t) => {
                        seen.push(format!("  {at:+.2} s  = {t}   → {:?}", crate::nova_live::command::parse_all(&t)));
                        stop.store(true, Ordering::SeqCst);
                    }
                    _ => {}
                }
                if at > 3.0 {
                    stop.store(true, Ordering::SeqCst);
                }
            })
            .unwrap();
            recognizer.vad.reset();
            println!("spoken ({seconds:.2} s, times from its end): {text}\n{}", seen.join("\n"));
        }
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
