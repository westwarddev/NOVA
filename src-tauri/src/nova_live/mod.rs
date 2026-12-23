//! NOVA Live: "Hey NOVA, live" and the microphone stays open until "Live beenden".
//! NOVA doesn't greet and doesn't answer, it does: opens sites and apps,
//! searches while the words are still being said, scrolls, switches tabs and
//! windows, clicks what has a name or a number, writes down what is dictated.
//! What it doesn't know at once goes to the AI as a typed request would, with
//! every confirmation the AI asks for; so does whatever fails.
//!
//! Three threads: the ear (`speech::stt::live`) never waits for anything, the
//! hands (`hands`) do one thing after another, and the Island hears about both
//! through `EVENT`.

mod clicks;
pub mod command;
pub(crate) mod count;
mod deeds;
mod dictate;
mod names;
mod writing;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::agent::{pc, tools};
use crate::control::input;
use crate::speech::stt;
use command::{Command, Parsed, Site};

type CommandResult<T> = Result<T, String>;

/// Sent to every window whenever something changes.
pub const EVENT: &str = "nova-live://state";
/// Nothing said for this long: NOVA Live ends by itself.
const IDLE_END: Duration = Duration::from_secs(10 * 60);
/// How often the microphone level goes out.
const LEVEL_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Off,
    Starting,
    Listening,
    /// Words are coming in.
    Hearing,
    /// A command runs.
    Doing,
    /// Handed to the AI.
    Thinking,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveState {
    pub on: bool,
    pub phase: Phase,
    /// The words of the phrase being said, or of the last one.
    pub heard: String,
    /// `heard` is a whole phrase (not one still being said).
    #[serde(rename = "final")]
    pub complete: bool,
    /// What NOVA just did, in a few words.
    pub did: Option<String>,
    pub problem: Option<String>,
    /// Everything said is being written down.
    pub dictating: bool,
    /// Microphone level, 0 to 1.
    pub level: f32,
    /// When it was started (ms since 1970).
    pub since: Option<i64>,
}

const OFF: LiveState = LiveState { on: false, phase: Phase::Off, heard: String::new(), complete: false, did: None, problem: None, dictating: false, level: 0.0, since: None };

static STATE: Mutex<LiveState> = Mutex::new(OFF);
/// The stop flag of the session that runs (or is winding down).
static SESSION: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The microphone's peak as the island shows it: 0 to 1 in tenths.
fn level_step(peak: f32) -> f32 {
    ((peak * 2.5).clamp(0.0, 1.0) * 10.0).round() / 10.0
}

fn update<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut LiveState)) {
    let state = {
        let mut state = lock(&STATE);
        change(&mut state);
        state.clone()
    };
    let _ = app.emit(EVENT, state);
}

/// Done with a phrase: what came of it.
fn show<R: Runtime>(app: &AppHandle<R>, did: Option<String>, problem: Option<String>) {
    update(app, |state| {
        // A command that ran on while Live ended: why it ended stays there to be read.
        if !state.on {
            return;
        }
        state.phase = Phase::Listening;
        state.did = did;
        state.problem = problem;
    });
}

/// NOVA Live listens: everything the user asks for runs without asking back.
pub fn on() -> bool {
    lock(&STATE).on
}

pub fn state() -> LiveState {
    lock(&STATE).clone()
}

pub fn start<R: Runtime>(app: &AppHandle<R>) -> Result<LiveState, String> {
    if !cfg!(windows) {
        return Err("NOVA Live gibt es nur unter Windows.".into());
    }
    if !stt::ready(app) {
        return Err("Für NOVA Live braucht NOVA die Offline-Spracherkennung. Du lädst sie in den Einstellungen bei „Sprache auf diesem PC“.".into());
    }
    // One that is still winding down lets go of the microphone and recognizer first.
    let deadline = Instant::now() + Duration::from_secs(3);
    let stop = loop {
        let mut session = lock(&SESSION);
        match session.as_ref() {
            Some(running) if !running.load(Ordering::SeqCst) => return Ok(state()),
            Some(_) if Instant::now() < deadline => {
                drop(session);
                std::thread::sleep(Duration::from_millis(50));
            }
            Some(_) => return Err("NOVA Live hört gerade noch auf. Versuch es gleich noch einmal.".into()),
            None => {
                let stop = Arc::new(AtomicBool::new(false));
                *session = Some(stop.clone());
                break stop;
            }
        }
    };
    update(app, |state| *state = LiveState { on: true, phase: Phase::Starting, since: Some(now_ms()), ..OFF });
    crate::assistant::ready_for_live(app);
    let app = app.clone();
    std::thread::Builder::new()
        .name("nova-live".into())
        .spawn(move || run(&app, &stop))
        .map_err(|e| {
            *lock(&SESSION) = None;
            format!("NOVA Live startet nicht: {e}")
        })?;
    Ok(state())
}

pub fn stop<R: Runtime>(app: &AppHandle<R>) -> LiveState {
    if let Some(session) = lock(&SESSION).as_ref() {
        session.store(true, Ordering::SeqCst);
    }
    // The Island shows it off at once; the microphone closes a moment later.
    update(app, |state| {
        *state = LiveState { heard: std::mem::take(&mut state.heard), complete: true, ..OFF };
    });
    state()
}

/// A normal spoken turn begins: NOVA Live stops and lets go of the recognizer.
pub fn end_for_a_turn<R: Runtime>(app: &AppHandle<R>) {
    if lock(&SESSION).is_none() {
        return;
    }
    stop(app);
    let deadline = Instant::now() + Duration::from_secs(3);
    while lock(&SESSION).is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn run<R: Runtime>(app: &AppHandle<R>, stop: &Arc<AtomicBool>) {
    com();
    crate::voice::end_for_live(app, stop);
    crate::wake::pause_for_dictation(app, true);
    let outcome = listen(app, stop);
    crate::wake::pause_for_dictation(app, false);
    {
        let mut session = lock(&SESSION);
        if session.as_ref().is_some_and(|ours| Arc::ptr_eq(ours, stop)) {
            *session = None;
        }
    }
    update(app, |state| {
        // Off, both only say why it ended by itself: not what the last phrase came to.
        *state = LiveState { problem: outcome.err(), did: state.did.take(), heard: std::mem::take(&mut state.heard), complete: true, ..OFF };
    });
}

/// What the ear passes to the hands.
enum Heard {
    Partial(String),
    Final(String),
    /// NOVA is free again: the next of the wishes that waited.
    Next,
}

/// The way to the hands of the session that runs.
static HANDS: Mutex<Option<mpsc::Sender<Heard>>> = Mutex::new(None);
/// The beginning of a sentence that waits for its rest: shown together with what comes.
static HELD: Mutex<String> = Mutex::new(String::new());

fn with_held(text: String) -> String {
    let held = lock(&HELD);
    if held.is_empty() { text } else { command::joined(&held, &text) }
}

fn listen<R: Runtime>(app: &AppHandle<R>, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let mut recognizer = stt::take(app).map_err(|e| format!("Die Offline-Erkennung startet nicht: {e}"))?;
    if stop.load(Ordering::SeqCst) {
        stt::give_back(app, recognizer);
        return Ok(());
    }
    let (to_hands, inbox) = mpsc::channel::<Heard>();
    {
        let (app, stop) = (app.clone(), stop.clone());
        std::thread::Builder::new().name("nova-live-hands".into()).spawn(move || hands(&app, &stop, inbox)).map_err(|e| e.to_string())?;
    }
    *lock(&HANDS) = Some(to_hands.clone());
    #[cfg(debug_assertions)]
    say_from_file(app, stop, to_hands.clone());
    let mut loudest = 0f32;
    let mut level_sent = Instant::now();
    let mut level_shown = 0f32;
    let mut last_words = Instant::now();
    let outcome = stt::live::listen(&mut recognizer, stop, &mut |event| match event {
        stt::live::LiveEvent::Listening => update(app, |state| {
            state.phase = Phase::Listening;
            state.problem = None;
        }),
        stt::live::LiveEvent::Level(peak) => {
            loudest = loudest.max(peak);
            if level_sent.elapsed() >= LEVEL_EVERY {
                level_sent = Instant::now();
                // In tenths, and only when that changes: every state goes to every window, and
                // the island draws each one. In the quiet nothing goes out.
                let level = level_step(loudest);
                loudest = 0.0;
                if level != level_shown {
                    level_shown = level;
                    update(app, |state| state.level = level);
                }
            }
            // Watching NOVA work is no silence.
            if last_words.elapsed() >= IDLE_END && working(app) {
                last_words = Instant::now();
            }
            if last_words.elapsed() >= IDLE_END && !stop.swap(true, Ordering::SeqCst) {
                update(app, |state| state.did = Some("Zehn Minuten war es still, darum habe ich NOVA Live beendet.".into()));
            }
        }
        // NOVA's own voice (a reply read aloud) is not the user's. "Stopp" and "Live beenden"
        // count all the same: they are what someone says who has heard enough.
        stt::live::LiveEvent::Partial(_) if crate::wake::nova_speaks(app) => {}
        stt::live::LiveEvent::Final(ref text) if crate::wake::nova_speaks(app) && !command::enough(text) => {}
        stt::live::LiveEvent::Partial(text) => {
            last_words = Instant::now();
            let shown = with_held(text.clone());
            update(app, |state| {
                state.phase = Phase::Hearing;
                state.heard = shown;
                state.complete = false;
            });
            let _ = to_hands.send(Heard::Partial(text));
        }
        stt::live::LiveEvent::Final(text) => {
            last_words = Instant::now();
            let shown = with_held(text.clone());
            // Before Live is over for the page: outside Live it would listen itself after that.
            if command::enough(&text) {
                crate::wake::barge::hush(app);
            }
            let writes = lock(&STATE).dictating;
            // The end of Live doesn't wait behind what the hands do right now: opening an app takes seconds.
            let over = !writes && command::enough(&text) && !command::is_halt(&text);
            update(app, |state| {
                state.heard = shown;
                state.complete = true;
                if over {
                    state.did = Some("Live beendet".into());
                    state.on = false;
                    state.phase = Phase::Off;
                }
            });
            if over {
                stop.store(true, Ordering::SeqCst);
                return;
            }
            // "Hey Nuba, öffne Paint": called by name all the same. Not in the middle of a sentence.
            let text = if writes || !lock(&HELD).is_empty() { text } else { crate::wake::without_call(text) };
            let _ = to_hands.send(Heard::Final(text));
        }
    });
    // The hands finish what they are doing and stop with the channel.
    *lock(&HANDS) = None;
    drop(to_hands);
    match outcome {
        Ok(()) => {
            stt::give_back(app, recognizer);
            Ok(())
        }
        Err(failure) => {
            stt::discard(app, recognizer);
            Err(match failure {
                stt::dictation::Failure::Microphone(error) => microphone_problem(&error),
                stt::dictation::Failure::Recognizer(error) => format!("Die Offline-Erkennung ist ausgefallen: {error}"),
            })
        }
    }
}

/// Test builds only: what stands in `live-say.txt` counts as said, so whole requests can be tried
/// without a voice. Read once, then gone.
#[cfg(debug_assertions)]
fn say_from_file<R: Runtime>(app: &AppHandle<R>, stop: &Arc<AtomicBool>, to_hands: mpsc::Sender<Heard>) {
    let Ok(file) = app.path().app_local_data_dir().map(|dir| dir.join("live-say.txt")) else { return };
    let stop = stop.clone();
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            if let Ok(said) = std::fs::read_to_string(&file) {
                let _ = std::fs::remove_file(&file);
                let _ = to_hands.send(Heard::Final(said.trim().to_string()));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

fn microphone_problem(error: &crate::wake::mic::MicError) -> String {
    use crate::wake::mic::MicError;
    match error {
        MicError::Denied => "Windows lässt NOVA nicht ans Mikrofon. Erlaube es unter Einstellungen › Datenschutz › Mikrofon.".into(),
        MicError::Missing => "Es ist kein Mikrofon angeschlossen.".into(),
        MicError::Lost => "Das Mikrofon ist nicht mehr da.".into(),
        MicError::Other(code) => format!("Das Mikrofon macht Probleme ({code})."),
    }
}

/// What the hands remember between phrases.
#[derive(Default)]
struct Hands {
    /// The search field typed into while the words came, and its window.
    field: Option<(isize, pc::SearchField)>,
    typed: Option<String>,
    /// No field to type into for this phrase: don't look again on every word.
    no_field: bool,
    /// The site NOVA Live opened last ("Öffne Pinterest", then "Such nach …").
    opened: Option<(Site, Instant)>,
    /// "Such auf YouTube nach …": the rest is still to come.
    held: Option<Held>,
    /// What was done last, for "nochmal" and "noch mehr".
    last: Option<deeds::Last>,
    /// A dictation runs.
    writing: Option<writing::Dictation>,
}

struct Held {
    text: String,
    until: Instant,
    /// NOVA asked for the rest already ("Was soll ich öffnen?").
    asked: bool,
}

/// So long the rest of a sentence may take (after the quiet that ended its beginning), and from
/// one word to the next once it comes.
const BREATH: Duration = Duration::from_millis(1700);
const STILL_TALKING: Duration = Duration::from_millis(2500);
/// So long NOVA waits for an answer to its question.
const ANSWER: Duration = Duration::from_secs(8);

fn hands<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, inbox: Receiver<Heard>) {
    com();
    let mut memory = Hands::default();
    while !stop.load(Ordering::SeqCst) {
        let first = match memory.held.as_ref().map(|held| held.until.saturating_duration_since(Instant::now())) {
            None => match inbox.recv() {
                Ok(heard) => heard,
                Err(_) => break,
            },
            Some(left) => match inbox.recv_timeout(left) {
                Ok(heard) => heard,
                Err(RecvTimeoutError::Timeout) => {
                    broke_off(app, stop, &mut memory);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
        };
        let mut batch = vec![first];
        batch.extend(inbox.try_iter());
        // Every finished phrase counts; of the words in between only the newest.
        let last_final = batch.iter().rposition(|h| matches!(h, Heard::Final(_)));
        let newest_partial = batch.iter().rposition(|h| matches!(h, Heard::Partial(_))).filter(|p| last_final.is_none_or(|f| *p > f));
        for (index, heard) in batch.into_iter().enumerate() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            match heard {
                Heard::Partial(text) if Some(index) == newest_partial => {
                    let said = match &mut memory.held {
                        Some(held) => {
                            held.until = held.until.max(Instant::now() + STILL_TALKING);
                            command::joined(&held.text, &text)
                        }
                        None => text,
                    };
                    if memory.writing.is_none() {
                        type_along(&mut memory, &said);
                    }
                }
                Heard::Partial(_) => {}
                Heard::Final(text) => {
                    phrase(app, stop, &mut memory, &text);
                    memory.field = None;
                    memory.typed = None;
                    memory.no_field = false;
                }
                Heard::Next => next_wish(app, stop, &mut memory),
            }
        }
    }
    lock(&HELD).clear();
    lock(&NEXT).clear();
    clicks::hide_numbers(app);
    if memory.writing.is_some() {
        writing::end(app, &mut memory);
    }
}

/// A finished phrase: part of a dictation, the rest of a sentence, half of one, or a wish.
fn phrase<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str) {
    // A cough, a chair: nothing was said, and a sentence that waits goes on waiting.
    if command::normalize(text).is_empty() && !command::unfinished(text) {
        update(app, |state| state.phase = Phase::Listening);
        return;
    }
    // What the phrase before came to is over. Without this, the same twice ("Angehalten", "Was
    // soll ich öffnen?") would look to the island like the one it has shown already.
    update(app, |state| {
        state.did = None;
        state.problem = None;
    });
    if memory.writing.is_some() && !writing::heard(app, memory, text) {
        return;
    }
    lock(&HELD).clear();
    // "Was soll ich öffnen?" – "Vergiss es."
    let never_mind = command::is_halt(text) || matches!(command::normalize(text).as_str(), "nichts" | "egal" | "schon gut" | "doch nicht" | "nein");
    if memory.held.as_ref().is_some_and(|held| held.asked) && never_mind && !working(app) {
        memory.held = None;
        return show(app, Some("Okay".into()), None);
    }
    let whole = match memory.held.take() {
        Some(held) if goes_with(&held, text) => command::joined(&held.text, text),
        _ => text.trim().to_string(),
    };
    if whole != text.trim() {
        update(app, |state| state.heard.clone_from(&whole));
    }
    if command::unfinished(&whole) {
        lock(&HELD).clone_from(&whole);
        update(app, |state| state.complete = false);
        memory.held = Some(Held { text: whole, until: Instant::now() + BREATH, asked: false });
        return;
    }
    act(app, stop, memory, &whole);
}

fn goes_with(held: &Held, text: &str) -> bool {
    let too_long = held.asked && text.split_whitespace().count() > 10;
    !too_long && !command::is_halt(text) && !command::starts_anew(&held.text, text)
}

/// The rest never came. What was said may do as it is ("Scroll runter und …"); if not, NOVA asks
/// for the rest instead of puzzling the AI with half a sentence.
fn broke_off<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands) {
    let Some(held) = memory.held.take() else { return };
    lock(&HELD).clear();
    if held.asked {
        return update(app, |state| state.phase = Phase::Listening);
    }
    let text = command::without_dangling(&held.text);
    let does = command::parse_all(text).iter().any(|p| matches!(p, Parsed::Fast(_)));
    match command::asks_back(text).filter(|_| !does && !working(app)) {
        Some(question) => {
            show(app, Some(question.into()), None);
            update(app, |state| state.complete = true);
            memory.held = Some(Held { until: Instant::now() + ANSWER, asked: true, ..held });
        }
        None => {
            update(app, |state| state.complete = true);
            act(app, stop, memory, text);
        }
    }
}

/// "Such nach einem Por…": the words go into the page's search field as they come.
fn type_along(memory: &mut Hands, text: &str) {
    let said = command::normalize(text);
    let Some((None, Some(query))) = command::search(&said) else { return };
    if memory.no_field || memory.typed.as_deref() == Some(query.as_str()) {
        return;
    }
    let Some(browser) = front_browser() else {
        memory.no_field = true;
        return;
    };
    if memory.field.as_ref().is_none_or(|(window, _)| *window != browser.hwnd) {
        match pc::search_field(&browser) {
            Ok(field) => memory.field = Some((browser.hwnd, field)),
            Err(_) => {
                memory.no_field = true;
                return;
            }
        }
    }
    if let Some((_, field)) = &memory.field {
        match field.fill(&browser, &query, false) {
            Ok(()) => memory.typed = Some(query),
            Err(_) => memory.no_field = true,
        }
    }
}

/// What a finished phrase leads to.
enum Done {
    Did(String),
    /// For the AI after all (an app NOVA doesn't know by that name, …).
    Ai,
    /// NOVA doesn't do that, or there is nothing to do it with; the AI couldn't either. Why.
    No(String),
}

/// When the AI last got a request: the page takes a moment before it runs.
static HANDED: Mutex<Option<Instant>> = Mutex::new(None);
/// When its last work ended.
static ENDED: Mutex<Option<Instant>> = Mutex::new(None);
/// Wishes said while NOVA works: they come after, one by one.
static NEXT: Mutex<VecDeque<(String, Instant)>> = Mutex::new(VecDeque::new());
const MOST_WISHES: usize = 8;
/// A wish that waited longer has been forgotten by whoever said it.
const WISH_LASTS: Duration = Duration::from_secs(5 * 60);

fn working<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::agent::busy(app) || lock(&HANDED).is_some_and(|at| at.elapsed() < Duration::from_millis(2500))
}

fn call_off() {
    if let Some((_, called_off)) = lock(&HANDED_ON).as_mut() {
        *called_off = true;
    }
}

fn halt<R: Runtime>(app: &AppHandle<R>) {
    lock(&NEXT).clear();
    *lock(&HANDED) = None;
    call_off();
    crate::agent::cancel_run(app);
    crate::control::stop(app);
}

/// A request is over: what was said meanwhile comes now, unless the user took over.
pub fn work_done() {
    *lock(&HANDED) = None;
    *lock(&ENDED) = Some(Instant::now());
    if !on() || input::stopped() {
        lock(&NEXT).clear();
    }
    if lock(&NEXT).is_empty() {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        if let Some(to_hands) = lock(&HANDS).as_ref() {
            let _ = to_hands.send(Heard::Next);
        }
    });
}

/// The wishes that waited, until one of them is the AI's.
fn next_wish<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands) {
    while !stop.load(Ordering::SeqCst) && !working(app) {
        let next = lock(&NEXT).pop_front();
        let Some((text, said)) = next else { return };
        if said.elapsed() < WISH_LASTS {
            act(app, stop, memory, &text);
        }
    }
}

/// Heard while NOVA works on something. What is left to do now, if anything.
fn heard_at_work<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> Option<String> {
    use command::Meanwhile;
    let did = if command::is_halt(text) {
        halt(app);
        Some("Angehalten".to_string())
    } else if let Some(yes) = command::answers(text).filter(|_| crate::agent::asks(app)) {
        // SECURITY: a no counts, a yes has to be clicked: the microphone hears videos and visitors too.
        (!yes && crate::agent::answer_pending(app, false)).then(|| "Okay, dann nicht.".to_string())
    } else if let Some(command) = command::beside_work(text) {
        // The sound, the clock: nothing NOVA works on minds.
        match run_command(app, memory, command) {
            Ok(Done::Did(did) | Done::No(did)) | Err(did) => Some(did),
            Ok(Done::Ai) => None,
        }
    } else {
        match command::meanwhile(text) {
            Meanwhile::End => return Some(text.to_string()),
            Meanwhile::Nothing => None,
            Meanwhile::After => {
                let mut next = lock(&NEXT);
                next.retain(|(_, said)| said.elapsed() < WISH_LASTS);
                if next.len() < MOST_WISHES {
                    next.push_back((text.trim().to_string(), Instant::now()));
                    Some(format!("Danach: {}", text.trim()))
                } else {
                    Some("Ich habe schon acht Wünsche auf der Liste.".into())
                }
            }
            Meanwhile::Instead(wish) => {
                halt(app);
                // What runs lets go first, or the AI would say it is still busy.
                let until = Instant::now() + Duration::from_secs(5);
                while working(app) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(40));
                }
                return Some(wish);
            }
        }
    };
    update(app, |state| {
        state.phase = Phase::Listening;
        state.problem = None;
        state.did = did.or(state.did.take());
    });
    None
}

fn act<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str) {
    // For whoever looks at the test version's terminal: what Live understood.
    #[cfg(debug_assertions)]
    eprintln!("[NOVA Live] heard{}: {text}", if working(app) { " while working" } else { "" });
    let left = if working(app) { heard_at_work(app, memory, text) } else { Some(text.to_string()) };
    let Some(text) = left.as_deref() else { return };
    if clicks::numbers_shown() && clicks::not_wanted(text) {
        clicks::hide_numbers(app);
        return show(app, Some("Nummern weg".into()), None);
    }
    // "Zwölf", while numbers stand on the screen.
    if let Some((number, hand)) = clicks::chosen(text).filter(|_| clicks::numbers_shown()) {
        update(app, |state| state.phase = Phase::Doing);
        return match clicks::number(app, number, hand) {
            Ok(clicks::Picked::Done(Done::Did(did))) => show(app, Some(did), None),
            Ok(clicks::Picked::Done(Done::No(why))) => show(app, None, Some(why)),
            Ok(clicks::Picked::Ask(wish)) => ask_ai(app, memory, &wish),
            Ok(clicks::Picked::Done(Done::Ai)) => ask_ai(app, memory, text),
            Err(problem) => show(app, None, Some(problem)),
        };
    }
    let parsed = command::parse_all(text);
    if parsed.iter().all(|p| *p == Parsed::Nothing) {
        update(app, |state| state.phase = Phase::Listening);
        return;
    }
    if parsed.contains(&Parsed::Fast(Command::Stop)) {
        stop.store(true, Ordering::SeqCst);
        update(app, |state| {
            state.did = None;
            state.on = false;
            state.phase = Phase::Off;
        });
        return;
    }
    let commands: Vec<Command> = parsed.into_iter().filter_map(|p| if let Parsed::Fast(c) = p { Some(c) } else { None }).collect();
    if commands.is_empty() {
        // "Spiel Lofi auf YouTube", "Spiel Entspannungsmusik": what NOVA knows without the AI too.
        match play(app, text) {
            Some(Ok(did)) => return show(app, Some(did), None),
            Some(Err(problem)) => return over_to_ai(app, memory, text, &[], Some(problem)),
            None => {}
        }
        // "Öffne Paint und mal ein Haus": Paint comes up now, the AI gets the rest.
        let mut did = Vec::new();
        if let Some(Command::Open(name)) = command::lead(text) {
            update(app, |state| state.phase = Phase::Doing);
            let before = input::foreground();
            if let Ok(Done::Did(opened)) = open(app, memory, &name) {
                did.push(opened);
                wait_for_front(before);
            }
        }
        return over_to_ai(app, memory, text, &did, None);
    }
    // "Nochmal" after something the AI did.
    if let ([Command::Again(None)], Some(deeds::Last::Asked(wish))) = (commands.as_slice(), memory.last.as_ref()) {
        let wish = wish.clone();
        return ask_ai(app, memory, &wish);
    }
    if about_the_ais_work(memory, text, &commands) {
        return over_to_ai(app, memory, text, &[], None);
    }
    update(app, |state| state.phase = Phase::Doing);
    let mut did = Vec::new();
    // What was in front before something was opened.
    let mut opening: Option<Option<isize>> = None;
    for command in commands {
        let command = match command {
            Command::Again(or) => match deeds::again(memory.last.as_ref(), or.map(|c| *c)) {
                Some(command) => command,
                None => return show(app, Some("Es gibt noch nichts zum Wiederholen.".into()), None),
            },
            command => command,
        };
        if command == Command::Halt {
            let since = lock(&ENDED).map(|at| at.elapsed());
            lock(&NEXT).clear();
            call_off();
            if clicks::numbers_shown() {
                clicks::hide_numbers(app);
                did.push("Nummern weg".to_string());
            } else if let Done::Did(what) = deeds::halt(text, since) {
                if what == "Pause" {
                    memory.last = Some(deeds::Last::Command(Command::Media("pause"), Instant::now()));
                }
                did.push(what);
            }
            continue;
        }
        let scrolls = matches!(command, Command::Scroll(_));
        let elsewhere = !matches!(command, Command::Media(_) | Command::Volume(_) | Command::Brightness(_) | Command::Tell(_) | Command::Timer(_) | Command::Numbers(_) | Command::Screenshot);
        let numbers = clicks::numbers_shown();
        // What was done moves things, so the numbers would stand on the wrong ones.
        if numbers && elsewhere {
            clicks::hide_numbers(app);
        }
        // "Öffne Paint und mach das Fenster groß": Paint's window, not the one that is still in front.
        if let Some(before) = opening.take().filter(|_| command::about_the_front(&command)) {
            wait_for_front(before);
        }
        // "Such nach Katzen und scroll runter": the page with what was found, once it is there.
        if matches!(command, Command::Open(_) | Command::Search { .. }) {
            opening = Some(input::foreground());
        }
        match run_command(app, memory, command.clone()) {
            // "Welche Nummer?": what else was said waits for no answer.
            Ok(Done::Did(what)) if matches!(command, Command::Click { .. }) && clicks::numbers_shown() => {
                did.push(what);
                return show(app, Some(did.join(" · ")), None);
            }
            Ok(Done::Did(what)) => {
                did.push(what);
                if deeds::repeats(&command) {
                    memory.last = Some(deeds::Last::Command(command, Instant::now()));
                }
                if numbers && scrolls {
                    // The page still glides a moment.
                    std::thread::sleep(Duration::from_millis(450));
                    let _ = clicks::show_numbers(app);
                }
            }
            Ok(Done::No(why)) => return show(app, None, Some(why)),
            Ok(Done::Ai) => return over_to_ai(app, memory, text, &did, None),
            Err(problem) => return over_to_ai(app, memory, text, &did, Some(problem)),
        }
    }
    show(app, Some(did.join(" · ")), None);
}

/// "Rückgängig", "Mach es kleiner", "Weiter" right after the AI did something mean that: the
/// drawing that is still in front, not one stroke of it, its window or the next song.
fn about_the_ais_work(memory: &Hands, text: &str, commands: &[Command]) -> bool {
    use crate::control::draw;
    // "Mach es größer und schieb es nach links", "Zweimal zurück": each of them is about it.
    !commands.is_empty() && commands.iter().all(|command| match command {
        Command::Press { keys, .. } if keys == "ctrl+z" => draw::as_nova_left_it(),
        Command::Again(Some(or)) => match &memory.last {
            Some(deeds::Last::Asked(wish)) => match or.as_ref() {
                Command::Media(_) => !command::about_sound(wish) && lock(&ENDED).is_some_and(|at| at.elapsed() < Duration::from_secs(90)),
                _ => draw::drew_in_front(),
            },
            _ => false,
        },
        // "Mach Discord kleiner" names a program, whatever is in front.
        Command::Window { name, .. } if !name.is_empty() && deeds::runs(name) => false,
        command => command::fits_a_picture(text, command) && draw::drew_in_front(),
    })
}

/// The AI finds another way, or works out what was meant. It is told what is done already, and
/// what didn't work, so it does neither again.
fn over_to_ai<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str, did: &[String], failed: Option<String>) {
    if let Some(problem) = failed.as_ref().filter(|_| !crate::agent::has_ai(app)) {
        return show(app, None, Some(problem.clone()));
    }
    let mut notes = Vec::new();
    if !did.is_empty() {
        notes.push(format!("Already done just now, don't do it again: {}.", did.join(", ")));
    }
    if let Some(problem) = failed {
        notes.push(format!("NOVA tried it directly just now and that didn't work: {}. Do it another way.", problem.trim_end_matches('.')));
    }
    if !notes.is_empty() {
        *lock(&AHEAD) = Some((text.trim().to_string(), notes.join(" ")));
    }
    ask_ai(app, memory, text);
}

/// What NOVA did or tried already of a request that then went to the AI: the request, and a note.
static AHEAD: Mutex<Option<(String, String)>> = Mutex::new(None);

/// For the AI: which part of `request` is done, or what of it failed.
pub fn done_ahead(request: &str) -> Option<String> {
    lock(&AHEAD).take().filter(|(text, _)| text == request.trim()).map(|(_, note)| note)
}

/// The request on its way from here to the AI, and whether the user said "Stopp" meanwhile.
static HANDED_ON: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// Whether `request` comes from NOVA Live, which opened and searched what it could itself; and
/// then whether it was called off on the way. The page may take a second or two to pass it on,
/// and until then there is nothing running that "Stopp" could end.
pub fn handed_on(request: &str) -> Option<bool> {
    lock(&HANDED_ON).take_if(|(text, _)| text == request.trim()).map(|(_, called_off)| called_off)
}

/// An app that was just started: until its window is in front (it is elsewhere than `before`)
/// and had a moment to draw. An app that was in front already doesn't change that, so not long.
pub fn wait_for_front(before: Option<isize>) {
    let until = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < until {
        if input::foreground().is_some_and(|now| Some(now) != before) {
            std::thread::sleep(Duration::from_millis(450));
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Outside Live too: "Öffne Pinterest", "Such auf YouTube nach Lofi" need no AI. Only opening
/// and searching on a named site: a single "Mehr" or "Zurück" can mean something else in a
/// conversation, and "Such nach …" alone can mean a file. None: something else, or nothing
/// NOVA knows by that name.
pub fn open_only<R: Runtime>(app: &AppHandle<R>, text: &str) -> Option<Result<String, String>> {
    let parsed = command::parse_all(text);
    let commands: Vec<Command> = parsed
        .into_iter()
        .map(|p| match p {
            Parsed::Fast(command @ (Command::Open(_) | Command::Search { site: Some(_), .. })) => Some(command),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let mut memory = Hands::default();
    let mut did = Vec::new();
    for command in commands {
        match run_command(app, &mut memory, command) {
            Ok(Done::Did(what)) => did.push(what),
            Ok(Done::Ai) => return None,
            Ok(Done::No(problem)) | Err(problem) => return Some(Err(problem)),
        }
    }
    Some(Ok(did.join(" · ")))
}

/// Music and videos NOVA's own words already know ("spiel … auf YouTube", "spiele …" on Spotify).
fn play<R: Runtime>(app: &AppHandle<R>, text: &str) -> Option<Result<String, String>> {
    use crate::agent::local::{self, Intent};
    let (tool, input, did) = match local::parse(text) {
        Intent::YouTube(query) => {
            let query = command::corrected(&query);
            ("youtube", json!({ "action": "play", "query": query }), format!("Spielt „{query}“ auf YouTube"))
        }
        Intent::Spotify(query) => {
            let query = command::corrected(&query);
            ("search_on_spotify", json!({ "query": query }), format!("Sucht „{query}“ auf Spotify"))
        }
        _ => return None,
    };
    update(app, |state| state.phase = Phase::Doing);
    let prepared = match tools::prepare(app, tool, &input) {
        Ok(prepared) if prepared.risk == tools::Risk::Safe => prepared,
        Ok(_) => return None,
        Err(problem) => return Some(Err(problem)),
    };
    Some(tools::execute(app, &prepared.action).map(|_| did))
}

/// Anything else: NOVA's AI, as if it had been typed into the Island.
fn ask_ai<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) {
    clicks::hide_numbers(app);
    memory.last = Some(deeds::Last::Asked(text.trim().to_string()));
    update(app, |state| {
        state.phase = Phase::Thinking;
        state.problem = None;
        state.did = None;
    });
    *lock(&HANDED) = Some(Instant::now());
    *lock(&HANDED_ON) = Some((text.trim().to_string(), false));
    crate::assistant::hand_on(app, text.trim().to_string());
    update(app, |state| state.phase = Phase::Listening);
}

fn run_command<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, command: Command) -> Result<Done, String> {
    match command {
        Command::Stop => Ok(Done::Did("Live beendet".into())),
        Command::Open(name) => open(app, memory, &name),
        Command::Search { query, site } => search(memory, &query, site).map(Done::Did),
        Command::Scroll(how) => deeds::scroll(how),
        Command::Browser(step) => deeds::browser(step),
        Command::Tabs(by) => deeds::tabs(by),
        Command::Tab(number) => deeds::tab(number),
        Command::Media(action) => deeds::media(action),
        Command::Volume(level) => deeds::volume(level),
        Command::Brightness(level) => deeds::brightness(level),
        Command::Close(name) => close(app, &name),
        Command::SwitchTo(name) => match deeds::switch_to(&name)? {
            Some(done) => Ok(done),
            None => open(app, memory, &name),
        },
        Command::Window { name, how } => deeds::window(app, &name, how),
        Command::Press { keys, did } => deeds::press(&keys, &did),
        Command::Click { name, how } if name.is_empty() => clicks::here(how),
        Command::Click { name, how } => clicks::named(app, &name, how),
        Command::Numbers(true) => clicks::show_numbers(app),
        Command::Numbers(false) => {
            clicks::hide_numbers(app);
            Ok(Done::Did("Nummern weg".into()))
        }
        Command::Dictation => Ok(writing::begin(app, memory)),
        Command::Type(typed) => writing::once(&typed),
        Command::Tell(fact) => Ok(deeds::tell(fact)),
        Command::Timer(seconds) => deeds::timer(app, seconds),
        Command::Screenshot => deeds::screenshot(app),
        // `act` sees to these.
        Command::Halt | Command::Again(_) => Ok(Done::Ai),
    }
}

/// "Schließ Paint": what the AI's window_action does, without asking: in Live NOVA may do
/// everything. The app still asks about unsaved work itself. Not found: the AI looks.
fn close<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<Done, String> {
    let window = if name.is_empty() { front_window().map(|w| w.hwnd.to_string()) } else { Some(name.to_string()) };
    let Some(window) = window else { return Ok(Done::Ai) };
    let Ok(prepared) = tools::prepare(app, "window_action", &json!({ "window": window, "action": "close" })) else { return Ok(Done::Ai) };
    tools::execute(app, &prepared.action)?;
    let what = if name.is_empty() { "Fenster".to_string() } else { capitalized(name) };
    Ok(Done::Did(format!("{what} geschlossen")))
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn open<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, name: &str) -> Result<Done, String> {
    if let Some(site) = command::site(name) {
        open_link(site.home)?;
        memory.opened = Some((site, Instant::now()));
        return Ok(Done::Did(format!("{} geöffnet", site.name)));
    }
    if let Some(url) = command::address(name) {
        crate::shell::open_url(&url)?;
        return Ok(Done::Did(format!("{} geöffnet", name.replace(" punkt ", "."))));
    }
    // An installed app or game, found as NOVA's AI finds it. Not found: the AI works out what was meant.
    let find = |name: &str| tools::prepare(app, "open_app", &json!({ "name": name }));
    let prepared = match find(name) {
        Ok(prepared) => prepared,
        // "Öffne Peint": the installed app that sounds like it.
        Err(_) => {
            // The whole name, before one that only sounds a little like it.
            if command::perhaps_live(name) {
                start(app)?;
                return Ok(Done::Did("Live ist an".into()));
            }
            let Ok((apps, _)) = app.state::<crate::apps::AppCatalog>().scanned(false) else { return Ok(Done::Ai) };
            let Some(Ok(prepared)) = names::closest(name, apps.iter().map(|a| a.name.as_str())).map(find) else { return Ok(Done::Ai) };
            prepared
        }
    };
    if prepared.risk != tools::Risk::Safe {
        return Ok(Done::Ai);
    }
    tools::execute(app, &prepared.action)?;
    let title = prepared.title;
    Ok(Done::Did(title.strip_suffix(" öffnen").map(|n| format!("{n} geöffnet")).or_else(|| title.strip_suffix(" starten").map(|n| format!("{n} gestartet"))).unwrap_or(title)))
}

fn search(memory: &mut Hands, query: &str, site: Option<Site>) -> Result<String, String> {
    if let Some(site) = site {
        open_link(&command::search_url(Some(site), query))?;
        return Ok(format!("Sucht „{query}“ auf {}", site.name));
    }
    let recent = memory.opened.filter(|(_, at)| at.elapsed() < Duration::from_secs(120)).map(|(site, _)| site);
    let on_site = |site: Site| -> Result<String, String> {
        open_link(&command::search_url(Some(site), query))?;
        Ok(format!("Sucht „{query}“ auf {}", site.name))
    };
    let front = front_main_window();
    if let Some(browser) = front.as_ref().filter(|w| is_browser(w)) {
        // Typed along already, or the page's field now; Enter sends it.
        let field = match memory.field.take() {
            Some((window, field)) if window == browser.hwnd => Ok(field),
            _ => pc::search_field(browser),
        };
        if field.is_ok_and(|field| field.fill(browser, query, true).is_ok()) {
            return Ok(format!("Sucht „{query}“"));
        }
        // No field NOVA can use: the search page of the site that is open.
        if let Some(site) = command::site_in_title(&browser.label).or(recent).filter(|s| s.search.is_some()) {
            return on_site(site);
        }
    } else {
        // The Microsoft Store in front, or a site just opened that isn't in front yet.
        let store = front.as_ref().filter(|w| w.label.ends_with("(winstore.app)")).and_then(|_| command::site("store"));
        let just_opened = memory.opened.filter(|(_, at)| at.elapsed() < Duration::from_secs(20)).map(|(site, _)| site);
        if let Some(site) = store.or(just_opened).filter(|s| s.search.is_some()) {
            return on_site(site);
        }
        // Another app with a search field: Explorer, Spotify, Discord, Steam.
        if let Some(window) = front.as_ref().filter(|w| !pc::is_terminal(&w.label) && pc::accepts_input(&w.label) && !pc::is_guarded_game(&w.label)) {
            if pc::search_field(window).is_ok_and(|field| field.fill(window, query, true).is_ok()) {
                return Ok(format!("Sucht „{query}“"));
            }
        }
        if let Some(site) = recent.filter(|s| s.search.is_some()) {
            return on_site(site);
        }
    }
    crate::shell::open_url(&command::search_url(None, query))?;
    Ok(format!("Sucht „{query}“ bei Google"))
}

/// A site, a search page, or the Microsoft Store.
fn open_link(url: &str) -> Result<(), String> {
    if url.starts_with("ms-windows-store://") {
        crate::shell::open_store(url)
    } else {
        crate::shell::open_url(url)
    }
}

/// A window as the PC helpers expect it, labelled "Title (program)".
fn labelled(window: &pc::WindowInfo) -> pc::Target {
    pc::Target { hwnd: window.hwnd, pid: window.pid, label: format!("{} ({})", window.title, window.process) }
}

/// Anything but a program's main window: a dialog ("Speichern unter"), an open menu.
fn aside(window: isize) -> bool {
    pc::is_dialog(window) || !pc::open_windows().iter().any(|w| w.hwnd == window)
}

/// A dialog that asks whether to send, delete, buy or run something ("Möchten Sie die Datei
/// wirklich löschen?"): its "Ja" is the thing itself, and as careful. So is one that doesn't say.
fn grave(window: &pc::Target) -> bool {
    aside(window.hwnd) && (command::careful(&window.label) || pc::controls(window, Duration::from_millis(1500)).map_or(true, |all| asks_gravely(all.iter().map(|c| (c.kind, c.name.as_str())))))
}

/// By what a dialog says and what its buttons are called, not by the files it lists: a "Rechnung
/// bezahlt.pdf" in "Speichern unter" asks nothing.
fn asks_gravely<'a>(mut controls: impl Iterator<Item = (&'static str, &'a str)>) -> bool {
    controls.any(|(kind, name)| matches!(kind, "text" | "button") && command::careful(name))
}

/// Windows' own questions for a password, for more rights and about unknown programs are the
/// user's alone.
fn for_the_user(label: &str) -> bool {
    ["()", "(credentialuibroker)", "(consent)", "(smartscreen)", "(lockapp)", "(logonui)"].iter().any(|app| label.ends_with(app))
}

/// The window in front, or the dialog a program has in front of it ("Speichern unter"): that is
/// where keys go and what there is to click.
fn front_window() -> Option<pc::Target> {
    pc::windows().iter().find(|w| w.foreground).map(labelled).filter(|window| !for_the_user(&window.label))
}

/// The window in front, or the topmost one where NOVA itself or the desktop is in front. With a
/// dialog in front the one it belongs to: that is the one to move, or to make larger.
fn window_to_use() -> Option<pc::Target> {
    let windows = pc::windows();
    let front = windows.iter().find(|w| w.foreground).map(|w| pc::main_window(w.hwnd));
    windows.iter().find(|w| Some(w.hwnd) == front).or_else(|| windows.iter().find(|w| !w.minimized && pc::comes_up(w.hwnd).0)).map(labelled)
}

/// The window in front, unless that is a dialog: the search field of "Speichern unter" finds files,
/// and a browser's dialog has no tabs.
fn front_main_window() -> Option<pc::Target> {
    front_window().filter(|window| !pc::is_dialog(window.hwnd))
}

fn is_browser(target: &pc::Target) -> bool {
    pc::BROWSERS.iter().any(|name| target.label.ends_with(&format!("({name})")))
}

fn front_browser() -> Option<pc::Target> {
    front_main_window().filter(is_browser)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// UI Automation and the microphone are COM; these threads are NOVA's own.
fn com() {
    #[cfg(windows)]
    // SAFETY: initializes COM for this thread only; a second call is harmless.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
}

#[tauri::command]
pub async fn nova_live_start<R: Runtime>(app: AppHandle<R>) -> CommandResult<LiveState> {
    tauri::async_runtime::spawn_blocking(move || start(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn nova_live_stop<R: Runtime>(app: AppHandle<R>) -> CommandResult<LiveState> {
    Ok(stop(&app))
}

#[tauri::command]
pub async fn nova_live_status() -> CommandResult<LiveState> {
    Ok(state())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_reads_as_the_island_expects() {
        let value = serde_json::to_value(LiveState { on: true, phase: Phase::Hearing, heard: "such nach".into(), complete: false, ..OFF }).unwrap();
        assert_eq!(value["phase"], "hearing");
        assert_eq!(value["final"], false);
        assert_eq!(value["did"], serde_json::Value::Null);
        assert!(value.get("complete").is_none());
    }

    #[test]
    fn what_live_hands_on_is_known_once_as_its_own() {
        *lock(&HANDED_ON) = Some(("Öffne Paint und Foo".into(), false));
        assert_eq!(handed_on("Öffne Pinterest"), None, "typed meanwhile: that wasn't tried yet");
        assert_eq!(handed_on(" Öffne Paint und Foo "), Some(false));
        assert_eq!(handed_on("Öffne Paint und Foo"), None, "typed later it is a new wish");
        // "Stopp" before the page has passed it on.
        *lock(&HANDED_ON) = Some(("Mal ein Haus".into(), false));
        call_off();
        assert_eq!(handed_on("Mal ein Haus"), Some(true));
        call_off();
        assert_eq!(handed_on("Mal ein Haus"), None);
    }

    #[test]
    fn the_level_goes_out_in_tenths_and_quiet_is_nothing() {
        assert_eq!(level_step(0.0), 0.0);
        // A room's hum is still quiet: no state for it.
        assert_eq!(level_step(0.015), 0.0);
        assert_eq!(level_step(0.2), 0.5);
        assert_eq!(level_step(0.9), 1.0);
        assert_eq!(level_step(-1.0), 0.0);
    }

    #[test]
    fn browsers_are_told_apart_by_their_program() {
        let target = |label: &str| pc::Target { hwnd: 1, pid: 1, label: label.into() };
        assert!(is_browser(&target("YouTube – Opera (opera)")));
        assert!(!is_browser(&target("Opera-Notizen (notepad)")));
    }

    #[test]
    fn the_yes_of_a_dialog_is_as_careful_as_its_question() {
        assert!(asks_gravely([("text", "Möchten Sie diese Datei wirklich löschen?"), ("button", "Ja"), ("button", "Nein")].into_iter()));
        assert!(asks_gravely([("text", "Bist du sicher?"), ("button", "Senden"), ("button", "Abbrechen")].into_iter()));
        assert!(!asks_gravely([("text", "Möchten Sie die Änderungen speichern?"), ("button", "Speichern"), ("button", "Nicht speichern")].into_iter()));
        assert!(!asks_gravely([("item", "Bestellung.pdf"), ("button", "Speichern"), ("text", "Dateiname:")].into_iter()), "a file in the list");
    }

    /// Against the browsers open on this PC, changing nothing: does each page offer its
    /// scroll control and a search field NOVA Live can type into? Prints the program and
    /// the field's name only. By hand: `cargo test --lib -- --ignored live_hands_on_this_pc --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_hands_on_this_pc() {
        com();
        for window in pc::windows().into_iter().filter(|w| pc::BROWSERS.contains(&w.process.as_str()) && !w.minimized) {
            let target = pc::Target { hwnd: window.hwnd, pid: window.pid, label: format!("browser ({})", window.process) };
            let started = Instant::now();
            let scroll = pc::scroll_page(&target, pc::PageScroll::Ask);
            let scroll_ms = started.elapsed().as_millis();
            let started = Instant::now();
            let field = pc::search_field(&target).map(|f| f.name);
            println!("{}: scroll control {:?} ({scroll_ms} ms), search field {:?} ({} ms)", window.process, scroll.map(|_| "yes"), field, started.elapsed().as_millis());
        }
    }
}
