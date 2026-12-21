//! NOVA Live: "Hey NOVA, live" and the microphone stays open until "Stopp".
//! NOVA doesn't greet and doesn't answer, it does: opens sites and apps,
//! searches while the words are still being said, scrolls, switches tabs,
//! turns the sound up. What it doesn't know at once goes to the AI as a
//! typed request would, with every confirmation the AI asks for.
//!
//! Three threads: the ear (`speech::stt::live`) never waits for anything, the
//! hands (`hands`) do one thing after another, and the Island hears about both
//! through `EVENT`.

pub mod command;
mod names;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::agent::{pc, tools};
use crate::control::input;
use crate::speech::stt;
use command::{BrowserMove, Command, Parsed, Scroll, Site};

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
    /// Microphone level, 0 to 1.
    pub level: f32,
    /// When it was started (ms since 1970).
    pub since: Option<i64>,
}

const OFF: LiveState = LiveState { on: false, phase: Phase::Off, heard: String::new(), complete: false, did: None, problem: None, level: 0.0, since: None };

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
        state.on = false;
        state.phase = Phase::Off;
        state.level = 0.0;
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
        let problem = outcome.err().or_else(|| state.problem.take());
        *state = LiveState { problem, did: state.did.take(), heard: std::mem::take(&mut state.heard), complete: true, ..OFF };
    });
}

/// What the ear passes to the hands.
enum Heard {
    Partial(String),
    Final(String),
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
            if last_words.elapsed() >= IDLE_END && !stop.swap(true, Ordering::SeqCst) {
                update(app, |state| state.did = Some("Nach 10 Minuten Stille beendet".into()));
            }
        }
        // NOVA's own voice (a reply read aloud) is not the user's.
        stt::live::LiveEvent::Partial(_) | stt::live::LiveEvent::Final(_) if crate::wake::nova_speaks(app) => {}
        stt::live::LiveEvent::Partial(text) => {
            last_words = Instant::now();
            update(app, |state| {
                state.phase = Phase::Hearing;
                state.heard.clone_from(&text);
                state.complete = false;
            });
            let _ = to_hands.send(Heard::Partial(text));
        }
        stt::live::LiveEvent::Final(text) => {
            last_words = Instant::now();
            update(app, |state| {
                state.heard.clone_from(&text);
                state.complete = true;
            });
            let _ = to_hands.send(Heard::Final(text));
        }
    });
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
}

fn hands<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, inbox: Receiver<Heard>) {
    com();
    let mut memory = Hands::default();
    while let Ok(first) = inbox.recv() {
        let mut batch = vec![first];
        batch.extend(inbox.try_iter());
        // Every finished phrase counts; of the words in between only the newest.
        let last_final = batch.iter().rposition(|h| matches!(h, Heard::Final(_)));
        let newest_partial = batch.iter().rposition(|h| matches!(h, Heard::Partial(_))).filter(|p| last_final.is_none_or(|f| *p > f));
        for (index, heard) in batch.into_iter().enumerate() {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            match heard {
                Heard::Partial(text) if Some(index) == newest_partial => type_along(&mut memory, &text),
                Heard::Partial(_) => {}
                Heard::Final(text) => {
                    act(app, stop, &mut memory, &text);
                    memory.field = None;
                    memory.typed = None;
                    memory.no_field = false;
                }
            }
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
}

/// When the AI last got a request: the page takes a moment before it runs.
static HANDED: Mutex<Option<Instant>> = Mutex::new(None);
/// A wish said while NOVA works: it comes next.
static NEXT: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn working<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::agent::busy(app) || lock(&HANDED).is_some_and(|at| at.elapsed() < Duration::from_millis(2500))
}

fn halt<R: Runtime>(app: &AppHandle<R>) {
    *lock(&NEXT) = None;
    *lock(&HANDED) = None;
    crate::agent::cancel_run(app);
    crate::control::stop(app);
}

/// A request is over: what was said meanwhile comes now, unless the user took over.
pub fn work_done<R: Runtime>(app: &AppHandle<R>) {
    *lock(&HANDED) = None;
    let next = lock(&NEXT).take().filter(|(_, said)| said.elapsed() < Duration::from_secs(120));
    let Some((text, _)) = next.filter(|_| on() && !input::stopped()) else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        if on() && !working(&app) {
            ask_ai(&app, &text);
        }
    });
}

/// Heard while NOVA works on something. True: that is all there is to it.
fn heard_at_work<R: Runtime>(app: &AppHandle<R>, text: &str) -> bool {
    use command::Meanwhile;
    let did = if command::is_halt(text) {
        halt(app);
        Some("Angehalten".to_string())
    } else {
        match command::meanwhile(text) {
            Meanwhile::End => return false,
            Meanwhile::Nothing => None,
            Meanwhile::After => {
                *lock(&NEXT) = Some((text.trim().to_string(), Instant::now()));
                Some(format!("Danach: {}", text.trim()))
            }
            Meanwhile::Instead(wish) => {
                halt(app);
                ask_ai(app, &wish);
                return true;
            }
        }
    };
    update(app, |state| {
        state.phase = Phase::Listening;
        state.problem = None;
        state.did = did.or(state.did.take());
    });
    true
}

fn act<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool, memory: &mut Hands, text: &str) {
    // For whoever looks at the test version's terminal: what Live understood.
    #[cfg(debug_assertions)]
    eprintln!("[NOVA Live] heard{}: {text}", if working(app) { " while working" } else { "" });
    if working(app) && heard_at_work(app, text) {
        return;
    }
    let parsed = command::parse_all(text);
    if parsed.iter().all(|p| *p == Parsed::Nothing) {
        update(app, |state| state.phase = Phase::Listening);
        return;
    }
    if parsed.contains(&Parsed::Fast(Command::Stop)) {
        stop.store(true, Ordering::SeqCst);
        update(app, |state| {
            state.did = Some("Live beendet".into());
            state.on = false;
            state.phase = Phase::Off;
        });
        return;
    }
    let commands: Vec<Command> = parsed.into_iter().filter_map(|p| if let Parsed::Fast(c) = p { Some(c) } else { None }).collect();
    if commands.is_empty() {
        // "Spiel Lofi auf YouTube", "Spiel Entspannungsmusik": what NOVA knows without the AI too.
        return match play(app, text) {
            Some(Ok(did)) => update(app, |state| {
                state.phase = Phase::Listening;
                state.problem = None;
                state.did = Some(did);
            }),
            Some(Err(problem)) => update(app, |state| {
                state.phase = Phase::Listening;
                state.problem = Some(problem);
            }),
            None => {
                // "Öffne Paint und mal ein Haus": Paint comes up now, the AI gets the rest.
                if let Some(Command::Open(name)) = command::lead(text) {
                    update(app, |state| state.phase = Phase::Doing);
                    let before = input::foreground();
                    if let Ok(Done::Did(did)) = open(app, memory, &name) {
                        *lock(&AHEAD) = Some((text.trim().to_string(), did));
                        wait_for_front(before);
                    }
                }
                ask_ai(app, text)
            }
        };
    }
    update(app, |state| state.phase = Phase::Doing);
    let mut did = Vec::new();
    for command in commands {
        match run_command(app, memory, command) {
            Ok(Done::Did(what)) => did.push(what),
            Ok(Done::Ai) => return ask_ai(app, text),
            Err(problem) => {
                update(app, |state| {
                    state.phase = Phase::Listening;
                    state.problem = Some(problem);
                    state.did = None;
                });
                return;
            }
        }
    }
    update(app, |state| {
        state.phase = Phase::Listening;
        state.problem = None;
        state.did = Some(did.join(" · "));
    });
}

/// What NOVA did already of a request that then went to the AI: the request, and what was done.
static AHEAD: Mutex<Option<(String, String)>> = Mutex::new(None);

/// For the AI: this part of `request` is done ("Paint geöffnet").
pub fn done_ahead(request: &str) -> Option<String> {
    lock(&AHEAD).take().filter(|(text, _)| text == request.trim()).map(|(_, did)| did)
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
            Err(problem) => return Some(Err(problem)),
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
fn ask_ai<R: Runtime>(app: &AppHandle<R>, text: &str) {
    update(app, |state| {
        state.phase = Phase::Thinking;
        state.problem = None;
        state.did = None;
    });
    *lock(&HANDED) = Some(Instant::now());
    crate::assistant::hand_on(app, text.trim().to_string());
    update(app, |state| state.phase = Phase::Listening);
}

fn run_command<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, command: Command) -> Result<Done, String> {
    match command {
        Command::Stop => Ok(Done::Did("Live beendet".into())),
        Command::Open(name) => open(app, memory, &name),
        Command::Search { query, site } => search(memory, &query, site).map(Done::Did),
        Command::Scroll(how) => scroll(how).map(Done::Did),
        Command::Browser(step) => browser(step).map(Done::Did),
        Command::Media(action) => media(app, action).map(Done::Did),
        Command::Close(name) => close(app, &name),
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
    let front = front_window();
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

fn scroll(how: Scroll) -> Result<String, String> {
    let (step, keys, did) = match how {
        Scroll::Down => (1, "pagedown", "Runter"),
        Scroll::Up => (-1, "pageup", "Hoch"),
        Scroll::Bottom => (2, "ctrl+end", "Ganz unten"),
        Scroll::Top => (-2, "ctrl+home", "Ganz oben"),
    };
    let front = front_window().ok_or("Vorne ist kein Fenster, das NOVA scrollen kann.")?;
    if is_browser(&front) && pc::scroll_page(&front, step).is_ok() {
        return Ok(did.into());
    }
    // Keys are typed input: never into a terminal or one of Windows' consoles.
    if pc::is_terminal(&front.label) || !pc::accepts_input(&front.label) {
        return Err("Hier scrollt NOVA Live nicht: In Terminals tippt es nichts.".into());
    }
    pc::send_input(&front, &[pc::parse_combo(keys)?], 1, None)?;
    Ok(did.into())
}

fn browser(step: BrowserMove) -> Result<String, String> {
    let (keys, did) = match step {
        BrowserMove::NewTab => ("ctrl+t", "Neuer Tab"),
        BrowserMove::NextTab => ("ctrl+tab", "Nächster Tab"),
        BrowserMove::PreviousTab => ("ctrl+shift+tab", "Voriger Tab"),
        BrowserMove::CloseTab => ("ctrl+w", "Tab geschlossen"),
        BrowserMove::Back => ("alt+left", "Zurück"),
        BrowserMove::Forward => ("alt+right", "Vor"),
        BrowserMove::Reload => ("f5", "Neu geladen"),
    };
    let front = front_browser().ok_or("Vorne ist kein Browser.")?;
    pc::send_input(&front, &[pc::parse_combo(keys)?], 1, None)?;
    Ok(did.into())
}

fn media<R: Runtime>(app: &AppHandle<R>, action: &str) -> Result<String, String> {
    let prepared = tools::prepare(app, "media_control", &json!({ "action": action }))?;
    tools::execute(app, &prepared.action)?;
    Ok(match action {
        "volume_up" => "Lauter",
        "volume_down" => "Leiser",
        "mute" => "Ton aus",
        "unmute" => "Ton an",
        "pause" => "Pause",
        "play" => "Weiter",
        "next" => "Nächster Titel",
        "previous" => "Voriger Titel",
        other => other,
    }
    .into())
}

/// A site, a search page, or the Microsoft Store.
fn open_link(url: &str) -> Result<(), String> {
    if url.starts_with("ms-windows-store://") {
        crate::shell::open_store(url)
    } else {
        crate::shell::open_url(url)
    }
}

/// The window in front, labelled "Title (program)" as the PC helpers expect.
fn front_window() -> Option<pc::Target> {
    pc::windows().into_iter().find(|w| w.foreground).map(|w| pc::Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) })
}

fn is_browser(target: &pc::Target) -> bool {
    pc::BROWSERS.iter().any(|name| target.label.ends_with(&format!("({name})")))
}

fn front_browser() -> Option<pc::Target> {
    front_window().filter(is_browser)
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
            let scroll = pc::scroll_page(&target, 0);
            let scroll_ms = started.elapsed().as_millis();
            let started = Instant::now();
            let field = pc::search_field(&target).map(|f| f.name);
            println!("{}: scroll control {:?} ({scroll_ms} ms), search field {:?} ({} ms)", window.process, scroll.map(|_| "yes"), field, started.elapsed().as_millis());
        }
    }
}
