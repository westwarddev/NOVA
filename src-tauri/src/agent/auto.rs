//! NOVA acting by itself: routines (several steps on one word, or on a schedule),
//! watchers (it keeps an eye on something and says when it happens), and what played
//! lately. All of it runs from one background thread, only while NOVA runs. Saving
//! a routine or a watcher is what the user approves, with every step listed.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use super::memory::EVENT_CHANGED;
use super::{games, pc, tidy, tools, youtube};
use crate::storage::{self, now_millis, Database};

const KEY: &str = "nova.automation";
const PLAYED_KEY: &str = "nova.played";
/// How often the thread looks.
const TICK: Duration = Duration::from_secs(15);
/// How often a channel is asked for new videos.
const CHANNEL_EVERY: Duration = Duration::from_secs(30 * 60);
/// Load has to stay this many ticks over the limit: a spike isn't worth a word.
const SUSTAINED_TICKS: u32 = 4;
const MOST_ROUTINES: usize = 50;
const MOST_WATCHERS: usize = 30;
const MOST_STEPS: usize = 20;
const MOST_PLAYED: usize = 50;
const LONGEST_WAIT: u64 = 120;
const LONGEST_NAME: usize = 60;
const LONGEST_SAY: usize = 200;
const LONGEST_PROMPT: usize = 2000;
/// A step on a schedule runs right at its time. A question to NOVA, such as a morning
/// briefing, still counts when the PC came on a little later.
const STEPS_LATE_MINUTES: u32 = 2;
/// Decided 2026-11-08: a check for the phone every 10 minutes, at most 12 times.
const AI_CHECK_MINUTES: u32 = 10;
const AI_CHECK_CALLS: u32 = 12;
const PROMPT_LATE_MINUTES: u32 = 120;
/// After signing in, the PC is busy with itself first.
const START_DELAY: u32 = 30;
const LONGEST_START_DELAY: u32 = 600;
/// Two readings of when the PC came on differ a little (clock corrections); more is another start.
const SAME_BOOT_SECONDS: i64 = 600;
const MOST_EVENTS: usize = 5;

/// What a routine may do without asking each time. Nothing here deletes, reads
/// private things or types into other apps.
const ROUTINE_TOOLS: &[&str] = &["open_app", "open_website", "start_game", "media_control", "spotify_play", "youtube", "app_volume", "audio_output", "timer", "window_action", "end_process", "power", "wait"];

// ---------------------------------------------------------------------------
// What is saved
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub tool: String,
    #[serde(default)]
    pub input: Value,
}

/// One signing in to Windows: its number, and when the PC came on. Windows counts the numbers
/// from the start again after a real restart, so both have to match.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logon {
    pub id: String,
    /// Unix seconds.
    pub booted: i64,
}

impl Logon {
    fn is(&self, other: &Logon) -> bool {
        self.id == other.id && (self.booted - other.booted).abs() < SAME_BOOT_SECONDS
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub steps: Vec<Step>,
    /// Asked of NOVA when it runs, e.g. a briefing.
    pub prompt: Option<String>,
    /// "HH:MM"; without one it doesn't go by the clock.
    pub time: Option<String>,
    /// 0 is Sunday; empty means every day.
    pub days: Vec<u8>,
    pub last_run: Option<String>,
    /// Switched off it never runs by itself; the user can still start it.
    pub enabled: bool,
    /// "PC-Start": once after signing in to Windows, when NOVA is up.
    pub on_start: bool,
    pub delay_seconds: u32,
    /// The signing in it last ran for, so a restart of NOVA alone doesn't start it again.
    pub last_logon: Option<Logon>,
}

impl Default for Routine {
    fn default() -> Self {
        Routine { id: String::new(), name: String::new(), steps: Vec::new(), prompt: None, time: None, days: Vec::new(), last_run: None, enabled: true, on_start: false, delay_seconds: START_DELAY, last_logon: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Condition {
    /// A game has finished downloading or updating.
    GameReady { game: String },
    /// A game needs an update, or has started one.
    GameUpdate { game: String },
    CpuAbove { percent: f32 },
    MemoryAbove { percent: f32 },
    TemperatureAbove { celsius: f32 },
    /// Free space on the Windows drive.
    DiskBelow { gigabytes: f64 },
    ProgramStarts { program: String },
    ProgramEnds { program: String },
    /// The browser's downloads in the Downloads folder are finished.
    DownloadsDone,
    NewVideo { channel_id: String, channel: String },
    /// NOVA Companion: NOVA looks at the screen every few minutes and asks the AI,
    /// for a phone that asked; it gives up after `calls_left` checks.
    AiCheck { question: String, device_id: String, every_minutes: u32, calls_left: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watcher {
    pub id: String,
    /// What NOVA says when it happens, in the user's language.
    pub say: String,
    pub condition: Condition,
    /// Keeps watching afterwards; otherwise it's done after once.
    #[serde(default)]
    pub repeat: bool,
    /// A routine to run when it happens.
    #[serde(default)]
    pub routine: Option<String>,
    /// It wasn't so last time, so it counts when it becomes so.
    #[serde(default)]
    pub armed: bool,
    /// The newest video seen, for `NewVideo`.
    #[serde(default)]
    pub seen: Option<String>,
    /// NOVA Companion: the paired phone that asked, told too when it happens.
    #[serde(default)]
    pub notify_device: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Automation {
    pub routines: Vec<Routine>,
    pub watchers: Vec<Watcher>,
}

/// Only one at a time reads, changes and writes: the thread and the commands.
static SAVING: Mutex<()> = Mutex::new(());

pub fn load<R: Runtime>(app: &AppHandle<R>) -> Automation {
    app.state::<Database>().with(|c| storage::kv_get(c, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).map(in_shape).unwrap_or_default()
}

/// Steps an earlier version saved get the same shape as new ones, here, so that the warning before
/// a shutdown and the question about it see what will run.
fn in_shape(mut automation: Automation) -> Automation {
    for step in automation.routines.iter_mut().flat_map(|routine| routine.steps.iter_mut()) {
        if let Ok(input) = tools::shaped(&step.tool, &step.input) {
            step.input = input;
        }
        // SECURITY: a routine never ends a program the hard way (`checked_routine`). A "true" saved
        // as text went unread before, and must not come to count now.
        if let Some(fields) = step.input.as_object_mut().filter(|_| step.tool == "end_process") {
            fields.remove("force");
        }
    }
    automation
}

fn change<R: Runtime, T>(app: &AppHandle<R>, work: impl FnOnce(&mut Automation) -> Result<T, String>) -> Result<T, String> {
    let _saving = SAVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let before = load(app);
    let mut automation = before.clone();
    let result = work(&mut automation)?;
    if automation == before {
        return Ok(result);
    }
    let raw = serde_json::to_string(&automation).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, KEY, &raw))?;
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(result)
}

// ---------------------------------------------------------------------------
// Routines
// ---------------------------------------------------------------------------

/// What the model asked for, checked. Refuses what a routine may not do, before the user is asked.
pub fn checked_routine(name: &str, steps: &Value, prompt: Option<&str>, time: Option<&str>, days: &Value) -> Result<Routine, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
        return Err(format!("Die Routine braucht einen Namen mit höchstens {LONGEST_NAME} Zeichen."));
    }
    let steps: Vec<Step> = match steps {
        Value::Null => Vec::new(),
        Value::Array(steps) => steps.iter().map(step_from).collect::<Result<_, _>>()?,
        other => serde_json::from_value(other.clone()).map_err(|_| NO_STEP.to_string())?,
    };
    if steps.len() > MOST_STEPS {
        return Err(format!("Mehr als {MOST_STEPS} Schritte kann eine Routine nicht haben."));
    }
    for step in &steps {
        if !ROUTINE_TOOLS.contains(&step.tool.as_str()) {
            return Err(format!("„{}“ geht nicht in einer Routine, weil sie ohne Nachfragen läuft. Möglich sind: {}.", step.tool, ROUTINE_TOOLS.join(", ")));
        }
        if step.tool == "end_process" && step.input["force"].as_bool() == Some(true) {
            return Err("Eine Routine kann Programme nicht hart beenden, sonst ginge Ungespeichertes verloren.".into());
        }
        if let Some(missing) = missing_in(step) {
            return Err(format!("Bei „{}“ fehlt noch etwas: {missing}.", step_title(&step.tool)));
        }
    }
    let prompt = prompt.map(str::trim).filter(|p| !p.is_empty()).map(str::to_string);
    if prompt.as_ref().is_some_and(|p| p.chars().count() > LONGEST_PROMPT) {
        return Err(format!("Die Bitte an NOVA kann höchstens {LONGEST_PROMPT} Zeichen haben."));
    }
    if steps.is_empty() && prompt.is_none() {
        return Err("Die Routine braucht mindestens einen Schritt oder eine Bitte an NOVA.".into());
    }
    let time = time.map(|time| clock(time).ok_or("Die Uhrzeit muss wie 07:30 aussehen (HH:MM).")).transpose()?;
    let days = weekdays(days)?;
    Ok(Routine { id: storage::new_id("routine"), name: name.to_string(), steps, prompt, time, days, ..Routine::default() })
}

const NO_STEP: &str = "Jeder Schritt braucht ein Werkzeug (tool) und seine Angaben (input).";

/// A step as the model wrote it. Its arguments get the shape the tool wants now: the user sees
/// them, and a routine that runs alone at night has nobody to correct them. Some models write
/// them beside the tool's name instead of into `input`.
fn step_from(step: &Value) -> Result<Step, String> {
    let fields = step.as_object().ok_or(NO_STEP)?;
    let tool = fields.get("tool").or_else(|| fields.get("name").filter(|_| fields.contains_key("input") || fields.contains_key("arguments"))).and_then(Value::as_str).ok_or(NO_STEP)?.trim().to_string();
    let input = match ["input", "arguments", "args"].iter().find_map(|key| fields.get(*key)) {
        Some(input) => input.clone(),
        None => Value::Object(fields.iter().filter(|(key, _)| *key != "tool").map(|(key, value)| (key.clone(), value.clone())).collect()),
    };
    let input = if tool == "wait" { serde_json::json!({ "seconds": wait_seconds(&input) }) } else { tools::shaped(&tool, &input)? };
    Ok(Step { tool, input })
}

/// "7:30", "07:30:00", "7.30 Uhr" and "8 Uhr", as 07:30.
pub(super) fn clock(said: &str) -> Option<String> {
    let said = said.trim().to_lowercase();
    let plain = said.trim_start_matches("um ").trim_end_matches("uhr").trim();
    let mut parts = plain.split([':', '.']);
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = match parts.next() {
        Some(minutes) => minutes.parse().ok().filter(|_| minutes.len() == 2)?,
        None => said.ends_with("uhr").then_some(0)?,
    };
    let seconds = parts.next().is_none_or(|seconds| seconds == "00");
    (hours < 24 && minutes < 60 && seconds && parts.next().is_none()).then(|| format!("{hours:02}:{minutes:02}"))
}

/// The weekdays, 0 is Sunday. As names too; one that can't be read is an error, because without
/// any the routine would run every single day.
fn weekdays(days: &Value) -> Result<Vec<u8>, String> {
    const NAMES: &[(&str, &[u8])] = &[
        ("werktag", &[1, 2, 3, 4, 5]), ("weekday", &[1, 2, 3, 4, 5]), ("wochentag", &[1, 2, 3, 4, 5]), ("wochenende", &[6, 0]), ("weekend", &[6, 0]),
        ("so", &[0]), ("sun", &[0]), ("mo", &[1]), ("di", &[2]), ("tu", &[2]), ("mi", &[3]), ("we", &[3]), ("do", &[4]), ("th", &[4]), ("fr", &[5]), ("sa", &[6]),
    ];
    let mut read: Vec<u8> = Vec::new();
    let given = days.as_array().map(Vec::as_slice).unwrap_or_default();
    for day in given {
        if let Some(name) = day.as_str() {
            let name = name.trim().to_lowercase();
            let found = NAMES.iter().find(|(start, _)| name.starts_with(start)).map(|(_, days)| *days);
            read.extend(found.ok_or_else(|| format!("Den Wochentag „{name}“ kennt NOVA nicht: 0 ist Sonntag, 1 Montag, 6 Samstag"))?);
        } else if let Some(number) = day.as_u64().filter(|day| *day <= 7) {
            read.push((number % 7) as u8);
        }
    }
    if read.is_empty() && !given.is_empty() {
        return Err("Die Wochentage gehen von 0 (Sonntag) bis 6 (Samstag)".into());
    }
    let mut seen = std::collections::HashSet::new();
    read.retain(|day| seen.insert(*day));
    Ok(read)
}

/// What each kind of step can't do without, and what that is called in the editor.
const NEEDED: &[(&str, &str, &str)] = &[
    ("open_app", "name", "welches Programm"),
    ("open_website", "url", "die Adresse"),
    ("start_game", "game", "welches Spiel"),
    ("media_control", "action", "was passieren soll"),
    ("spotify_play", "query", "was laufen soll"),
    ("youtube", "action", "was passieren soll"),
    ("app_volume", "program", "welches Programm"),
    ("audio_output", "device", "welches Gerät"),
    ("timer", "seconds", "wie lange"),
    ("window_action", "window", "welches Fenster"),
    ("window_action", "action", "was passieren soll"),
    ("end_process", "process", "welches Programm"),
    ("power", "action", "was passieren soll"),
];

fn missing_in(step: &Step) -> Option<&'static str> {
    let is_missing = |key: &str| match &step.input[key] {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        _ => false,
    };
    NEEDED.iter().find(|(tool, key, _)| *tool == step.tool && is_missing(key)).map(|(.., words)| *words)
}

/// The name of a kind of step, as in the editor.
pub(super) fn step_title(tool: &str) -> &str {
    match tool {
        "open_app" => "Programm öffnen",
        "open_website" => "Webseite öffnen",
        "start_game" => "Spiel starten",
        "media_control" => "Wiedergabe",
        "spotify_play" => "Spotify",
        "youtube" => "YouTube",
        "app_volume" => "Lautstärke eines Programms",
        "audio_output" => "Tonausgabe",
        "timer" => "Timer",
        "window_action" => "Fenster",
        "end_process" => "Programm beenden",
        "power" => "Ein/Aus",
        "wait" => "Warten",
        other => other,
    }
}

/// One step in plain German, for the user's OK.
pub fn step_words(step: &Step) -> String {
    let text = |key: &str| step.input[key].as_str().unwrap_or_default().to_string();
    let number = |key: &str| step.input[key].as_f64().map_or(0, |n| n.round() as i64);
    let (action, window) = (text("action"), text("window"));
    match (step.tool.as_str(), action.as_str()) {
        ("open_app", _) => format!("{} öffnen", text("name")),
        ("open_website", _) => format!("{} öffnen", text("url")),
        ("start_game", _) => format!("{} starten", text("game")),
        ("spotify_play", _) => format!("„{}“ auf Spotify spielen", text("query")),
        ("audio_output", _) => format!("Ton über {} ausgeben", text("device")),
        ("end_process", _) => format!("{} beenden", text("process")),
        ("app_volume", "mute") => format!("{} stumm schalten", text("program")),
        ("app_volume", "unmute") => format!("{} wieder laut schalten", text("program")),
        ("app_volume", _) => format!("{} auf {} % Lautstärke", text("program"), number("level")),
        ("wait", _) => format!("{} Sekunden warten", number("seconds")),
        ("media_control", "play") => "Musik weiterspielen".into(),
        ("media_control", "pause") => "Musik anhalten".into(),
        ("media_control", "next") => "Nächster Titel".into(),
        ("media_control", "previous") => "Voriger Titel".into(),
        ("media_control", "set_volume") => format!("Lautstärke auf {} %", number("level")),
        ("media_control", "mute") => "Ton aus".into(),
        ("media_control", "unmute") => "Ton an".into(),
        ("power", "shutdown" | "restart") => {
            let what = if action == "restart" { "PC neu starten" } else { "PC herunterfahren" };
            match number("in_minutes") {
                0 => what.into(),
                minutes => format!("{what} in {minutes} Minuten"),
            }
        }
        ("power", "sleep") => "PC schlafen legen".into(),
        ("power", "lock") => "PC sperren".into(),
        ("window_action", "focus") => format!("{window} nach vorn holen"),
        ("window_action", "minimize") => format!("{window} minimieren"),
        ("window_action", "maximize") => format!("{window} maximieren"),
        ("window_action", "close") => format!("{window} schließen"),
        _ => call_words(step),
    }
}

/// One step as the model calls it: "open_app (name: Discord)".
fn call_words(step: &Step) -> String {
    let input = step.input.as_object().map(|fields| fields.iter().map(|(key, value)| format!("{key}: {}", value.as_str().map_or_else(|| value.to_string(), str::to_string))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    if input.is_empty() { step.tool.clone() } else { format!("{} ({input})", step.tool) }
}

const DAY_NAMES: [&str; 7] = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];

/// When it runs by itself: "täglich um 08:00", "nach dem PC-Start"; None when only on request.
pub fn schedule_words(routine: &Routine) -> Option<String> {
    let by_clock = routine.time.as_ref().map(|time| {
        let days = if routine.days.is_empty() { "täglich".to_string() } else { routine.days.iter().map(|day| DAY_NAMES[*day as usize % 7]).collect::<Vec<_>>().join(", ") };
        format!("{days} um {time}")
    });
    let when: Vec<String> = by_clock.into_iter().chain(routine.on_start.then(|| "nach dem PC-Start".to_string())).collect();
    (!when.is_empty()).then(|| when.join(" und "))
}

pub fn pick_routine(routines: &[Routine], wanted: &str) -> Result<Routine, String> {
    // "Gaming Modus", as it is heard, is "Gaming-Modus".
    let letters = |name: &str| name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let said = letters(wanted);
    let lower = wanted.trim().to_lowercase();
    if let Some(routine) = routines.iter().find(|r| r.id == wanted.trim() || r.name.to_lowercase() == lower).or_else(|| routines.iter().find(|r| !said.is_empty() && letters(&r.name) == said)) {
        return Ok(routine.clone());
    }
    let similar: Vec<&Routine> = routines.iter().filter(|r| letters(&r.name).contains(&said)).collect();
    match similar.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!("Eine Routine „{wanted}“ gibt es nicht. Es gibt: {}.", if routines.is_empty() { "noch keine".to_string() } else { routines.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ") })),
        many => Err(format!("Gemeint sein könnten: {}.", many.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// A routine that is new, or switched on again: what already passed doesn't count any more.
/// A time gone today starts tomorrow, and "PC-Start" with the next signing in.
fn from_now_on(routine: &mut Routine, now: &Clock, logon: Option<&Logon>) {
    if routine.time.as_deref().and_then(minutes_of).is_some_and(|at| at <= now.minutes) {
        routine.last_run = Some(now.date.clone());
    }
    routine.last_logon = logon.cloned();
}

/// For NOVA AI: saving under the same name replaces it.
pub fn save_routine<R: Runtime>(app: &AppHandle<R>, mut routine: Routine) -> Result<(), String> {
    from_now_on(&mut routine, &Clock::now(), logon().as_ref());
    change(app, |automation| {
        if let Some(known) = automation.routines.iter_mut().find(|known| known.name.eq_ignore_ascii_case(&routine.name)) {
            // The watchers that start it know it by its name.
            *known = Routine { id: known.id.clone(), name: known.name.clone(), ..routine };
            return Ok(());
        }
        push_routine(automation, routine)
    })
}

fn push_routine(automation: &mut Automation, routine: Routine) -> Result<(), String> {
    if automation.routines.len() >= MOST_ROUTINES {
        return Err(format!("Mehr als {MOST_ROUTINES} Routinen merkt sich NOVA nicht. Lösch erst eine."));
    }
    automation.routines.push(routine);
    Ok(())
}

/// What the editor on the Routines page sends.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// None for a new one.
    id: Option<String>,
    name: String,
    #[serde(default)]
    steps: Value,
    prompt: Option<String>,
    time: Option<String>,
    #[serde(default)]
    days: Value,
    #[serde(default = "switched_on")]
    enabled: bool,
    #[serde(default)]
    on_start: bool,
    #[serde(default)]
    delay_seconds: u32,
    /// What else starts it.
    #[serde(default)]
    events: Vec<EventDraft>,
}

fn switched_on() -> bool {
    true
}

/// Either a watcher that already starts this routine and stays, by its id, or a new one.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventDraft {
    id: Option<String>,
    /// "program_starts", as for `checked_watcher`.
    what: Option<String>,
    target: Option<String>,
    value: Option<f64>,
}

impl Draft {
    fn checked(&self) -> Result<Routine, String> {
        let time = self.time.as_deref().map(str::trim).filter(|time| !time.is_empty());
        let routine = checked_routine(&self.name, &self.steps, self.prompt.as_deref(), time, &self.days)?;
        Ok(Routine { enabled: self.enabled, on_start: self.on_start, delay_seconds: self.delay_seconds.min(LONGEST_START_DELAY), ..routine })
    }
}

/// Puts an edited routine in its place, with the watchers that start it. Returns its id.
fn put_edited(automation: &mut Automation, id: Option<&str>, mut routine: Routine, kept: &[String], added: Vec<Watcher>, now: &Clock, logon: Option<&Logon>) -> Result<String, String> {
    if automation.routines.iter().any(|known| Some(known.id.as_str()) != id && known.name.to_lowercase() == routine.name.to_lowercase()) {
        return Err(format!("Eine Routine „{}“ gibt es schon. Nimm einen anderen Namen.", routine.name));
    }
    let mut old_name = routine.name.clone();
    if let Some(id) = id {
        let known = automation.routines.iter_mut().find(|known| known.id == id).ok_or("Diese Routine gibt es nicht mehr.")?;
        routine.id = known.id.clone();
        if known.enabled && known.time == routine.time && known.days == routine.days && known.on_start == routine.on_start {
            (routine.last_run, routine.last_logon) = (known.last_run.clone(), known.last_logon.clone());
        } else {
            from_now_on(&mut routine, now, logon);
        }
        old_name = std::mem::replace(known, routine.clone()).name;
    } else {
        from_now_on(&mut routine, now, logon);
        push_routine(automation, routine.clone())?;
    }
    automation.watchers.retain_mut(|watcher| {
        if watcher.routine.as_deref() != Some(&old_name) {
            return true;
        }
        watcher.routine = Some(routine.name.clone());
        kept.contains(&watcher.id)
    });
    if automation.watchers.len() + added.len() > MOST_WATCHERS {
        return Err(format!("NOVA kann nur {MOST_WATCHERS} Dinge im Blick behalten. Nimm erst etwas heraus."));
    }
    automation.watchers.extend(added);
    Ok(routine.id)
}

fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
    if window.label() == crate::desktop::MAIN_LABEL { Ok(()) } else { Err("Nur im Hauptfenster.".into()) }
}

/// Saves what the editor shows: a new routine, or a known one by its id. Returns the id.
#[tauri::command]
pub async fn automation_save_routine<R: Runtime>(window: WebviewWindow<R>, app: AppHandle<R>, draft: Draft) -> Result<String, String> {
    only_main(&window)?;
    let work = move || {
        let routine = draft.checked()?;
        if draft.events.len() > MOST_EVENTS {
            return Err(format!("Mehr als {MOST_EVENTS} Auslöser gehen nicht."));
        }
        // Asks games, YouTube and Windows, so before anything is locked.
        let mut look = Look::default();
        let mut added = Vec::new();
        for event in draft.events.iter().filter(|event| event.id.is_none()) {
            let input = json!({ "target": event.target, "value": event.value });
            let (condition, seen) = condition_for(&app, event.what.as_deref().unwrap_or_default(), &input)?;
            let armed = !holds(&app, &condition, &mut look).unwrap_or(false);
            added.push(Watcher { id: storage::new_id("watch"), say: String::new(), condition, repeat: true, routine: Some(routine.name.clone()), armed, seen, notify_device: None });
        }
        let kept: Vec<String> = draft.events.iter().filter_map(|event| event.id.clone()).collect();
        change(&app, |automation| put_edited(automation, draft.id.as_deref(), routine, &kept, added, &Clock::now(), logon().as_ref()))
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// The switch in the list.
#[tauri::command]
pub async fn automation_set_enabled<R: Runtime>(window: WebviewWindow<R>, app: AppHandle<R>, id: String, enabled: bool) -> Result<(), String> {
    only_main(&window)?;
    change(&app, |automation| {
        let routine = automation.routines.iter_mut().find(|routine| routine.id == id).ok_or("Diese Routine gibt es nicht mehr.")?;
        if enabled && !routine.enabled {
            from_now_on(routine, &Clock::now(), logon().as_ref());
        }
        routine.enabled = enabled;
        Ok(())
    })
}

/// How one step of a test went.
#[derive(Debug, Serialize)]
pub struct Tested {
    tool: String,
    ok: bool,
    text: String,
}

/// "Testen" in the editor, after the user confirmed: runs what it shows right now, saved or not.
#[tauri::command]
pub async fn automation_test<R: Runtime>(window: WebviewWindow<R>, app: AppHandle<R>, draft: Draft) -> Result<Vec<Tested>, String> {
    only_main(&window)?;
    let routine = draft.checked()?;
    let work = move || {
        let report = run_steps(&app, &routine).into_iter().map(|(tool, outcome)| Tested { tool, ok: outcome.is_ok(), text: outcome.unwrap_or_else(|why| why) }).collect();
        ask_nova(&app, &routine);
        report
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())
}

pub fn delete_routine<R: Runtime>(app: &AppHandle<R>, wanted: &str) -> Result<String, String> {
    let routine = pick_routine(&load(app).routines, wanted)?;
    change(app, |automation| {
        forget_routine(automation, &routine.id);
        Ok(routine.name.clone())
    })
}

/// Takes a routine out, with the events that only started it. A watcher that also says something goes on without it.
fn forget_routine(automation: &mut Automation, id: &str) {
    let Some(at) = automation.routines.iter().position(|routine| routine.id == id) else { return };
    let name = automation.routines.remove(at).name;
    automation.watchers.retain_mut(|watcher| {
        if watcher.routine.as_deref() != Some(&name) {
            return true;
        }
        watcher.routine = None;
        !watcher.say.is_empty()
    });
}

/// "5", 5.0 and 5 are all five seconds.
fn wait_seconds(input: &Value) -> u64 {
    let seconds = input["seconds"].as_f64().or_else(|| input["seconds"].as_str()?.trim().parse().ok()).filter(|seconds| seconds.is_finite());
    (seconds.unwrap_or(1.0).ceil().max(0.0) as u64).min(LONGEST_WAIT)
}

/// Runs the steps one after another; each step's own checks still apply, and one
/// that fails doesn't stop the others. Returns what happened, for each step.
pub fn run_steps<R: Runtime>(app: &AppHandle<R>, routine: &Routine) -> Vec<(String, Result<String, String>)> {
    let mut report = Vec::new();
    let waited = Instant::now();
    for step in &routine.steps {
        if step.tool == "wait" {
            let seconds = wait_seconds(&step.input);
            if waited.elapsed() < Duration::from_secs(LONGEST_WAIT) {
                std::thread::sleep(Duration::from_secs(seconds));
            }
            continue;
        }
        if !ROUTINE_TOOLS.contains(&step.tool.as_str()) {
            report.push((step.tool.clone(), Err("geht nicht in einer Routine".to_string())));
            continue;
        }
        if tools::window_still_coming(&step.input) {
            while tools::window_still_coming(&step.input) {
                std::thread::sleep(tools::WINDOW_LOOK);
            }
            std::thread::sleep(tools::WINDOW_LOOK);
        }
        let outcome = tools::prepare(app, &step.tool, &step.input).and_then(|prepared| {
            let done = tools::execute(app, &prepared.action).map(|outcome| outcome.summary);
            let _ = app.state::<Database>().with(|c| storage::actions::log(c, &step.tool, &prepared.title, prepared.risk.as_str(), if done.is_ok() { "done" } else { "failed" }, &format!("Routine „{}“", routine.name)));
            crate::telemetry::track(app, crate::telemetry::Event::Tool { name: &step.tool, outcome: i64::from(done.is_ok()) });
            done
        });
        report.push((step.tool.clone(), outcome));
    }
    report
}

/// Runs a routine by itself: its steps here, and its prompt as a question to NOVA.
fn run_alone<R: Runtime>(app: &AppHandle<R>, routine: &Routine) {
    let title = format!("Routine „{}“", routine.name);
    if routine.steps.iter().any(|step| step.tool == "power" && matches!(step.input["action"].as_str(), Some("shutdown" | "restart"))) {
        crate::assistant::notify(app, &title, "Dein PC fährt gleich herunter oder startet neu. Speicher jetzt. Wenn es doch nicht sein soll, sag NOVA „Fahr doch nicht runter“.");
    }
    let report = run_steps(app, routine);
    let failed: Vec<String> = report.iter().filter_map(|(tool, outcome)| outcome.as_ref().err().map(|why| format!("{}: {why}", step_title(tool)))).collect();
    if !failed.is_empty() {
        crate::assistant::notify(app, &title, &failed.join("\n"));
    } else if !routine.steps.is_empty() {
        crate::assistant::notify(app, "NOVA", &format!("{title} ist fertig."));
    }
    ask_nova(app, routine);
}

fn ask_nova<R: Runtime>(app: &AppHandle<R>, routine: &Routine) {
    if let Some(prompt) = &routine.prompt {
        crate::assistant::wake(app, crate::wake::Source::Schedule, false, true, Some(format!("(Scheduled routine “{}”, the user isn't waiting for it) {prompt}", routine.name)));
    }
}

/// The ▶ on the Routines page.
#[tauri::command]
pub async fn automation_run<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    let routine = pick_routine(&load(&app).routines, &id)?;
    tauri::async_runtime::spawn_blocking(move || run_alone(&app, &routine)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn automation_list<R: Runtime>(app: AppHandle<R>) -> Result<Automation, String> {
    Ok(load(&app))
}

#[tauri::command]
pub async fn automation_delete_routine<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    change(&app, |automation| {
        forget_routine(automation, &id);
        Ok(())
    })
}

#[tauri::command]
pub async fn automation_delete_watcher<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    change(&app, |automation| {
        automation.watchers.retain(|watcher| watcher.id != id);
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// The clock
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Clock {
    pub weekday: u8,
    pub date: String,
    pub minutes: u32,
}

impl Clock {
    /// From the same text the model gets: "Saturday, 2026-11-07 14:03".
    fn parse(text: &str) -> Option<Clock> {
        let (day, rest) = text.split_once(", ")?;
        let (date, time) = rest.split_once(' ')?;
        let weekday = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].iter().position(|name| *name == day)? as u8;
        Some(Clock { weekday, date: date.to_string(), minutes: minutes_of(time)? })
    }

    fn now() -> Clock {
        Clock::parse(&super::local_time()).unwrap_or(Clock { weekday: 0, date: String::new(), minutes: 0 })
    }
}

fn minutes_of(time: &str) -> Option<u32> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (hours < 24 && minutes < 60 && time.len() == 5).then_some(hours * 60 + minutes)
}

/// This signing in to Windows. None when Windows doesn't say: then "PC-Start" doesn't run,
/// which is better than at every start of NOVA.
#[cfg(windows)]
fn logon() -> Option<Logon> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TokenStatistics, TOKEN_QUERY, TOKEN_STATISTICS};
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    let mut statistics = TOKEN_STATISTICS::default();
    let mut length = 0;
    // SAFETY: reads this process's own token into a struct of the size passed; the handle is closed once.
    let (read, running) = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let read = GetTokenInformation(token, TokenStatistics, Some((&raw mut statistics).cast()), size_of::<TOKEN_STATISTICS>() as u32, &mut length);
        let _ = CloseHandle(token);
        (read, GetTickCount64())
    };
    read.ok()?;
    let id = statistics.AuthenticationId;
    Some(Logon { id: format!("{:x}-{:x}", id.HighPart, id.LowPart), booted: (now_millis() - running as i64) / 1000 })
}

#[cfg(not(windows))]
fn logon() -> Option<Logon> {
    None
}

/// Whether a "PC-Start" routine runs now: its delay is over and it hasn't run since this
/// signing in. `running`: how long NOVA has been up.
fn starts_now(routine: &Routine, logon: Option<&Logon>, running: Duration) -> bool {
    let waited = running >= Duration::from_secs(u64::from(routine.delay_seconds));
    routine.enabled && routine.on_start && waited && logon.is_some_and(|now| !routine.last_logon.as_ref().is_some_and(|last| last.is(now)))
}

/// Whether a routine's time has come today and it hasn't run yet.
fn is_due(routine: &Routine, now: &Clock) -> bool {
    if !routine.enabled {
        return false;
    }
    let Some(at) = routine.time.as_deref().and_then(minutes_of) else { return false };
    let late = if routine.prompt.is_some() { PROMPT_LATE_MINUTES } else { STEPS_LATE_MINUTES };
    (routine.days.is_empty() || routine.days.contains(&now.weekday)) && routine.last_run.as_deref() != Some(&now.date) && now.minutes >= at && now.minutes - at <= late
}

// ---------------------------------------------------------------------------
// Watchers
// ---------------------------------------------------------------------------

/// Everything a check may need, read once per tick and only if a watcher asks for it.
#[derive(Default)]
struct Look {
    processes: Option<Option<Vec<String>>>,
    games: Option<Vec<games::Installed>>,
    overview: Option<Value>,
}

impl Look {
    /// `None` when Windows didn't say: nothing has ended just because the list came back empty.
    fn processes(&mut self) -> Option<&[String]> {
        self.processes.get_or_insert_with(|| pc::processes().ok().map(|list| list.into_iter().map(|(_, name)| name).collect())).as_deref()
    }

    fn game(&mut self, wanted: &str) -> Option<games::Installed> {
        games::pick_installed(self.games.get_or_insert_with(games::library), wanted).ok()
    }

    fn overview<R: Runtime>(&mut self, app: &AppHandle<R>) -> &Value {
        self.overview.get_or_insert_with(|| crate::system::overview(&app.state::<crate::system::SystemMonitor>()).unwrap_or_default())
    }
}

fn runs(processes: &[String], program: &str) -> bool {
    let wanted = pc::stem(program);
    processes.iter().any(|name| *name == wanted || name.contains(&wanted))
}

fn downloads_folder() -> Option<std::path::PathBuf> {
    crate::files::known_folders().into_iter().find(|folder| folder.id == "downloads").map(|folder| folder.path.into())
}

/// How many unfinished browser downloads there are.
pub fn partial_downloads() -> usize {
    let Some(entries) = downloads_folder().and_then(|folder| std::fs::read_dir(folder).ok()) else { return 0 };
    entries.flatten().filter(|entry| entry.path().extension().is_some_and(|e| tidy::PARTIAL.contains(&e.to_string_lossy().to_lowercase().as_str()))).count()
}

/// Whether the condition holds right now; `None` when that can't be told at the moment.
fn holds<R: Runtime>(app: &AppHandle<R>, condition: &Condition, look: &mut Look) -> Option<bool> {
    Some(match condition {
        Condition::GameReady { game } => look.game(game)?.ready,
        Condition::GameUpdate { game } => !look.game(game)?.ready,
        Condition::CpuAbove { percent } => look.overview(app)["now"]["cpuUsage"].as_f64()? as f32 >= *percent,
        Condition::MemoryAbove { percent } => {
            let now = &look.overview(app)["now"];
            (now["memoryUsed"].as_f64()? / now["memoryTotal"].as_f64()?) as f32 * 100.0 >= *percent
        }
        Condition::TemperatureAbove { celsius } => crate::system::hottest_sensor()? >= *celsius,
        Condition::DiskBelow { gigabytes } => (super::cleanup::free_space() as f64 / 1_073_741_824.0) < *gigabytes,
        Condition::ProgramStarts { program } => runs(look.processes()?, program),
        Condition::ProgramEnds { program } => !runs(look.processes()?, program),
        Condition::DownloadsDone => partial_downloads() == 0,
        // Asked apart from the others, see `tick`.
        Condition::NewVideo { .. } => false,
        Condition::AiCheck { .. } => return None,
    })
}

/// The state machine of one watcher: it goes off when the condition becomes true.
fn step_watcher(watcher: &mut Watcher, holds_now: bool) -> bool {
    if !holds_now {
        watcher.armed = true;
        return false;
    }
    let fires = watcher.armed;
    watcher.armed = false;
    fires
}

/// What to look out for, from a kind ("program_starts"), a target and a value; for a channel
/// also its newest video, which doesn't count as new.
fn condition_for<R: Runtime>(app: &AppHandle<R>, what: &str, input: &Value) -> Result<(Condition, Option<String>), String> {
    let text = |key: &str| input[key].as_str().map(str::trim).filter(|value| !value.is_empty()).map(|value| value.chars().take(300).collect::<String>()).ok_or("Sag noch, worauf NOVA achten soll (target).");
    let number = |key: &str| input[key].as_f64().filter(|value| value.is_finite()).ok_or("Da fehlt noch eine Zahl (value).");
    let mut seen = None;
    let condition = match what {
        "game_ready" => Condition::GameReady { game: games::pick_installed(&games::library(), &text("target")?)?.name },
        "game_update" => Condition::GameUpdate { game: games::pick_installed(&games::library(), &text("target")?)?.name },
        "cpu_above" => Condition::CpuAbove { percent: number("value")?.clamp(1.0, 100.0) as f32 },
        "memory_above" => Condition::MemoryAbove { percent: number("value")?.clamp(1.0, 100.0) as f32 },
        "temperature_above" => {
            if crate::system::hottest_sensor().is_none() {
                return Err("Dieser PC verrät nicht, wie warm er ist. Nimm stattdessen die Auslastung des Prozessors (cpu_above).".into());
            }
            Condition::TemperatureAbove { celsius: number("value")?.clamp(20.0, 120.0) as f32 }
        }
        "disk_below" => Condition::DiskBelow { gigabytes: number("value")?.max(0.1) },
        "program_starts" => Condition::ProgramStarts { program: text("target")? },
        "program_ends" => Condition::ProgramEnds { program: text("target")? },
        "downloads_done" => Condition::DownloadsDone,
        "new_video" => {
            let (channel_id, channel) = youtube::find_channel(&text("target")?)?;
            seen = youtube::channel_videos(&channel_id, &channel)?.first().map(|video| video.id.clone());
            Condition::NewVideo { channel_id, channel }
        }
        "ai_check" => {
            // Each check costs an AI call, so only a phone's request starts one, with a cap.
            let phone = super::phone(app).ok_or("ai_check geht nur bei Bitten vom Handy. Hier braucht es eine andere Art zu achten.")?;
            Condition::AiCheck { question: text("target")?, device_id: phone.device_id, every_minutes: AI_CHECK_MINUTES, calls_left: AI_CHECK_CALLS }
        }
        _ => return Err("Darauf kann NOVA nicht achten.".into()),
    };
    Ok((condition, seen))
}

/// What NOVA says when it happens. One that starts a routine needs no words: "Gaming-Modus, sobald
/// Fortnite startet" failed for want of them, and only after the user had said yes to it.
fn words_to_say(input: &Value) -> Result<&str, String> {
    let given = |key: &str| input[key].as_str().map(str::trim).filter(|text| !text.is_empty());
    let say = given("say").or(given("routine").map(|_| "")).ok_or("Es fehlt, was NOVA dann sagen soll (say)")?;
    if say.chars().count() > LONGEST_SAY {
        return Err(format!("Was NOVA sagt, darf höchstens {LONGEST_SAY} Zeichen haben"));
    }
    Ok(say)
}

/// What the model asked for, checked and with its starting state. Refuses what would never go off.
pub fn checked_watcher<R: Runtime>(app: &AppHandle<R>, what: &str, input: &Value) -> Result<Watcher, String> {
    let say = words_to_say(input)?;
    let (condition, seen) = condition_for(app, what, input)?;
    let routine = match input["routine"].as_str().map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => Some(pick_routine(&load(app).routines, name)?.name),
        None => None,
    };
    let holds_now = holds(app, &condition, &mut Look::default()).unwrap_or(false);
    let done_already = holds_now && !input["repeat"].as_bool().unwrap_or(false);
    match &condition {
        Condition::GameReady { game } if done_already => return Err(format!("{game} ist schon fertig installiert: Es lädt nichts.")),
        Condition::GameUpdate { game } if done_already => return Err(format!("{game} braucht schon ein Update oder bekommt gerade eins.")),
        Condition::ProgramEnds { program } if done_already => return Err(format!("{program} läuft gar nicht.")),
        Condition::ProgramStarts { program } if done_already => return Err(format!("{program} läuft schon.")),
        Condition::DownloadsDone if done_already => return Err("Im Ordner Downloads lädt gerade nichts aus dem Browser. Downloads aus Spiele-Launchern sieht NOVA so nicht; dafür gibt es game_ready.".into()),
        _ => {}
    }
    let notify_device = super::phone(app).map(|phone| phone.device_id);
    Ok(Watcher { id: storage::new_id("watch"), say: say.to_string(), condition, repeat: input["repeat"].as_bool().unwrap_or(false), routine, armed: !holds_now, seen, notify_device })
}

pub fn condition_words(condition: &Condition) -> String {
    match condition {
        Condition::GameReady { game } => format!("{game} ist fertig geladen"),
        Condition::GameUpdate { game } => format!("{game} braucht ein Update"),
        Condition::CpuAbove { percent } => format!("Prozessor über {percent:.0} %"),
        Condition::MemoryAbove { percent } => format!("Arbeitsspeicher über {percent:.0} %"),
        Condition::TemperatureAbove { celsius } => format!("Wärmer als {celsius:.0} °C"),
        Condition::DiskBelow { gigabytes } => format!("Weniger als {gigabytes:.0} GB frei"),
        Condition::ProgramStarts { program } => format!("{program} startet"),
        Condition::ProgramEnds { program } => format!("{program} wird beendet"),
        Condition::DownloadsDone => "Downloads im Browser sind fertig".into(),
        Condition::NewVideo { channel, .. } => format!("Neues Video von {channel}"),
        Condition::AiCheck { question, .. } => format!("Fürs Handy prüfen: {question}"),
    }
}

/// The same for a wish nobody has looked into yet (no game found, no channel asked).
pub fn wish_words(what: &str, input: &Value) -> String {
    let target = || input["target"].as_str().map(str::trim).filter(|target| !target.is_empty()).unwrap_or("?").chars().take(300).collect::<String>();
    let value = input["value"].as_f64().unwrap_or_default();
    condition_words(&match what {
        "game_ready" => Condition::GameReady { game: target() },
        "game_update" => Condition::GameUpdate { game: target() },
        "cpu_above" => Condition::CpuAbove { percent: value as f32 },
        "memory_above" => Condition::MemoryAbove { percent: value as f32 },
        "temperature_above" => Condition::TemperatureAbove { celsius: value as f32 },
        "disk_below" => Condition::DiskBelow { gigabytes: value },
        "program_starts" => Condition::ProgramStarts { program: target() },
        "program_ends" => Condition::ProgramEnds { program: target() },
        "downloads_done" => Condition::DownloadsDone,
        "new_video" => Condition::NewVideo { channel_id: String::new(), channel: target() },
        "ai_check" => Condition::AiCheck { question: target(), device_id: String::new(), every_minutes: 0, calls_left: 0 },
        other => return other.to_string(),
    })
}

pub fn add_watcher<R: Runtime>(app: &AppHandle<R>, watcher: Watcher) -> Result<(), String> {
    change(app, |automation| {
        if automation.watchers.len() >= MOST_WATCHERS {
            return Err(format!("NOVA kann nur {MOST_WATCHERS} Dinge im Blick behalten. Nimm erst etwas heraus."));
        }
        automation.watchers.push(watcher);
        Ok(())
    })
}

/// Whether `lower` is this one's id, or part of what it says, watches or starts.
fn is_meant(watcher: &Watcher, lower: &str) -> bool {
    watcher.id == lower || [watcher.say.as_str(), condition_words(&watcher.condition).as_str(), watcher.routine.as_deref().unwrap_or_default()].iter().any(|text| text.to_lowercase().contains(lower))
}

/// What happens then, in German for the user: what NOVA says, or the routine it starts.
pub fn then_words(watcher: &Watcher) -> String {
    let starts = watcher.routine.as_ref().map(|name| format!("Startet „{name}“"));
    [Some(watcher.say.clone()).filter(|say| !say.is_empty()), starts].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Stops by id, or by part of what it says, watches or starts; nothing given means all.
pub fn stop_watchers<R: Runtime>(app: &AppHandle<R>, wanted: Option<&str>) -> Result<usize, String> {
    change(app, |automation| {
        let before = automation.watchers.len();
        match wanted.map(|w| w.trim().to_lowercase()).filter(|w| !matches!(w.as_str(), "" | "all" | "alle" | "alles")) {
            None => automation.watchers.clear(),
            Some(lower) => automation.watchers.retain(|w| !is_meant(w, &lower)),
        }
        Ok(before - automation.watchers.len())
    })
}

// ---------------------------------------------------------------------------
// What played
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Played {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub at: i64,
}

/// What played lately, newest first. The first time, with what the Media page used to keep.
pub fn played<R: Runtime>(app: &AppHandle<R>) -> Vec<Played> {
    let db = app.state::<Database>();
    if let Some(list) = db.with(|c| storage::kv_get(c, PLAYED_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()) {
        return list;
    }
    let old = db.with(|c| storage::kv_get(c, "nova.media")).ok().flatten().and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    old.and_then(|document| serde_json::from_value(document["state"]["entries"].clone()).ok()).unwrap_or_default()
}

fn note_played<R: Runtime>(app: &AppHandle<R>) {
    let Ok(Some(state)) = crate::media::platform::state_heard() else { return };
    if !state.is_playing() || state.title().is_empty() {
        return;
    }
    let mut list = played(app);
    if list.first().is_some_and(|last| last.title == state.title() && last.artist == state.artist()) {
        return;
    }
    list.insert(0, Played { title: state.title().to_string(), artist: state.artist().to_string(), source: state.source_app_id().to_string(), at: now_millis() });
    list.truncate(MOST_PLAYED);
    if let Ok(raw) = serde_json::to_string(&list) {
        let _ = app.state::<Database>().with(|c| storage::kv_set(c, PLAYED_KEY, &raw));
    }
}

#[tauri::command]
pub async fn media_played<R: Runtime>(app: AppHandle<R>) -> Result<Vec<Played>, String> {
    Ok(played(&app))
}

#[tauri::command]
pub async fn media_played_clear<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    app.state::<Database>().with(|c| storage::kv_set(c, PLAYED_KEY, "[]"))
}

// ---------------------------------------------------------------------------
// The thread
// ---------------------------------------------------------------------------

struct Memory {
    /// Since when NOVA runs.
    started: Instant,
    over_limit: HashMap<String, u32>,
    channels_asked: HashMap<String, Instant>,
    /// When each AI check last asked.
    checks_asked: HashMap<String, Instant>,
}

impl Default for Memory {
    fn default() -> Self {
        Memory { started: Instant::now(), over_limit: HashMap::new(), channels_asked: HashMap::new(), checks_asked: HashMap::new() }
    }
}

fn sustained(watcher: &Watcher, holds_now: bool, memory: &mut Memory) -> bool {
    if !matches!(watcher.condition, Condition::CpuAbove { .. } | Condition::MemoryAbove { .. } | Condition::TemperatureAbove { .. }) {
        return holds_now;
    }
    let ticks = memory.over_limit.entry(watcher.id.clone()).or_insert(0);
    *ticks = if holds_now { *ticks + 1 } else { 0 };
    *ticks >= SUSTAINED_TICKS
}

/// New videos of the channels that are due to be asked: watcher id → (id, title).
fn new_videos(watchers: &[Watcher], memory: &mut Memory) -> HashMap<String, (String, String)> {
    let mut found = HashMap::new();
    for watcher in watchers {
        let Condition::NewVideo { channel_id, channel } = &watcher.condition else { continue };
        if memory.channels_asked.get(&watcher.id).is_some_and(|at| at.elapsed() < CHANNEL_EVERY) {
            continue;
        }
        memory.channels_asked.insert(watcher.id.clone(), Instant::now());
        if let Some(video) = youtube::channel_videos(channel_id, channel).ok().and_then(|videos| videos.into_iter().next()) {
            if watcher.seen.as_deref() != Some(&video.id) {
                found.insert(watcher.id.clone(), (video.id, video.title));
            }
        }
    }
    found
}

fn tick<R: Runtime>(app: &AppHandle<R>, memory: &mut Memory) {
    note_played(app);
    crate::tidyup::regular::tick(app);
    let snapshot = load(app);
    let now = Clock::now();
    let mut due: Vec<Routine> = Vec::new();
    // A question to NOVA waits for its turn, one at a time; steps don't need NOVA to be free.
    let mut free = !super::busy(app);
    let (logon, running) = (snapshot.routines.iter().any(|routine| routine.on_start).then(logon).flatten(), memory.started.elapsed());
    let starting = |routine: &Routine| starts_now(routine, logon.as_ref(), running);
    for routine in snapshot.routines.iter().filter(|routine| is_due(routine, &now) || starting(routine)) {
        if routine.prompt.is_some() && !std::mem::take(&mut free) {
            continue;
        }
        due.push(routine.clone());
    }
    // Asked with nothing locked: this can take seconds.
    let videos = new_videos(&snapshot.watchers, memory);
    let mut look = Look::default();
    let readings: HashMap<String, bool> = snapshot.watchers.iter().filter_map(|watcher| Some((watcher.id.clone(), holds(app, &watcher.condition, &mut look)?))).collect();
    let mut fired: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let changed = change(app, |automation| {
        for routine in automation.routines.iter_mut().filter(|routine| due.iter().any(|d| d.id == routine.id)) {
            // Each trigger notes only itself: a run after the PC start doesn't use up the one at eight.
            if is_due(routine, &now) {
                routine.last_run = Some(now.date.clone());
            }
            if starting(routine) {
                routine.last_logon = logon.clone();
            }
        }
        automation.watchers.retain_mut(|watcher| {
            if let Some((id, title)) = videos.get(&watcher.id) {
                watcher.seen = Some(id.clone());
                let say = if watcher.say.is_empty() { String::new() } else { format!("{} {title}", watcher.say) };
                fired.push((say, watcher.routine.clone(), watcher.notify_device.clone()));
                return watcher.repeat;
            }
            let Some(reading) = readings.get(&watcher.id) else { return true };
            let holds_now = sustained(watcher, *reading, memory);
            if step_watcher(watcher, holds_now) {
                fired.push((watcher.say.clone(), watcher.routine.clone(), watcher.notify_device.clone()));
                return watcher.repeat;
            }
            true
        });
        Ok(())
    });
    if changed.is_err() {
        return;
    }
    let all = load(app).routines;
    for (say, routine, device) in fired {
        if let Some(device) = device {
            crate::companion::tasks::notify(app, &device, crate::companion::protocol::NoticeKind::Watch, &say, None);
        }
        // Nothing to say: it only starts a routine, which speaks for itself.
        if !say.is_empty() {
            crate::assistant::announce(app, say);
        }
        if let Some(routine) = routine.and_then(|name| all.iter().find(|known| known.name == name && known.enabled).cloned()) {
            due.push(routine);
        }
    }
    for routine in due {
        run_alone(app, &routine);
    }
    start_ai_check(app, &snapshot.watchers, memory);
    crate::companion::tasks::tick(app);
}

/// NOVA Companion: starts one due AI check per tick, while NOVA is free.
fn start_ai_check<R: Runtime>(app: &AppHandle<R>, watchers: &[Watcher], memory: &mut Memory) {
    if super::busy(app) {
        return;
    }
    for watcher in watchers {
        let Condition::AiCheck { question, device_id, every_minutes, .. } = &watcher.condition else { continue };
        let asked = memory.checks_asked.entry(watcher.id.clone()).or_insert_with(Instant::now);
        if asked.elapsed() < Duration::from_secs(u64::from(*every_minutes) * 60) {
            continue;
        }
        *asked = Instant::now();
        crate::companion::tasks::start_check(app, watcher.id.clone(), question.clone(), device_id.clone());
        return;
    }
}

/// The answer of an AI check: it happened (NOVA says so and stops), or one check fewer is left.
pub fn finish_check<R: Runtime>(app: &AppHandle<R>, id: &str, happened: bool) {
    let mut outcome: Option<(String, String, bool)> = None;
    let _ = change(app, |automation| {
        let Some(index) = automation.watchers.iter().position(|w| w.id == id) else { return Ok(()) };
        let say = automation.watchers[index].say.clone();
        let Condition::AiCheck { question, device_id, calls_left, .. } = &mut automation.watchers[index].condition else { return Ok(()) };
        *calls_left = calls_left.saturating_sub(1);
        if happened {
            outcome = Some((say, device_id.clone(), false));
        } else if *calls_left == 0 {
            outcome = Some((format!("Ich habe aufgehört zu prüfen: {question}"), device_id.clone(), true));
        }
        if outcome.is_some() {
            automation.watchers.remove(index);
        }
        Ok(())
    });
    use crate::companion::protocol::NoticeKind;
    match outcome {
        Some((say, device, false)) => {
            crate::companion::tasks::notify(app, &device, NoticeKind::Watch, &say, None);
            crate::assistant::announce(app, say);
        }
        Some((text, device, true)) => crate::companion::tasks::notify(app, &device, NoticeKind::CheckStopped, &text, None),
        None => {}
    }
}

/// Starts the background thread.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut memory = Memory::default();
        loop {
            std::thread::sleep(TICK);
            tick(&app, &mut memory);
        }
    });
}

/// For the model: everything saved, in lines.
pub fn listing<R: Runtime>(app: &AppHandle<R>) -> (Vec<String>, Vec<String>) {
    let automation = load(app);
    let routines = automation
        .routines
        .iter()
        .map(|routine| {
            let steps = routine.steps.iter().map(call_words).collect::<Vec<_>>().join("; ");
            let prompt = routine.prompt.as_ref().map_or_else(String::new, |prompt| format!(" Asks: {prompt}"));
            format!("{}: {steps}.{prompt}{}", routine.name, schedule_words(routine).map_or_else(String::new, |when| format!(" Runs by itself: {when}{}.", if routine.enabled { "" } else { " (switched off)" })))
        })
        .collect();
    let watchers = automation.watchers.iter().map(|watcher| {
        let says = Some(&watcher.say).filter(|say| !say.is_empty()).map(|say| format!("says “{say}”"));
        let starts = watcher.routine.as_ref().map(|name| format!("starts the routine “{name}”"));
        format!("{}: {}{}", condition_words(&watcher.condition), [says, starts].into_iter().flatten().collect::<Vec<_>>().join(" and "), if watcher.repeat { ", every time" } else { "" })
    }).collect();
    (routines, watchers)
}

/// The card the panel draws for saved things.
pub fn facts_card(icon: &str, title: &str, lines: Vec<String>) -> Value {
    json!({ "kind": "facts", "icon": icon, "title": title, "lines": lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watcher(condition: Condition, armed: bool) -> Watcher {
        Watcher { id: "w".into(), say: "Fertig".into(), condition, repeat: false, routine: None, armed, seen: None, notify_device: None }
    }

    #[test]
    fn goes_off_only_when_it_becomes_so() {
        let mut w = watcher(Condition::DownloadsDone, false);
        assert!(!step_watcher(&mut w, true), "already so when it was set");
        assert!(!step_watcher(&mut w, false));
        assert!(step_watcher(&mut w, true), "it became so");
        assert!(!step_watcher(&mut w, true), "once");
        assert!(!step_watcher(&mut w, false));
        assert!(step_watcher(&mut w, true), "again after it went away");
    }

    #[test]
    fn a_spike_of_load_isnt_worth_a_word() {
        let mut memory = Memory::default();
        let w = watcher(Condition::CpuAbove { percent: 90.0 }, true);
        for _ in 1..SUSTAINED_TICKS {
            assert!(!sustained(&w, true, &mut memory));
        }
        assert!(sustained(&w, true, &mut memory));
        assert!(!sustained(&w, false, &mut memory));
        assert!(!sustained(&w, true, &mut memory), "starts over");
        assert!(sustained(&watcher(Condition::DownloadsDone, true), true, &mut memory), "only load has to last");
    }

    #[test]
    fn routines_only_do_what_needs_no_asking() {
        let steps = json!([{ "tool": "open_app", "input": { "name": "Discord" } }, { "tool": "wait", "input": { "seconds": 5 } }]);
        let routine = checked_routine(" Gaming-Modus ", &steps, None, Some("08:00"), &json!([1, 2, 9])).unwrap();
        assert_eq!(routine.name, "Gaming-Modus");
        assert_eq!(routine.days, [1, 2]);
        assert_eq!(step_words(&routine.steps[0]), "Discord öffnen");
        assert_eq!(call_words(&routine.steps[0]), "open_app (name: Discord)");
        assert!(checked_routine("x", &json!([{ "tool": "open_app", "input": { "name": " " } }]), None, None, &Value::Null).unwrap_err().contains("welches Programm"));
        assert!(checked_routine("x", &json!([{ "tool": "delete_item", "input": {} }]), None, None, &Value::Null).unwrap_err().contains("delete_item"));
        assert!(checked_routine("x", &json!([{ "tool": "send_input" }]), None, None, &Value::Null).is_err());
        assert!(checked_routine("x", &json!([{ "tool": "end_process", "input": { "process": "a", "force": true } }]), None, None, &Value::Null).is_err());
        assert!(checked_routine("x", &Value::Null, None, None, &Value::Null).unwrap_err().contains("mindestens einen Schritt"));
        assert!(checked_routine("x", &Value::Null, Some("Wetter"), Some("25:00"), &Value::Null).unwrap_err().contains("HH:MM"));
        assert!(checked_routine("", &Value::Null, Some("Wetter"), None, &Value::Null).is_err());
    }

    #[test]
    fn routines_are_saved_as_they_were_meant() {
        // The arguments beside the tool's name, numbers as words, a time and days as people say them.
        let steps = json!([{ "tool": "open_app", "name": "Discord" }, { "tool": "media_control", "input": { "action": "Set Volume", "level": "50" } }, { "tool": "wait", "input": { "seconds": "5" } }]);
        let routine = checked_routine("Abend", &steps, None, Some("7:30 Uhr"), &json!(["Montag", "Fri", 7])).unwrap();
        assert_eq!(routine.steps.iter().map(step_words).collect::<Vec<_>>(), ["Discord öffnen", "Lautstärke auf 50 %", "5 Sekunden warten"]);
        assert_eq!((routine.time.as_deref(), routine.days.as_slice()), (Some("07:30"), &[1, 5, 0][..]));
        assert_eq!(weekdays(&json!(["werktags"])), Ok(vec![1, 2, 3, 4, 5]));
        // Never quietly every day.
        assert!(checked_routine("x", &steps, None, Some("08:00"), &json!(["Feiertag"])).unwrap_err().contains("feiertag"));
        assert!(checked_routine("x", &steps, None, Some("08:00"), &json!([9])).is_err());
        for (said, time) in [("8 Uhr", Some("08:00")), ("07:30:00", Some("07:30")), ("7.30", Some("07:30")), ("8", None), ("7:3", None), ("24:00", None), ("bald", None)] {
            assert_eq!(clock(said).as_deref(), time, "{said}");
        }
    }

    #[test]
    fn a_watcher_that_starts_a_routine_needs_no_words() {
        assert_eq!(words_to_say(&json!({ "routine": "Gaming-Modus" })), Ok(""));
        assert_eq!(words_to_say(&json!({ "routine": "Gaming-Modus", "say": " Los geht's. " })), Ok("Los geht's."));
        assert!(words_to_say(&json!({ "say": " ", "routine": "" })).is_err(), "it would do nothing at all");
        assert!(words_to_say(&json!({ "say": "x".repeat(LONGEST_SAY + 1) })).is_err());
        // Its routine's name is all there is to call it by.
        let watcher = Watcher { id: "watch-1".into(), say: String::new(), condition: Condition::ProgramStarts { program: "Fortnite".into() }, repeat: true, routine: Some("Gaming-Modus".into()), armed: true, seen: None, notify_device: None };
        assert_eq!(then_words(&watcher), "Startet „Gaming-Modus“");
        assert!(is_meant(&watcher, "gaming") && is_meant(&watcher, "fortnite") && !is_meant(&watcher, "minecraft"));
    }

    #[test]
    fn steps_saved_by_an_earlier_version_do_no_more_than_they_did() {
        let step = |tool: &str, input: Value| Step { tool: tool.into(), input };
        let routine = Routine { steps: vec![step("end_process", json!({ "process": "blender", "force": "true" })), step("power", json!({ "action": "Shutdown" })), step("wait", json!({ "seconds": 5 }))], ..Routine::default() };
        let steps = in_shape(Automation { routines: vec![routine], ..Automation::default() }).routines.remove(0).steps;
        assert_eq!(steps[0].input, json!({ "process": "blender" }), "never the hard way, with nobody there");
        assert_eq!(steps[1].input["action"], "shutdown", "so the warning before it is given");
        assert_eq!(steps[2].input, json!({ "seconds": 5 }));
        let steps = json!([{ "tool": "end_process", "input": { "process": "a", "force": "true" } }]);
        assert!(checked_routine("x", &steps, None, None, &Value::Null).unwrap_err().contains("nicht hart"), "nor as a new one");
    }

    #[test]
    fn knows_when_a_routine_is_due() {
        let now = Clock::parse("Saturday, 2026-11-07 08:01").unwrap();
        assert_eq!(now, Clock { weekday: 6, date: "2026-11-07".into(), minutes: 481 });
        let steps = Routine { steps: vec![Step { tool: "wait".into(), input: Value::Null }], time: Some("08:00".into()), ..Routine::default() };
        assert!(is_due(&steps, &now));
        assert!(!is_due(&Routine { days: vec![1], ..steps.clone() }, &now), "wrong day");
        assert!(is_due(&Routine { days: vec![6], ..steps.clone() }, &now));
        assert!(!is_due(&Routine { last_run: Some("2026-11-07".into()), ..steps.clone() }, &now), "already ran today");
        assert!(!is_due(&Routine { time: Some("09:00".into()), ..steps.clone() }, &now), "not yet");
        assert!(!is_due(&Routine { time: None, ..steps.clone() }, &now));
        let later = Clock { minutes: 490, ..now.clone() };
        assert!(!is_due(&steps, &later), "a shutdown at 23:00 doesn't happen when the PC comes back on");
        let briefing = Routine { prompt: Some("Wetter".into()), time: Some("08:00".into()), ..Routine::default() };
        assert!(is_due(&briefing, &later), "a briefing does");
        assert!(is_due(&Routine { steps: steps.steps.clone(), ..briefing.clone() }, &later), "also when it opens something first");
        assert!(!is_due(&briefing, &Clock { minutes: 700, ..now }));
    }

    #[test]
    fn finds_routines_by_name() {
        let routine = |name: &str| Routine { id: name.into(), name: name.into(), ..Routine::default() };
        let all = [routine("Gaming-Modus"), routine("Morgenbriefing"), routine("Morgensport")];
        assert_eq!(pick_routine(&all, "gaming").unwrap().name, "Gaming-Modus");
        assert_eq!(pick_routine(&all, "Gaming Modus").unwrap().name, "Gaming-Modus", "a hyphen can't be heard");
        assert_eq!(pick_routine(&all, "Morgenbriefing").unwrap().name, "Morgenbriefing");
        assert!(pick_routine(&all, "morgen").unwrap_err().contains("könnten"));
        assert!(pick_routine(&all, "nichts").unwrap_err().contains("Gaming-Modus"));
    }

    fn signed_in(id: &str, booted: i64) -> Logon {
        Logon { id: id.into(), booted }
    }

    #[test]
    fn pc_start_runs_once_per_signing_in_and_after_its_delay() {
        let first = signed_in("0-1a2b", 1_000_000);
        let routine = Routine { on_start: true, delay_seconds: 60, ..Routine::default() };
        let minute = Duration::from_secs(60);
        assert!(!starts_now(&routine, Some(&first), Duration::from_secs(45)), "the PC is still busy");
        assert!(starts_now(&routine, Some(&first), minute));
        let ran = Routine { last_logon: Some(first.clone()), ..routine.clone() };
        assert!(!starts_now(&ran, Some(&signed_in("0-1a2b", 1_000_004)), minute), "NOVA alone was restarted");
        assert!(starts_now(&ran, Some(&signed_in("0-9f00", 1_000_000)), minute), "signed out and in again");
        assert!(starts_now(&ran, Some(&signed_in("0-1a2b", 1_090_000)), minute), "a real restart counts from the start again");
        assert!(!starts_now(&Routine { enabled: false, ..routine.clone() }, Some(&first), minute));
        assert!(!starts_now(&Routine { on_start: false, ..routine.clone() }, Some(&first), minute));
        assert!(!starts_now(&routine, None, minute), "Windows didn't say: not at every start of NOVA");
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_this_signing_in_apart() {
        let (one, two) = (logon().unwrap(), logon().unwrap());
        assert!(one.is(&two) && one.booted > 0 && one.id.contains('-'), "{one:?}");
    }

    #[test]
    fn a_switched_off_routine_stays_quiet() {
        let now = Clock { weekday: 6, date: "2026-11-07".into(), minutes: 481 };
        let routine = Routine { time: Some("08:00".into()), steps: vec![Step { tool: "wait".into(), input: Value::Null }], ..Routine::default() };
        assert!(is_due(&routine, &now));
        assert!(!is_due(&Routine { enabled: false, ..routine }, &now));
    }

    fn draft(value: Value) -> Draft {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_editor_saves_by_id_and_takes_its_events_along() {
        let now = Clock { weekday: 1, date: "2026-12-14".into(), minutes: 600 };
        let logon = signed_in("0-1", 5000);
        let steps = json!([{ "tool": "open_app", "input": { "name": "Discord" } }]);
        let mut automation = Automation::default();
        let new = draft(json!({ "name": "Gaming", "steps": steps, "time": "08:00", "days": [1], "onStart": true, "delaySeconds": 60 })).checked().unwrap();
        assert!(new.enabled && new.on_start && new.delay_seconds == 60);
        let starts = |id: &str, name: &str| Watcher { routine: Some(name.into()), id: id.into(), say: String::new(), ..watcher(Condition::DownloadsDone, true) };
        let id = put_edited(&mut automation, None, new.clone(), &[], vec![starts("w1", "Gaming")], &now, Some(&logon)).unwrap();
        // Saved after eight and after signing in: both start with the next one.
        assert_eq!(automation.routines[0].last_run.as_deref(), Some("2026-12-14"));
        assert!(!starts_now(&automation.routines[0], Some(&logon), Duration::from_secs(999)));

        // Renamed, one event kept, one added; a watcher of another routine stays out of it.
        automation.watchers.push(starts("other", "Musik"));
        let edited = Routine { name: "Zocken".into(), ..new.clone() };
        let again = put_edited(&mut automation, Some(&id), edited.clone(), &["w1".into()], vec![starts("w2", "Zocken")], &now, None).unwrap();
        assert_eq!((again.as_str(), automation.routines.len()), (id.as_str(), 1));
        assert_eq!(automation.routines[0].last_logon, Some(logon), "only the name changed: what ran stays noted");
        let linked: Vec<(&str, Option<&str>)> = automation.watchers.iter().map(|w| (w.id.as_str(), w.routine.as_deref())).collect();
        assert_eq!(linked, [("w1", Some("Zocken")), ("other", Some("Musik")), ("w2", Some("Zocken"))]);
        put_edited(&mut automation, Some(&id), edited.clone(), &[], Vec::new(), &now, None).unwrap();
        assert_eq!(automation.watchers.len(), 1, "an event taken out is gone");

        // Gone with its silent event; one that also says something stays and starts nothing any more.
        automation.watchers.push(starts("w3", "Zocken"));
        automation.watchers.push(Watcher { say: "Fertig!".into(), ..starts("w4", "Zocken") });
        let mut without = automation.clone();
        forget_routine(&mut without, &id);
        let left: Vec<(&str, Option<&str>)> = without.watchers.iter().map(|w| (w.id.as_str(), w.routine.as_deref())).collect();
        assert_eq!((without.routines.len(), left), (0, vec![("other", Some("Musik")), ("w4", None)]));

        assert!(put_edited(&mut automation, None, edited, &[], Vec::new(), &now, None).unwrap_err().contains("gibt es schon"));
        assert!(put_edited(&mut automation, Some("weg"), new, &[], Vec::new(), &now, None).is_err());
        assert!(draft(json!({ "name": "x", "steps": [{ "tool": "delete_item", "input": {} }] })).checked().is_err(), "the editor can't do more than NOVA");
    }

    #[test]
    fn says_in_german_what_a_routine_does_and_when() {
        let words = |tool: &str, input: Value| step_words(&Step { tool: tool.into(), input });
        assert_eq!(words("app_volume", json!({ "action": "set", "program": "Discord", "level": 40 })), "Discord auf 40 % Lautstärke");
        assert_eq!(words("power", json!({ "action": "shutdown", "in_minutes": 30 })), "PC herunterfahren in 30 Minuten");
        assert_eq!(words("media_control", json!({ "action": "set_volume", "level": 20 })), "Lautstärke auf 20 %");
        assert_eq!(words("youtube", json!({ "action": "play" })), "youtube (action: play)", "never nothing");
        let routine = Routine { time: Some("08:00".into()), days: vec![1, 2], on_start: true, ..Routine::default() };
        assert_eq!(schedule_words(&routine).unwrap(), "Mo, Di um 08:00 und nach dem PC-Start");
        assert_eq!(schedule_words(&Routine::default()), None);
    }

    #[test]
    fn old_saved_data_still_loads() {
        let automation: Automation = serde_json::from_str(r#"{"routines":[{"id":"a","name":"x"}],"watchers":[{"id":"b","say":"s","condition":{"type":"downloadsDone"}}]}"#).unwrap();
        assert_eq!(automation.watchers[0].condition, Condition::DownloadsDone);
        assert!(!automation.watchers[0].armed);
        assert!(automation.routines[0].enabled && !automation.routines[0].on_start, "routines from before 2.0 keep running");
        let roundtrip = serde_json::to_string(&Condition::NewVideo { channel_id: "UC".into(), channel: "x".into() }).unwrap();
        assert!(roundtrip.contains("newVideo") && roundtrip.contains("channelId"));
    }
}
