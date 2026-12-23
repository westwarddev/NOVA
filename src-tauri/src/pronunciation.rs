//! The user's pronunciation dictionary: names, English terms and made-up words,
//! and how NOVA says them. The spelling never changes anywhere, in a reply or
//! in the panel; only what goes to a voice does. NOVA's own voices get each
//! word's IPA, spliced into the phonemes (see `speech::lexicon`); engines that
//! only take text (piper.exe, online voices, Windows voices in the panel) get
//! the respelling in its place, where there is one.
//!
//! Learning from the user's voice is deliberately modest: NOVA records the word
//! once, its offline recognizer (Parakeet) writes down what it heard, and eSpeak
//! NG turns that spelling into IPA by German and by English rules. That is a
//! guess derived from how the recognizer heard the word, not an analysis of the
//! sounds the user made (NOVA has no phoneme recognizer, and adds no model for
//! it). The user listens to the candidates and corrects the respelling until
//! it sounds right. The recording is dropped as soon as it is transcribed.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::speech::lexicon::{self, Pronunciation};
use crate::storage::{self, now_millis, Database};

type CommandResult<T> = Result<T, String>;

pub const KEY: &str = "nova.pronunciation";
/// → every window: the dictionary changed (the panel's Windows voices respell with it).
pub const EVENT_CHANGED: &str = "pronunciation://changed";
const MOST_ENTRIES: usize = 500;
const LONGEST_WORD: usize = 60;
const LONGEST_RESPELLING: usize = 120;
const LONGEST_CONTEXT: usize = 200;
const LONGEST_IPA: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    De,
    En,
}

impl Language {
    /// eSpeak NG's voice for the rules of this language (the bundle has "en-US").
    pub fn espeak_voice(self) -> &'static str {
        match self {
            Language::De => "de",
            Language::En => "en-us",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Language::De => "German",
            Language::En => "English",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Typed in Settings or told to NOVA AI.
    #[default]
    Typed,
    /// Said aloud once ("Vorsprechen"); see the module comment for what that means.
    Voice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    /// As it is written; never changed in any text.
    pub word: String,
    pub language: Language,
    /// How to say it, in IPA as eSpeak NG writes it (accents composed). Empty
    /// when eSpeak NG wasn't there to make it; the respelling still counts then.
    pub ipa: String,
    /// How it is said, written the way it sounds ("Willo Sie-rap-tor").
    pub respelling: Option<String>,
    pub context: Option<String>,
    pub source: Source,
    /// What the offline recognizer heard when the user said the word.
    pub heard: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A new entry or a change to one, as Settings and NOVA AI send it.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    /// Which entry changes; without one an entry for the same word is updated, or a new one made.
    pub id: Option<String>,
    pub word: String,
    pub language: Language,
    pub respelling: Option<String>,
    /// Set by hand (advanced): used as it is, instead of the respelling's.
    pub ipa: Option<String>,
    pub context: Option<String>,
    pub source: Option<Source>,
    pub heard: Option<String>,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn optional(value: Option<&str>, longest: usize, what: &str) -> Result<Option<String>, String> {
    let value = one_line(value.unwrap_or_default());
    if value.chars().count() > longest {
        return Err(format!("{what} darf höchstens {longest} Zeichen haben."));
    }
    Ok((!value.is_empty()).then_some(value))
}

/// The word as it is stored: on one line, starting with a letter or digit.
pub fn clean_word(raw: &str) -> Result<String, String> {
    let word = one_line(raw);
    if word.is_empty() {
        return Err("Gib das Wort oder den Namen ein.".into());
    }
    if word.chars().count() > LONGEST_WORD {
        return Err(format!("Ein Wort oder Name darf höchstens {LONGEST_WORD} Zeichen haben."));
    }
    if !word.starts_with(char::is_alphanumeric) || !word.chars().any(char::is_alphabetic) {
        return Err("Das Wort muss mit einem Buchstaben oder einer Ziffer anfangen.".into());
    }
    Ok(word)
}

/// A draft with everything trimmed and checked.
pub fn validate(draft: Draft) -> Result<Draft, String> {
    let ipa = draft.ipa.as_deref().map(lexicon::clean_ipa).filter(|ipa| !ipa.is_empty());
    if ipa.as_ref().is_some_and(|ipa| ipa.chars().count() > LONGEST_IPA) {
        return Err(format!("Die Lautschrift darf höchstens {LONGEST_IPA} Zeichen haben."));
    }
    Ok(Draft {
        id: draft.id.filter(|id| storage::is_identifier(id, 80)),
        word: clean_word(&draft.word)?,
        language: draft.language,
        respelling: optional(draft.respelling.as_deref(), LONGEST_RESPELLING, "Die Aussprache")?,
        ipa,
        context: optional(draft.context.as_deref(), LONGEST_CONTEXT, "Der Zusammenhang")?,
        source: draft.source,
        heard: optional(draft.heard.as_deref(), LONGEST_RESPELLING, "Das Gehörte")?,
    })
}

/// The entry for `wanted`: its id, or the word in any case.
pub fn find_entry<'a>(entries: &'a [Entry], wanted: &str) -> Option<&'a Entry> {
    let wanted = one_line(wanted);
    entries.iter().find(|e| e.id == wanted).or_else(|| entries.iter().find(|e| e.word.to_lowercase() == wanted.to_lowercase()))
}

/// Saves a checked `draft` with its `ipa` into `entries`: changes the entry
/// it names (or the one for the same word), else adds one.
pub fn upsert(entries: &mut Vec<Entry>, draft: Draft, ipa: String, now: i64) -> Result<Entry, String> {
    let same_word = |e: &Entry| e.word.to_lowercase() == draft.word.to_lowercase();
    let index = match &draft.id {
        Some(id) => {
            let index = entries.iter().position(|e| &e.id == id).ok_or("Diesen Eintrag gibt es nicht mehr.")?;
            if entries.iter().any(|e| &e.id != id && same_word(e)) {
                return Err(format!("„{}“ steht schon im Wörterbuch.", draft.word));
            }
            Some(index)
        }
        None => entries.iter().position(same_word),
    };
    let entry = match index {
        Some(index) => {
            let old = &mut entries[index];
            old.word = draft.word;
            old.language = draft.language;
            old.ipa = ipa;
            old.respelling = draft.respelling;
            old.context = draft.context;
            old.source = draft.source.unwrap_or(old.source);
            old.heard = draft.heard.or(old.heard.take());
            old.updated_at = now;
            old.clone()
        }
        None => {
            if entries.len() >= MOST_ENTRIES {
                return Err(format!("Das Wörterbuch hat höchstens {MOST_ENTRIES} Einträge. Lösch erst ein paar."));
            }
            let entry = Entry {
                id: storage::new_id("say"),
                word: draft.word,
                language: draft.language,
                ipa,
                respelling: draft.respelling,
                context: draft.context,
                source: draft.source.unwrap_or_default(),
                heard: draft.heard,
                created_at: now,
                updated_at: now,
            };
            entries.push(entry.clone());
            entry
        }
    };
    Ok(entry)
}

/// What NOVA says differently for one text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Personal {
    /// For NOVA's own engine: the text, with the respelling of words that have no IPA yet.
    pub text: String,
    /// For NOVA's own engine: the dictionary words in the text and their IPA.
    pub lexicon: Vec<Pronunciation>,
    /// For engines that only take text: every respelling put in.
    pub respelled: String,
}

impl Personal {
    pub fn plain(text: &str) -> Self {
        Self { text: text.to_string(), lexicon: Vec::new(), respelled: text.to_string() }
    }
}

pub fn personal_from(entries: &[Entry], text: &str) -> Personal {
    let found = lexicon::find(text, &entries.iter().map(|e| e.word.as_str()).collect::<Vec<_>>());
    if found.is_empty() {
        return Personal::plain(text);
    }
    let mut used: Vec<&Entry> = Vec::new();
    for hit in found {
        if !used.iter().any(|e| e.id == entries[hit.entry].id) {
            used.push(&entries[hit.entry]);
        }
    }
    let respellings = |only_without_ipa: bool| -> Vec<(String, String)> {
        used.iter().filter(|e| !only_without_ipa || e.ipa.is_empty()).filter_map(|e| Some((e.word.clone(), e.respelling.clone()?))).collect()
    };
    Personal {
        text: lexicon::replace_words(text, &respellings(true)),
        lexicon: used.iter().filter(|e| !e.ipa.is_empty()).map(|e| Pronunciation { word: e.word.clone(), ipa: e.ipa.clone() }).collect(),
        respelled: lexicon::replace_words(text, &respellings(false)),
    }
}

/// What the recognizer heard, as a word: without the full stop and quotes it adds.
fn clean_heard(text: &str) -> String {
    one_line(text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '"' | '„' | '“' | '”' | '\'')))
}

// ---------------------------------------------------------------------------
// The store
// ---------------------------------------------------------------------------

pub fn list<R: Runtime>(app: &AppHandle<R>) -> Vec<Entry> {
    app.state::<Database>().with(|c| storage::kv_get(c, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn store<R: Runtime>(app: &AppHandle<R>, entries: &[Entry]) -> Result<(), String> {
    let raw = serde_json::to_string(entries).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, KEY, &raw))?;
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(())
}

/// What NOVA says differently in `text` (the dictionary is read for each sentence: a few kilobytes).
pub fn personal<R: Runtime>(app: &AppHandle<R>, text: &str) -> Personal {
    personal_from(&list(app), text)
}

/// `text` with every respelling put in, for engines that only take text.
pub fn respell<R: Runtime>(app: &AppHandle<R>, text: &str) -> String {
    personal(app, text).respelled
}

const NO_ESPEAK: &str = "Für die Lautschrift braucht NOVA seine eigene Stimme (Einstellungen → Sprache auf diesem PC).";

/// IPA for `spelling` by the rules of `language`, from eSpeak NG as NOVA's voices use it.
pub fn derive<R: Runtime>(app: &AppHandle<R>, spelling: &str, language: Language) -> Result<String, String> {
    let espeak = crate::tts::bundle_dir(app).ok_or(NO_ESPEAK)?;
    if crate::speech::phonemize::helper_path().is_none() {
        return Err(NO_ESPEAK.into());
    }
    let sentences = crate::speech::phonemize::sentences_composed(&espeak, language.espeak_voice(), spelling);
    // Nothing else in NOVA's own process phonemizes (the voices do it in their speech process).
    crate::speech::phonemize::stop();
    let ipa = lexicon::clean_ipa(&sentences.map_err(|e| format!("eSpeak NG: {e}"))?.join(" "));
    if ipa.is_empty() {
        return Err("Daraus konnte NOVA keine Lautschrift machen.".into());
    }
    Ok(ipa)
}

/// What saving gave.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub entry: Entry,
    /// Symbols of the IPA that the user's NOVA voice has no sound for (it leaves them out).
    pub unknown: Vec<String>,
    /// Why the entry has no IPA (only its respelling counts then).
    pub note: Option<String>,
}

pub fn save<R: Runtime>(app: &AppHandle<R>, draft: Draft) -> Result<Saved, String> {
    let draft = validate(draft)?;
    let (ipa, note) = match &draft.ipa {
        Some(ipa) => (ipa.clone(), None),
        None => match derive(app, draft.respelling.as_deref().unwrap_or(&draft.word), draft.language) {
            Ok(ipa) => (ipa, None),
            Err(error) => (String::new(), Some(error)),
        },
    };
    if ipa.chars().count() > LONGEST_IPA {
        return Err(format!("Die Lautschrift darf höchstens {LONGEST_IPA} Zeichen haben."));
    }
    let mut entries = list(app);
    let entry = upsert(&mut entries, draft, ipa, now_millis())?;
    store(app, &entries)?;
    let voice = crate::agent::prefs(app).voice;
    let unknown = crate::speech::unknown_symbols(app, Some(&voice), &entry.ipa).into_iter().map(String::from).collect();
    Ok(Saved { entry, unknown, note })
}

/// Removes the entry `wanted` (id or word); returns it.
pub fn delete<R: Runtime>(app: &AppHandle<R>, wanted: &str) -> Result<Entry, String> {
    let mut entries = list(app);
    let id = find_entry(&entries, wanted).map(|e| e.id.clone()).ok_or("Dieses Wort steht nicht im Aussprache-Wörterbuch.")?;
    let index = entries.iter().position(|e| e.id == id).ok_or("Dieses Wort steht nicht im Aussprache-Wörterbuch.")?;
    let gone = entries.remove(index);
    store(app, &entries)?;
    Ok(gone)
}

/// One line per entry, for NOVA AI.
pub fn describe(entry: &Entry) -> String {
    let mut line = format!("{} ({}", entry.word, entry.language.label());
    if let Some(respelling) = &entry.respelling {
        line.push_str(&format!(", said like “{respelling}”"));
    }
    if !entry.ipa.is_empty() {
        line.push_str(&format!(", IPA /{}/", entry.ipa));
    }
    if let Some(context) = &entry.context {
        line.push_str(&format!(", context: {context}"));
    }
    if entry.source == Source::Voice {
        line.push_str(", learned from the user's voice");
    }
    line.push(')');
    line
}

// ---------------------------------------------------------------------------
// Learning from the user's voice
// ---------------------------------------------------------------------------

/// A spelling's IPA by the rules of one language.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub language: Language,
    pub ipa: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    /// What the offline recognizer understood.
    pub heard: String,
    /// Its IPA by German and by English rules (one if both are the same).
    pub candidates: Vec<Candidate>,
    /// Why there are no candidates.
    pub note: Option<String>,
}

const NEEDS_RECOGNIZER: &str = "Zum Vorsprechen braucht NOVA die Offline-Spracherkennung. Richte sie unter Einstellungen → Sprache auf diesem PC ein.";
const NOTHING_HEARD: &str = "Ich habe nichts gehört. Klick auf „Vorsprechen“ und sag das Wort deutlich ins Mikrofon.";
const NO_WORDS: &str = "Ich habe kein Wort verstanden. Sag es noch einmal, deutlich und ohne Pause.";

/// How long NOVA waits for the word, how long the word may be, and the pause that ends it.
const WAIT_FOR_SPEECH_MS: u32 = 5_000;
const LONGEST_SPEECH_MS: u32 = 4_000;
const END_PAUSE_MS: u32 = 800;
const FRAME_MS: u32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Take {
    Waiting,
    Speaking,
    /// The word was said and a pause followed (or it got too long).
    Done,
    /// Nothing was said in time.
    Nothing,
}

/// Decides, VAD frame by frame, when a spoken word is complete.
struct WordTake {
    segmenter: crate::speech::stt::vad::Segmenter,
    frames: u32,
    speech_frames: u32,
    state: Take,
}

impl WordTake {
    fn new() -> Self {
        Self { segmenter: crate::speech::stt::vad::Segmenter::new(END_PAUSE_MS), frames: 0, speech_frames: 0, state: Take::Waiting }
    }

    fn push(&mut self, probability: f32) -> Take {
        use crate::speech::stt::vad::Edge;
        if matches!(self.state, Take::Done | Take::Nothing) {
            return self.state;
        }
        self.frames += 1;
        match self.segmenter.push(probability) {
            Some(Edge::Start) => self.state = Take::Speaking,
            Some(Edge::End) => self.state = Take::Done,
            None => {}
        }
        if self.state == Take::Speaking {
            self.speech_frames += 1;
            if self.speech_frames * FRAME_MS >= LONGEST_SPEECH_MS {
                self.state = Take::Done;
            }
        } else if self.state == Take::Waiting && self.frames * FRAME_MS >= WAIT_FOR_SPEECH_MS {
            self.state = Take::Nothing;
        }
        self.state
    }
}

#[cfg(windows)]
fn mic_problem(error: crate::wake::mic::MicError) -> String {
    use crate::wake::mic::MicError;
    match error {
        MicError::Denied => "NOVA darf das Mikrofon nicht benutzen. Erlaube es in den Windows-Einstellungen unter Datenschutz → Mikrofon.".into(),
        MicError::Missing | MicError::Lost => "Kein Mikrofon gefunden.".into(),
        MicError::Other(code) => format!("Das Mikrofon ließ sich nicht benutzen ({code})."),
    }
}

/// Records one word: from shortly before the user starts until a short pause
/// after it. The audio at the microphone's rate, or None when nothing was said.
#[cfg(windows)]
fn record_word(recognizer: &mut crate::speech::stt::Recognizer) -> Result<Option<(Vec<f32>, u32)>, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use crate::speech::stt::dictation::Downsampler;
    use crate::speech::stt::vad::FRAME;
    let stop = AtomicBool::new(false);
    let mut take = WordTake::new();
    let mut downsampler: Option<Downsampler> = None;
    let mut frames: Vec<f32> = Vec::new();
    let mut pre_roll: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
    let mut audio: Vec<f32> = Vec::new();
    let mut rate = 48_000;
    let mut state = Take::Waiting;
    let mut vad_error = None;
    recognizer.vad.reset();
    let captured = crate::wake::mic::capture_with(&stop, false, |chunk, mic_rate| {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        rate = mic_rate;
        if state == Take::Speaking {
            audio.extend_from_slice(chunk);
        } else {
            pre_roll.extend(chunk);
            let keep = mic_rate as usize * 3 / 10;
            while pre_roll.len() > keep {
                pre_roll.pop_front();
            }
        }
        downsampler.get_or_insert_with(|| Downsampler::new(mic_rate)).push(chunk, &mut frames);
        while frames.len() >= FRAME {
            let frame: Vec<f32> = frames.drain(..FRAME).collect();
            let probability = match recognizer.vad.probability(&frame) {
                Ok(p) => p,
                Err(error) => {
                    vad_error = Some(error);
                    stop.store(true, Ordering::SeqCst);
                    return;
                }
            };
            let before = state;
            state = take.push(probability);
            if before == Take::Waiting && state != Take::Waiting {
                // The word starts in the chunk just heard: everything since the pre-roll counts.
                audio = pre_roll.drain(..).collect();
            }
            if matches!(state, Take::Done | Take::Nothing) {
                stop.store(true, Ordering::SeqCst);
                return;
            }
        }
    });
    if let Some(error) = vad_error {
        return Err(format!("NOVAs Offline-Erkennung: {error}"));
    }
    captured.map_err(mic_problem)?;
    Ok((matches!(state, Take::Done | Take::Speaking) && !audio.is_empty()).then_some((audio, rate)))
}

/// Records the word and transcribes it. The recording exists only in here.
#[cfg(windows)]
fn hear_word<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    use crate::speech::stt;
    if !stt::ready(app) {
        return Err(NEEDS_RECOGNIZER.into());
    }
    // NOVA Live would take the word for a wish. "Hey NOVA" and the clap detector let go of the
    // microphone meanwhile.
    crate::nova_live::end_for_a_turn(app);
    crate::wake::pause_for_dictation(app, true);
    let outcome = crate::shell::with_com(false, || {
        let mut recognizer = stt::take(app).map_err(|e| format!("NOVAs Offline-Erkennung startet nicht: {e}"))?;
        let heard = record_word(&mut recognizer).and_then(|recording| {
            let Some((audio, rate)) = recording else { return Err(NOTHING_HEARD.to_string()) };
            let phrase = stt::prepared(&audio, rate);
            drop(audio);
            let text = recognizer.asr.transcribe(&phrase);
            drop(phrase);
            text.map_err(|e| format!("NOVAs Offline-Erkennung: {e}"))
        });
        stt::give_back(app, recognizer);
        heard
    });
    crate::wake::pause_for_dictation(app, false);
    let heard = clean_heard(&outcome?);
    if heard.is_empty() {
        return Err(NO_WORDS.into());
    }
    Ok(heard)
}

#[cfg(not(windows))]
fn hear_word<R: Runtime>(_app: &AppHandle<R>) -> Result<String, String> {
    Err("Vorsprechen gibt es nur unter Windows.".into())
}

/// The candidates for what was heard: its IPA by German and by English rules.
fn candidates<R: Runtime>(app: &AppHandle<R>, heard: &str) -> (Vec<Candidate>, Option<String>) {
    let mut out: Vec<Candidate> = Vec::new();
    let mut note = None;
    for language in [Language::De, Language::En] {
        match derive(app, heard, language) {
            Ok(ipa) if !out.iter().any(|c| c.ipa == ipa) => out.push(Candidate { language, ipa }),
            Ok(_) => {}
            Err(error) => note = Some(error),
        }
    }
    (out, note)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn pronunciation_list<R: Runtime>(app: AppHandle<R>) -> CommandResult<Vec<Entry>> {
    let mut entries = list(&app);
    entries.sort_by_key(|e| e.word.to_lowercase());
    Ok(entries)
}

#[tauri::command]
pub async fn pronunciation_save<R: Runtime>(app: AppHandle<R>, entry: Draft) -> CommandResult<Saved> {
    tauri::async_runtime::spawn_blocking(move || save(&app, entry)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pronunciation_delete<R: Runtime>(app: AppHandle<R>, id: String) -> CommandResult<()> {
    delete(&app, &id).map(|_| ())
}

/// Records the user saying a word (up to about 4 seconds, offline) and returns
/// what the recognizer heard, with IPA candidates for it. No audio is kept.
#[tauri::command]
pub async fn pronunciation_listen<R: Runtime>(app: AppHandle<R>) -> CommandResult<Heard> {
    tauri::async_runtime::spawn_blocking(move || {
        let heard = hear_word(&app)?;
        let (candidates, note) = candidates(&app, &heard);
        Ok(Heard { heard, candidates, note })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `word` spoken by the user's NOVA voice, said as `ipa` (or as the IPA of
/// `respelling`, or of the word itself, by the rules of `language`): WAV audio.
#[tauri::command]
pub async fn pronunciation_preview<R: Runtime>(app: AppHandle<R>, word: String, ipa: Option<String>, respelling: Option<String>, language: Language) -> CommandResult<tauri::ipc::Response> {
    let word = clean_word(&word)?;
    let wav = tauri::async_runtime::spawn_blocking(move || {
        let respelling = respelling.map(|r| one_line(&r)).filter(|r| !r.is_empty());
        let ipa = match ipa.map(|i| lexicon::clean_ipa(&i)).filter(|i| !i.is_empty()) {
            Some(ipa) => ipa,
            None => derive(&app, respelling.as_deref().unwrap_or(&word), language)?,
        };
        let personal = Personal { text: word.clone(), lexicon: vec![Pronunciation { word: word.clone(), ipa }], respelled: respelling.unwrap_or(word) };
        let prefs = crate::agent::prefs(&app);
        crate::speech::speak_personal(&app, Some(&prefs.voice), &personal, prefs.speech_rate, false).map_err(|e| format!("NOVAs Stimme konnte das nicht sprechen: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(wav))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(word: &str, respelling: Option<&str>) -> Draft {
        Draft { word: word.into(), respelling: respelling.map(str::to_string), ..Draft::default() }
    }

    fn entry(word: &str, ipa: &str, respelling: Option<&str>) -> Entry {
        let mut entries = Vec::new();
        upsert(&mut entries, validate(draft(word, respelling)).unwrap(), ipa.into(), 1).unwrap()
    }

    #[test]
    fn words_are_checked() {
        assert_eq!(clean_word("  Willow \n Ziraptor ").unwrap(), "Willow Ziraptor");
        assert!(clean_word("   ").is_err());
        assert!(clean_word("-Willow").is_err(), "must start with a letter or digit");
        assert!(clean_word("2024").is_err(), "a number alone isn't a word");
        assert!(clean_word(&"a".repeat(61)).is_err());
        assert_eq!(clean_word(&"ä".repeat(60)).unwrap().chars().count(), 60, "counted in characters, not bytes");
        assert_eq!(clean_word("C#").unwrap(), "C#");
    }

    #[test]
    fn drafts_are_trimmed_and_limited() {
        let checked = validate(Draft { word: "Willow".into(), respelling: Some("  Willo  ".into()), context: Some(" ".into()), ipa: Some("/ˈvɪloː./".into()), id: Some("bad id!".into()), ..Draft::default() }).unwrap();
        assert_eq!(checked.respelling.as_deref(), Some("Willo"));
        assert_eq!(checked.context, None);
        assert_eq!(checked.ipa.as_deref(), Some("ˈvɪloː"));
        assert_eq!(checked.id, None, "only ids of NOVA's shape");
        assert!(validate(Draft { word: "W".into(), respelling: Some("x".repeat(121)), ..Draft::default() }).is_err());
        assert!(validate(Draft { word: "W".into(), context: Some("x".repeat(201)), ..Draft::default() }).is_err());
        assert!(validate(Draft { word: "W".into(), ipa: Some("a".repeat(201)), ..Draft::default() }).is_err());
    }

    #[test]
    fn the_same_word_is_updated_not_added_twice() {
        let mut entries = Vec::new();
        let first = upsert(&mut entries, validate(draft("Willow", Some("Willo"))).unwrap(), "vˈɪloː".into(), 1).unwrap();
        let again = upsert(&mut entries, validate(Draft { word: "WILLOW".into(), language: Language::En, source: Some(Source::Voice), heard: Some("Willow".into()), ..Draft::default() }).unwrap(), "wˈɪloʊ".into(), 2).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(again.id, first.id);
        assert_eq!((again.word.as_str(), again.language, again.source, again.created_at, again.updated_at), ("WILLOW", Language::En, Source::Voice, 1, 2));
        assert_eq!(again.respelling, None, "a change says everything");
        // By id, the word itself can change, but not into another entry's word.
        let other = upsert(&mut entries, validate(draft("Ziraptor", None)).unwrap(), String::new(), 3).unwrap();
        let renamed = upsert(&mut entries, Draft { id: Some(other.id.clone()), ..validate(draft("Zi-Raptor", None)).unwrap() }, String::new(), 4).unwrap();
        assert_eq!(renamed.word, "Zi-Raptor");
        assert_eq!(renamed.source, Source::Typed);
        assert!(upsert(&mut entries, Draft { id: Some(other.id), ..validate(draft("willow", None)).unwrap() }, String::new(), 5).is_err());
        assert!(upsert(&mut entries, Draft { id: Some("say-gone".into()), ..validate(draft("Neu", None)).unwrap() }, String::new(), 5).is_err());
    }

    #[test]
    fn the_dictionary_has_a_limit() {
        let mut entries = Vec::new();
        for i in 0..MOST_ENTRIES {
            upsert(&mut entries, validate(draft(&format!("Wort{i}"), None)).unwrap(), String::new(), 1).unwrap();
        }
        assert!(upsert(&mut entries, validate(draft("Eins zu viel", None)).unwrap(), String::new(), 1).is_err());
        // A change to one that is there still works.
        assert!(upsert(&mut entries, validate(draft("Wort7", Some("Wort sieben"))).unwrap(), String::new(), 2).is_ok());
    }

    #[test]
    fn finds_entries_by_id_or_word() {
        let entries = vec![entry("Willow Ziraptor", "x", None)];
        assert!(find_entry(&entries, "willow  ziraptor").is_some());
        assert!(find_entry(&entries, &entries[0].id).is_some());
        assert!(find_entry(&entries, "Willow").is_none());
    }

    #[test]
    fn the_engine_gets_ipa_and_text_engines_the_respelling() {
        let entries = vec![entry("Willow Ziraptor", "vˈɪloː tsiːʁˈaptoːɐ", Some("Willo Zieraptor")), entry("Nyx", "", Some("Nüx")), entry("Aether", "ˈiːθɚ", None)];
        let personal = personal_from(&entries, "Willow Ziraptor, Nyx und Aether sind da.");
        assert_eq!(personal.text, "Willow Ziraptor, Nüx und Aether sind da.", "only words without IPA are respelled for the engine");
        assert_eq!(personal.lexicon.iter().map(|p| p.word.as_str()).collect::<Vec<_>>(), vec!["Willow Ziraptor", "Aether"]);
        assert_eq!(personal.respelled, "Willo Zieraptor, Nüx und Aether sind da.", "no respelling, no change");
        assert_eq!(personal_from(&entries, "Hallo"), Personal::plain("Hallo"));
    }

    #[test]
    fn heard_words_lose_the_recognizers_punctuation() {
        assert_eq!(clean_heard(" Willow Ziraptor. "), "Willow Ziraptor");
        assert_eq!(clean_heard("„Nyx?“"), "Nyx");
        assert_eq!(clean_heard("..."), "");
    }

    #[test]
    fn a_word_is_taken_from_speech_to_the_pause_after_it() {
        let frames = |ms: u32| (ms / FRAME_MS) as usize;
        // Quiet, the word, a pause: done after the pause.
        let mut take = WordTake::new();
        let states: Vec<Take> = std::iter::repeat_n(0.1, frames(1_000)).chain(std::iter::repeat_n(0.9, frames(700))).chain(std::iter::repeat_n(0.1, frames(900))).map(|p| take.push(p)).collect();
        assert_eq!(states[frames(500)], Take::Waiting);
        assert_eq!(states[frames(1_300)], Take::Speaking);
        assert_eq!(*states.last().unwrap(), Take::Done);
        // A short pause inside the word doesn't end it.
        let mut take = WordTake::new();
        for p in std::iter::repeat_n(0.9, frames(300)).chain(std::iter::repeat_n(0.1, frames(400))).chain(std::iter::repeat_n(0.9, frames(300))) {
            assert_ne!(take.push(p), Take::Done);
        }
        // Nothing said: gives up after five seconds.
        let mut take = WordTake::new();
        let last = std::iter::repeat_n(0.0, frames(WAIT_FOR_SPEECH_MS) + 1).map(|p| take.push(p)).last();
        assert_eq!(last, Some(Take::Nothing));
        // Talking on and on: cut at four seconds.
        let mut take = WordTake::new();
        let last = std::iter::repeat_n(0.9, frames(LONGEST_SPEECH_MS) + 3).map(|p| take.push(p)).last();
        assert_eq!(last, Some(Take::Done));
    }

    #[test]
    fn entries_read_back_as_stored() {
        let stored = entry("Willow", "vˈɪloː", Some("Willo"));
        let json = serde_json::to_value(&stored).unwrap();
        assert_eq!(json["language"], "de");
        assert_eq!(json["source"], "typed");
        assert!(json.get("createdAt").is_some());
        let back: Entry = serde_json::from_value(json).unwrap();
        assert_eq!(back, stored);
        let draft: Draft = serde_json::from_value(serde_json::json!({ "word": "Nyx", "language": "en" })).unwrap();
        assert_eq!((draft.word.as_str(), draft.language), ("Nyx", Language::En));
    }

    #[test]
    fn nova_ai_reads_entries_in_one_line() {
        let mut stored = entry("Willow", "vˈɪloː", Some("Willo"));
        stored.source = Source::Voice;
        assert_eq!(describe(&stored), "Willow (German, said like “Willo”, IPA /vˈɪloː/, learned from the user's voice)");
    }
}
