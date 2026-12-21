//! Smart conversation ending in Discord calls (1.12.2). After an announcement through
//! NOVA-Relay the bot doesn't leave at once: NOVA asks „Bevor ich gehe: Möchte mir noch
//! jemand etwas mitteilen? …“, the relay hands over what each person says (16 kHz WAV,
//! one per utterance and speaker), NOVA transcribes it here with its offline recognizer
//! (Parakeet, nothing leaves the PC for that) and ends the round as soon as someone says
//! „Das war's“ or something like it, after 30 seconds of silence, or after two minutes.
//!
//! Privacy: only people in the call when the question ended are recorded (they heard that
//! NOVA writes down what they say; the relay enforces it). Audio lives in memory until it
//! is transcribed and is then dropped, here and on the relay; only the text is kept, in
//! the Discord tab, until the user deletes it. Without the offline recognizer NOVA doesn't
//! ask at all and leaves as before.

use std::time::{Duration, Instant};

use base64::Engine;
use rusqlite::params;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const CONFIG_KEY: &str = "nova.discord.closing";
pub const EVENT_CHANGED: &str = "closing://changed";
/// The question, word for word as the user wants it.
pub const QUESTION: &str = "Bevor ich gehe: Möchte mir noch jemand etwas mitteilen? Wenn ihr fertig mit eurer Nachricht seid, sagt bitte einfach: Das war's.";
const FAREWELL_DONE: &str = "Danke, ich richte es aus. Tschüss!";
const FAREWELL_QUIET: &str = "Okay, dann bin ich weg. Tschüss!";
/// How long one poll waits on the relay for something new.
const POLL_WAIT: u64 = 15;
/// Polls that may fail in a row before NOVA gives the round up.
const MOST_FAILED_POLLS: u32 = 3;
const MOST_ROUNDS_KEPT: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub enabled: bool,
    /// Ends the round when nobody spoke for this long.
    pub silence_seconds: u64,
    /// The whole round, at most.
    pub max_seconds: u64,
    /// Adds „Was ihr jetzt sagt, schreibe ich für … auf.“ to the question.
    pub notice: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: true, silence_seconds: 30, max_seconds: 120, notice: true }
    }
}

impl Config {
    fn clamped(mut self) -> Self {
        self.silence_seconds = self.silence_seconds.clamp(10, 120);
        self.max_seconds = self.max_seconds.clamp(30, 300).max(self.silence_seconds);
        self
    }
}

pub fn config<R: Runtime>(app: &AppHandle<R>) -> Config {
    let saved: Option<Config> = app.state::<Database>().with(|c| storage::kv_get(c, CONFIG_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok());
    saved.unwrap_or_default().clamped()
}

/// Whether an announcement should keep the bot for a closing round: on, and the offline
/// recognizer is there to understand the answers.
pub fn wanted<R: Runtime>(app: &AppHandle<R>) -> bool {
    config(app).enabled && crate::speech::stt::ready(app)
}

/// What NOVA says to open the round.
pub fn question(owner: Option<&str>, notice: bool) -> String {
    if !notice {
        return QUESTION.to_string();
    }
    let whom = owner.map_or_else(|| "meinen Besitzer".to_string(), str::to_string);
    format!("{QUESTION} Was ihr jetzt sagt, schreibe ich für {whom} auf.")
}

// ---------------------------------------------------------------------------
// „Das war's“: recognized on the transcribed text, with room for how people say it and
// for what the recognizer makes of it.
// ---------------------------------------------------------------------------

/// Lowercase words without punctuation; umlauts spelled out and apostrophes dropped, so
/// „War's“, „wars“ and „war’s“ are the same word.
pub fn words(text: &str) -> Vec<String> {
    let mut clean = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        match c {
            '\'' | '’' | '‘' | '´' | '`' => {}
            'ä' => clean.push_str("ae"),
            'ö' => clean.push_str("oe"),
            'ü' => clean.push_str("ue"),
            'ß' => clean.push_str("ss"),
            c if c.is_alphanumeric() => clean.push(c),
            _ => clean.push(' '),
        }
    }
    clean.split_whitespace().map(str::to_string).collect()
}

/// Words people add after the end: „Das war's, danke!“, „Ich bin fertig, tschüss.“
const TRAILING: &[&str] = &["danke", "dankeschoen", "vielen", "tschuess", "tschau", "ciao", "bye", "ok", "okay", "so", "ja", "jo", "gut", "also", "dann", "nova", "erstmal", "mal", "erst", "schon", "eigentlich", "auch", "jetzt", "von", "mir", "uns", "zu", "sagen", "leute", "jungs"];

/// How a message can end. Two words at least: „fertig“ alone ends too many sentences.
const ENDINGS: &[&[&str]] = &[
    &["das", "wars"],
    &["das", "war", "es"],
    &["das", "war", "alles"],
    &["das", "ist", "alles"],
    &["das", "waere", "alles"],
    &["ich", "bin", "fertig"],
    &["bin", "fertig"],
    &["mehr", "habe", "ich", "nicht"],
    &["mehr", "hab", "ich", "nicht"],
    &["mehr", "hab", "ich", "nich"],
    &["mehr", "gibts", "nicht"],
    &["ende", "der", "nachricht"],
    &["nachricht", "ende"],
];

/// Equal, or one letter off for longer words (the recognizer hears „waas“ or „wahrs“).
fn near(heard: &str, wanted: &str) -> bool {
    if heard == wanted {
        return true;
    }
    if heard.chars().count() < 4 || wanted.chars().count() < 4 {
        return false;
    }
    edit_distance(heard, wanted) <= 1
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let current = row[j + 1];
            row[j + 1] = (previous + usize::from(ca != cb)).min(row[j] + 1).min(current + 1);
            previous = current;
        }
    }
    row[b.len()]
}

/// Whether this utterance ends the speaker's message: one of the endings is how it ends,
/// after dropping thanks and goodbyes. „Das war's noch nicht“ and „ich bin noch nicht
/// fertig“ don't end anything.
pub fn ends_message(text: &str) -> bool {
    let mut words = words(text);
    // „…nicht“ is the end of „mehr habe ich nicht“, so it is never dropped as filler.
    while words.last().is_some_and(|w| TRAILING.contains(&w.as_str())) {
        // Keep „von mir“ / „schon“ when they are all there is: nothing ended then.
        if words.len() <= 2 {
            break;
        }
        words.pop();
    }
    ENDINGS.iter().any(|ending| words.len() >= ending.len() && words[words.len() - ending.len()..].iter().zip(ending.iter()).all(|(heard, wanted)| near(heard, wanted)))
}

// ---------------------------------------------------------------------------
// The round
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// Someone said „Das war's“.
    Done,
    Silent,
    Max,
    /// Everybody left the call.
    Empty,
    /// The relay ended the round on its own.
    Ended,
}

impl Ending {
    fn state(self) -> &'static str {
        match self {
            Ending::Done => "done",
            Ending::Silent => "silent",
            Ending::Max => "max",
            Ending::Empty => "empty",
            Ending::Ended => "ended",
        }
    }

    fn farewell(self) -> Option<&'static str> {
        match self {
            Ending::Done => Some(FAREWELL_DONE),
            Ending::Silent | Ending::Max => Some(FAREWELL_QUIET),
            Ending::Empty | Ending::Ended => None,
        }
    }
}

fn changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(EVENT_CHANGED, ());
}

fn set_state<R: Runtime>(app: &AppHandle<R>, id: &str, state: &str, detail: Option<&str>, ended: bool) {
    let ended_at = ended.then(storage::now_millis);
    let _ = app.state::<Database>().with(|c| {
        Ok(c.execute("UPDATE discord_closings SET state = ?2, detail = COALESCE(?3, detail), ended_at = COALESCE(?4, ended_at) WHERE id = ?1", params![id, state, detail, ended_at])?)
    });
    changed(app);
}

/// Text of one utterance; the audio is gone when this returns.
fn transcribe<R: Runtime>(app: &AppHandle<R>, wav_b64: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(wav_b64).map_err(|_| "NOVA-Relay hat eine Aufnahme geschickt, die NOVA nicht lesen kann".to_string())?;
    let pcm = crate::speech::wav::from_wav(&bytes).ok_or("NOVA-Relay hat eine Aufnahme geschickt, die NOVA nicht lesen kann")?;
    drop(bytes);
    let samples = if pcm.rate == 16_000 { pcm.samples } else { crate::speech::wav::resample(&pcm.samples, pcm.rate, 16_000) };
    let mut recognizer = crate::speech::stt::take(app)?;
    match recognizer.asr.transcribe(&samples) {
        Ok(text) => {
            crate::speech::stt::give_back(app, recognizer);
            Ok(text.trim().to_string())
        }
        Err(error) => {
            crate::speech::stt::discard(app, recognizer);
            Err(error)
        }
    }
}

/// Asks, listens, transcribes, until the round ends. Errors leave the call in `run`.
fn round<R: Runtime>(app: &AppHandle<R>, id: &str, session: &str, config: &Config) -> Result<Ending, String> {
    let owner = crate::agent::user_name(app);
    let wav = crate::speech::speak(app, None, &question(owner.as_deref(), config.notice), 1.0)?;
    let informed = tauri::async_runtime::block_on(crate::relay::closing_ask(session, wav, config.silence_seconds, config.max_seconds))?;
    let _ = app.state::<Database>().with(|c| Ok(c.execute("UPDATE discord_closings SET informed = ?2 WHERE id = ?1", params![id, informed as i64])?));
    set_state(app, id, "listening", None, false);
    let started = Instant::now();
    // NOVA's own limit, in case the relay's never comes.
    let limit = Duration::from_secs(config.max_seconds + 45);
    let mut after = 0u64;
    let mut failures = 0;
    loop {
        if started.elapsed() > limit {
            return Ok(Ending::Max);
        }
        let poll = match tauri::async_runtime::block_on(crate::relay::closing_poll(session, after, POLL_WAIT)) {
            Ok(poll) => {
                failures = 0;
                poll
            }
            Err(why) => {
                failures += 1;
                if failures >= MOST_FAILED_POLLS {
                    return Err(why);
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        for utterance in poll["utterances"].as_array().cloned().unwrap_or_default() {
            let seq = utterance["seq"].as_u64().unwrap_or(0);
            if seq <= after {
                continue;
            }
            after = seq;
            let Some(audio) = utterance["wav"].as_str() else { continue };
            let text = match transcribe(app, audio) {
                Ok(text) => text,
                Err(why) => {
                    eprintln!("[NOVA] closing round: an utterance couldn't be transcribed ({why})");
                    continue;
                }
            };
            if text.is_empty() {
                continue;
            }
            let ends = ends_message(&text);
            let user_id: String = utterance["userId"].as_str().unwrap_or_default().chars().filter(char::is_ascii_digit).take(20).collect();
            let speaker: String = utterance["name"].as_str().unwrap_or("Jemand").chars().take(100).collect();
            let said_at = utterance["at"].as_i64().unwrap_or_else(storage::now_millis);
            let seconds = utterance["seconds"].as_f64().unwrap_or(0.0);
            let _ = app.state::<Database>().with(|c| {
                Ok(c.execute(
                    "INSERT INTO discord_closing_messages (closing_id, user_id, speaker, said_at, seconds, text, ends_round) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, user_id, speaker, said_at, seconds, text, ends],
                )?)
            });
            changed(app);
            if ends {
                return Ok(Ending::Done);
            }
        }
        match poll["state"].as_str().unwrap_or("listening") {
            // "waiting": the question is still playing.
            "listening" | "waiting" => {}
            "silent" => return Ok(Ending::Silent),
            "max" => return Ok(Ending::Max),
            "empty" => return Ok(Ending::Empty),
            _ => return Ok(Ending::Ended),
        }
    }
}

/// Starts a closing round in the background; the announcement tool returns at once.
pub fn run<R: Runtime>(app: &AppHandle<R>, session: String, server: String, channel: String) {
    let config = config(app);
    let id = session.clone();
    let inserted = app.state::<Database>().with(|c| {
        Ok(c.execute("INSERT OR REPLACE INTO discord_closings (id, server, channel, started_at, state) VALUES (?1, ?2, ?3, ?4, 'asking')", params![id, server, channel, storage::now_millis()])?)
    });
    if let Err(why) = inserted {
        eprintln!("[NOVA] closing round: couldn't be saved ({why})");
    }
    prune(app);
    changed(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = round(&app, &id, &session, &config);
        let (state, detail) = match &outcome {
            Ok(ending) => (ending.state(), None),
            Err(why) => ("error", Some(why.clone())),
        };
        // Always leave, with a goodbye when there is someone to hear it.
        let farewell = outcome.as_ref().ok().and_then(|ending| ending.farewell()).and_then(|text| crate::speech::speak(&app, None, text, 1.0).ok());
        if let Err(why) = tauri::async_runtime::block_on(crate::relay::closing_end(&session, farewell)) {
            // The relay leaves on its own when NOVA stops asking; nothing else to do here.
            eprintln!("[NOVA] closing round: the relay didn't confirm the end ({why})");
        }
        set_state(&app, &id, state, detail.as_deref(), true);
        let count: i64 = app.state::<Database>().with(|c| Ok(c.query_row("SELECT count(*) FROM discord_closing_messages WHERE closing_id = ?1", [&id], |row| row.get(0))?)).unwrap_or(0);
        eprintln!("[NOVA] closing round in {channel} ({server}): {count} messages, ended: {state}");
        if count > 0 {
            let body = if count == 1 { format!("1 Nachricht aus {channel}. Du findest sie im Discord-Tab.") } else { format!("{count} Nachrichten aus {channel}. Du findest sie im Discord-Tab.") };
            crate::assistant::notify(&app, "Nachrichten aus dem Discord-Call", &body);
        }
    });
}

/// Keeps the newest rounds.
fn prune<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.state::<Database>().with(|c| {
        Ok(c.execute(
            "DELETE FROM discord_closings WHERE id NOT IN (SELECT id FROM discord_closings ORDER BY started_at DESC LIMIT ?1)",
            [MOST_ROUNDS_KEPT as i64],
        )?)
    });
}

/// A round NOVA was running when it closed can't go on: the relay left on its own.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.state::<Database>().with(|c| {
        Ok(c.execute(
            "UPDATE discord_closings SET state = 'error', detail = 'NOVA wurde während der Runde beendet.', ended_at = COALESCE(ended_at, started_at) WHERE state IN ('asking', 'listening')",
            [],
        )?)
    });
}

// ---------------------------------------------------------------------------
// The Discord tab
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    user_id: String,
    speaker: String,
    said_at: i64,
    seconds: f64,
    text: String,
    ends_round: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Round {
    id: String,
    server: String,
    channel: String,
    started_at: i64,
    ended_at: Option<i64>,
    state: String,
    detail: Option<String>,
    informed: i64,
    messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingView {
    config: Config,
    /// The offline recognizer is downloaded.
    stt_ready: bool,
    relay_configured: bool,
    rounds: Vec<Round>,
}

fn rounds<R: Runtime>(app: &AppHandle<R>) -> Vec<Round> {
    app.state::<Database>()
        .with(|c| {
            let mut statement = c.prepare("SELECT id, server, channel, started_at, ended_at, state, detail, informed FROM discord_closings ORDER BY started_at DESC LIMIT ?1")?;
            let mut rounds: Vec<Round> = statement
                .query_map([MOST_ROUNDS_KEPT as i64], |row| {
                    Ok(Round { id: row.get(0)?, server: row.get(1)?, channel: row.get(2)?, started_at: row.get(3)?, ended_at: row.get(4)?, state: row.get(5)?, detail: row.get(6)?, informed: row.get(7)?, messages: Vec::new() })
                })?
                .collect::<Result<_, _>>()?;
            let mut messages = c.prepare("SELECT user_id, speaker, said_at, seconds, text, ends_round FROM discord_closing_messages WHERE closing_id = ?1 ORDER BY said_at, id")?;
            for round in &mut rounds {
                round.messages = messages
                    .query_map([&round.id], |row| Ok(Message { user_id: row.get(0)?, speaker: row.get(1)?, said_at: row.get(2)?, seconds: row.get(3)?, text: row.get(4)?, ends_round: row.get(5)? }))?
                    .collect::<Result<_, _>>()?;
            }
            Ok(rounds)
        })
        .unwrap_or_default()
}

fn view<R: Runtime>(app: &AppHandle<R>) -> ClosingView {
    ClosingView { config: config(app), stt_ready: crate::speech::stt::ready(app), relay_configured: crate::relay::configured(), rounds: rounds(app) }
}

#[tauri::command]
pub async fn closing_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<ClosingView> {
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn closing_configure<R: Runtime>(app: AppHandle<R>, enabled: Option<bool>, silence_seconds: Option<u64>, max_seconds: Option<u64>, notice: Option<bool>) -> CommandResult<ClosingView> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut config = config(&app);
        if let Some(enabled) = enabled {
            config.enabled = enabled;
        }
        if let Some(silence) = silence_seconds {
            config.silence_seconds = silence;
        }
        if let Some(max) = max_seconds {
            config.max_seconds = max;
        }
        if let Some(notice) = notice {
            config.notice = notice;
        }
        let config = config.clamped();
        let raw = serde_json::to_string(&config).map_err(|e| e.to_string())?;
        app.state::<Database>().with(|c| storage::kv_set(c, CONFIG_KEY, &raw))?;
        changed(&app);
        Ok(view(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn closing_delete<R: Runtime>(app: AppHandle<R>, id: String) -> CommandResult<ClosingView> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Database>().with(|c| {
            c.execute("DELETE FROM discord_closing_messages WHERE closing_id = ?1", [&id])?;
            c.execute("DELETE FROM discord_closings WHERE id = ?1 AND state NOT IN ('asking', 'listening')", [&id])?;
            Ok(())
        })?;
        changed(&app);
        Ok(view(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn closing_clear<R: Runtime>(app: AppHandle<R>) -> CommandResult<ClosingView> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Database>().with(|c| {
            c.execute("DELETE FROM discord_closing_messages WHERE closing_id IN (SELECT id FROM discord_closings WHERE state NOT IN ('asking', 'listening'))", [])?;
            c.execute("DELETE FROM discord_closings WHERE state NOT IN ('asking', 'listening')", [])?;
            Ok(())
        })?;
        changed(&app);
        Ok(view(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The relay's poll answer as NOVA reads it, for tests of the loop's decisions.
#[cfg(test)]
fn poll_state(poll: &Value) -> &str {
    poll["state"].as_str().unwrap_or("listening")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn das_wars_and_its_variants_end_a_message() {
        for text in [
            "Das war's.",
            "Das war es.",
            "das wars",
            "Das war’s von mir.",
            "Das war's von mir, danke!",
            "Ich bin fertig.",
            "Mehr habe ich nicht.",
            "Mehr hab ich nicht zu sagen.",
            "Sag Luca, dass wir morgen um acht zocken. Das war's.",
            "Bring bitte Chips mit. Das wars dann, tschüss!",
            "Das ist alles.",
            "Ok, das war es schon.",
            // What the recognizer makes of it now and then.
            "Das waas.",
            "Das wahrs.",
        ] {
            assert!(ends_message(text), "{text}");
        }
    }

    #[test]
    fn other_sentences_dont() {
        for text in [
            "Das war's noch nicht, warte.",
            "Ich bin noch nicht fertig.",
            "Das war echt lustig gestern.",
            "Ich bin mit dem Essen fertig und komme gleich.",
            "Das war es wert.",
            "Fertig.",
            "Was?",
            "Das was ich sagen wollte ist, dass ich später komme.",
            "",
            "Danke",
            "von mir",
        ] {
            assert!(!ends_message(text), "{text}");
        }
    }

    #[test]
    fn words_are_cleaned() {
        assert_eq!(words("Das War’s, tschüss!"), vec!["das", "wars", "tschuess"]);
        assert_eq!(words("  Mehr  hab' ich nicht… "), vec!["mehr", "hab", "ich", "nicht"]);
    }

    #[test]
    fn the_question_is_word_for_word_and_says_who_listens() {
        assert_eq!(question(None, false), QUESTION);
        let asked = question(Some("Luca"), true);
        assert!(asked.starts_with(QUESTION));
        assert!(asked.ends_with("Was ihr jetzt sagt, schreibe ich für Luca auf."));
        assert!(question(None, true).contains("für meinen Besitzer"));
    }

    #[test]
    fn settings_stay_in_range() {
        let config = Config { enabled: true, silence_seconds: 1, max_seconds: 9999, notice: true }.clamped();
        assert_eq!((config.silence_seconds, config.max_seconds), (10, 300));
        let config = Config { enabled: true, silence_seconds: 100, max_seconds: 40, notice: true }.clamped();
        assert!(config.max_seconds >= config.silence_seconds);
        assert_eq!(Config::default().silence_seconds, 30);
        assert_eq!(Config::default().max_seconds, 120);
    }

    #[test]
    fn endings_say_goodbye_only_to_someone() {
        assert_eq!(Ending::Done.farewell(), Some(FAREWELL_DONE));
        assert_eq!(Ending::Silent.farewell(), Some(FAREWELL_QUIET));
        assert_eq!(Ending::Empty.farewell(), None);
        assert_eq!(poll_state(&serde_json::json!({})), "listening");
        assert_eq!(poll_state(&serde_json::json!({ "state": "silent" })), "silent");
    }

    #[test]
    fn edit_distance_counts_letters() {
        assert_eq!(edit_distance("wars", "waas"), 1);
        assert_eq!(edit_distance("wars", "wars"), 0);
        assert_eq!(edit_distance("fertig", "fertich"), 2);
        assert!(near("fertik", "fertig"));
        assert!(!near("was", "wars"));
    }
}
