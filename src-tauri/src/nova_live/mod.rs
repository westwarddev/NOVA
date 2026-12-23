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
pub(crate) mod names;
mod places;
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
use crate::faultlog;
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
/// It still loads the recognizer. Changes back with SESSION locked.
static LOADS: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What was heard, as the log may keep it: in a dictation only how much there was.
pub(crate) fn for_the_log(text: &str) -> String {
    let writes = lock(&STATE).dictating;
    kept(text, writes)
}

/// From the word on that says it is to be written, or that it is a password, only how much there was.
fn kept(text: &str, writes: bool) -> String {
    if writes {
        return format!("beim Diktieren ({} Zeichen)", text.chars().count());
    }
    const WRITES: &[&str] = &["schreib", "schrieb", "geschrieben", "tipp", "diktier", "diktat", "notier", "notiz", "mail", "nachricht", "antworte", "sende", "schick", "passwort", "kennwort", "pin", "iban", "ergänz", "eingeben", "gib", "type", "write", "text", "trag", "füll", "setz", "buchstab", "merk", "frag", "sag", "dass"];
    let mut shown = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        shown += word.len();
        let plain: String = word.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let is_one = |sign: &&str| if sign.len() < 4 { plain == **sign } else { plain.contains(*sign) };
        if WRITES.iter().any(|sign| is_one(&sign)) && shown < text.len() {
            return format!("{} … ({} Zeichen)", text[..shown].trim_end(), text[shown..].chars().count());
        }
    }
    text.to_string()
}

/// The microphone's peak as the island shows it: 0 to 1 in tenths.
fn level_step(peak: f32) -> f32 {
    ((peak * 2.5).clamp(0.0, 1.0) * 10.0).round() / 10.0
}

fn update<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut LiveState)) {
    /// The ear and the hands both report: the windows keep whatever came last, so the states go
    /// out in the order they came about.
    static IN_ORDER: Mutex<()> = Mutex::new(());
    let _one_at_a_time = lock(&IN_ORDER);
    let state = {
        let mut state = lock(&STATE);
        let (was_on, problem) = (state.on, state.problem.clone());
        change(&mut state);
        if state.on != was_on {
            faultlog::note("Live", || if state.on { "an" } else { "aus" }.into());
        }
        if let Some(now) = state.problem.as_ref().filter(|now| Some(*now) != problem.as_ref()) {
            faultlog::note("Live", || format!("Meldung: {}", faultlog::nameless(now)));
        }
        // Hands that still finish something after the end don't make it look alive.
        if !state.on {
            state.phase = Phase::Off;
            state.dictating = false;
            state.level = 0.0;
        }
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
        if let Some(percent) = crate::speech::setup::hearing_loads(app) {
            return Err(format!("Ich lade mein Gehör noch, {percent} %. Danach geht NOVA Live."));
        }
        return Err("Für NOVA Live braucht NOVA die Offline-Spracherkennung. Du lädst sie in den Einstellungen bei „Sprache auf diesem PC“.".into());
    }
    // One that is still winding down lets go of the microphone and recognizer first.
    let deadline = Instant::now() + Duration::from_secs(3);
    let stop = loop {
        let mut session = lock(&SESSION);
        match session.as_ref() {
            Some(running) if !running.load(Ordering::SeqCst) => return Ok(state()),
            Some(running) if goes_on_after_all(running) => {
                let running = running.clone();
                drop(session);
                update(app, |state| *state = LiveState { on: true, phase: Phase::Starting, since: Some(now_ms()), ..OFF });
                crate::assistant::ready_for_live(app);
                crate::voice::end_for_live(app, &running);
                return Ok(state());
            }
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
    let own = app.clone();
    std::thread::Builder::new()
        .name("nova-live".into())
        .spawn(move || run(&own, &stop))
        .map_err(|e| {
            // The windows have heard that it starts.
            update(app, |state| *state = OFF);
            *lock(&SESSION) = None;
            format!("NOVA Live startet nicht: {e}")
        })?;
    Ok(state())
}

/// On, off and on again while the recognizer loads, which can take half a minute the first time:
/// nothing to wait for, or to be told to try again for. The one that loads goes on.
fn goes_on_after_all(ended: &AtomicBool) -> bool {
    let loads = LOADS.load(Ordering::SeqCst);
    if loads {
        ended.store(false, Ordering::SeqCst);
    }
    loads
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
    // Before the next session may begin, or it would be the one that looks ended.
    stop.store(true, Ordering::SeqCst);
    update(app, |state| {
        // Off, both only say why it ended by itself: not what the last phrase came to.
        *state = LiveState { problem: outcome.err(), did: state.did.take(), heard: std::mem::take(&mut state.heard), complete: true, ..OFF };
    });
    let mut session = lock(&SESSION);
    if session.as_ref().is_some_and(|ours| Arc::ptr_eq(ours, stop)) {
        *session = None;
    }
}

/// What the ear passes to the hands.
enum Heard {
    Partial(String),
    Final(String, When),
}

/// When a phrase was said: the hands may still have been busy with another one then.
#[derive(Debug, Clone, Copy)]
struct When {
    began: Option<Instant>,
    heard: Instant,
}

impl When {
    fn just_now() -> Self {
        Self { began: stt::live::began(), heard: Instant::now() }
    }
}

/// The hands do something right now: opening an app or finding a song takes them seconds, and what
/// is said meanwhile waits.
static BUSY: AtomicBool = AtomicBool::new(false);
/// When a "Stopp" was heard that the hands haven't come to yet, because they were busy. What was
/// said before it isn't done any more.
static HALTED: Mutex<Option<Instant>> = Mutex::new(None);

fn halted() -> bool {
    lock(&HALTED).is_some()
}

/// The ear passes this on to the hands. If it is a "Stopp" and they are busy, it counts at once.
fn stops_the_hands<R: Runtime>(app: &AppHandle<R>, text: &str, when: When) {
    if BUSY.load(Ordering::SeqCst) && calls_off(text) {
        *lock(&HALTED) = Some(when.heard);
        crate::agent::cancel_run(app);
        crate::control::stop(app);
    }
}

/// The beginning of a sentence that waits for its rest: shown together with what comes.
static HELD: Mutex<String> = Mutex::new(String::new());

fn with_held(text: String) -> String {
    let held = lock(&HELD);
    if held.is_empty() { text } else { command::joined(&held, &text) }
}

fn listen<R: Runtime>(app: &AppHandle<R>, stop: &Arc<AtomicBool>) -> Result<(), String> {
    LOADS.store(true, Ordering::SeqCst);
    let loaded = stt::take(app);
    let ended = {
        let _session = lock(&SESSION);
        LOADS.store(false, Ordering::SeqCst);
        stop.load(Ordering::SeqCst)
    };
    let mut recognizer = loaded.map_err(|e| deaf("startet nicht", &e))?;
    if ended {
        stt::give_back(app, recognizer);
        return Ok(());
    }
    let (to_hands, inbox) = mpsc::channel::<Heard>();
    // Nothing is left of the session before, whose hands may still be finishing something.
    lock(&HELD).clear();
    lock(&NEXT).clear();
    *lock(&HANDED) = None;
    *lock(&AHEAD) = None;
    *lock(&HALTED) = None;
    stt::live::PATIENT.store(false, Ordering::SeqCst);
    {
        let (app, stop) = (app.clone(), stop.clone());
        std::thread::Builder::new().name("nova-live-hands".into()).spawn(move || hands(&app, &stop, inbox)).map_err(|e| e.to_string())?;
    }
    #[cfg(debug_assertions)]
    say_from_file(app, stop, to_hands.clone());
    let mut loudest = 0f32;
    let mut level_sent = Instant::now();
    let mut level_shown = 0f32;
    let mut last_words = Instant::now();
    let mut sound = Sound::NoneYet(Instant::now());
    let mut hear = |event| match event {
        stt::live::LiveEvent::Listening => update(app, |state| {
            state.phase = Phase::Listening;
            state.problem = None;
        }),
        stt::live::LiveEvent::Level(peak) => {
            match sound.next(peak) {
                Some(true) => update(app, |state| state.problem = Some(silent_microphone())),
                Some(false) => update(app, |state| state.problem = state.problem.take().filter(|problem| *problem != silent_microphone())),
                None => {}
            }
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
            if last_words.elapsed() >= IDLE_END {
                if working(app) {
                    // Whoever waits for NOVA to be done has nothing to say meanwhile.
                    last_words = Instant::now();
                } else if !stop.swap(true, Ordering::SeqCst) {
                    update(app, |state| state.did = Some("Zehn Minuten war es still, darum habe ich NOVA Live beendet.".into()));
                }
            }
        }
        // The PC is locked, or another account is in front: whoever talks in the room now is not
        // to use what belongs to somebody else, and on a screen that takes no input nothing works
        // anyway. It is no talk that keeps Live on either.
        stt::live::LiveEvent::Partial(_) if crate::wake::mic::pc_locked() => {}
        stt::live::LiveEvent::Final(ref text) if !stops_at_least(text) && crate::wake::mic::pc_locked() => {
            faultlog::note("Live", || "nicht beachtet, der PC ist gesperrt".into());
            quiet_again(app);
        }
        // NOVA's own voice (a reply read aloud) is not the user's. "Stopp" and "Live beenden"
        // count all the same: they are what someone says who has heard enough. And in headphones
        // the microphone doesn't hear NOVA at all.
        stt::live::LiveEvent::Partial(_) if crate::wake::hears_nova(app, stt::live::began()) => {}
        stt::live::LiveEvent::Final(ref text) if crate::wake::hears_nova(app, stt::live::began()) && !stops_at_least(text) && !crate::wake::barge::only_the_user_hears(app) => {
            faultlog::note("Live", || format!("nicht beachtet, NOVA spricht gerade selbst: {}", for_the_log(text)));
            quiet_again(app);
        }
        stt::live::LiveEvent::Nothing => quiet_again(app),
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
            faultlog::note("Live", || match &shown {
                shown if writes => format!("beim Diktieren gehört ({} Zeichen)", shown.chars().count()),
                shown => format!("gehört{}: {}", if working(app) { ", während NOVA arbeitet" } else { "" }, for_the_log(shown)),
            });
            // The end of Live doesn't wait behind what the hands do right now: opening an app takes
            // seconds. Only a wish that was just said still goes first ("Mal ein Haus … Live beenden").
            let over = !writes && command::enough(&text) && !command::is_halt(&text) && lock(&HELD).is_empty();
            update(app, |state| {
                state.heard = shown;
                state.complete = true;
                if over {
                    state.did = None;
                    state.problem = None;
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
            let when = When::just_now();
            // "Stopp" doesn't wait behind them either.
            if !writes {
                stops_the_hands(app, &text, when);
            }
            let _ = to_hands.send(Heard::Final(text, when));
        }
    };
    let mut broke_down: Option<Instant> = None;
    let outcome = loop {
        match stt::live::listen(&mut recognizer, stop, &mut hear) {
            // Its process ended, as a graphics driver does to it now and then: a new one goes on.
            // Not when that one breaks down right away as well.
            Err(stt::dictation::Failure::Recognizer(why)) if !stop.load(Ordering::SeqCst) && broke_down.is_none_or(|at| at.elapsed() > Duration::from_secs(60)) => {
                broke_down = Some(Instant::now());
                faultlog::note("Live", || format!("Erkennung ausgefallen, sie startet neu: {why}"));
                update(app, |state| state.phase = Phase::Starting);
                stt::discard(app, recognizer);
                recognizer = stt::take(app).map_err(|e| deaf("ausgefallen", &e))?;
            }
            outcome => break outcome,
        }
    };
    // The hands finish what they are doing and stop with the channel.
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
                stt::dictation::Failure::Recognizer(error) => deaf("ausgefallen", &error),
            })
        }
    }
}

/// "Stopp", "Live beenden", "Sei still": counts whoever says it, and whenever.
fn stops_at_least(text: &str) -> bool {
    command::enough(text) || command::hushes(text)
}

/// The recognizer doesn't start or broke down. Why is English with codes in it: for the log.
fn deaf(how: &str, why: &str) -> String {
    faultlog::note("Live", || format!("Spracherkennung {how}: {why}"));
    crate::voice::VoiceError::new(crate::voice::Trouble::OfflineFailed, "").message
}

fn silent_microphone() -> String {
    crate::voice::VoiceError::new(crate::voice::Trouble::MicrophoneSilent, "").message
}

/// Whether the microphone gives any sound at all. A muted one opens like any other, and NOVA would
/// seem to listen and never answer.
#[derive(Debug, PartialEq)]
enum Sound {
    NoneYet(Instant),
    /// The user was told.
    Missed,
    Heard,
}

impl Sound {
    /// Some microphones give nothing while nobody speaks, so not at once.
    const TOLD_AFTER: Duration = Duration::from_secs(10);

    /// True: tell the user. False: there it is after all.
    fn next(&mut self, peak: f32) -> Option<bool> {
        let heard = peak >= crate::voice::DEAD_MICROPHONE;
        let (next, tell) = match self {
            Sound::NoneYet(since) if !heard && since.elapsed() >= Self::TOLD_AFTER => (Sound::Missed, Some(true)),
            Sound::Missed if heard => (Sound::Heard, Some(false)),
            Sound::NoneYet(_) if heard => (Sound::Heard, None),
            _ => return None,
        };
        *self = next;
        tell
    }
}

/// What was being said came to nothing: the words so far don't stay up as if more came.
fn quiet_again<R: Runtime>(app: &AppHandle<R>) {
    if lock(&STATE).phase == Phase::Hearing {
        update(app, |state| {
            if state.phase == Phase::Hearing {
                state.phase = Phase::Listening;
            }
        });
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
                let _ = to_hands.send(Heard::Final(said.trim().to_string(), When::just_now()));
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
        MicError::Other(code) => {
            faultlog::note("Live", || format!("Mikrofon: {code}"));
            "Das Mikrofon lässt sich gerade nicht öffnen. Vielleicht hat es ein anderes Programm. Versuch es gleich noch mal.".into()
        }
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
    /// The browser window whose page turned out to have none, a moment ago while the words came.
    without_field: Option<isize>,
    /// The site NOVA Live opened last ("Öffne Pinterest", then "Such nach …").
    opened: Option<(Site, Instant)>,
    /// When it opened a program last: a search is for that one then.
    started: Option<Instant>,
    /// The browser among them: "Öffne Chrome und geh auf YouTube" is about Chrome, whatever
    /// browser Windows opens links with.
    browser: Option<(&'static str, Instant)>,
    /// "Such auf YouTube nach …": the rest is still to come.
    held: Option<Held>,
    /// What was done last, for "nochmal" and "noch mehr".
    last: Option<deeds::Last>,
    /// That and `ENDED` as they were before the AI got its last request (`forget_talk`).
    before_that: (Option<deeds::Last>, Option<Instant>),
    /// The phrase before this one.
    before: Option<Before>,
    /// The AI got a request, and hasn't begun with it yet.
    handed: bool,
    /// A new wish came instead of an answer to NOVA's question: what NOVA works on may end, but
    /// asks nothing more.
    moved_on: bool,
    /// A dictation runs.
    writing: Option<writing::Dictation>,
}

/// Something that was said and isn't done yet.
struct Held {
    text: String,
    why: Waiting,
    /// It waits until then, longer while somebody is still talking.
    until: Instant,
    since: Instant,
    when: When,
    /// What it begins with is under way already ("Öffne Paint und …").
    ahead: Option<Ahead>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    /// It is half a sentence.
    Half,
    /// NOVA asked for the rest already ("Was soll ich öffnen?").
    Asked,
    /// It is whole as it is, but there may be more to it ("Mal ein Haus" – "mit einem roten Dach").
    More,
}

/// What was opened (none: it didn't work), and which window was in front before that.
struct Ahead {
    did: Option<String>,
    front: Option<isize>,
}

struct Before {
    text: String,
    when: When,
    done: Instant,
    did: Option<String>,
}

/// So long the rest of a sentence may take (after the quiet that ended its beginning), and from
/// one word to the next once it comes.
const BREATH: Duration = Duration::from_millis(1700);
const STILL_TALKING: Duration = Duration::from_millis(2500);
/// So long NOVA waits for an answer to its question.
const ANSWER: Duration = Duration::from_secs(8);
/// A phrase ends after a third of a second of quiet, so that a command is done at once. In a
/// longer wish that is only a breath: what is for the AI, which takes seconds anyway, waits this
/// much longer, and as long as somebody is still talking.
const MORE: Duration = Duration::from_millis(450);
/// But not for ever: with a video running somebody is always talking. A phrase is cut at twelve
/// seconds, so after so long nothing more came of it; and no wish is longer than that.
const LONGEST_WAIT: Duration = Duration::from_secs(15);
const LONGEST_WISH: Duration = Duration::from_secs(30);
/// While something waits for the AI to begin or to be done, that is looked at this often.
const LOOK_AGAIN: Duration = Duration::from_millis(150);

/// The breath begins with the end of the phrase, not when the hands are done with what is before
/// it or have opened what it begins with: whoever goes on talking has done so by then.
fn more_until(when: When) -> Instant {
    when.heard + MORE
}

/// What the hands turn to next.
enum Turn {
    Heard(Heard),
    /// What is held has waited long enough.
    HeldIsDue,
    /// Nothing new: how far is the AI, and is there a wish that waited for it?
    Look,
    Over,
}

/// Waits for the next words, but not longer than what is held may wait. `look`: something waits
/// for the AI. `talking`: somebody is, so what is held goes on waiting.
fn next_turn(inbox: &Receiver<Heard>, held: Option<&Held>, look: bool, talking: &dyn Fn() -> bool) -> Turn {
    loop {
        let now = Instant::now();
        if held.is_some_and(|held| now >= held.until && (now >= held.until + LONGEST_WAIT || !talking())) {
            // The words of a phrase are sent before nobody counts as talking any more.
            return inbox.try_recv().map_or(Turn::HeldIsDue, Turn::Heard);
        }
        let wait = held.map(|held| held.until.saturating_duration_since(now).max(Duration::from_millis(40))).into_iter().chain(look.then_some(LOOK_AGAIN)).min();
        let Some(wait) = wait else { return inbox.recv().map_or(Turn::Over, Turn::Heard) };
        match inbox.recv_timeout(wait) {
            Ok(heard) => return Turn::Heard(heard),
            Err(RecvTimeoutError::Disconnected) => return Turn::Over,
            Err(RecvTimeoutError::Timeout) if look => return Turn::Look,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn hands<R: Runtime>(app: &AppHandle<R>, stop: &Arc<AtomicBool>, inbox: Receiver<Heard>) {
    com();
    let mut memory = Hands::default();
    // Live was ended in the middle of a dictation and started anew: commands don't wait that long.
    stt::live::PATIENT.store(false, Ordering::SeqCst);
    let talking = || stt::live::UNDER_WAY.load(Ordering::SeqCst);
    while !stop.load(Ordering::SeqCst) {
        let look = memory.handed || !lock(&NEXT).is_empty();
        BUSY.store(false, Ordering::SeqCst);
        let turn = next_turn(&inbox, memory.held.as_ref(), look, &talking);
        BUSY.store(!matches!(turn, Turn::Heard(Heard::Partial(_))), Ordering::SeqCst);
        let first = match turn {
            Turn::Heard(heard) => heard,
            Turn::HeldIsDue => {
                held_is_due(app, stop, &mut memory);
                continue;
            }
            Turn::Look => {
                has_begun(app, &mut memory);
                if !working(app) {
                    memory.moved_on = false;
                } else if memory.moved_on {
                    crate::agent::answer_pending(app, false);
                }
                next_wish(app, stop, &mut memory);
                continue;
            }
            Turn::Over => break,
        };
        let mut batch = vec![first];
        batch.extend(inbox.try_iter());
        // Every finished phrase counts; of the words in between only the newest.
        let last_final = batch.iter().rposition(|h| matches!(h, Heard::Final(..)));
        let newest_partial = batch.iter().rposition(|h| matches!(h, Heard::Partial(_))).filter(|p| last_final.is_none_or(|f| *p > f));
        for (index, heard) in batch.into_iter().enumerate() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            match heard {
                Heard::Partial(text) if Some(index) == newest_partial => {
                    let said = match &mut memory.held {
                        Some(held) => {
                            if held.why != Waiting::More {
                                held.until = held.until.max(Instant::now() + STILL_TALKING);
                            }
                            command::joined(&held.text, &text)
                        }
                        None => text,
                    };
                    // While NOVA works the page in front may be the one it works in.
                    if memory.writing.is_none() && !working(app) {
                        type_along(&mut memory, &said);
                    }
                }
                Heard::Partial(_) => {}
                Heard::Final(text, when) => {
                    phrase(app, stop, &mut memory, &text, when);
                    memory.field = None;
                    memory.typed = None;
                    memory.no_field = false;
                    memory.without_field = None;
                }
            }
        }
    }
    BUSY.store(false, Ordering::SeqCst);
    // Live may have been started anew while the last command was still running: what is there
    // now belongs to the new hands.
    if lock(&SESSION).as_ref().is_some_and(|now| !Arc::ptr_eq(now, stop)) {
        return;
    }
    lock(&HELD).clear();
    lock(&NEXT).clear();
    clicks::hide_numbers(app);
    if memory.writing.is_some() {
        writing::end(app, &mut memory);
    }
}

/// A finished phrase: part of a dictation, the rest of a sentence, half of one, or a wish.
fn phrase<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str, when: When) {
    // A cough, a chair: nothing was said, and a sentence that waits goes on waiting.
    if memory.writing.is_none() && command::normalize(text).is_empty() && !command::unfinished(text) {
        update(app, |state| state.phase = Phase::Listening);
        return;
    }
    // What the phrase before came to is over. Without this, the same twice ("Angehalten", "Was
    // soll ich öffnen?") would look to the island like the one it has shown already.
    update(app, |state| {
        state.did = None;
        state.problem = None;
    });
    let stops = lock(&HALTED).take_if(|at| *at == when.heard).is_some();
    if memory.writing.is_none() && (stops || lock(&HALTED).is_some_and(|at| when.heard < at)) {
        if !stops {
            return update(app, |state| state.phase = Phase::Listening);
        }
        // It ended what the hands were doing, and this is the rest of it.
        lock(&HELD).clear();
        memory.held = None;
        // Said once more after that, it isn't impatience.
        memory.before = None;
        clicks::hide_numbers(app);
        halt(app);
        return show(app, Some("Angehalten".into()), None);
    }
    if memory.writing.is_some() && !writing::heard(app, memory, text) {
        return;
    }
    lock(&HELD).clear();
    let held = memory.held.take();
    // "Was soll ich öffnen?" – "Vergiss es." And "Mal ein Haus" – "Stopp", before it began.
    let not_that = matches!(command::normalize(text).as_str(), "nichts" | "egal" | "schon gut" | "doch nicht" | "nein");
    if held.as_ref().is_some_and(|held| calls_off(text) || (held.why == Waiting::Asked && not_that)) && !working(app) {
        lock(&NEXT).clear();
        if crate::wake::nova_speaks(app) {
            crate::assistant::be_quiet(app);
        }
        let did = stops_the_video(memory, held.as_ref().map(|held| held.text.as_str()), text);
        return show(app, Some(did.unwrap_or_else(|| "Okay".into())), None);
    }
    // "Nein, mal eine Katze" turns the work round, whatever else is waiting.
    let turns_round = working(app) && matches!(command::meanwhile(text), command::Meanwhile::Instead(_) | command::Meanwhile::End);
    let (whole, since, ahead) = match held {
        Some(held) if !turns_round && goes_with(&held, text) => (with_the_rest(&held, text), held.since, held.ahead),
        held => {
            // It was whole, and this is something else: both count, one after the other.
            if let Some(held) = held.filter(|held| held.why == Waiting::More && !calls_off(text)) {
                finish(app, stop, memory, &held.text, held.when, held.ahead);
            }
            (searched_on(memory.before.as_ref(), text, when).unwrap_or_else(|| text.trim().to_string()), Instant::now(), None)
        }
    };
    // The ear had shown it together with what was held.
    if lock(&STATE).heard != whole {
        update(app, |state| state.heard.clone_from(&whole));
    }
    // Stopped at once; but there may be more to the new wish than its first words.
    let whole = match command::meanwhile(&whole) {
        command::Meanwhile::Instead(wish) if working(app) && !command::is_halt(&whole) && command::beside_work(&whole).is_none() => {
            make_room(app, &wish);
            wish
        }
        _ => whole,
    };
    if let Some(before) = memory.before.as_ref().filter(|before| out_of_impatience(before, &whole, when)) {
        return show(app, before.did.clone(), None);
    }
    if command::unfinished(&whole) {
        lock(&HELD).clone_from(&whole);
        update(app, |state| state.complete = false);
        memory.held = Some(Held { text: whole, why: Waiting::Half, until: Instant::now() + BREATH, since, when, ahead });
        return;
    }
    if since.elapsed() < LONGEST_WISH && may_go_on(app, &whole) {
        lock(&HELD).clone_from(&whole);
        // What opens needs its time, so that begins now.
        let ahead = ahead.or_else(|| opens(app, memory, &whole));
        if !stt::live::UNDER_WAY.load(Ordering::SeqCst) {
            update(app, |state| state.phase = Phase::Listening);
        }
        // The breath is not for nothing: what the wish needs next is looked for already.
        match wanted(&whole) {
            // "Spiel Minecraft" may be a game installed since NOVA read the list of apps.
            Some(Wanted::Music(name, "song")) => drop(tools::find_app(app, &name)),
            Some(_) => {}
            None if ahead.is_none() && !working(app) && command::about_the_screen(&whole) && command::parse(&whole) == Parsed::Ai => crate::control::view::ask_ahead(),
            None => {}
        }
        memory.held = Some(Held { text: whole, why: Waiting::More, until: more_until(when), since, when, ahead });
        return;
    }
    finish(app, stop, memory, &whole, when, ahead);
}

/// All of it was said: does it, and remembers that it did.
fn finish<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str, when: When, ahead: Option<Ahead>) {
    act(app, stop, memory, text, ahead);
    memory.before = Some(Before { text: text.to_string(), when, done: Instant::now(), did: lock(&STATE).did.clone() });
}

/// "Stopp", "Stopp, das ist falsch", but not "Stopp, mach das Dach blau".
fn calls_off(text: &str) -> bool {
    command::is_halt(text) || (command::says_stop(text) && command::meanwhile(text) == command::Meanwhile::Nothing)
}

fn goes_with(held: &Held, text: &str) -> bool {
    if calls_off(text) {
        return false;
    }
    match held.why {
        // Whole as it is: any command after it stands for itself.
        Waiting::More => !command::stands_alone(text),
        // The answer to "Was soll ich schreiben?" can be as long as it likes.
        Waiting::Asked if text.split_whitespace().count() > 10 && !dictate::waits(&held.text) => false,
        Waiting::Half | Waiting::Asked => !command::starts_anew(&held.text, text),
    }
}

fn with_the_rest(held: &Held, text: &str) -> String {
    // Said twice in one breath, it is meant once.
    if command::normalize(&held.text) == command::normalize(text) {
        return held.text.clone();
    }
    // What is written down keeps its full stops and commas.
    if held.why == Waiting::More && command::is_writing(&held.text) {
        return format!("{} {}", held.text.trim(), text.trim());
    }
    command::joined(&held.text, text)
}

/// Whether more may come after this, so that it is worth a short wait: a wish for the AI, or
/// words to write down. Everything else NOVA does the moment it is said.
fn may_go_on<R: Runtime>(app: &AppHandle<R>, text: &str) -> bool {
    let a_number = || clicks::numbers_shown() && (clicks::chosen(text).is_some() || clicks::not_wanted(text));
    // "Spiel es ab". But "Spiel Lofi" may go on with "auf YouTube".
    let at_once = || wanted(text) == Some(Wanted::Start);
    // What is said to NOVA's work stops it, turns it round or is nothing: all at once.
    let to_its_work = || working(app) && command::meanwhile(text) != command::Meanwhile::After;
    command::may_have_more(text) && !a_number() && !at_once() && !to_its_work()
}

/// "Such nach roten" – "Schuhen", "Such nach Lofi" – "auf YouTube": at the breath NOVA was
/// quicker. Once more with all of it.
fn searched_on(before: Option<&Before>, text: &str, when: When) -> Option<String> {
    let before = before.filter(|before| matches!(command::parse_all(&before.text).last(), Some(Parsed::Fast(Command::Search { .. }))))?;
    let in_one_breath = when.began.is_some_and(|at| at < before.when.heard + Duration::from_millis(700));
    let there = command::elsewhere(text) && when.heard < before.when.heard + Duration::from_secs(8);
    (there || in_one_breath && command::more_to_look_for(text)).then(|| command::joined(&before.text, text))
}

/// "Öffne YouTube … öffne YouTube": said again because nothing had happened yet. Once is enough,
/// but for what one does several times ("Runter, runter").
fn out_of_impatience(before: &Before, text: &str, when: When) -> bool {
    when.heard < before.done && command::normalize(&before.text) == command::normalize(text) && command::parse_all(text).iter().all(command::once_is_enough)
}

/// The rest never came. What was said may do as it is ("Scroll runter und …"); if not, NOVA asks
/// for the rest instead of puzzling the AI with half a sentence.
fn held_is_due<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands) {
    let Some(held) = memory.held.take() else { return };
    lock(&HELD).clear();
    match held.why {
        Waiting::Asked => return update(app, |state| state.phase = Phase::Listening),
        Waiting::More => return finish(app, stop, memory, &held.text, held.when, held.ahead),
        Waiting::Half => {}
    }
    let text = command::without_dangling(&held.text).to_string();
    let does = command::parse_all(&text).iter().any(|p| matches!(p, Parsed::Fast(_)));
    match command::asks_back(&text).filter(|_| !does && !working(app)) {
        Some(question) => {
            show(app, Some(question.into()), None);
            update(app, |state| state.complete = true);
            memory.held = Some(Held { until: Instant::now() + ANSWER, why: Waiting::Asked, ..held });
        }
        None => {
            update(app, |state| state.complete = true);
            finish(app, stop, memory, &text, held.when, held.ahead);
        }
    }
}

/// "Such nach einem Por…": the words go into the page's search field as they come.
fn type_along(memory: &mut Hands, text: &str) {
    let said = command::normalize(text);
    let Some(query) = command::to_type_along(&said) else { return };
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
                // One that was still on its way may have it by the end of the sentence.
                memory.without_field = Some(browser.hwnd).filter(|_| !crate::shell::opened_within(Duration::from_secs(6)));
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

/// The request the AI got last, until its work on it begins: NOVA's page takes a moment.
static HANDED: Mutex<Option<Handed>> = Mutex::new(None);
/// One the user stopped before that: it must not begin any more.
static CALLED_OFF: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// When the AI's last work ended.
static ENDED: Mutex<Option<Instant>> = Mutex::new(None);
/// The AI's last request turned out to be none (`not_meant`).
static NOT_MEANT: AtomicBool = AtomicBool::new(false);
/// Wishes said while NOVA works: they come after, one by one.
static NEXT: Mutex<VecDeque<(String, Instant)>> = Mutex::new(VecDeque::new());
const MOST_WISHES: usize = 8;
/// A wish that waited longer has been forgotten by whoever said it.
const WISH_LASTS: Duration = Duration::from_secs(5 * 60);

struct Handed {
    text: String,
    since: Instant,
    /// The page has been there since then to begin with it.
    at: Instant,
}

/// The page begins with a request at once, or after the answer before it has let go. After so
/// long it won't any more.
const BEGINS_WITHIN: Duration = Duration::from_secs(8);
/// Right after NOVA's start the page itself still loads, on a slow PC for quite a while.
const PAGE_LOADS: Duration = Duration::from_secs(30);

impl Handed {
    fn pending(&mut self, page_ready: bool) -> bool {
        if !page_ready && self.since.elapsed() < PAGE_LOADS {
            self.at = Instant::now();
        }
        self.at.elapsed() < BEGINS_WITHIN
    }
}

/// NOVA works on something, or is about to.
fn working<R: Runtime>(app: &AppHandle<R>) -> bool {
    // In this order: a request counts as running before it stops counting as handed on.
    let pending = lock(&HANDED).as_mut().is_some_and(|handed| handed.pending(crate::assistant::page_ready(app)));
    pending || crate::agent::busy(app)
}

/// The page passes a request on to the AI in a moment, and then the island shows what the AI
/// does. Should it get stuck on the way, the user hears of it instead of waiting for nothing.
fn has_begun<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands) {
    if !memory.handed {
        return;
    }
    let ready = crate::assistant::page_ready(app);
    let stuck = {
        let mut handed = lock(&HANDED);
        if handed.as_mut().is_some_and(|request| request.pending(ready)) {
            return;
        }
        handed.take()
    };
    memory.handed = false;
    if let Some(stuck) = stuck {
        // The user is about to say it again. Should the page still come to it, that would be twice.
        *lock(&CALLED_OFF) = Some((stuck.text, Instant::now()));
        crate::assistant::load_page_again(app);
        show(app, None, Some("Das ist bei mir hängen geblieben. Sag es bitte noch einmal.".into()));
    } else {
        update(app, |state| {
            if state.phase == Phase::Thinking {
                state.phase = Phase::Listening;
            }
        });
    }
}

/// What NOVA works on, in the words it was asked with. What was stopped and only lets go isn't
/// worked on: "Stopp … mal ein Haus" is that house once more.
fn works_on<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let handed = lock(&HANDED).as_ref().map(|handed| handed.text.clone());
    handed.or_else(|| crate::agent::working_on(app).filter(|_| !input::stopped()))
}

fn halt<R: Runtime>(app: &AppHandle<R>) {
    lock(&NEXT).clear();
    let handed = lock(&HANDED).take();
    if let Some(handed) = handed {
        *lock(&CALLED_OFF) = Some((handed.text, Instant::now()));
    }
    crate::agent::cancel_run(app);
    crate::control::stop(app);
    crate::assistant::be_quiet(app);
}

/// Where a request that the AI begins with comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// From Live, which has tried what NOVA can do without the AI.
    Live,
    /// From Live, but the user has said "Stopp" since.
    CalledOff,
    Elsewhere,
}

/// The AI begins with `request`.
pub fn taken_up(request: &str) -> From {
    let request = request.trim();
    let called_off = lock(&CALLED_OFF).take();
    if called_off.is_some_and(|(text, at)| text == request && at.elapsed() < PAGE_LOADS) {
        return From::CalledOff;
    }
    let mut handed = lock(&HANDED);
    if handed.as_ref().is_some_and(|handed| handed.text == request) {
        *handed = None;
        return From::Live;
    }
    From::Elsewhere
}

/// NOVA's page did something else with it ("Neuer Chat"): nothing to wait for.
pub fn not_taken_up() {
    *lock(&HANDED) = None;
}

/// The AI answered a request with nothing at all: talk in the room, a sentence of a video.
pub fn not_meant() {
    NOT_MEANT.store(true, Ordering::SeqCst);
}

/// "Weiter", "Nochmal" and "Stopp" after such talk are about what was before it.
fn forget_talk(memory: &mut Hands) {
    if NOT_MEANT.swap(false, Ordering::SeqCst) {
        (memory.last, *lock(&ENDED)) = std::mem::take(&mut memory.before_that);
    }
}

/// "Stopp" while NOVA only puzzles over a sentence of the video: it is for the video. With a wish
/// ("Mal ein Haus") it is for NOVA, and the music goes on.
fn stops_the_video(memory: &mut Hands, heard: Option<&str>, stopp: &str) -> Option<String> {
    heard.filter(|heard| command::may_be_talk(heard))?;
    let Done::Did(what) = deeds::halt(stopp, None) else { return None };
    (what == "Pause").then(|| {
        memory.last = Some(deeds::Last::Command(Command::Media("pause"), Instant::now()));
        what
    })
}

/// A request is over: what was said meanwhile comes now (`next_wish`), unless the user took over.
pub fn work_done() {
    *lock(&ENDED) = Some(Instant::now());
    let (on, stopped) = (on(), input::stopped_at());
    // "Stopp … mal eine Blume": what was stopped takes a moment to let go, and the wish that came
    // after the stop has waited for just that.
    lock(&NEXT).retain(|(_, said)| on && still_wanted(*said, stopped));
}

fn still_wanted(said: Instant, stopped: Option<Instant>) -> bool {
    stopped.is_none_or(|at| said > at)
}

/// The user took mouse or keyboard back, and the work has stopped. Whoever only clicked beside it
/// would wait for the rest otherwise.
pub fn taken_back<R: Runtime>(app: &AppHandle<R>) {
    update(app, says_why_it_stopped);
}

fn says_why_it_stopped(state: &mut LiveState) {
    if state.on {
        state.did = Some("Angehalten, weil du Maus oder Tastatur benutzt hast.".into());
        state.problem = None;
    }
}

/// The wishes that waited, until one of them is the AI's.
fn next_wish<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands) {
    // NOVA's page closes the last answer first.
    if lock(&ENDED).is_some_and(|at| at.elapsed() < Duration::from_millis(300)) {
        return;
    }
    while !stop.load(Ordering::SeqCst) && !halted() && !working(app) {
        let next = lock(&NEXT).pop_front();
        let Some((text, said)) = next else { return };
        if said.elapsed() < WISH_LASTS {
            update(app, |state| {
                state.heard.clone_from(&text);
                state.complete = true;
            });
            act(app, stop, memory, &text, None);
        }
    }
}

/// Heard while NOVA works on something. What is left to do now, if anything.
fn heard_at_work<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> Option<String> {
    use command::Meanwhile;
    let stops = |memory: &mut Hands| {
        let heard = works_on(app);
        halt(app);
        stops_the_video(memory, heard.as_deref(), text).or_else(|| Some("Angehalten".to_string()))
    };
    let did = if command::is_halt(text) {
        stops(memory)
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
            Meanwhile::Nothing if command::says_stop(text) => stops(memory),
            Meanwhile::Nothing => None,
            // On NOVA's own "Erlauben", too: that takes the user's hand. Later it would be some other button.
            Meanwhile::After if crate::agent::asks(app) && matches!(command::parse(text), Parsed::Fast(Command::Click { .. })) => None,
            Meanwhile::After => {
                let wish = command::afterwards(text);
                let now = works_on(app);
                let the_same = now.as_deref().is_some_and(|now| command::normalize(now) == command::normalize(wish));
                // NOVA waits for a click on "Erlauben", and the wish would wait with it for as long
                // as nobody clicks. Whoever wants something else doesn't want that: a no, never a
                // yes. Talk in the room (`Nothing`) leaves the question where it is.
                let withdrawn = !the_same && !command::about_the_question(text) && crate::agent::answer_pending(app, false);
                memory.moved_on |= withdrawn;
                let mut next = lock(&NEXT);
                next.retain(|(_, said)| said.elapsed() < WISH_LASTS);
                let after = queue(&mut next, now.as_deref(), wish);
                Some(if withdrawn { format!("Okay, das lasse ich. {after}") } else { after })
            }
            Meanwhile::Instead(wish) => {
                make_room(app, &wish);
                return Some(wish);
            }
        }
    };
    match did {
        Some(did) => show(app, Some(did), None),
        None => update(app, |state| {
            state.phase = Phase::Listening;
            state.problem = None;
        }),
    }
    None
}

/// "Nein, mal eine Katze": what NOVA works on ends at once.
fn make_room<R: Runtime>(app: &AppHandle<R>, wish: &str) {
    halt(app);
    // What runs lets go first, or the AI would say it is still busy.
    let until = Instant::now() + Duration::from_secs(5);
    while working(app) && !halted() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(40));
    }
    update(app, |state| wish.clone_into(&mut state.heard));
}

/// Puts a wish behind the others; `now` is what NOVA works on. What to tell the user.
fn queue(next: &mut VecDeque<(String, Instant)>, now: Option<&str>, wish: &str) -> String {
    let said = command::normalize(wish);
    // "Mal ein Haus … mal ein Haus!", because nothing is to be seen yet: one house. "Noch eins"
    // is one more.
    let again = |other: &str| !said.split(' ').any(|w| w.starts_with("noch")) && command::normalize(other) == said;
    if now.is_some_and(again) {
        return "Bin schon dabei.".into();
    }
    if !next.iter().any(|(waits, _)| again(waits)) {
        if next.len() >= MOST_WISHES {
            return "Ich habe schon acht Wünsche auf der Liste.".into();
        }
        next.push_back((wish.to_string(), Instant::now()));
    }
    format!("Danach: {wish}")
}

/// "Öffne Paint und mal ein Haus": Paint comes up now, the AI gets the rest.
fn opens<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> Option<Ahead> {
    let Some(Command::Open(name)) = command::lead(text).filter(|_| !working(app)) else { return None };
    update(app, |state| state.phase = Phase::Doing);
    let front = input::foreground();
    let did = match open(app, memory, &name) {
        Ok(Done::Did(did)) => Some(did),
        _ => None,
    };
    update(app, |state| {
        if state.on {
            state.did.clone_from(&did);
        }
    });
    Some(Ahead { did, front })
}

fn act<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str, ahead: Option<Ahead>) {
    // For whoever looks at the test version's terminal: what Live understood.
    #[cfg(debug_assertions)]
    eprintln!("[NOVA Live] heard{}: {text}", if working(app) { " while working" } else { "" });
    if halted() {
        return;
    }
    if command::hushes(text) && crate::wake::nova_speaks(app) {
        crate::assistant::be_quiet(app);
        return show(app, Some("Okay".into()), None);
    }
    let left = if working(app) { heard_at_work(app, memory, text) } else { Some(text.to_string()) };
    let Some(text) = left.as_deref() else { return };
    // A stop from now on ends this for good, like the typing of a long text; one from before,
    // which made room for it, doesn't.
    input::errand().run(|| do_it(app, stop, memory, text, ahead));
}

fn do_it<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str, ahead: Option<Ahead>) {
    forget_talk(memory);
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
            Ok(clicks::Picked::Ask(wish, note)) => {
                leave_note(&wish, &note);
                ask_ai(app, memory, &wish);
            }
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
            state.problem = None;
            state.on = false;
            state.phase = Phase::Off;
        });
        return;
    }
    let commands: Vec<Command> = parsed.into_iter().filter_map(|p| if let Parsed::Fast(c) = p { Some(c) } else { None }).collect();
    if commands.is_empty() {
        // "Spiel Lofi auf YouTube", "Spiel Entspannungsmusik": what NOVA knows without the AI too.
        if played(app, memory, text) {
            return;
        }
        let mut did = Vec::new();
        if let Some(Ahead { did: Some(opened), front }) = ahead.or_else(|| opens(app, memory, text)) {
            did.push(opened);
            // The AI gets a picture with it on (`done_ahead`), so it has to be there.
            if !command::draws_on_a_new_sheet(text) {
                wait_for_front(front);
            }
        }
        return over_to_ai(app, memory, text, &did, None);
    }
    // "Nochmal" after something the AI did, or a song.
    if let ([Command::Again(None)], Some(deeds::Last::Asked(wish))) = (commands.as_slice(), memory.last.as_ref()) {
        let wish = wish.clone();
        if !played(app, memory, &wish) {
            ask_ai(app, memory, &wish);
        }
        return;
    }
    if about_the_ais_work(memory, text, &commands) {
        return over_to_ai(app, memory, text, &[], None);
    }
    update(app, |state| state.phase = Phase::Doing);
    let mut did = Vec::new();
    // What the command before this one opened (a search: no name), and what was in front before.
    let mut opening: Option<(Option<String>, Option<isize>)> = None;
    // Live was ended meanwhile, or this was stopped.
    let over = || stop.load(Ordering::SeqCst) || halted();
    for command in commands {
        if over() {
            return;
        }
        let command = match command {
            Command::Again(or) => match deeds::again(memory.last.as_ref(), or.map(|c| deeds::rather_on(*c, memory.last.as_ref(), deeds::music))) {
                Some(command) => command,
                None => return show(app, Some("Es gibt noch nichts zum Wiederholen.".into()), None),
            },
            // "Wechsel zu Word und mach es groß" while Word isn't open starts it: what comes next waits
            // for its window, or it would be done to the one in front now.
            Command::SwitchTo(name) if !deeds::is_open(&name) => Command::Open(name),
            Command::Close(name) if name.is_empty() && command::closes_only_that(text) && front_browser().is_some() => Command::Browser(command::BrowserMove::CloseTab),
            Command::Window { .. } if deeds::ends_zoom(text, memory.last.as_ref()) => Command::Press { keys: "ctrl+0".into(), did: "Normale Größe".into() },
            command => command,
        };
        if command == Command::Halt {
            let since = lock(&ENDED).map(|at| at.elapsed());
            lock(&NEXT).clear();
            if crate::wake::nova_speaks(app) {
                crate::assistant::be_quiet(app);
                did.push("Okay".to_string());
            } else if clicks::numbers_shown() {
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
        // "Öffne Discord und such nach Max": the search is for what just opened. "Such nach
        // Katzen und scroll runter": in the page with what was found.
        // "Öffne Chrome und such nach Katzen" goes along to the browser that is on its way.
        let goes_along = matches!(command, Command::Open(_) | Command::Search { site: Some(_), .. }) || (matches!(command, Command::Search { .. }) && starting(memory));
        if let Some((name, before)) = opening.take_if(|_| elsewhere && !goes_along) {
            match name {
                Some(name) => comes_up(&name, before),
                None => wait_for_front(before),
            }
            if over() {
                return;
            }
        }
        let front = input::foreground();
        match run_command(app, memory, command.clone()) {
            // "Welche Nummer?": what else was said waits for no answer.
            Ok(Done::Did(what)) if matches!(command, Command::Click { .. }) && clicks::numbers_shown() => {
                did.push(what);
                return show(app, Some(did.join(" · ")), None);
            }
            Ok(Done::Did(what)) => {
                did.push(what);
                match &command {
                    Command::Open(name) => opening = Some((Some(name.clone()), front)),
                    Command::Search { .. } => opening = Some((None, front)),
                    _ => {}
                }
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
    // It didn't work because of the "Stopp", or that came right after.
    if halted() {
        return;
    }
    // Stopped with Esc or the mouse: the AI isn't to do it after all.
    if failed.is_some() && input::called_off().is_err() {
        return show(app, None, failed);
    }
    faultlog::note("Live", || failed.as_ref().map_or_else(|| "geht an die KI".to_string(), |why| format!("geht an die KI, weil: {}", faultlog::nameless(why))));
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
        leave_note(text, &notes.join(" "));
    }
    ask_ai(app, memory, text);
}

/// Goes to the AI along with that request. What buttons and windows are called stands in it too: it
/// comes in brackets there, and no name may end them.
fn leave_note(request: &str, note: &str) {
    *lock(&AHEAD) = Some((request.trim().to_string(), note.replace('[', "(").replace(']', ")").replace(char::is_control, " ")));
}

/// What NOVA did or tried already of a request that then went to the AI: the request, and a note.
static AHEAD: Mutex<Option<(String, String)>> = Mutex::new(None);

/// For the AI: which part of `request` is done, or what of it failed. And whether it needs a
/// picture of how it looks now.
pub fn done_ahead(request: &str) -> Option<(String, bool)> {
    let (text, note) = lock(&AHEAD).take().filter(|(text, _)| text == request.trim())?;
    if command::draws_on_a_new_sheet(&text) {
        return Some((format!("{note} It comes up with an empty canvas, and draw waits for it by itself: draw right away, there is nothing to look at yet."), false));
    }
    Some((note, true))
}

/// An app that was just started: until its window is in front (it is elsewhere than `before`)
/// and had a moment to draw. An app that was in front already doesn't change that, so not long.
pub fn wait_for_front(before: Option<isize>) {
    let until = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < until && input::called_off().is_ok() {
        if input::foreground().is_some_and(|now| Some(now) != before) {
            std::thread::sleep(Duration::from_millis(450));
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Until what was opened by this name is in front, for a command that is about it. A big program
/// takes its time, and shows something small of its own first.
fn comes_up(name: &str, before: Option<isize>) {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(8) && input::called_off().is_ok() {
        let front = pc::windows().into_iter().find(|w| w.foreground);
        let named = front.as_ref().is_some_and(|w| goes_by(w, name).is_some());
        let changed = input::foreground() != before;
        // A page in the browser that was in front already, with a title that doesn't say its name.
        let same_browser = !changed && front.as_ref().map(labelled).is_some_and(|w| is_browser(&w));
        if (named && (changed || started.elapsed() > Duration::from_millis(700))) || (changed && started.elapsed() > Duration::from_millis(2500)) || (same_browser && started.elapsed() > Duration::from_secs(3)) {
            std::thread::sleep(Duration::from_millis(450));
            return;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    // It stayed behind: what comes next would be done to the window that is still in front.
    if input::called_off().is_ok() {
        if let Some((window, names::Called::Program)) = window_called(&pc::windows(), name) {
            let _ = pc::window_action(&labelled(window), pc::WindowVerb::Focus);
        }
    }
}

/// The open window that goes by this name.
fn window_called<'a>(windows: &'a [pc::WindowInfo], name: &str) -> Option<(&'a pc::WindowInfo, names::Called)> {
    names::window_called(name, windows.iter().map(|w| (w.title.as_str(), w.process.as_str(), pc::BROWSERS.contains(&w.process.as_str())))).map(|(at, how)| (&windows[at], how))
}

fn goes_by(window: &pc::WindowInfo, name: &str) -> Option<names::Called> {
    names::called(name, &window.title, &window.process, pc::BROWSERS.contains(&window.process.as_str()))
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
            // "Zeig mir Word". "Wechsel zu Deutsch" is said to the AI.
            Parsed::Fast(Command::SwitchTo(name)) if command::is_program(&name) => Some(Command::SwitchTo(name)),
            _ => None,
        })
        .collect::<Option<_>>()?;
    // All of it or nothing: the AI, which gets the whole request, would open the first one again.
    if commands.len() > 1 && !commands.iter().all(|command| !matches!(command, Command::Open(name) | Command::SwitchTo(name) if !knows(app, name))) {
        return None;
    }
    let mut memory = Hands::default();
    let mut did = Vec::new();
    for command in commands {
        match run_command(app, &mut memory, command) {
            Ok(Done::Did(what)) => did.push(what),
            Ok(Done::Ai) => return None,
            // The AI may know another way; without one, that is the answer.
            Err(_) if did.is_empty() && crate::agent::has_ai(app) => return None,
            Ok(Done::No(problem)) | Err(problem) => return Some(Err(problem)),
        }
    }
    Some(Ok(did.join(" · ")))
}

/// What "Spiel …" asks for.
#[derive(Debug, PartialEq)]
enum Wanted {
    Video(String),
    /// And what it is, as the AI's `spotify_play` names it.
    Music(String, &'static str),
    /// "Spiel das Video ab": what is there already.
    Start,
}

/// "Spiel … auf YouTube", "Spiele …" on Spotify, without the AI. None: nothing of the kind, or it
/// isn't said what.
fn wanted(text: &str) -> Option<Wanted> {
    let said = command::normalize(text);
    let mut query = ["spiel ", "spiele ", "play "].iter().find_map(|verb| said.strip_prefix(verb))?.trim();
    query = ["mir ", "uns ", "einfach ", "doch "].iter().find_map(|word| query.strip_prefix(word)).unwrap_or(query);
    let mut video = false;
    // Where: "auf YouTube Lofi", "Daft Punk bei Spotify", "Lofi auf YouTube ab".
    query = query.strip_suffix(" ab").or_else(|| query.strip_suffix(" vor")).unwrap_or(query);
    for (place, is_video) in [("youtube", true), ("spotify", false)] {
        for prep in ["auf ", "bei ", "in ", "über ", "on "] {
            let named = format!("{prep}{place}");
            let rest = query.strip_prefix(&named).filter(|rest| rest.starts_with(' ')).or_else(|| query.strip_suffix(&named).filter(|rest| rest.ends_with(' ')));
            if let Some(rest) = rest {
                query = rest.trim();
                video = is_video;
            }
        }
    }
    // What of: "ein Video über Katzen", "das Lied Thunderstruck".
    for start in ["ein video über ", "ein video von ", "ein video zu ", "ein video mit ", "videos über ", "videos von "] {
        if let Some(rest) = query.strip_prefix(start) {
            query = rest;
            video = true;
        }
    }
    let mut kind = "song";
    for (start, is) in [
        ("das lied ", "song"), ("den song ", "song"), ("den titel ", "song"), ("das album ", "album"), ("die playlist ", "playlist"), ("ein lied von ", "artist"), ("einen song von ", "artist"), ("lieder von ", "artist"), ("songs von ", "artist"), ("etwas musik von ", "artist"), ("musik von ", "artist"), ("was von ", "artist"), ("etwas von ", "artist"),
    ] {
        // "Das Lied vom Tod" is one.
        if let Some(rest) = query.strip_prefix(start).filter(|rest| !["von ", "vom ", "der ", "des ", "aus "].iter().any(|of| rest.starts_with(of))) {
            query = rest;
            kind = is;
        }
    }
    if matches!(query, "das video" | "dieses video" | "das lied" | "den song" | "dieses lied" | "diesen song" | "den film" | "das" | "es" | "das hier" | "weiter" | "video") {
        return Some(Wanted::Start);
    }
    // "Spiel ein Lied", "Spiel was Schönes", "Spiel meine Playlist", "Spiel das nochmal", "Spiel
    // Lofi und mach leiser": the AI chooses, asks, or does both.
    let words: Vec<&str> = query.split(' ').collect();
    let vague = names::is_a_thing(query)
        || matches!(words.as_slice(), [.., "mit", "mir" | "uns"] | [.., "nochmal" | "nochmals" | "vorne" | "mit"] | ["eine", "runde", ..])
        || matches!(query, "musik" | "etwas musik" | "ein bisschen musik" | "die musik" | "ein lied" | "einen song" | "ein video" | "lieder" | "songs" | "ein spiel" | "das spiel")
        || matches!(words[0], "was" | "etwas" | "irgendwas" | "mein" | "meine" | "meinen" | "unsere" | "mit")
        || (words[0] == "das" && words.get(1).is_some_and(|w| matches!(*w, "erste" | "zweite" | "dritte" | "nächste" | "letzte" | "nochmal" | "wieder" | "neue" | "neueste")))
        || words.windows(2).any(|pair| pair[0] == "und" && matches!(pair[1], "mach" | "stell" | "öffne" | "dreh" | "dann" | "geh" | "schließ"));
    if vague {
        return None;
    }
    let query = command::corrected(query);
    Some(if video { Wanted::Video(query) } else { Wanted::Music(query, kind) })
}

/// Sees to "Spiel …", if it is one that can be done without the AI, or hands it on when it failed.
fn played<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> bool {
    match play(app, memory, text) {
        // "Stopp" came meanwhile, and is what comes next.
        Some(_) if halted() => {}
        Some(Ok(Done::Did(did))) => {
            // "Nochmal" is this one, and not what was done before it.
            memory.last = Some(deeds::Last::Asked(text.trim().to_string()));
            show(app, Some(did), None);
        }
        Some(Ok(Done::No(why))) => show(app, None, Some(why)),
        Some(Err(problem)) => over_to_ai(app, memory, text, &[], Some(problem)),
        Some(Ok(Done::Ai)) | None => return false,
    }
    true
}

/// Without Spotify "Spiel Daft Punk" plays on YouTube: Spotify's website would only show the song.
/// Not when it was to be Spotify.
fn without_spotify(wanted: Wanted, text: &str) -> Wanted {
    match wanted {
        Wanted::Music(query, kind) if !command::normalize(text).contains("spotify") => Wanted::Video(if matches!(kind, "album" | "playlist") { format!("{query} {kind}") } else { query }),
        wanted => wanted,
    }
}

fn play<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> Option<Result<Done, String>> {
    let mut wanted = wanted(text)?;
    if let Wanted::Music(query, "song") = &wanted {
        // "Spiel Minecraft" is no song.
        if matches!(tools::find_app(app, query), Ok(tools::Found::Sure(names::Fit::Exact | names::Fit::Known(_) | names::Fit::Begins | names::Fit::Initials, ..))) {
            return match open(app, memory, query) {
                Ok(Done::Did(did)) => Some(Ok(Done::Did(did))),
                Ok(_) => None,
                Err(problem) => Some(Err(problem)),
            };
        }
    }
    let spotify = !matches!(wanted, Wanted::Music(..)) || has_spotify(app);
    if !spotify {
        wanted = without_spotify(wanted, text);
    }
    update(app, |state| state.phase = Phase::Doing);
    let run = |tool: &str, input: serde_json::Value| -> Option<Result<tools::Outcome, String>> {
        match tools::prepare(app, tool, &input) {
            Ok(prepared) if prepared.risk == tools::Risk::Safe => Some(tools::execute(app, &prepared.action)),
            Ok(_) => None,
            Err(problem) => Some(Err(problem)),
        }
    };
    let did = match wanted {
        Wanted::Start => run("media_control", json!({ "action": "play" }))?.map(|_| "Weiter".to_string()),
        // It may only have opened: some browsers want a click first.
        Wanted::Video(query) => run("youtube", json!({ "action": "play", "query": query }))?.map(|video| {
            if video.for_model.starts_with("Now playing") { format!("Spielt „{}“ auf YouTube", video.summary) } else { format!("„{}“ ist auf YouTube offen", if video.summary.is_empty() { query } else { video.summary }) }
        }),
        Wanted::Music(query, _) if !spotify => search_spotify(app, &query),
        Wanted::Music(query, kind) => match tools::prepare(app, "spotify_play", &json!({ "query": query, "kind": kind })) {
            Ok(prepared) => match tools::execute(app, &prepared.action) {
                Ok(played) => Ok(format!("Spielt {}", played.summary)),
                // Stopped: no search either.
                Err(why) if input::called_off().is_err() => Err(why),
                // Nobody is signed in: there is no search to show, and the AI would only wait again.
                Err(why) if why == crate::agent::spotify::NOT_READY => return Some(Ok(Done::No(why))),
                // It looks different: at least the search is there.
                Err(why) => {
                    // Without what was looked for.
                    faultlog::note("Live", || format!("Spotify hat es nicht gespielt: {}", why.split(['„', '(']).next().unwrap_or_default()));
                    search_spotify(app, &query)
                }
            },
            // Not in the middle of a game.
            Err(problem) => Err(problem),
        },
    };
    // "Stopp" while the video was still loading: it doesn't play on.
    if did.is_ok() && halted() {
        let _ = crate::media::platform::control_heard("pause");
    }
    Some(did.map(Done::Did))
}

fn has_spotify<R: Runtime>(app: &AppHandle<R>) -> bool {
    matches!(tools::find_app(app, "spotify"), Ok(tools::Found::Sure(names::Fit::Exact, ..)))
}

/// In the app if it is here: without it Windows may ask for one instead of saying that there is none.
fn search_spotify<R: Runtime>(app: &AppHandle<R>, query: &str) -> Result<String, String> {
    if has_spotify(app) {
        crate::shell::open_spotify_search(query)?;
    } else {
        pc::open_page(&format!("https://open.spotify.com/search/{}", crate::shell::encode_query(query)))?;
    }
    Ok(format!("Sucht „{query}“ auf Spotify"))
}

/// Anything else: NOVA's AI, as if it had been typed into the Island.
fn ask_ai<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) {
    clicks::hide_numbers(app);
    let request = text.trim().to_string();
    memory.before_that = (memory.last.replace(deeds::Last::Asked(request.clone())), *lock(&ENDED));
    NOT_MEANT.store(false, Ordering::SeqCst);
    // What this one asks is new.
    memory.moved_on = false;
    update(app, |state| {
        state.phase = Phase::Thinking;
        state.problem = None;
        state.did = None;
    });
    *lock(&CALLED_OFF) = None;
    let now = Instant::now();
    *lock(&HANDED) = Some(Handed { text: request.clone(), since: now, at: now });
    memory.handed = true;
    crate::assistant::hand_on(app, request);
}

fn run_command<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, command: Command) -> Result<Done, String> {
    let writes = matches!(command, Command::Type(_) | Command::Again(_));
    let what = if !faultlog::on() { String::new() } else if writes { "Type".into() } else { format!("{command:?}").chars().take(200).collect() };
    // What was clicked can be a chat with its last message.
    let private = writes || matches!(command, Command::Click { .. });
    let started = Instant::now();
    let done = carry_out(app, memory, command);
    faultlog::note("Sofort", || {
        let how = match &done {
            Ok(Done::Did(_)) if private => "ok".into(),
            Ok(Done::Did(did)) => format!("ok, {}", faultlog::nameless(did)),
            Ok(Done::No(why)) => format!("abgelehnt: {}", faultlog::nameless(why)),
            Ok(Done::Ai) => "lieber die KI".into(),
            Err(problem) => format!("FEHLER: {}", faultlog::nameless(problem)),
        };
        format!("{what} nach {} ms: {how}", started.elapsed().as_millis())
    });
    done
}

fn carry_out<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, command: Command) -> Result<Done, String> {
    match command {
        Command::Open(name) => open(app, memory, &name),
        Command::Search { query, site } => search(app, memory, &query, site),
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
        Command::Stop | Command::Halt | Command::Again(_) => Ok(Done::Ai),
    }
}

/// "Schließ Paint": what the AI's window_action does, without asking: in Live NOVA may do
/// everything. The app still asks about unsaved work itself. Not found: the AI looks.
fn close<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<Done, String> {
    // "Schließ das Fenster" with NOVA's own in front: the AI doesn't get to see that one.
    if name == "nova" || (name.is_empty() && pc::own_in_front().is_some()) {
        if let Some(window) = app.get_webview_window(crate::desktop::MAIN_LABEL) {
            window.close().map_err(|e| e.to_string())?;
        }
        return Ok(Done::Did("NOVA geschlossen".into()));
    }
    let windows = pc::windows();
    let window = if name.is_empty() {
        front_window().map(|window| (window.hwnd, names::Called::Program))
    } else if matches!(name, "browser" | "internet" | "webbrowser") {
        windows.iter().find(|w| pc::BROWSERS.contains(&w.process.as_str())).map(|w| (w.hwnd, names::Called::Program))
    } else {
        let name = [" tab", " seite", " webseite"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name);
        window_called(&windows, name).map(|(w, how)| (w.hwnd, how))
    };
    let Some((window, how)) = window else { return Ok(Done::Ai) };
    let what = if name.is_empty() { "Fenster".to_string() } else { capitalized(name) };
    if how == names::Called::Page {
        // One tab of many: the others stay.
        let Some(browser) = windows.iter().find(|w| w.hwnd == window).map(labelled) else { return Ok(Done::Ai) };
        let title = windows.iter().find(|w| w.hwnd == window).map(|w| w.title.clone());
        pc::send_input(&browser, &[pc::parse_combo("ctrl+w")?], 1, None)?;
        // The browser may ask first ("Website verlassen?"), and the page stays until then.
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(100));
            if !pc::windows().iter().any(|w| w.hwnd == window && Some(&w.title) == title.as_ref()) {
                return Ok(Done::Did(format!("{what} geschlossen")));
            }
        }
        return Ok(Done::Did(format!("{what} ist noch offen, vielleicht fragt der Browser nach.")));
    }
    let Ok(prepared) = tools::prepare(app, "window_action", &json!({ "window": window.to_string(), "action": "close" })) else { return Ok(Done::Ai) };
    tools::execute(app, &prepared.action)?;
    if !pc::windows().iter().any(|w| w.hwnd == window) {
        return Ok(Done::Did(format!("{what} geschlossen")));
    }
    Ok(Done::Did(format!("{what} ist noch offen und fragt vielleicht, ob etwas gespeichert werden soll.")))
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn open<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, name: &str) -> Result<Done, String> {
    // "Paint Punkt net" is the app's name as well as an address.
    let name = &command::corrected(name).replace(" punkt ", ".");
    // "Öffne Spotify im Browser": the page, although there is an app.
    let in_the_browser = [" im browser", " im internet", " im web", " web"].iter().find_map(|end| name.strip_suffix(end)).and_then(page_called);
    if let Some(site) = in_the_browser {
        return open_page(memory, site);
    }
    if let Some(site) = command::site(name) {
        // Whoever has the app of ChatGPT or Netflix means that one.
        let apps = app.state::<crate::apps::AppCatalog>().with_own(&app.state::<crate::storage::Database>(), false).unwrap_or_default();
        if names::has_its_app(site, apps.iter().map(|a| a.name.as_str())) {
            if let Ok(tools::Found::Sure(names::Fit::Exact, action, title)) = tools::find_app(app, site.name) {
                return start_app(app, memory, &action, &title);
            }
        }
        return open_page(memory, site);
    }
    if let Some(place) = places::place(name) {
        return go_to(app, place);
    }
    // "Rechnung.pdf" is a file, and the AI has the search for those.
    if command::is_file(name) {
        return Ok(Done::Ai);
    }
    // An installed app or game, found as NOVA's AI finds it.
    let found = tools::find_app(app, name)?;
    // "Paint.net" and "Battle.net" are apps, if they are here.
    if !matches!(found, tools::Found::Sure(names::Fit::Exact | names::Fit::Known(_), ..)) {
        if let Some(url) = command::address(name) {
            open_link(memory.browser, &url)?;
            return Ok(Done::Did(format!("{name} geöffnet")));
        }
    }
    // "Öffne den Link", "Öffne das Video": in the app in front, where the AI looks.
    let thing = names::is_a_thing(name);
    let page = names::page(name);
    match found {
        tools::Found::Sure(names::Fit::Exact, action, title) => return start_app(app, memory, &action, &title),
        _ if thing => return Ok(Done::Ai),
        // Only a part of its name: a page of just that name is meant rather.
        tools::Found::Sure(names::Fit::Initials | names::Fit::Starts | names::Fit::Within, ..) if page.is_some() => {}
        tools::Found::Sure(_, action, title) => return start_app(app, memory, &action, &title),
        tools::Found::Several(_) => return Ok(Done::Ai),
        tools::Found::Nothing => {}
    }
    if let Some(page) = page {
        return open_page(memory, page);
    }
    if let Some(place) = places::instead(name) {
        return go_to(app, place);
    }
    // The whole name, before one that only sounds a little like it.
    if command::perhaps_live(name) {
        start(app)?;
        return Ok(Done::Did("Live ist an".into()));
    }
    // "Öffne Peint": the installed app or game that sounds like it, or the page.
    let apps = app.state::<crate::apps::AppCatalog>().with_own(&app.state::<crate::storage::Database>(), false).unwrap_or_default();
    let games = crate::agent::games::library();
    if let Some(meant) = names::closest_app(name, apps.iter().map(|a| a.name.as_str()).chain(games.iter().map(|g| g.name.as_str()))) {
        if let tools::Found::Sure(_, action, title) = tools::find_app(app, meant)? {
            return start_app(app, memory, &action, &title);
        }
    }
    match names::closest_page(name) {
        Some(page) => open_page(memory, page),
        // The AI works out what was meant.
        None => Ok(Done::Ai),
    }
}

/// Whether `open` would open something without the AI.
fn knows<R: Runtime>(app: &AppHandle<R>, name: &str) -> bool {
    let found = || matches!(tools::find_app(app, name), Ok(tools::Found::Sure(fit, ..)) if fit == names::Fit::Exact || !names::is_a_thing(name));
    page_called(name).is_some() || places::place(name).is_some() || command::address(name).is_some() || found()
}

fn page_called(name: &str) -> Option<Site> {
    command::site(name).or_else(|| names::page(name))
}

fn open_page(memory: &mut Hands, site: Site) -> Result<Done, String> {
    open_link(memory.browser, site.home)?;
    (memory.opened, memory.started) = (Some((site, Instant::now())), None);
    Ok(Done::Did(format!("{} geöffnet", site.name)))
}

fn start_app<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, action: &tools::Action, title: &str) -> Result<Done, String> {
    // "Öffne Windows Terminal" and what else runs commands stays with the AI, by whatever name.
    if command::careful_to_start(title) {
        return Ok(Done::Ai);
    }
    let started = tools::execute(app, action);
    if started.is_ok() {
        // What comes next is about this one, not about the page before it.
        (memory.started, memory.opened) = (Some(Instant::now()), None);
        memory.browser = names::browser(title.strip_suffix(" öffnen").unwrap_or(title)).map(|program| (program, Instant::now()));
    }
    match started {
        Ok(_) => Ok(Done::Did(title.strip_suffix(" öffnen").map(|n| format!("{n} geöffnet")).or_else(|| title.strip_suffix(" starten").map(|n| format!("{n} gestartet"))).unwrap_or_else(|| title.to_string()))),
        Err(problem) if problem == crate::shell::DECLINED => Ok(Done::No(format!("{problem}."))),
        Err(problem) => Err(problem),
    }
}

fn go_to<R: Runtime>(app: &AppHandle<R>, place: places::Place) -> Result<Done, String> {
    use places::Place;
    let name = match place {
        Place::Folder(id) => {
            let Some(folder) = crate::files::known_folders().into_iter().find(|f| f.id == id) else { return Ok(Done::Ai) };
            crate::shell::open_path(std::path::Path::new(&folder.path))?;
            folder.name
        }
        Place::Screenshots => {
            // Windows makes the folder with the first screenshot.
            let Some(path) = crate::dock::extras::screenshots_folder().filter(|path| path.is_dir()) else {
                return Ok(Done::No("Den Ordner mit Screenshots gibt es noch nicht.".into()));
            };
            crate::shell::open_path(&path)?;
            "Screenshots"
        }
        Place::Shell(link, name) | Place::Setting(link, name) => {
            crate::shell::open_system_link(link)?;
            name
        }
        // The AI may only open the user's own folders, and "Öffne Laufwerk D" ended there.
        Place::Drive(letter) => {
            let path = format!("{letter}:\\");
            if !std::path::Path::new(&path).is_dir() {
                return Ok(Done::No(format!("Ein Laufwerk {letter} finde ich nicht.")));
            }
            crate::shell::open_path(std::path::Path::new(&path))?;
            return Ok(Done::Did(format!("Laufwerk {letter} geöffnet")));
        }
        Place::Desktop => return deeds::window(app, "", command::WindowMove::Desktop),
        Place::StartMenu => {
            pc::press_combo(&pc::parse_combo("ctrl+esc")?)?;
            "Startmenü"
        }
        Place::Browser => {
            crate::shell::open_url("https://www.google.com/")?;
            "Browser"
        }
        Place::Nova(page) => {
            match page {
                Some(page) => crate::desktop::open_main_at(app, page, ""),
                None => crate::desktop::show_main_window(app),
            }
            "NOVA"
        }
    };
    Ok(Done::Did(format!("{name} geöffnet")))
}

fn search<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, query: &str, site: Option<Site>) -> Result<Done, String> {
    let opened_browser = memory.browser;
    let on_site = |site: Site| -> Result<Done, String> {
        if site.name == "Spotify" {
            return search_spotify(app, query).map(Done::Did);
        }
        if site.search.is_some() {
            open_link(opened_browser, &command::search_url(Some(site), query))?;
        } else {
            return Ok(Done::Ai);
        }
        Ok(Done::Did(format!("Sucht „{query}“ auf {}", site.name)))
    };
    if let Some(site) = site {
        return on_site(site);
    }
    // Its window isn't there yet, and what is in front so long (Discord) may have a search too.
    if starting(memory) {
        open_link(opened_browser, &command::search_url(None, query))?;
        return Ok(Done::Did(format!("Sucht „{query}“ bei Google")));
    }
    let since = |most: u64| memory.opened.filter(|(_, at)| at.elapsed() < Duration::from_secs(most)).map(|(site, _)| site).filter(|s| s.search.is_some());
    let (just_opened, recent) = (since(20), since(120));
    let front = front_main_window();
    if let Some(browser) = front.as_ref().filter(|w| is_browser(w)) {
        // Typed along already, or the page's field now; Enter sends it.
        let field = match memory.field.take() {
            Some((window, field)) if window == browser.hwnd => Some(field),
            // Looked for already, while the words came: not a second time.
            _ if memory.without_field == Some(browser.hwnd) => None,
            _ => pc::search_field(browser).ok(),
        };
        if field.is_some_and(|field| field.fill(browser, query, true).is_ok()) {
            return Ok(Done::Did(format!("Sucht „{query}“")));
        }
        // No field NOVA can use: the search page of the site that is open. One opened a while ago
        // may have been left again.
        if let Some(site) = command::site_in_title(&browser.label).or(just_opened).filter(|s| s.search.is_some()) {
            return on_site(site);
        }
    } else {
        // The Microsoft Store or Spotify in front, or a site just opened that isn't in front yet.
        let its_own = front.as_ref().and_then(|w| if w.label.ends_with("(winstore.app)") { command::site("store") } else if w.label.ends_with("(spotify)") { names::page("spotify") } else { None });
        if let Some(site) = its_own.or(just_opened) {
            return on_site(site);
        }
        // Another app with a search field: Explorer, Discord, Steam.
        if let Some(window) = front.as_ref().filter(|w| !pc::is_terminal(&w.label) && pc::accepts_input(&w.label) && !pc::is_guarded_game(&w.label)) {
            if pc::search_field(window).is_ok_and(|field| field.fill(window, query, true).is_ok()) {
                return Ok(Done::Did(format!("Sucht „{query}“")));
            }
        }
        if let Some(site) = recent {
            return on_site(site);
        }
        // "Öffne Steam und such nach GTA" was no wish for Google: the AI finds where to type it.
        if memory.started.is_some_and(|at| at.elapsed() < Duration::from_secs(20)) {
            return Ok(Done::Ai);
        }
    }
    open_link(opened_browser, &command::search_url(None, query))?;
    Ok(Done::Did(format!("Sucht „{query}“ bei Google")))
}

/// A browser was opened just now ("Öffne Chrome"), and no page after it: it takes an address before
/// its window is there.
fn starting(memory: &Hands) -> bool {
    memory.opened.is_none() && memory.browser.is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(3))
}

/// A site, a search page, or the Microsoft Store. In the browser that was opened a moment ago, if
/// Windows knows it by its program's name; else in the one in front, or the one for links.
fn open_link(browser: Option<(&'static str, Instant)>, url: &str) -> Result<(), String> {
    if url.starts_with("ms-windows-store://") {
        return crate::shell::open_store(url);
    }
    // One address and nothing the browser could take for more.
    let plain = url.starts_with("https://") && !url.contains([' ', '"']);
    if let Some((program, _)) = browser.filter(|(_, at)| plain && at.elapsed() < Duration::from_secs(20)) {
        if crate::shell::run_program(program, url).is_ok() {
            return Ok(());
        }
    }
    pc::open_page(url)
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
    // Windows asks about a downloaded program by its publisher: its "Ausführen" installs it.
    let runs = |name: &str| ["herausgeber", "publisher"].iter().any(|word| name.to_lowercase().contains(word));
    controls.any(|(kind, name)| matches!(kind, "text" | "button") && (command::careful(name) || runs(name)))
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
    fn the_log_never_holds_what_was_to_be_written() {
        assert_eq!(kept("Öffne Paint und mal ein Haus", false), "Öffne Paint und mal ein Haus");
        assert_eq!(kept("Schreib Liebe Oma", false), "Schreib … (9 Zeichen)");
        assert_eq!(kept("Kannst du Max eine Nachricht schicken dass ich krank bin", false), "Kannst du Max eine Nachricht … (27 Zeichen)");
        assert_eq!(kept("Mein Passwort ist Hund", false), "Mein Passwort … (8 Zeichen)");
        assert_eq!(kept("Meine PIN: 1234", false), "Meine PIN: … (4 Zeichen)");
        assert_eq!(kept("Gib mir einen Tipp für Minecraft", false), "Gib … (28 Zeichen)");
        assert_eq!(kept("Spiel Pinguin-Musik", false), "Spiel Pinguin-Musik");
        assert_eq!(kept("Type Hello", false), "Type … (5 Zeichen)");
        assert_eq!(kept("Trag Max Mustermann ein", false), "Trag … (18 Zeichen)");
        assert_eq!(kept("Merk dir, dass ich krank bin", false), "Merk … (23 Zeichen)");
        assert_eq!(kept("Sag Max, ich bin krank", false), "Sag … (18 Zeichen)");
        assert_eq!(kept("Richte Max aus, dass ich krank bin", false), "Richte Max aus, dass … (13 Zeichen)");
        // What a video drowns, or NOVA's own voice, is written down there as "nicht beachtet": in a
        // dictation it is the user's text.
        assert_eq!(kept("Liebe Oma, ich bin krank", true), "beim Diktieren (24 Zeichen)");
    }

    #[test]
    fn a_muted_microphone_is_mentioned_once_and_forgotten_when_it_is_on() {
        let mut sound = Sound::NoneYet(Instant::now());
        assert_eq!(sound.next(0.0), None, "nobody has said anything yet");
        assert_eq!((sound.next(0.01), sound), (None, Sound::Heard));
        let mut sound = Sound::NoneYet(Instant::now().checked_sub(Sound::TOLD_AFTER).unwrap());
        assert_eq!((sound.next(0.0), sound.next(0.0)), (Some(true), None));
        assert_eq!((sound.next(0.2), sound.next(0.0)), (Some(false), None));
    }

    #[test]
    fn a_locked_pc_does_nothing_but_stop() {
        for stops in ["Stopp", "Nova, stopp!", "Live beenden", "Hör auf", "Sei still"] {
            assert!(stops_at_least(stops), "{stops}");
        }
        for wish in ["Lies mir meine Mails vor", "Öffne Paint", "Schick Max eine Nachricht", "Mal ein Haus", "Klick auf Stopp", "Mach das Licht aus"] {
            assert!(!stops_at_least(wish), "{wish}");
        }
    }

    #[test]
    fn the_state_reads_as_the_island_expects() {
        let value = serde_json::to_value(LiveState { on: true, phase: Phase::Hearing, heard: "such nach".into(), complete: false, ..OFF }).unwrap();
        assert_eq!(value["phase"], "hearing");
        assert_eq!(value["final"], false);
        assert_eq!(value["did"], serde_json::Value::Null);
        assert!(value.get("complete").is_none());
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
    fn what_to_play_and_where_is_found_in_what_is_said() {
        let (video, music) = (|query: &str| Some(Wanted::Video(query.into())), |query: &str| Some(Wanted::Music(query.into(), "song")));
        for (said, meant) in [
            ("Spiel Lofi auf YouTube", video("lofi")), ("Spiel auf YouTube Lofi", video("lofi")), ("Spiel ein Video über Katzen", video("katzen")), ("Spiel Lofi auf YouTube ab", video("lofi")), ("Spiel Daft Punk", music("daft punk")), ("Spiel auf Spotify Daft Punk", music("daft punk")), ("Spiel Daft Punk bei Spotify", music("daft punk")),
            ("Spiel den Song Thunderstruck", music("thunderstruck")), ("Spiel mir das Lied vom Tod", music("das lied vom tod")), ("Spiel Musik von Queen", Some(Wanted::Music("queen".into(), "artist"))), ("Spiel das Album Discovery", Some(Wanted::Music("discovery".into(), "album"))), ("Spiel Simon und Garfunkel", music("simon und garfunkel")), ("Spiel Minecraft", music("minecraft")), ("Spiele Entspannungsmusik", music("entspannungsmusik")),
            ("Spiel das Video ab", Some(Wanted::Start)), ("Spiel es ab", Some(Wanted::Start)),
            ("Spiel Musik", None), ("Spiel ein Lied", None), ("Spiel meine Playlist", None), ("Spiel das erste Video ab", None), ("Spiel was Schönes", None), ("Spiel Schach mit mir", None), ("Spiel mit mir", None), ("Spiel das Lied nochmal", None), ("Wo ist das Spiel Hogwarts", None), ("Spiel Lofi und mach leiser", None), ("Öffne Spotify", None),
        ] {
            assert_eq!(wanted(said), meant, "{said}");
        }
    }

    #[test]
    fn without_spotify_music_plays_on_youtube() {
        let plays = |said: &str| without_spotify(wanted(said).unwrap(), said);
        assert_eq!(plays("Spiel Daft Punk"), Wanted::Video("daft punk".into()));
        assert_eq!(plays("Spiel das Album Discovery"), Wanted::Video("discovery album".into()));
        assert_eq!(plays("Spiel Daft Punk auf Spotify"), Wanted::Music("daft punk".into(), "song"), "its website then");
        assert_eq!(plays("Spiel das Video ab"), Wanted::Start);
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
        assert!(asks_gravely([("text", "Der Herausgeber konnte nicht verifiziert werden. Möchten Sie diese Software ausführen?"), ("button", "Ausführen"), ("button", "Abbrechen")].into_iter()));
        assert!(!asks_gravely([("text", "Möchten Sie die Änderungen speichern?"), ("button", "Speichern"), ("button", "Nicht speichern")].into_iter()));
        assert!(!asks_gravely([("item", "Bestellung.pdf"), ("button", "Speichern"), ("text", "Dateiname:")].into_iter()), "a file in the list");
    }

    fn held(text: &str, why: Waiting, wait_ms: u64) -> Held {
        let now = Instant::now();
        Held { text: text.into(), why, until: now + Duration::from_millis(wait_ms), since: now, when: When { began: None, heard: now }, ahead: None }
    }

    fn said(text: &str) -> Heard {
        Heard::Final(text.into(), When { began: None, heard: Instant::now() })
    }

    #[test]
    fn what_is_held_waits_for_its_time_and_as_long_as_somebody_talks() {
        let (ear, inbox) = mpsc::channel();
        let wish = held("Mal ein Haus", Waiting::More, 80);
        let started = Instant::now();
        assert!(matches!(next_turn(&inbox, Some(&wish), false, &|| false), Turn::HeldIsDue));
        assert!(started.elapsed() >= Duration::from_millis(80));
        // Time is up, but the next words are being said.
        let started = Instant::now();
        assert!(matches!(next_turn(&inbox, Some(&wish), false, &|| started.elapsed() < Duration::from_millis(200)), Turn::HeldIsDue));
        assert!(started.elapsed() >= Duration::from_millis(200));
        // They arrive just before the talking ends, and count.
        let talking = || {
            let _ = ear.send(said("mit einem roten Dach"));
            false
        };
        assert!(matches!(next_turn(&inbox, Some(&wish), false, &talking), Turn::Heard(Heard::Final(text, _)) if text == "mit einem roten Dach"));
        // A video that never stops talking doesn't hold it up for ever.
        let Some(long_ago) = Instant::now().checked_sub(LONGEST_WAIT + Duration::from_secs(1)) else { return };
        assert!(matches!(next_turn(&inbox, Some(&Held { until: long_ago, ..wish }), false, &|| true), Turn::Heard(_) | Turn::HeldIsDue));
    }

    #[test]
    fn while_something_waits_for_the_ai_the_hands_look_again() {
        let (ear, inbox) = mpsc::channel();
        assert!(matches!(next_turn(&inbox, None, true, &|| false), Turn::Look));
        assert!(matches!(next_turn(&inbox, Some(&held("Such nach", Waiting::Half, 5_000)), true, &|| false), Turn::Look));
        ear.send(said("Lauter")).unwrap();
        assert!(matches!(next_turn(&inbox, None, false, &|| false), Turn::Heard(_)));
        drop(ear);
        assert!(matches!(next_turn(&inbox, None, false, &|| false), Turn::Over));
    }

    #[test]
    fn a_wish_goes_on_after_a_breath_and_a_command_stands_for_itself() {
        let house = held("Mal ein Haus.", Waiting::More, 0);
        assert!(goes_with(&house, "mit einem roten Dach"));
        assert_eq!(with_the_rest(&house, "mit einem roten Dach"), "Mal ein Haus mit einem roten Dach");
        assert_eq!(with_the_rest(&house, "mal ein Haus"), "Mal ein Haus.", "said twice, meant once");
        for other in ["Öffne YouTube", "Lauter", "Stopp", "Stopp, das ist falsch!", "Live beenden"] {
            assert!(!goes_with(&house, other), "{other}");
        }
        let music = held("Spiel Lofi.", Waiting::More, 0);
        assert!(goes_with(&music, "auf YouTube"));
        assert_eq!(wanted(&with_the_rest(&music, "auf YouTube")), Some(Wanted::Video("lofi".into())));
        // What is written down keeps its full stops.
        let letter = held("Schreib Hallo Max.", Waiting::More, 0);
        assert_eq!(with_the_rest(&letter, "Wie geht es dir?"), "Schreib Hallo Max. Wie geht es dir?");
        // Half a sentence takes nearly anything.
        let half = held("Such nach", Waiting::Half, 0);
        assert!(goes_with(&half, "roten Schuhen") && !goes_with(&half, "Stopp") && !goes_with(&half, "Öffne YouTube"));
        // An answer is short.
        let asked = held("Öffne", Waiting::Asked, 0);
        assert!(goes_with(&asked, "Paint") && !goes_with(&asked, "und dann hat er mir gestern noch gesagt dass er morgen gar nicht kommen kann"));
    }

    #[test]
    fn the_wait_for_more_begins_when_the_phrase_ended() {
        // The hands opened Paint meanwhile, or did what was said before: that much less to wait.
        let Some(heard) = Instant::now().checked_sub(Duration::from_millis(300)) else { return };
        assert!(more_until(When { began: None, heard }) <= Instant::now() + MORE - Duration::from_millis(300));
    }

    #[test]
    fn a_search_goes_along_to_a_browser_that_is_on_its_way() {
        let opened = |at: Option<Instant>| Hands { browser: at.map(|at| ("chrome.exe", at)), ..Hands::default() };
        assert!(starting(&opened(Some(Instant::now()))));
        assert!(!starting(&opened(None)));
        let youtube = Hands { opened: command::site("youtube").map(|site| (site, Instant::now())), ..opened(Some(Instant::now())) };
        assert!(!starting(&youtube), "then it is for that page");
        assert!(!starting(&opened(Instant::now().checked_sub(Duration::from_secs(5)))), "its window is there, with a search field perhaps");
    }

    #[test]
    fn a_drawing_begins_without_a_picture_of_an_empty_paint() {
        let done = |said: &str| {
            *lock(&AHEAD) = Some((said.to_string(), "Already done just now, don't do it again: Paint geöffnet.".to_string()));
            done_ahead(said).unwrap()
        };
        let (note, to_see) = done("Öffne Paint und mal ein Haus");
        assert!(!to_see && note.starts_with("Already done") && note.contains("draw right away"), "{note}");
        assert!(done("Öffne Word und schreib einen Brief").1);
        assert_eq!(done_ahead("Öffne Paint und mal ein Haus"), None);
    }

    #[test]
    fn a_search_that_was_too_quick_is_done_again_with_all_of_it() {
        let now = Instant::now();
        let when = |ms: u64| When { began: Some(now + Duration::from_millis(ms)), heard: now + Duration::from_millis(ms + 900) };
        let before = |text: &str| Before { text: text.into(), when: when(0), done: now, did: None };
        let (next_to_it, later) = (when(1_100), when(4_000));
        assert_eq!(searched_on(Some(&before("Such nach roten")), "Schuhen", next_to_it).as_deref(), Some("Such nach roten Schuhen"));
        assert_eq!(searched_on(Some(&before("Such nach roten")), "Schuhen", later), None);
        assert_eq!(searched_on(Some(&before("Such nach Lofi")), "auf YouTube", later).as_deref(), Some("Such nach Lofi auf YouTube"));
        assert_eq!(searched_on(Some(&before("Such nach Lofi")), "auf YouTube", when(20_000)), None);
        assert_eq!(searched_on(Some(&before("Such nach Lofi")), "Wie wird das Wetter?", next_to_it), None);
        assert_eq!(searched_on(Some(&before("Öffne Paint")), "Schuhen", next_to_it), None);
        assert_eq!(searched_on(None, "auf YouTube", later), None);
    }

    #[test]
    fn a_command_said_again_while_it_is_still_being_done_is_done_once() {
        let heard = Instant::now();
        let when = |seconds: u64| When { began: None, heard: heard + Duration::from_secs(seconds) };
        let before = |text: &str| Before { text: text.into(), when: when(0), done: heard + Duration::from_secs(3), did: Some("YouTube geöffnet".into()) };
        let meanwhile = when(2);
        assert!(out_of_impatience(&before("Öffne YouTube"), "öffne YouTube!", meanwhile));
        assert!(!out_of_impatience(&before("Öffne YouTube"), "Öffne YouTube", when(4)), "afterwards it is meant");
        assert!(!out_of_impatience(&before("Öffne YouTube"), "Öffne Paint", meanwhile));
        assert!(!out_of_impatience(&before("Runter"), "Runter", meanwhile));
    }

    #[test]
    fn a_wish_waits_once_and_not_behind_itself() {
        let mut next = VecDeque::new();
        assert_eq!(queue(&mut next, Some("Mal ein Haus."), "mal ein Haus"), "Bin schon dabei.");
        assert!(next.is_empty());
        assert_eq!(queue(&mut next, Some("Mal ein Haus"), "Mal einen Baum"), "Danach: Mal einen Baum");
        assert_eq!(queue(&mut next, Some("Mal ein Haus"), "mal einen Baum!"), "Danach: mal einen Baum!");
        assert_eq!(next.len(), 1);
        for _ in 0..2 {
            queue(&mut next, Some("Noch einen Baum"), "Noch einen Baum");
        }
        assert_eq!(next.len(), 3, "one more is one more");
        for n in next.len()..MOST_WISHES {
            queue(&mut next, None, &format!("Mal {n} Vögel"));
        }
        assert_eq!(queue(&mut next, None, "Mal eine Katze"), "Ich habe schon acht Wünsche auf der Liste.");
        assert_eq!(next.len(), MOST_WISHES);
    }

    #[test]
    fn stopp_ends_the_wait_for_a_window_that_was_opened() {
        let _one = lock(&input::tests::FLAGS);
        // One from before, that nothing has reset since, counts for nothing.
        input::stop("Stopped by test");
        let (work, started) = (input::errand(), Instant::now());
        assert!(work.run(input::called_off).is_ok());
        input::stop("Stopped by test");
        work.run(|| {
            comes_up("ein Programm das es nicht gibt", input::foreground());
            wait_for_front(input::foreground());
        });
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        input::reset();
    }

    #[test]
    fn on_off_and_on_again_while_it_loads_is_on() {
        let ended = AtomicBool::new(true);
        assert!(!goes_on_after_all(&ended) && ended.load(Ordering::SeqCst), "it lets go of the microphone already");
        LOADS.store(true, Ordering::SeqCst);
        assert!(goes_on_after_all(&ended) && !ended.load(Ordering::SeqCst));
        LOADS.store(false, Ordering::SeqCst);
    }

    #[test]
    fn a_wish_said_after_stopp_outlives_what_was_stopped() {
        let stopped = Instant::now();
        let (before, after) = (stopped.checked_sub(Duration::from_secs(2)).unwrap(), stopped + Duration::from_millis(900));
        assert!(still_wanted(after, Some(stopped)), "Stopp … mal eine Blume");
        assert!(!still_wanted(before, Some(stopped)), "it went with the stop");
        assert!(still_wanted(before, None), "nobody stopped anything");
    }

    #[test]
    fn a_request_counts_until_the_page_had_its_time_to_begin() {
        let Some(long_ago) = Instant::now().checked_sub(BEGINS_WITHIN + Duration::from_secs(1)) else { return };
        assert!(Handed { text: String::new(), since: Instant::now(), at: Instant::now() }.pending(true));
        let mut late = Handed { text: String::new(), since: long_ago, at: long_ago };
        // The page still loads after NOVA's start: its time begins when it is there.
        assert!(late.pending(false));
        assert!(late.pending(true));
        assert!(!Handed { text: String::new(), since: long_ago, at: long_ago }.pending(true));
    }

    #[test]
    fn whoever_takes_the_mouse_back_is_told_that_the_work_stopped() {
        // The user speaks already: the island goes on showing their words.
        let mut live = LiveState { on: true, phase: Phase::Hearing, problem: Some("Alt".into()), ..OFF };
        says_why_it_stopped(&mut live);
        assert!(live.did.as_deref().is_some_and(|did| did.ends_with('.')) && live.problem.is_none() && live.phase == Phase::Hearing);
        // Off, `did` would say why Live ended.
        let mut off = OFF;
        says_why_it_stopped(&mut off);
        assert_eq!(off.did, None);
    }

    #[test]
    fn what_goes_wrong_with_the_ear_is_said_without_codes() {
        use crate::wake::mic::MicError;
        for said in [microphone_problem(&MicError::Other("0x8889000A".into())), deaf("ausgefallen", "ort: session.run failed (0x80004005)")] {
            assert!(!said.contains("0x") && !said.contains("ort") && said.ends_with('.'), "{said}");
        }
    }

    #[test]
    fn talk_that_was_answered_with_nothing_is_not_what_weiter_and_nochmal_are_about() {
        let scrolled = || Some(deeds::Last::Command(Command::Scroll(command::Scroll::Down), Instant::now()));
        let asked = || Some(deeds::Last::Asked("Hast du das gesehen?".into()));
        let mut memory = Hands { last: asked(), before_that: (scrolled(), None), ..Hands::default() };
        forget_talk(&mut memory);
        assert!(matches!(memory.last, Some(deeds::Last::Asked(_))), "it was a wish");
        work_done();
        not_meant();
        forget_talk(&mut memory);
        assert!(matches!(memory.last, Some(deeds::Last::Command(Command::Scroll(_), _))));
        assert!(lock(&ENDED).is_none(), "\"Stopp\" after it is no \"Ist schon fertig\"");
        forget_talk(&mut memory);
        assert!(memory.last.is_some(), "once");
    }

    #[test]
    fn stopp_before_the_ai_begins_counts_and_the_same_wish_again_is_new() {
        let hand = |text: &str| *lock(&HANDED) = Some(Handed { text: text.into(), since: Instant::now(), at: Instant::now() });
        hand("Mal ein Haus");
        assert_eq!(taken_up("Wie spät ist es?"), From::Elsewhere, "typed meanwhile");
        assert_eq!(taken_up(" Mal ein Haus "), From::Live);
        assert_eq!(taken_up("Mal ein Haus"), From::Elsewhere, "typed later: opened without the AI again");
        // What `halt` leaves behind.
        *lock(&CALLED_OFF) = Some(("Mal ein Haus".into(), Instant::now()));
        assert_eq!(taken_up("Mal ein Haus"), From::CalledOff);
        assert_eq!(taken_up("Mal ein Haus"), From::Elsewhere);
        hand("Mal ein Haus");
        not_taken_up();
        assert!(lock(&HANDED).is_none());
    }

    /// The hands from end to end, with a page and an AI that are only played: what is said in
    /// which moment, and which requests come of it. Alone, since a stop and Live's state belong to
    /// the whole process: `cargo test --lib --features companion-e2e -- --ignored whole_evening`.
    #[cfg(feature = "companion-e2e")]
    #[test]
    #[ignore]
    fn a_whole_evening_with_the_hands() {
        use std::sync::atomic::AtomicU64;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::Listener;

        let app = mock_builder()
            .manage(crate::storage::Database::in_memory_for_tests())
            .manage(crate::agent::AgentState::default())
            .manage(crate::assistant::AssistantState::default())
            .manage(crate::wake::WakeState::default())
            .manage(crate::wake::barge::BargeState::default())
            .manage(crate::speech::SpeechState::default())
            .manage(crate::voice::VoiceState::default())
            .manage(crate::tts::TtsState::default())
            .manage(crate::island::IslandState::default())
            .manage(crate::apps::AppCatalog::default())
            .manage(crate::mail::MailState::default())
            .manage(crate::companion::CompanionState::default())
            .manage(crate::desktop::DesktopState::default())
            .manage(crate::agent::play::PlayState::default())
            .manage(crate::finder::FinderState::default())
            .manage(crate::dock::DockState::default())
            .manage(crate::performance::PerformanceState::default())
            .manage(crate::telemetry::TelemetryState::default())
            .manage(crate::replay::ReplayState::default())
            .build(mock_context(noop_assets()))
            .unwrap();
        let handle = app.handle().clone();
        // NOVA's page: passes a request on after a moment, as slowly as `takes` says.
        static TAKES: AtomicU64 = AtomicU64::new(50);
        static WORKS: AtomicU64 = AtomicU64::new(1_500);
        static LETS_GO: AtomicU64 = AtomicU64::new(0);
        let window = tauri::WebviewWindowBuilder::new(&app, crate::assistant::PANEL_LABEL, Default::default()).build().unwrap();
        tauri::async_runtime::block_on(crate::assistant::assistant_panel_ready(handle.clone(), window)).unwrap();
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let (page, seen) = (handle.clone(), log.clone());
        app.listen_any("assistant://wake", move |event| {
            let call: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            let request = call["request"].as_str().unwrap().to_string();
            let (page, seen) = (page.clone(), seen.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(TAKES.load(Ordering::SeqCst)));
                let ended = crate::agent::pretend_to_work(&page, &request, Duration::from_millis(WORKS.load(Ordering::SeqCst)), Duration::from_millis(LETS_GO.load(Ordering::SeqCst)));
                lock(&seen).push(format!("{request} ({})", ended.unwrap_or("never")));
            });
        });
        update(&handle, |state| *state = LiveState { on: true, phase: Phase::Listening, ..OFF });
        let stop = Arc::new(AtomicBool::new(false));
        let (ear, inbox) = mpsc::channel();
        let hands = std::thread::spawn({
            let (handle, stop) = (handle.clone(), stop.clone());
            move || hands(&handle, &stop, inbox)
        });
        let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
        let say = |text: &str| {
            let when = When { began: Some(Instant::now()), heard: Instant::now() };
            stops_the_hands(&handle, text, when);
            ear.send(Heard::Final(text.into(), when)).unwrap();
        };
        let did = || lock(&STATE).did.clone().unwrap_or_default();
        let came = || std::mem::take(&mut *lock(&log));

        // One wish in three breaths, somebody still talking in the last one.
        say("Mal ein Haus.");
        wait(300);
        say("mit einem roten Dach");
        wait(300);
        stt::live::UNDER_WAY.store(true, Ordering::SeqCst);
        wait(900);
        say("und daneben ein Baum.");
        stt::live::UNDER_WAY.store(false, Ordering::SeqCst);
        wait(800);
        // Meanwhile two more, the second one twice, and a remark.
        say("Danach mal noch eine Sonne.");
        wait(600);
        say("Mal einen Hund.");
        wait(500);
        say("Mal einen Hund!");
        wait(600);
        assert_eq!(did(), "Danach: Mal einen Hund!");
        say("Das sieht aber toll aus.");
        wait(7_000);
        assert_eq!(came(), ["Mal ein Haus mit einem roten Dach und daneben ein Baum. (done)", "Danach mal noch eine Sonne. (done)", "Mal einen Hund. (done)"]);

        // Stopped before the page has begun: it never does.
        TAKES.store(700, Ordering::SeqCst);
        say("Mal ein Auto.");
        wait(600);
        say("Stopp!");
        wait(200);
        assert_eq!(did(), "Angehalten");
        wait(1_000);
        assert_eq!(came(), ["Mal ein Auto. (never)"]);
        // In the breath after it: nobody hears of it.
        say("Mal ein Auto.");
        wait(100);
        say("Stopp.");
        wait(1_500);
        assert_eq!((came(), did()), (vec![], "Okay".to_string()));

        // Turned round in the middle of the work, and more of the new wish.
        TAKES.store(50, Ordering::SeqCst);
        say("Mal ein Schiff.");
        wait(900);
        say("Nein, mal lieber eine Katze.");
        wait(200);
        say("mit blauen Augen");
        wait(2_800);
        assert_eq!(came(), ["Mal ein Schiff. (stopped)", "mal lieber eine Katze mit blauen Augen (done)"]);

        // What was stopped takes a while to let go: the wish after the "Stopp" waits for that and
        // comes then, the same one too. What waited before it is gone.
        LETS_GO.store(1_500, Ordering::SeqCst);
        for wish in ["Mal eine Blume.", "Mal eine Tulpe."] {
            say("Mal eine Tulpe.");
            wait(900);
            say("Danach mal eine Wolke.");
            wait(600);
            say("Stopp!");
            wait(200);
            assert_eq!(did(), "Angehalten");
            say(wish);
            wait(4_000);
            assert_eq!(came(), ["Mal eine Tulpe. (stopped)".to_string(), format!("{wish} (done)")]);
        }
        // "Stopp" while the hands themselves are busy (here they wait for the old work to let go):
        // it counts at once, and for all that was said before it.
        say("Mal ein Schiff.");
        wait(900);
        say("Nein, mal lieber eine Katze.");
        wait(150);
        say("Danach mal eine Wolke.");
        wait(150);
        say("Stopp.");
        wait(250);
        assert_eq!(did(), "Angehalten");
        assert!(!halted() && crate::agent::busy(&handle));
        wait(3_000);
        assert_eq!(came(), ["Mal ein Schiff. (stopped)"]);
        LETS_GO.store(0, Ordering::SeqCst);

        // The AI's answer breaks off: what waits still comes.
        say("Mal einen See.");
        wait(800);
        say("Mal danach ein Boot.");
        wait(700);
        input::call_off();
        wait(3_800);
        assert_eq!(came(), ["Mal einen See. (done)", "Mal danach ein Boot. (done)"]);

        // NOVA asks whether it may, and somebody talks: the question stays. "Ja" is no click.
        WORKS.store(6_000, Ordering::SeqCst);
        say("Schick Max eine Mail.");
        wait(900);
        WORKS.store(1_500, Ordering::SeqCst);
        let mut question = crate::agent::pretend_to_ask(&handle);
        for talk in ["Ja.", "Ja, mach das.", "Das sieht aber toll aus.", "Klick auf Erlauben", "Schick Max eine Mail!"] {
            say(talk);
            wait(550);
            assert_eq!(question.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty), "{talk}");
        }
        // Another wish: a no, and it comes next. What NOVA still asks is a no too.
        say("Mal eine Blume.");
        wait(600);
        assert_eq!(question.try_recv(), Ok(false));
        assert_eq!(did(), "Okay, das lasse ich. Danach: Mal eine Blume.");
        let mut another = crate::agent::pretend_to_ask(&handle);
        wait(300);
        assert_eq!(another.try_recv(), Ok(false));
        wait(5_000);
        assert_eq!(came(), ["Schick Max eine Mail. (done)", "Mal eine Blume. (done)"]);
        // Turned round right after such a no: what the new work asks is for the user again.
        WORKS.store(3_000, Ordering::SeqCst);
        say("Schick Max eine Mail.");
        wait(900);
        let mut question = crate::agent::pretend_to_ask(&handle);
        say("Mal eine Blume.");
        wait(600);
        assert_eq!(question.try_recv(), Ok(false));
        say("Nein, mal lieber einen Fisch");
        wait(1_200);
        say("Danach mal eine Wolke.");
        wait(700);
        let mut another = crate::agent::pretend_to_ask(&handle);
        wait(400);
        assert_eq!(another.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty));
        WORKS.store(1_500, Ordering::SeqCst);
        wait(4_000);
        assert_eq!(came(), ["Schick Max eine Mail. (stopped)", "mal lieber einen Fisch (done)", "Danach mal eine Wolke. (done)"]);

        // Half a sentence, a question, an answer.
        say("Kannst du");
        wait(2_000);
        assert_eq!(did(), "Was soll ich machen?");
        say("mir einen Turm malen?");
        wait(2_600);
        assert_eq!(came(), ["Kannst du mir einen Turm malen? (done)"]);

        // The page never comes to it: the user hears of it, and said again it is done once.
        TAKES.store(10_000, Ordering::SeqCst);
        say("Mal ein Dorf.");
        wait(9_300);
        assert!(lock(&STATE).problem.is_some());
        // It is loaded once more for that (`load_page_again`), and says so when it is there.
        assert!(!crate::assistant::page_ready(&handle));
        let page = app.get_webview_window(crate::assistant::PANEL_LABEL).unwrap();
        tauri::async_runtime::block_on(crate::assistant::assistant_panel_ready(handle.clone(), page)).unwrap();
        wait(2_000);
        TAKES.store(50, Ordering::SeqCst);
        say("Mal ein Dorf.");
        wait(2_600);
        assert_eq!(came(), ["Mal ein Dorf. (never)", "Mal ein Dorf. (done)"]);

        // Live ends in the middle of it all.
        say("Live beenden.");
        wait(200);
        assert!(!on());
        hands.join().unwrap();
        *lock(&STATE) = OFF;
        input::reset();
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
