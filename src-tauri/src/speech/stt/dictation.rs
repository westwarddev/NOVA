//! One spoken turn with the offline recognizer: the microphone runs through
//! Silero VAD; each phrase is transcribed by Parakeet the moment it ends,
//! while listening goes on, so at the end of the turn only the last phrase
//! is left to do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::vad::{Edge, Segmenter, FRAME, FRAME_MS};
use super::words::said;
use super::Recognizer;

/// What happens during the turn.
pub enum Event {
    Listening,
    Level(f32),
    /// Somebody began to speak (once a turn).
    Speech,
    /// Everything understood so far.
    Hypothesis(String),
    Processing,
}

#[derive(Debug, Default)]
pub struct Turn {
    pub text: String,
    pub heard_speech: bool,
    /// The loudest the microphone got, 0–1.
    pub peak: f32,
    pub speech_ms: Option<u128>,
    pub phrases: u32,
    /// How long each phrase took to transcribe.
    pub decode_ms: Vec<u128>,
    pub stop_ms: Option<u128>,
    pub last_change_ms: Option<u128>,
    /// Waiting for the last phrase after the turn ended.
    pub final_wait_ms: u128,
    pub end_pause_ms: u128,
}

/// Why a turn came to nothing.
#[derive(Debug)]
pub enum Failure {
    Microphone(crate::wake::mic::MicError),
    /// The model or its process.
    Recognizer(String),
}

/// Silence that ends a phrase (it is transcribed then).
const PHRASE_END_MS: u32 = 300;
const NOTHING_SAID: Duration = Duration::from_secs(8);
const LONGEST_TURN: Duration = Duration::from_secs(90);
/// Phrases are cut at this length, so a long monologue is transcribed as it goes: in the next
/// short gap, and anywhere (a word may be lost there) if none comes for some seconds more.
const LONG_PHRASE: u32 = 12_000 / FRAME_MS;
const LONGEST_PHRASE: u32 = 18_000 / FRAME_MS;
const GAP: u32 = 2;

/// Streams microphone audio down to 16 kHz for the VAD (a cheap low-pass and
/// linear steps; the phrases themselves are resampled properly).
pub struct Downsampler {
    ratio: f64,
    position: f64,
    previous: f32,
    smoothed: f32,
    alpha: f32,
}

impl Downsampler {
    pub fn new(rate: u32) -> Self {
        let ratio = rate as f64 / 16_000.0;
        // One-pole low-pass near 7 kHz.
        let alpha = (1.0 - (-2.0 * std::f64::consts::PI * 7_000.0 / rate as f64).exp()) as f32;
        Self { ratio, position: 0.0, previous: 0.0, smoothed: 0.0, alpha }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for &sample in input {
            self.smoothed += self.alpha * (sample - self.smoothed);
            while self.position < 1.0 {
                out.push(self.previous + (self.smoothed - self.previous) * self.position as f32);
                self.position += self.ratio;
            }
            self.position -= 1.0;
            self.previous = self.smoothed;
        }
    }
}

/// Runs the turn on the calling thread (COM must be initialized there).
#[cfg(windows)]
pub fn listen(recognizer: &mut Recognizer, stop: &AtomicBool, send: &mut dyn FnMut(Event), end_pause: &dyn Fn(&str) -> Duration) -> Result<Turn, Failure> {
    listen_to(&mut |stop, sink| capture(stop, sink), recognizer, stop, send, end_pause)
}

/// What a source hands over every few milliseconds: mono samples and their rate.
pub type Sink<'a> = &'a mut dyn FnMut(&[f32], u32);

/// The same for any source of audio: it calls the sink until the flag it gets is set.
#[cfg(windows)]
pub fn listen_to(
    source: &mut dyn FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError>,
    recognizer: &mut Recognizer,
    stop: &AtomicBool,
    send: &mut dyn FnMut(Event),
    end_pause: &dyn Fn(&str) -> Duration,
) -> Result<Turn, Failure> {
    let Recognizer { asr, vad, .. } = recognizer;
    let (to_decoder, phrases) = std::sync::mpsc::channel::<(usize, Vec<f32>, u32, u32)>();
    let (to_listener, results) = std::sync::mpsc::channel::<(usize, String, u128)>();
    let started = Instant::now();
    let mut turn = Turn::default();
    let capture_stop = AtomicBool::new(false);
    let decode_error = std::sync::OnceLock::<String>::new();
    let decode_error = &decode_error;
    let outcome: Result<(), Failure> = std::thread::scope(|scope| {
        // Transcribes each phrase as soon as it is complete.
        let decoder = scope.spawn(move || {
            for (index, audio, rate, sure) in phrases {
                let begun = Instant::now();
                let text = match asr.transcribe(&super::prepared(&audio, rate)) {
                    Ok(text) => said(&text, sure, false),
                    Err(error) => {
                        decode_error.get_or_init(|| error);
                        String::new()
                    }
                };
                if to_listener.send((index, text, begun.elapsed().as_millis())).is_err() {
                    break;
                }
            }
        });
        let mut texts: Vec<Option<String>> = Vec::new();
        let mut segmenter = Segmenter::new(PHRASE_END_MS);
        let mut downsampler = Downsampler::new(16_000);
        let mut frames: Vec<f32> = Vec::new();
        let mut pre_roll: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
        let mut phrase: Vec<f32> = Vec::new();
        // Frames of it so far.
        let mut phrase_frames: Option<u32> = None;
        let mut last_end: Option<Instant> = None;
        let mut last_change: Option<Instant> = None;
        let mut rate = 0;
        let mut announced = false;
        let mut vad_error = None;
        let close_phrase = |phrase: &mut Vec<f32>, texts: &mut Vec<Option<String>>, rate: u32, sure: u32| {
            if phrase.is_empty() {
                return;
            }
            texts.push(None);
            let _ = to_decoder.send((texts.len() - 1, std::mem::take(phrase), rate, sure));
        };
        let captured = source(&capture_stop, &mut |heard, mic_rate| {
            if !announced {
                announced = true;
                send(Event::Listening);
            }
            let peak = heard.iter().fold(0f32, |m, s| m.max(s.abs()));
            turn.peak = turn.peak.max(peak);
            send(Event::Level(peak.min(1.0)));
            if mic_rate != rate {
                // Another microphone: what the last one heard is over.
                if phrase_frames.take().is_some() {
                    turn.phrases += 1;
                    last_end = Some(Instant::now());
                    close_phrase(&mut phrase, &mut texts, rate, segmenter.sure());
                    segmenter.cut();
                }
                rate = mic_rate;
                pre_roll.clear();
                frames.clear();
                downsampler = Downsampler::new(rate);
            }
            let samples = |ms: u32| rate as usize * ms as usize / 1_000;
            // In small steps, also when a busy PC hands over a second at once.
            for chunk in heard.chunks(samples(20).max(1)) {
                // Pre-roll and the phrase in progress, at the microphone's rate.
                if phrase_frames.is_some() {
                    phrase.extend_from_slice(chunk);
                } else {
                    pre_roll.extend(chunk);
                    let more = pre_roll.len().saturating_sub(samples(super::PRE_ROLL_MS));
                    pre_roll.drain(..more);
                }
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
                    let edge = segmenter.push(probability);
                    if edge == Some(Edge::Start) {
                        if !turn.heard_speech {
                            send(Event::Speech);
                        }
                        turn.heard_speech = true;
                        turn.speech_ms.get_or_insert(started.elapsed().as_millis());
                        phrase_frames = Some(0);
                        phrase = pre_roll.drain(..).collect();
                        continue;
                    }
                    let Some(length) = &mut phrase_frames else { continue };
                    *length += 1;
                    let gap = *length >= LONG_PHRASE && segmenter.quiet() >= GAP;
                    if edge == Some(Edge::End) || gap {
                        phrase_frames = None;
                        last_end = Some(Instant::now());
                        turn.phrases += 1;
                        pre_roll = super::quiet_end(&phrase, samples(super::PRE_ROLL_MS.min(quiet_before * FRAME_MS)));
                        close_phrase(&mut phrase, &mut texts, rate, segmenter.sure());
                        if gap {
                            segmenter.cut();
                        }
                    } else if *length >= LONGEST_PHRASE {
                        *length = 0;
                        close_phrase(&mut phrase, &mut texts, rate, segmenter.sure());
                    }
                }
            }
            // Phrases finished meanwhile.
            while let Ok((index, text, ms)) = results.try_recv() {
                turn.decode_ms.push(ms);
                if let Some(slot) = texts.get_mut(index) {
                    *slot = Some(text);
                }
                last_change = Some(Instant::now());
                send(Event::Hypothesis(join(&texts)));
            }
            // The turn ends after a pause that fits what was said so far.
            let so_far = join(&texts);
            let pause = end_pause(&so_far).saturating_sub(Duration::from_millis(PHRASE_END_MS as u64));
            // A pause ends the turn only once it has words and they are all in: a
            // cough decodes to nothing, and a slow PC is still working on the last phrase.
            let all_in = !so_far.is_empty() && texts.iter().all(Option::is_some);
            let done = stop.load(Ordering::SeqCst)
                || (so_far.is_empty() && !segmenter.speaking() && texts.iter().all(Option::is_some) && started.elapsed() >= NOTHING_SAID)
                || (all_in && !segmenter.speaking() && last_end.is_some_and(|t| t.elapsed() >= pause))
                || started.elapsed() >= LONGEST_TURN;
            if done && !capture_stop.load(Ordering::SeqCst) {
                turn.stop_ms = Some(started.elapsed().as_millis());
                turn.end_pause_ms = pause.as_millis() + PHRASE_END_MS as u128;
                capture_stop.store(true, Ordering::SeqCst);
            }
        });
        if announced {
            send(Event::Processing);
        }
        // Whatever was still being said counts too.
        if phrase_frames.is_some() {
            turn.phrases += 1;
            close_phrase(&mut phrase, &mut texts, rate, segmenter.sure());
        }
        let waiting = Instant::now();
        drop(to_decoder);
        for (index, text, ms) in results.iter() {
            turn.decode_ms.push(ms);
            if let Some(slot) = texts.get_mut(index) {
                *slot = Some(text);
            }
            last_change = Some(Instant::now());
        }
        let _ = decoder.join();
        turn.final_wait_ms = waiting.elapsed().as_millis();
        turn.text = join(&texts);
        turn.last_change_ms = last_change.map(|t| t.duration_since(started).as_millis());
        // What was understood before something went wrong still counts: the user said it.
        if !turn.text.is_empty() {
            return Ok(());
        }
        if let Some(error) = vad_error {
            return Err(Failure::Recognizer(error));
        }
        if let Some(error) = decode_error.get() {
            return Err(Failure::Recognizer(error.clone()));
        }
        captured.map_err(Failure::Microphone)
    });
    outcome?;
    Ok(turn)
}

/// The microphone (with Windows' speech processing), or in debug builds a WAV
/// file from `NOVA_DEV_STT_WAV` played in real time, for end-to-end tests.
#[cfg(windows)]
pub(crate) fn capture(stop: &AtomicBool, sink: Sink) -> Result<(), crate::wake::mic::MicError> {
    let test_file = if cfg!(debug_assertions) { std::env::var_os("NOVA_DEV_STT_WAV") } else { None };
    let Some(path) = test_file else { return crate::wake::mic::capture_following(stop, sink) };
    let pcm = std::fs::read(path)
        .ok()
        .and_then(|b| crate::speech::wav::from_wav(&b))
        .ok_or_else(|| crate::wake::mic::MicError::Other("NOVA_DEV_STT_WAV isn't a 16-bit WAV".into()))?;
    let chunk = (pcm.rate / 50) as usize;
    // The file, then silence until the turn ends.
    let mut parts = pcm.samples.chunks(chunk);
    let silence = vec![0.0; chunk];
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
        sink(parts.next().unwrap_or(&silence), pcm.rate);
    }
    Ok(())
}

fn join(texts: &[Option<String>]) -> String {
    texts.iter().flatten().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsampling_keeps_time() {
        let mut down = Downsampler::new(48_000);
        let mut out = Vec::new();
        for _ in 0..50 {
            down.push(&[0.25; 960], &mut out);
        }
        // One second at 48 kHz → one second at 16 kHz.
        assert!((15_990..=16_010).contains(&out.len()), "{}", out.len());
        assert!((out.last().unwrap() - 0.25).abs() < 0.01);
        assert_eq!(join(&[Some(" Öffne ".into()), None, Some("die Datei".into())]), "Öffne die Datei");
    }

    /// "Understands" every phrase as the same words, or fails.
    struct Words(Result<&'static str, &'static str>);
    impl super::super::Transcriber for Words {
        fn transcribe(&mut self, _: &[f32]) -> Result<String, String> {
            self.0.map(str::to_string).map_err(str::to_string)
        }
    }

    /// Loud is speech.
    struct Loud;
    impl super::super::SpeechDetector for Loud {
        fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
            Ok(if frame.iter().any(|s| s.abs() > 0.1) { 0.95 } else { 0.01 })
        }
        fn reset(&mut self) {}
    }

    /// A microphone that hears `speech` ms of speech after 200 ms, then silence until it is
    /// stopped, or until it fails with `lost` after `lost_after` ms.
    #[cfg(windows)]
    fn microphone(speech: u64, lost: Option<(u64, crate::wake::mic::MicError)>) -> impl FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError> {
        move |stop, sink| {
            let mut at = 0;
            while !stop.load(Ordering::Relaxed) {
                if let Some((_, error)) = lost.as_ref().filter(|(after, _)| at >= *after) {
                    return Err(error.clone());
                }
                std::thread::sleep(Duration::from_millis(20));
                let loud = (200..200 + speech).contains(&at);
                sink(&[if loud { 0.4 } else { 0.0 }; 320], 16_000);
                at += 20;
            }
            Ok(())
        }
    }

    #[cfg(windows)]
    fn turn(words: Result<&'static str, &'static str>, mut source: impl FnMut(&AtomicBool, Sink) -> Result<(), crate::wake::mic::MicError>, stop: &AtomicBool) -> (Result<Turn, Failure>, Vec<&'static str>) {
        let mut seen = Vec::new();
        let mut recognizer = Recognizer::of(Words(words), Loud);
        let mut send = |event: Event| {
            let name = match event {
                Event::Listening => "listening",
                Event::Level(_) => "level",
                Event::Speech => "speech",
                Event::Hypothesis(_) => "hypothesis",
                Event::Processing => "processing",
            };
            if seen.last() != Some(&name) && name != "level" {
                seen.push(name);
            }
        };
        let outcome = listen_to(&mut source, &mut recognizer, stop, &mut send, &crate::voice::end_pause);
        (outcome, seen)
    }

    #[test]
    #[cfg(windows)]
    fn a_turn_ends_by_itself_after_the_words() {
        let (outcome, seen) = turn(Ok("Wie spät ist es?"), microphone(600, None), &AtomicBool::new(false));
        let said = outcome.unwrap();
        assert_eq!((said.text.as_str(), said.phrases, said.heard_speech), ("Wie spät ist es?", 1, true));
        assert_eq!(seen, ["listening", "speech", "hypothesis", "processing"]);
        assert!(said.peak > 0.3);
    }

    #[test]
    #[cfg(windows)]
    fn a_microphone_that_goes_away_keeps_the_words_said_so_far() {
        use crate::wake::mic::MicError;
        // Unplugged in the middle of the sentence: what was said is transcribed and counts.
        let (outcome, _) = turn(Ok("Mach das Licht"), microphone(5_000, Some((900, MicError::Lost))), &AtomicBool::new(false));
        assert_eq!(outcome.unwrap().text, "Mach das Licht");
        // Before anything was said, the user hears about it.
        let (outcome, _) = turn(Ok("nie gesagt"), microphone(0, Some((300, MicError::Lost))), &AtomicBool::new(false));
        assert!(matches!(outcome, Err(Failure::Microphone(MicError::Lost))));
        let (outcome, seen) = turn(Ok("nie gesagt"), |_, _| Err(MicError::Missing), &AtomicBool::new(false));
        assert!(matches!(outcome, Err(Failure::Microphone(MicError::Missing))));
        assert!(seen.is_empty(), "it never listened, so there is nothing to understand either: {seen:?}");
    }

    #[test]
    #[cfg(windows)]
    fn a_recognizer_that_breaks_down_is_reported_and_a_stop_ends_the_turn() {
        let (outcome, _) = turn(Err("the process ended"), microphone(400, None), &AtomicBool::new(true));
        // Stopped before anything was said: nothing broke, there was just nothing to understand.
        assert_eq!(outcome.unwrap().text, "");
        let stop = AtomicBool::new(false);
        let mut source = microphone(400, None);
        let mut calls = 0;
        let (outcome, _) = turn(
            Err("the process ended"),
            |halt, sink| {
                source(halt, &mut |chunk, rate| {
                    calls += 1;
                    stop.store(calls > 60, Ordering::SeqCst);
                    sink(chunk, rate);
                })
            },
            &stop,
        );
        assert!(matches!(outcome, Err(Failure::Recognizer(error)) if error.contains("ended")));
    }

    /// The whole chain without a microphone: a German sentence spoken by NOVA's own voice
    /// goes, in real time, through the VAD and Parakeet as a turn does. By hand:
    /// `cargo test --lib -- --ignored hears_a_spoken_sentence --nocapture`. Reads the models
    /// of the installed NOVA (or NOVA_SPEECH_DIR and NOVA_VOICE_DIR) and writes only to a
    /// temporary folder; nothing is played.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn hears_a_spoken_sentence() {
        use crate::speech::{catalog, hardware, phonemize, piper, runtime, wav};
        use std::path::{Path, PathBuf};
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("dev.nova.commandcenter");
        let path = |name: &str, fallback: PathBuf| std::env::var_os(name).map(PathBuf::from).unwrap_or(fallback);
        let (speech, voice) = (path("NOVA_SPEECH_DIR", local.join("speech")), path("NOVA_VOICE_DIR", local.join("voice")));
        let contents = |dir: &Path| {
            let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| (e.file_name(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect();
            names.sort();
            names
        };
        let before = (contents(&speech.join("parakeet")), contents(&voice));
        // Opening a voice writes its optimized graph beside it: not into the installed NOVA.
        let scratch = std::env::temp_dir().join(format!("nova-hearing-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        for file in ["thorsten.onnx", "thorsten.onnx.json"] {
            std::fs::copy(voice.join(file), scratch.join(file)).unwrap();
        }
        let runtime = runtime::get(&speech.join(catalog::RUNTIME_FOLDER)).unwrap();
        let threads = hardware::detect().physical_cores.min(4);
        let device = runtime::Device::Cpu { threads };
        let mut thorsten = piper::Piper::open(runtime, &scratch.join("thorsten.onnx"), &scratch.join("thorsten.onnx.json"), &device, None, &voice.join("piper")).unwrap();
        let sentences = [
            ("Wie wird das Wetter morgen in Berlin?", vec!["wetter", "morgen", "berlin"]),
            ("Stell bitte einen Timer auf zehn Minuten und mach danach die Musik leiser.", vec!["timer", "minuten", "musik", "leise"]),
            // Only looked at: half English, "Taskleiste" comes back wrong now and then
            // ("Tast gleich zu") when a synthetic voice says it.
            ("Mach meine Taskleiste blau.", vec!["blau"]),
            ("Färb die Taskleiste bitte dunkel.", vec![]),
        ];
        let spoken: Vec<_> = sentences
            .iter()
            .enumerate()
            .map(|(i, (text, _))| {
                let file = scratch.join(format!("satz{i}.wav"));
                std::fs::write(&file, wav::to_wav(&thorsten.synthesize(text, 1.0).unwrap())).unwrap();
                wav::from_wav(&std::fs::read(&file).unwrap()).unwrap()
            })
            .collect();
        drop(thorsten);
        phonemize::stop();

        let opened = Instant::now();
        let asr = super::super::parakeet::Parakeet::open(runtime, &speech.join("parakeet"), &device).unwrap();
        let vad = super::super::vad::Vad::open(runtime, &speech.join("parakeet").join("silero_vad.onnx")).unwrap();
        println!("recognizer loaded in {} ms ({})", opened.elapsed().as_millis(), device.label());
        let mut recognizer = Recognizer::in_process(asr, vad, device);
        for ((text, words), pcm) in sentences.iter().zip(&spoken) {
            let seconds = pcm.samples.len() as f64 / pcm.rate as f64;
            let begun = Instant::now();
            let mut first = None;
            let mut source = |stop: &AtomicBool, sink: Sink| {
                let chunk = (pcm.rate / 50) as usize;
                let mut parts = pcm.samples.chunks(chunk);
                let silence = vec![0.0; chunk];
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                    sink(parts.next().unwrap_or(&silence), pcm.rate);
                }
                Ok(())
            };
            let mut send = |event: Event| {
                if let Event::Hypothesis(_) = event {
                    first.get_or_insert(begun.elapsed().as_millis());
                }
            };
            let said = listen_to(&mut source, &mut recognizer, &AtomicBool::new(false), &mut send, &crate::voice::end_pause).unwrap();
            recognizer.vad.reset();
            println!(
                "spoken ({seconds:.2} s): {text}\n heard: {}\n first words after {:?} ms, turn over after {} ms, phrases {} decoded in {:?} ms, last wait {} ms",
                said.text,
                first,
                begun.elapsed().as_millis(),
                said.phrases,
                said.decode_ms,
                said.final_wait_ms
            );
            let heard = said.text.to_lowercase();
            assert!(words.iter().all(|word| heard.contains(word)), "{heard}");
        }
        let _ = std::fs::remove_dir_all(&scratch);
        assert!(before == (contents(&speech.join("parakeet")), contents(&voice)), "the installed NOVA's folders stay as they were");
    }
}
