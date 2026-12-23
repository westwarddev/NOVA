//! NOVA Live's ear: the microphone stays open until it is told to stop. Every
//! phrase comes out twice: while it is still being spoken (the words so far,
//! a few times a second, so NOVA can type along) and once it has ended.
//!
//! Parakeet has no streaming mode, so the phrase in progress is simply
//! transcribed again as it grows. At most one of those runs at a time and a
//! finished phrase always goes first: on a slow PC the words in between come
//! less often, never later.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::dictation::{Downsampler, Failure, Sink};
use super::echo::{looks_in, ms_of, Echo, ENOUGH};
use super::vad::{Edge, Segmenter, FRAME, FRAME_MS};
use super::words::said;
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

fn set_began(at: Instant) {
    *BEGAN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(at);
}

/// How often the phrase in progress is transcribed again.
const PARTIAL_EVERY: Duration = Duration::from_millis(280);
/// Too short to say anything yet.
const PARTIAL_FROM: Duration = Duration::from_millis(380);
/// After so much quiet the phrase is read as if it were over: when the quiet goes on until it
/// really is, the words are there already. Words read from 160 ms of quiet were as right as
/// with 300 (in recordings of 83 spoken requests).
const EARLY: u32 = 160 / FRAME_MS;
/// A monologue is cut into pieces, so its words still arrive: in the next short gap once it is
/// this long, and anywhere (a word may be lost there) if none comes for some seconds more.
const LONG_PHRASE: u32 = 10_000 / FRAME_MS;
const LONGEST_PHRASE: u32 = 14_000 / FRAME_MS;
const GAP: u32 = 2;

/// Something to read. Numbered in the order it was said.
struct Job {
    number: u64,
    audio: Vec<f32>,
    rate: u32,
}

/// Finished phrases in order, and the newest look at the phrase in progress.
#[derive(Default)]
struct Queue {
    finals: VecDeque<Job>,
    look: Option<Job>,
    closed: bool,
}

impl Queue {
    /// The phrase ended, and this look at it already had all of it.
    fn settle(&mut self, number: u64) {
        if let Some(job) = self.look.take_if(|look| look.number == number) {
            self.finals.push_back(job);
        }
    }
}

/// The phrase being spoken.
struct Phrase {
    /// The number of its first look: older ones are about the phrase before.
    first: u64,
    began: Instant,
    /// The same moment for `Echo`.
    from: usize,
    audio: Vec<f32>,
    frames: u32,
    /// Those of them with a voice in them.
    said: u32,
    /// The look taken in the quiet it may be ending with, and what came of it.
    early: Option<u64>,
    words: Option<String>,
    /// Some of it isn't what the PC plays.
    somebody: bool,
}

impl Phrase {
    fn new(first: u64, from: usize, audio: Vec<f32>) -> Self {
        Self { first, began: Instant::now(), from, audio, frames: 0, said: 0, early: None, words: None, somebody: false }
    }
}

/// A phrase that is over and whose words are still being read.
struct Ended {
    number: u64,
    began: Instant,
    sure: u32,
    /// It sounded like what the PC plays: only what one says to a video counts ("Stopp",
    /// "Leiser"), in case it wasn't.
    the_pc: bool,
}

/// What is being read, and for which phrase.
struct Reading {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    /// The number given last.
    number: u64,
    waiting: VecDeque<Ended>,
    /// The newest phrase that has ended, and the newest one whose words have come back.
    finished: Option<u64>,
    understood: Option<u64>,
}

impl Reading {
    fn change(&self, change: impl FnOnce(&mut Queue)) {
        let (mutex, ready) = &*self.queue;
        change(&mut lock(mutex));
        ready.notify_one();
    }

    /// Reads the phrase as far as it goes.
    fn look(&mut self, phrase: &Phrase, rate: u32) -> u64 {
        self.number += 1;
        let look = Job { number: self.number, audio: phrase.audio.clone(), rate };
        self.change(|queue| queue.look = Some(look));
        self.number
    }

    /// The phrase is over: its words are there already, or on their way.
    fn end(&mut self, phrase: Phrase, rate: u32, sure: u32, the_pc: bool, send: &mut dyn FnMut(LiveEvent)) {
        // No "Stopp" is that long: a video needn't be read all the time.
        if the_pc && phrase.audio.len() > rate as usize * 2 {
            crate::faultlog::note("Ohr", || format!("{} ms Ton aus dem PC selbst, nicht beachtet", phrase.audio.len() as u64 * 1000 / u64::from(rate.max(1))));
            return send(LiveEvent::Nothing);
        }
        let number = phrase.early.unwrap_or_else(|| {
            self.number += 1;
            self.number
        });
        self.finished = Some(number);
        let ended = Ended { number, began: phrase.began, sure, the_pc };
        if let Some(words) = phrase.words {
            return self.tell(&ended, &words, send);
        }
        self.waiting.push_back(ended);
        self.change(|queue| {
            if phrase.early.is_some() {
                queue.settle(number);
            } else {
                // A look at a phrase that has just ended is worth nothing now.
                queue.look = None;
                queue.finals.push_back(Job { number, audio: phrase.audio, rate });
            }
        });
    }

    /// The phrase that `text` was read from, if it is one that is over.
    fn ended(&mut self, number: u64) -> Option<Ended> {
        if self.waiting.front().is_some_and(|ended| ended.number == number) { self.waiting.pop_front() } else { None }
    }

    fn tell(&mut self, ended: &Ended, text: &str, send: &mut dyn FnMut(LiveEvent)) {
        self.understood = Some(ended.number);
        set_began(ended.began);
        let text = said(text.trim(), ended.sure, writes());
        let counts = !ended.the_pc || crate::nova_live::command::said_to_a_video(&text, writes());
        if !text.is_empty() && !counts {
            crate::faultlog::note("Ohr", || format!("kam aus dem PC selbst, nicht beachtet: {}", crate::nova_live::for_the_log(&text)));
        }
        send(if text.is_empty() || !counts { LiveEvent::Nothing } else { LiveEvent::Final(text) });
    }
}

fn writes() -> bool {
    PATIENT.load(Ordering::Relaxed)
}

fn under_way(speaking: bool, finished: Option<u64>, understood: Option<u64>) -> bool {
    speaking || finished > understood
}

/// Runs until `stop` is set (or the microphone or recognizer fails).
#[cfg(windows)]
pub fn listen(recognizer: &mut Recognizer, stop: &AtomicBool, send: &mut dyn FnMut(LiveEvent)) -> Result<(), Failure> {
    let mut speakers = crate::wake::mic::Played::default();
    listen_to(&mut |halt, sink| super::dictation::capture(halt, sink), &mut |sound| speakers.collect(sound), recognizer, stop, send)
}

/// Adds what the PC has played since the last time, and says at which rate.
pub type Played<'a> = &'a mut dyn FnMut(&mut Vec<f32>) -> u32;

/// The same for any source of audio (tests use their own).
pub fn listen_to(
    source: &mut dyn FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError>,
    played: Played,
    recognizer: &mut Recognizer,
    stop: &AtomicBool,
    send: &mut dyn FnMut(LiveEvent),
) -> Result<(), Failure> {
    let Recognizer { asr, vad, .. } = recognizer;
    let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
    let (to_listener, results) = std::sync::mpsc::channel::<(u64, String, Duration)>();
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
                        if let Some(job) = q.finals.pop_front().or_else(|| q.look.take()) {
                            break Some(job);
                        }
                        if q.closed {
                            break None;
                        }
                        q = ready.wait(q).unwrap_or_else(|p| p.into_inner());
                    }
                };
                let Some(Job { number, audio, rate }) = job else { break };
                let begun = Instant::now();
                let text = asr.transcribe(&super::prepared(&audio, rate)).unwrap_or_else(|error| {
                    decode_error2.get_or_init(|| error);
                    String::new()
                });
                busy2.store(false, Ordering::SeqCst);
                if to_listener.send((number, text, begun.elapsed())).is_err() {
                    break;
                }
            }
        });
        let mut reading = Reading { queue: queue.clone(), number: 0, waiting: VecDeque::new(), finished: None, understood: None };
        let mut segmenter = Segmenter::new(PHRASE_END_MS);
        let mut downsampler = Downsampler::new(16_000);
        let mut frames: Vec<f32> = Vec::new();
        let mut pre_roll: VecDeque<f32> = VecDeque::new();
        let mut rate = 0;
        let mut current: Option<Phrase> = None;
        let mut last_look = Instant::now();
        let mut look_every = PARTIAL_EVERY;
        let mut announced = false;
        let mut vad_error = None;
        let mut echo = Echo::default();
        let mut sound = Vec::new();
        let captured = source(&capture_stop, &mut |heard, mic_rate| {
            if !announced {
                announced = true;
                send(LiveEvent::Listening);
            }
            send(LiveEvent::Level(heard.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0)));
            if mic_rate != rate {
                // Another microphone: what the last one heard is over.
                if let Some(phrase) = current.take() {
                    reading.end(phrase, rate, segmenter.sure(), false, send);
                    segmenter.cut();
                }
                rate = mic_rate;
                pre_roll.clear();
                frames.clear();
                downsampler = Downsampler::new(rate);
            }
            sound.clear();
            let sound_rate = played(&mut sound);
            echo.plays(&sound, sound_rate);
            let samples = |ms: u32| rate as usize * ms as usize / 1_000;
            segmenter.wait(if writes() { DICTATED_END_MS } else { PHRASE_END_MS });
            // In small steps, also when a busy PC hands over a second at once: a phrase ends where
            // it ends, not with whatever came along.
            for chunk in heard.chunks(samples(20).max(1)) {
                if let Some(phrase) = &mut current {
                    phrase.audio.extend_from_slice(chunk);
                } else {
                    pre_roll.extend(chunk);
                    let more = pre_roll.len().saturating_sub(samples(super::PRE_ROLL_MS));
                    pre_roll.drain(..more);
                }
                echo.hears(chunk, rate);
                downsampler.push(chunk, &mut frames);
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
                    let quiet_before = segmenter.quiet();
                    match segmenter.push(probability) {
                        Some(Edge::Start) => {
                            last_look = Instant::now();
                            // Two likely frames ago.
                            current = Some(Phrase::new(reading.number + 1, echo.now().saturating_sub(looks_in(2 * FRAME_MS)), pre_roll.drain(..).collect()));
                        }
                        Some(Edge::End) => {
                            let Some(phrase) = current.take() else { continue };
                            pre_roll = super::quiet_end(&phrase.audio, samples(super::PRE_ROLL_MS.min(quiet_before * FRAME_MS)));
                            let the_pc = echo.is_the_pc(phrase.from, echo.now().saturating_sub(looks_in(quiet_before * FRAME_MS)));
                            reading.end(phrase, rate, segmenter.sure(), the_pc, send);
                        }
                        None => {
                            let Some(mut phrase) = current.take() else { continue };
                            phrase.frames += 1;
                            let quiet = segmenter.quiet();
                            if quiet == 0 {
                                phrase.said += 1;
                                // It goes on: what was read in the quiet wasn't all of it.
                                (phrase.early, phrase.words) = (None, None);
                            }
                            // A video that talks is as good as quiet: words said into it end where only it
                            // goes on. As long as in a quiet, which ends them by itself.
                            let now = echo.now();
                            let pause = if writes() { looks_in(DICTATED_END_MS) } else { ENOUGH };
                            if quiet == 0 && phrase.frames % 3 == 0 && now >= phrase.from + pause {
                                /// A fifth of a second more on both sides: of a short word too little may be in
                                /// what is looked at. (In simulated rooms 78 instead of 123 of 560 single words
                                /// were lost so, and 234 instead of 151 of 2,355 sentences of the video got
                                /// through. For phrases of any length it was 75 and 262. Those were synthetic
                                /// voices; of 640 requests of one or two words by real people it was 40 instead
                                /// of 49, and 230 instead of 157 of 2,690 sentences.)
                                const AROUND: usize = 12;
                                /// That is for a word or two: so much was said before what is looked at.
                                const SHORT_MS: u32 = 1_200;
                                let spoken = phrase.said.saturating_sub(ms_of(pause) / FRAME_MS) * FRAME_MS;
                                let around = if spoken <= SHORT_MS { AROUND } else { 0 };
                                if !echo.is_the_pc(now - pause, now) {
                                    phrase.somebody = true;
                                } else if phrase.somebody || around > 0 && !echo.is_the_pc(now.saturating_sub(pause + around), now) {
                                    pre_roll = super::quiet_end(&phrase.audio, samples(super::PRE_ROLL_MS));
                                    let the_pc = echo.is_the_pc(phrase.from.saturating_sub(around), now - pause + around);
                                    // The last sound may reach a little into what was looked at.
                                    phrase.audio.truncate(phrase.audio.len().saturating_sub(samples(ms_of(pause) - 150)));
                                    (phrase.early, phrase.words) = (None, None);
                                    reading.end(phrase, rate, segmenter.sure(), the_pc, send);
                                    segmenter.cut();
                                    continue;
                                } else {
                                    phrase = Phrase::new(reading.number + 1, now, super::quiet_end(&phrase.audio, samples(super::PRE_ROLL_MS)).into());
                                }
                            }
                            if phrase.frames >= LONG_PHRASE && quiet >= GAP {
                                pre_roll = super::quiet_end(&phrase.audio, samples(quiet_before * FRAME_MS));
                                let the_pc = echo.is_the_pc(phrase.from, now);
                                reading.end(phrase, rate, segmenter.sure(), the_pc, send);
                                segmenter.cut();
                                continue;
                            }
                            if phrase.frames >= LONGEST_PHRASE {
                                let the_pc = echo.is_the_pc(phrase.from, now);
                                reading.end(phrase, rate, segmenter.sure(), the_pc, send);
                                phrase = Phrase::new(reading.number + 1, now, Vec::new());
                            } else if quiet == EARLY && !echo.is_the_pc(phrase.from, echo.now().saturating_sub(looks_in(EARLY * FRAME_MS))) {
                                busy.store(true, Ordering::SeqCst);
                                phrase.early = Some(reading.look(&phrase, rate));
                            }
                            current = Some(phrase);
                        }
                    }
                }
            }
            // In a short quiet the early look comes next: nothing should be in its way.
            let looks = segmenter.quiet() == 0 && last_look.elapsed() >= look_every && !busy.load(Ordering::SeqCst);
            if let Some(phrase) = current.as_ref().filter(|phrase| looks && phrase.began.elapsed() >= PARTIAL_FROM) {
                // Not one word of a video is shown either.
                if !echo.undecided(phrase.from) {
                    last_look = Instant::now();
                    if !echo.is_the_pc(phrase.from, echo.now()) {
                        busy.store(true, Ordering::SeqCst);
                        reading.look(phrase, rate);
                    }
                }
            }
            echo.align();
            while let Ok((number, text, took)) = results.try_recv() {
                // At most half the time goes into looks in between, or the end of a phrase
                // would wait for the last of them on a slow PC.
                look_every = PARTIAL_EVERY.max(took * 2);
                if let Some(ended) = reading.ended(number) {
                    reading.tell(&ended, &text, send);
                } else if let Some(phrase) = current.as_mut().filter(|phrase| number >= phrase.first) {
                    let so_far = said(text.trim(), segmenter.sure(), writes());
                    if phrase.early == Some(number) {
                        phrase.words = Some(text);
                    }
                    if !so_far.is_empty() {
                        set_began(phrase.began);
                        send(LiveEvent::Partial(so_far));
                    }
                }
            }
            UNDER_WAY.store(under_way(current.is_some(), reading.finished, reading.understood), Ordering::SeqCst);
            if decode_error.get().is_some() || stop.load(Ordering::SeqCst) {
                capture_stop.store(true, Ordering::SeqCst);
            }
        });
        UNDER_WAY.store(false, Ordering::SeqCst);
        // The microphone went away in the middle of a sentence: what there is of it counts.
        if let Some(phrase) = current.take().filter(|_| !stop.load(Ordering::SeqCst)) {
            reading.end(phrase, rate, segmenter.sure(), false, send);
        }
        reading.change(|queue| queue.closed = true);
        // Phrases that ended just before the stop still count; a stop never waits for more.
        if !stop.load(Ordering::SeqCst) {
            for (number, text, _) in results.iter() {
                if let Some(ended) = reading.ended(number) {
                    reading.tell(&ended, &text, send);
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

    /// The PC plays nothing.
    fn silence(_: &mut Vec<f32>) -> u32 {
        48_000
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
        listen_to(&mut source, &mut silence, &mut recognizer, &stop, &mut |e| {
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

    /// "Reads" how many ms of a phrase were loud, and keeps what it was given.
    struct Length(Arc<Mutex<Vec<Vec<f32>>>>, Duration);
    impl super::super::Transcriber for Length {
        fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
            std::thread::sleep(self.1);
            self.0.lock().unwrap().push(audio.to_vec());
            Ok((audio.iter().filter(|s| s.abs() > 0.4).count() / 16).to_string())
        }
    }

    /// What is made of `spoken` ms windows when the microphone hands over `step` ms at once, much
    /// faster than time passes: the words of each phrase, and everything that was read.
    fn heard(spoken: &[(u64, u64)], until: u64, step: u64, rate: impl Fn(u64) -> u32) -> (Vec<u64>, Vec<Vec<f32>>) {
        let read = Arc::new(Mutex::new(Vec::new()));
        let mut recognizer = Recognizer::of(Length(read.clone(), Duration::ZERO), Loud);
        let mut finals = Vec::new();
        let mut source = |_: &AtomicBool, sink: Sink| {
            for at in (0..until).step_by(step as usize) {
                std::thread::sleep(Duration::from_millis(1));
                let rate = rate(at);
                let chunk: Vec<f32> = (0..step * rate as u64 / 1_000).map(|i| at + i * 1_000 / rate as u64).map(|ms| if spoken.iter().any(|(a, b)| (*a..*b).contains(&ms)) { 0.4 } else { 0.0 }).collect();
                sink(&chunk, rate);
            }
            Ok(())
        };
        listen_to(&mut source, &mut silence, &mut recognizer, &AtomicBool::new(false), &mut |event| {
            if let LiveEvent::Final(text) = event {
                finals.push(text.parse().unwrap());
            }
        })
        .unwrap();
        let read = read.lock().unwrap().clone();
        (finals, read)
    }

    fn about(ms: u64, expected: u64) -> bool {
        ms.abs_diff(expected) <= 40
    }

    #[test]
    fn the_soft_beginning_of_a_word_is_read_too() {
        let read = Arc::new(Mutex::new(Vec::new()));
        let mut recognizer = Recognizer::of(Length(read.clone(), Duration::ZERO), Loud);
        let mut source = |_: &AtomicBool, sink: Sink| {
            // 300 ms the detector doesn't notice yet, then the rest of the word.
            for (level, chunks) in [(0.0, 40), (0.05, 15), (0.2, 20), (0.0, 30)] {
                for _ in 0..chunks {
                    sink(&[level; 320], 16_000);
                }
            }
            Ok(())
        };
        listen_to(&mut source, &mut silence, &mut recognizer, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let read = read.lock().unwrap();
        let word = read.last().unwrap();
        assert_eq!(word.iter().filter(|s| (0.1..0.2).contains(*s)).count(), 15 * 320, "all of the soft part, made louder");
        assert!(word[..3_200].iter().chain(&word[word.len() - 3_200..]).all(|s| *s == 0.0), "a moment of silence around it");
        assert!((word.iter().fold(0f32, |m, s| m.max(*s)) - 0.5).abs() < 0.01, "at a steady level");
    }

    #[test]
    fn the_end_of_a_phrase_is_read_while_it_is_still_waited_for() {
        // Reading takes 100 ms: with the quiet that ends a phrase over, the words are there.
        let read = Arc::new(Mutex::new(Vec::new()));
        let mut recognizer = Recognizer::of(Length(read.clone(), Duration::from_millis(100)), Loud);
        let stop = Arc::new(AtomicBool::new(false));
        let mut finals = Vec::new();
        // The second one goes on after a breath: what was read in it wasn't the end.
        listen_to(&mut microphone(&[(200, 500), (1_300, 1_700), (1_920, 2_300)], 3_200, stop.clone()), &mut silence, &mut recognizer, &stop, &mut |event| {
            if let LiveEvent::Final(text) = event {
                finals.push(text.parse::<u64>().unwrap());
            }
        })
        .unwrap();
        assert!(finals.len() == 2 && about(finals[0], 300) && about(finals[1], 780), "{finals:?}");
        let whole = read.lock().unwrap().iter().filter(|audio| about(audio.iter().filter(|s| s.abs() > 0.4).count() as u64 / 16, 300)).count();
        assert_eq!(whole, 1, "read once, not again at its end");
    }

    #[test]
    fn a_long_talk_is_cut_in_a_gap_and_nothing_of_it_is_lost() {
        let (finals, _) = heard(&[(200, 11_000), (11_120, 12_000)], 13_000, 20, |_| 16_000);
        assert!(finals.len() == 2 && about(finals[0], 10_800) && about(finals[1], 880), "{finals:?}");
        // Not one gap: cut all the same.
        let (finals, _) = heard(&[(200, 16_000)], 17_000, 20, |_| 16_000);
        assert!(finals.len() == 2 && finals[0] >= 13_900 && about(finals.iter().sum(), 15_800), "{finals:?}");
    }

    #[test]
    fn a_busy_pc_that_hands_over_seconds_at_once_loses_no_phrase() {
        let (finals, _) = heard(&[(200, 700), (1_200, 1_500), (2_300, 2_900)], 4_000, 2_000, |_| 48_000);
        assert!(finals.len() == 3 && about(finals[0], 500) && about(finals[1], 300) && about(finals[2], 600), "{finals:?}");
    }

    #[test]
    fn another_microphone_goes_on_where_the_last_one_ended() {
        // A headset at 16 kHz is put on in the middle of a word.
        let (finals, _) = heard(&[(200, 900), (1_600, 2_000)], 3_000, 20, |at| if at < 600 { 48_000 } else { 16_000 });
        assert!(finals.len() == 3 && about(finals[0], 400) && about(finals[1], 300) && about(finals[2], 400), "{finals:?}");
    }

    /// Reads the same whatever it is given.
    struct Says(&'static str);
    impl super::super::Transcriber for Says {
        fn transcribe(&mut self, _: &[f32]) -> Result<String, String> {
            Ok(self.0.into())
        }
    }

    /// What is made of 6 s that the PC plays and the microphone hears from the loudspeakers, and
    /// of somebody who says something at `user` (from there on, so many ms, so loud), all of it
    /// read as `words`. The microphone makes everything `quieter` by so much.
    fn beside_a_video(user: Option<(usize, usize, f32)>, quieter: f32, words: &'static str) -> Vec<LiveEvent> {
        use super::super::echo::tests::{in_the_room, talk};
        let video = talk(4, 6.0);
        let mut room = in_the_room(&video, 60, 0.2);
        if let Some((at, ms, loud)) = user {
            for (heard, said) in room[at * 16..].iter_mut().zip(&talk(9, 0.4)[..ms * 16]) {
                *heard += said * loud;
            }
        }
        room.iter_mut().for_each(|sample| *sample /= quieter);
        let quiet = vec![0.0; 24_000];
        let (room, video) = ([&room[..], &quiet[..]].concat(), [&video[..], &quiet[..]].concat());
        /// Somebody speaks as soon as there is any sound.
        struct Any(f32);
        impl super::super::SpeechDetector for Any {
            fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
                Ok(if frame.iter().any(|s| s.abs() > self.0) { 0.95 } else { 0.01 })
            }
            fn reset(&mut self) {}
        }
        let at = std::cell::Cell::new(0);
        let mut source = |_: &AtomicBool, sink: Sink| {
            for (i, chunk) in room.chunks(320).enumerate() {
                at.set(i);
                sink(chunk, 16_000);
            }
            Ok(())
        };
        let mut played = |sound: &mut Vec<f32>| {
            sound.extend(video.iter().skip(at.get() * 320).take(320));
            16_000
        };
        let mut events = Vec::new();
        listen_to(&mut source, &mut played, &mut Recognizer::of(Says(words), Any(0.004 / quieter)), &AtomicBool::new(false), &mut |event| {
            if matches!(event, LiveEvent::Final(_) | LiveEvent::Partial(_)) {
                events.push(event);
            }
        })
        .unwrap();
        events
    }

    #[test]
    fn what_a_video_says_is_no_wish_but_what_is_said_into_it_is() {
        // Also with a microphone that makes everything quiet.
        for quieter in [1.0, 20.0] {
            assert_eq!(beside_a_video(None, quieter, "Öffne Paint."), vec![], "{quieter}");
            let mut events = beside_a_video(Some((3_000, 400, 3.0)), quieter, "Öffne Paint.");
            events.retain(|event| matches!(event, LiveEvent::Final(_)));
            assert_eq!(events, vec![LiveEvent::Final("Öffne Paint.".into())], "{quieter}");
        }
    }

    #[test]
    fn a_short_word_into_a_video_counts_whenever_it_is_said() {
        // What was heard is looked at half a second at a time, again and again: wherever a word
        // lies in that, it is found. (This is also so without `AROUND`, which only the recordings show.)
        for at in (3_000..3_600).step_by(40) {
            let events = beside_a_video(Some((at, 130, 3.0)), 1.0, "Öffne Paint.");
            assert!(events.contains(&LiveEvent::Final("Öffne Paint.".into())), "at {at} ms");
        }
    }

    #[test]
    fn a_stopp_counts_even_if_it_sounded_like_the_pc() {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let mut reading = Reading { queue, number: 0, waiting: VecDeque::new(), finished: None, understood: None };
        let mut told = |words: &str, ms: usize| {
            let mut events = Vec::new();
            let mut phrase = Phrase::new(1, 0, vec![0.1; ms * 16]);
            phrase.words = Some(words.into());
            reading.end(phrase, 16_000, 20, true, &mut |event| events.push(event));
            events
        };
        assert_eq!(told("Stopp!", 900), vec![LiveEvent::Final("Stopp!".into())]);
        assert_eq!(told("Hör auf damit.", 1_500), vec![LiveEvent::Final("Hör auf damit.".into())]);
        // A loud video drowns a single word: these are said to it.
        assert_eq!(told("Leiser.", 600), vec![LiveEvent::Final("Leiser.".into())]);
        assert_eq!(told("Pause.", 600), vec![LiveEvent::Final("Pause.".into())]);
        assert_eq!(told("Öffne Paint.", 900), vec![LiveEvent::Nothing]);
        assert_eq!(told("Stopp sagte sie und ging", 4_000), vec![LiveEvent::Nothing]);
    }

    #[test]
    fn a_cough_read_as_a_word_is_nothing() {
        struct Unsure;
        impl super::super::SpeechDetector for Unsure {
            fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
                Ok(if frame.iter().any(|s| s.abs() > 0.1) { 0.7 } else { 0.01 })
            }
            fn reset(&mut self) {}
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut events = Vec::new();
        listen_to(&mut microphone(&[(200, 900)], 1_600, stop.clone()), &mut silence, &mut Recognizer::of(Says("Yeah."), Unsure), &stop, &mut |event| {
            if !matches!(event, LiveEvent::Level(_)) {
                events.push(event);
            }
        })
        .unwrap();
        assert_eq!(events, vec![LiveEvent::Listening, LiveEvent::Nothing]);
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
            listen_to(&mut source, &mut silence, &mut recognizer, &stop, &mut |event| {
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
