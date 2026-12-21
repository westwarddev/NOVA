//! Online voices: Google Gemini (free tier, uses the Gemini key from AI
//! providers) and ElevenLabs (free monthly credits, its own key). The text NOVA
//! says goes to that service, only while such a voice is picked.
//!
//! A voice preference looks like "online:gemini:Kore" or "online:elevenlabs:<voice id>".
//! Audio comes back as a file the panel decodes (WAV from Gemini, MP3 from ElevenLabs).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, Runtime};

use crate::ai::Provider;
use crate::credentials;

type CommandResult<T> = Result<T, String>;

const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";
/// The faster of Google's two: about 3.5 s for a sentence here, against 5 s.
const GEMINI_MODEL: &str = "gemini-3.8-flash-lite-tts";
const ELEVENLABS_URL: &str = "https://api.elevenlabs.io/v1";
const ELEVENLABS_KEY: &str = "NOVA:tts:elevenlabs";
/// The library voices NOVA offers: German, a page at a time.
const LIBRARY_PAGE: u32 = 24;
const LONGEST_PREVIEW: usize = 4 * 1024 * 1024;
/// With the month's credits used up, ElevenLabs isn't asked again for this long.
const QUOTA_PAUSE: Duration = Duration::from_secs(15 * 60);

/// How ElevenLabs makes NOVA's voice: what the user hears against what it costs. (Flash
/// v2.5 costs as much per character as v4 Turbo and sounds flatter, so it isn't offered.)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VoiceQuality {
    /// Eleven v4 Turbo: its most expressive voice that still answers in real time (~100 ms),
    /// at half the credits per character of v4 (20,000 characters a month on a free account).
    #[default]
    #[serde(alias = "fast")]
    Expressive,
    /// Eleven v4: the most natural and emotional; starts a little later, twice the credits.
    Best,
}

impl VoiceQuality {
    pub fn model(self) -> &'static str {
        match self {
            Self::Expressive => "eleven_v4_turbo",
            Self::Best => "eleven_v4",
        }
    }
}

/// One piece of a reply; a slow service falls back to NOVA's own voice.
const REQUEST_LIMIT: Duration = Duration::from_secs(30);
const LONGEST_AUDIO: usize = 16 * 1024 * 1024;
/// After "too many requests" NOVA doesn't ask again for this long, so each
/// sentence doesn't wait for another refusal.
const RATE_LIMIT_PAUSE: Duration = Duration::from_secs(60);

/// Until when online voices aren't asked, and why.
static PAUSED_UNTIL: Mutex<Option<(Instant, &str)>> = Mutex::new(None);

const RATE_LIMIT_MESSAGE: &str = "Zu viele Anfragen: Das kostenlose Kontingent ist gerade aufgebraucht";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Service {
    Gemini,
    ElevenLabs,
}

pub fn is_online(voice: &str) -> bool {
    voice.starts_with("online:")
}

/// The voice id ends up in a URL, so only plain ids get through.
fn parse(voice: &str) -> Option<(Service, &str)> {
    let (service, id) = voice.strip_prefix("online:")?.split_once(':')?;
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return None;
    }
    match service {
        "gemini" => Some((Service::Gemini, id)),
        "elevenlabs" => Some((Service::ElevenLabs, id)),
        _ => None,
    }
}

fn gemini_body(voice: &str, text: &str, rate: f32) -> Value {
    // Gemini has no speed number; it takes its delivery from a short description.
    let style = if rate >= 1.15 { Some("speak quickly") } else if rate <= 0.85 { Some("speak slowly") } else { None };
    let mut content = json!({ "type": "text", "text": text });
    if let Some(style) = style {
        content["annotations"] = json!([{ "type": "speech_metadata", "style": style }]);
    }
    json!({
        "model": GEMINI_MODEL,
        "input": [{ "type": "user_input", "content": [content] }],
        "response_format": { "type": "audio" },
        "generation_config": { "speech_config": [{ "voice": voice }] },
    })
}

/// The last audio part of the model's output, as a complete WAV file.
fn gemini_audio(reply: &Value) -> Result<Vec<u8>, String> {
    let audio = reply["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|step| step["type"] == "model_output")
        .flat_map(|step| step["content"].as_array().into_iter().flatten())
        .rfind(|part| part["type"] == "audio")
        .and_then(|part| part["data"].as_str())
        .ok_or("Gemini hat keinen Ton geschickt")?;
    base64::engine::general_purpose::STANDARD.decode(audio).map_err(|_| "Der Ton von Gemini ließ sich nicht lesen".to_string())
}

fn elevenlabs_body(text: &str, rate: f32, language: Option<&str>, model: &str) -> Value {
    let mut body = json!({ "text": text, "model_id": model });
    if let Some(language) = language {
        body["language_code"] = json!(language);
    }
    if (rate - 1.0).abs() > 0.01 {
        // The service's range. Rounded: as a double, 1.2 from an f32 would be just above it.
        body["voice_settings"] = json!({ "speed": f64::from((rate.clamp(0.7, 1.2) * 100.0).round()) / 100.0 });
    }
    body
}

async fn checked(response: reqwest::Response) -> Result<Vec<u8>, String> {
    let code = response.status();
    let body = crate::http::read_limited(response, LONGEST_AUDIO).await?;
    if code == reqwest::StatusCode::TOO_MANY_REQUESTS {
        *PAUSED_UNTIL.lock().unwrap_or_else(|p| p.into_inner()) = Some((Instant::now() + RATE_LIMIT_PAUSE, RATE_LIMIT_MESSAGE));
    }
    if code.is_success() {
        return Ok(body);
    }
    let text = String::from_utf8_lossy(&body);
    match eleven_problem(&text) {
        Some(ElevenProblem::QuotaUsedUp) => {
            *PAUSED_UNTIL.lock().unwrap_or_else(|p| p.into_inner()) = Some((Instant::now() + QUOTA_PAUSE, QUOTA_MESSAGE));
            Err(QUOTA_MESSAGE.into())
        }
        Some(ElevenProblem::LibraryNeedsPlan) => Err(LIBRARY_NEEDS_PLAN.into()),
        Some(ElevenProblem::MissingPermission(permission)) => Err(missing_permission(&permission)),
        None => Err(error_message(code, &text)),
    }
}

const QUOTA_MESSAGE: &str = "Dein ElevenLabs-Guthaben für diesen Monat ist aufgebraucht. Bis es sich erneuert, spricht NOVA mit seiner eigenen Stimme.";
const LIBRARY_NEEDS_PLAN: &str = "Stimmen aus der ElevenLabs-Bibliothek darf NOVA mit dem kostenlosen Konto nicht benutzen, nur anhören. Nimm eine von ElevenLabs' eigenen Stimmen (unter „Deine Stimmen“) oder ein Starter-Abo.";

/// What ElevenLabs refused, as far as NOVA can do something about it.
#[derive(Debug, PartialEq)]
enum ElevenProblem {
    /// The month's credits are gone.
    QuotaUsedUp,
    /// A library voice on a free account (`paid_plan_required`).
    LibraryNeedsPlan,
    /// The key may not do this; ElevenLabs' name of the permission.
    MissingPermission(String),
}

/// Reads `detail` as ElevenLabs sends it, e.g. `{"code":"paid_plan_required","status":"payment_required",...}`.
fn eleven_problem(body: &str) -> Option<ElevenProblem> {
    let reply = serde_json::from_str::<Value>(body).unwrap_or_default();
    let detail = &reply["detail"];
    match (detail["code"].as_str(), detail["status"].as_str()) {
        (Some("paid_plan_required"), _) => Some(ElevenProblem::LibraryNeedsPlan),
        (_, Some("quota_exceeded")) | (Some("quota_exceeded"), _) => Some(ElevenProblem::QuotaUsedUp),
        (_, Some("missing_permissions")) => {
            // "The API key you used is missing the permission user_read to execute this operation."
            let message = detail["message"].as_str().unwrap_or_default();
            let permission = message.split("permission ").nth(1).and_then(|rest| rest.split_whitespace().next()).unwrap_or_default();
            Some(ElevenProblem::MissingPermission(permission.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect()))
        }
        _ => None,
    }
}

/// "user_read" → what the user ticks for it on ElevenLabs' API key page.
fn missing_permission(permission: &str) -> String {
    let what = match permission.split('_').next().unwrap_or_default() {
        "user" => "„User“ (Lesen), für den Guthaben-Balken",
        "voices" => "„Voices“ (Lesen und Schreiben), für die Stimmen",
        "text" => "„Text to Speech“, damit NOVA sprechen kann",
        _ => "",
    };
    if what.is_empty() {
        format!("Deinem ElevenLabs-Schlüssel fehlt das Recht „{permission}“. Gib es ihm in deinem ElevenLabs-Konto unter API-Keys.")
    } else {
        format!("Deinem ElevenLabs-Schlüssel fehlt das Recht {what}. Gib es ihm in deinem ElevenLabs-Konto unter API-Keys.")
    }
}

/// ElevenLabs puts its reason in `detail`, Gemini sends its `error` inside a list.
fn error_message(code: reqwest::StatusCode, body: &str) -> String {
    let reply = serde_json::from_str::<Value>(body).unwrap_or_default();
    let reply = reply.get(0).unwrap_or(&reply);
    let detail = reply["detail"]["message"].as_str().or(reply["error"]["message"].as_str());
    match detail {
        Some(detail) => crate::http::api_error_message(code, &json!({ "error": { "message": detail } }).to_string()),
        None => crate::http::api_error_message(code, body),
    }
}

async fn request(service: Service, voice: &str, text: &str, rate: f32, language: Option<&str>, quality: VoiceQuality) -> Result<Vec<u8>, String> {
    let client = crate::http::client();
    match service {
        Service::Gemini => {
            let key = Provider::Gemini.api_key()?;
            let response = client.post(GEMINI_URL).header("x-goog-api-key", key).json(&gemini_body(voice, text, rate)).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
            let reply = checked(response).await?;
            let reply = serde_json::from_slice::<Value>(&reply).map_err(|_| "Die Antwort von Gemini ließ sich nicht lesen".to_string())?;
            gemini_audio(&reply)
        }
        Service::ElevenLabs => {
            let key = elevenlabs_key()?;
            let url = format!("{ELEVENLABS_URL}/text-to-speech/{voice}?output_format=mp3_44100_128");
            let response = client.post(url).header("xi-api-key", key).json(&elevenlabs_body(text, rate, language, quality.model())).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
            checked(response).await
        }
    }
}

fn cache_file<R: Runtime>(app: &AppHandle<R>, voice: &str, model: &str, text: &str, rate: f32) -> Result<PathBuf, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| format!("Der lokale Datenordner fehlt: {e}"))?.join("voice").join("online");
    let digest = Sha256::digest(format!("{voice}|{model}|{rate}|{text}"));
    let name: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok(dir.join(name))
}

/// ElevenLabs' streamed audio: 16-bit mono PCM at this rate, no header.
pub const STREAM_RATE: u32 = 24_000;

/// Whether this voice can be streamed (ElevenLabs; Gemini answers in one piece).
pub fn streams(voice: &str) -> bool {
    matches!(parse(voice), Some((Service::ElevenLabs, _)))
}

/// Keeps whole 16-bit samples: a chunk can end in the middle of one, whose first byte
/// waits in `carry` for the next chunk.
fn whole_samples(carry: &mut Option<u8>, chunk: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(chunk.len() + 1);
    bytes.extend(carry.take());
    bytes.extend_from_slice(chunk);
    if bytes.len() % 2 == 1 {
        *carry = bytes.pop();
    }
    bytes
}

/// Says `text` with an ElevenLabs voice and hands its audio to `on_audio` as it comes
/// (16-bit PCM, `STREAM_RATE`), so NOVA starts talking after the first ~150 ms instead of
/// after the whole sentence. `on_audio` returns false to stop (NOVA was cut off).
pub async fn stream<R: Runtime>(app: &AppHandle<R>, voice: &str, text: &str, rate: f32, language: Option<&str>, mut on_audio: impl FnMut(Vec<u8>) -> bool) -> Result<(), String> {
    let Some((Service::ElevenLabs, id)) = parse(voice) else { return Err("Nur Stimmen von ElevenLabs kommen Stück für Stück".into()) };
    let paused = *PAUSED_UNTIL.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, why)) = paused.filter(|(until, _)| Instant::now() < *until) {
        return Err(why.into());
    }
    let quality = crate::agent::prefs(app).voice_quality;
    let key = elevenlabs_key()?;
    let url = format!("{ELEVENLABS_URL}/text-to-speech/{id}/stream?output_format=pcm_{STREAM_RATE}");
    let mut response = crate::http::client().post(url).header("xi-api-key", key).json(&elevenlabs_body(text, rate, language, quality.model())).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    if !response.status().is_success() {
        // The same reading of what went wrong as for a whole sentence.
        return checked(response).await.map(|_| ());
    }
    let mut carry = None;
    while let Some(chunk) = response.chunk().await.map_err(crate::http::describe)? {
        let bytes = whole_samples(&mut carry, &chunk);
        if !bytes.is_empty() && !on_audio(bytes) {
            break;
        }
    }
    Ok(())
}

/// Says `text` with an online voice. `keep`: one of NOVA's fixed lines
/// ("one moment", a greeting), kept on disk so it costs one request ever and
/// plays at once. What NOVA answers is never kept.
pub async fn speak<R: Runtime>(app: &AppHandle<R>, voice: &str, text: &str, rate: f32, language: Option<&str>, keep: bool) -> Result<Vec<u8>, String> {
    let (service, id) = parse(voice).ok_or("Diese Online-Stimme gibt es nicht")?;
    let quality = crate::agent::prefs(app).voice_quality;
    let model = if service == Service::ElevenLabs { quality.model() } else { GEMINI_MODEL };
    let cached = if keep { cache_file(app, voice, model, text, rate).ok() } else { None };
    if let Some(audio) = cached.as_ref().and_then(|file| std::fs::read(file).ok()) {
        return Ok(audio);
    }
    let paused = *PAUSED_UNTIL.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, why)) = paused.filter(|(until, _)| Instant::now() < *until) {
        return Err(why.into());
    }
    let audio = request(service, id, text, rate, language, quality).await?;
    if let Some(file) = cached {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, &audio);
    }
    Ok(audio)
}

#[derive(Debug, Serialize)]
pub struct OnlineVoiceKeys {
    gemini: bool,
    elevenlabs: bool,
}

#[tauri::command]
pub async fn online_voice_keys() -> CommandResult<OnlineVoiceKeys> {
    Ok(OnlineVoiceKeys { gemini: Provider::Gemini.api_key().is_ok(), elevenlabs: credentials::get(ELEVENLABS_KEY)?.is_some() })
}

fn elevenlabs_key() -> Result<String, String> {
    credentials::get(ELEVENLABS_KEY)?.ok_or_else(|| "Verbinde zuerst ElevenLabs: Einstellungen → Sprache auf diesem PC.".to_string())
}

/// Saves the key once ElevenLabs has accepted it, so a typo shows at once and not
/// in the middle of a conversation.
#[tauri::command]
pub async fn elevenlabs_key_set(key: String) -> CommandResult<()> {
    let key = key.trim();
    if key.len() < 10 || key.len() > 512 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Das sieht nicht nach einem ElevenLabs-Schlüssel aus".into());
    }
    let response = crate::http::client().get(format!("{ELEVENLABS_URL}/voices")).header("xi-api-key", key).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("ElevenLabs kennt diesen Schlüssel nicht. Kopier ihn noch einmal ganz aus deinem Konto.".into());
    }
    checked(response).await?;
    credentials::set(ELEVENLABS_KEY, key)
}

#[tauri::command]
pub async fn elevenlabs_key_delete() -> CommandResult<()> {
    credentials::delete(ELEVENLABS_KEY)
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineVoice {
    id: String,
    name: String,
    /// A sample ElevenLabs keeps of it (free to play), if there is one.
    preview: Option<String>,
    /// "premade" (ElevenLabs' own), "professional", "cloned", "generated", …
    category: Option<String>,
    gender: Option<String>,
    accent: Option<String>,
    description: Option<String>,
}

fn label(voice: &Value, key: &str) -> Option<String> {
    voice["labels"][key].as_str().map(|s| s.chars().take(40).collect::<String>()).filter(|s| !s.is_empty())
}

fn elevenlabs_voices(reply: &Value) -> Vec<OnlineVoice> {
    reply["voices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(OnlineVoice {
                id: v["voice_id"].as_str()?.to_string(),
                name: v["name"].as_str()?.chars().take(60).collect(),
                preview: v["preview_url"].as_str().filter(|url| preview_allowed(url)).map(str::to_string),
                category: v["category"].as_str().map(str::to_string),
                gender: label(v, "gender"),
                accent: label(v, "accent"),
                description: label(v, "descriptive").or_else(|| label(v, "description")),
            })
        })
        .filter(|v| parse(&format!("online:elevenlabs:{}", v.id)).is_some())
        .collect()
}

/// What ElevenLabs says about the account: the plan and how much of the month is used.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElevenAccount {
    tier: String,
    used: u64,
    limit: u64,
    /// Unix seconds.
    resets_at: Option<u64>,
}

fn eleven_account(reply: &Value) -> Option<ElevenAccount> {
    Some(ElevenAccount {
        tier: reply["tier"].as_str().unwrap_or("free").chars().take(40).collect(),
        used: reply["character_count"].as_u64()?,
        limit: reply["character_limit"].as_u64()?,
        resets_at: reply["next_character_count_reset_unix"].as_u64(),
    })
}

/// The plan and the month's credits. A key without the right to read them gives none.
#[tauri::command]
pub async fn elevenlabs_account() -> CommandResult<Option<ElevenAccount>> {
    let Some(key) = credentials::get(ELEVENLABS_KEY)? else { return Ok(None) };
    let response = crate::http::client().get(format!("{ELEVENLABS_URL}/user/subscription")).header("xi-api-key", key).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    // A key without "User" says so in the error, which Settings shows in place of the bar.
    let reply = checked(response).await?;
    Ok(serde_json::from_slice::<Value>(&reply).ok().as_ref().and_then(eleven_account))
}

/// What NOVA says when a voice is taken: the user hears it at once, and a voice that
/// can't be used shows that now rather than in the middle of a conversation.
const TRY_LINE: &str = "Hey, ich bin NOVA. So klinge ich jetzt.";

/// Says `TRY_LINE` with an ElevenLabs voice in the chosen quality: MP3 for the page.
#[tauri::command]
pub async fn elevenlabs_try_voice<R: Runtime>(app: AppHandle<R>, voice_id: String) -> CommandResult<tauri::ipc::Response> {
    if !plain_id(&voice_id) {
        return Err("Diese Stimme gibt es nicht".into());
    }
    let quality = crate::agent::prefs(&app).voice_quality;
    let audio = request(Service::ElevenLabs, &voice_id, TRY_LINE, 1.0, Some("de"), quality).await?;
    Ok(tauri::ipc::Response::new(audio))
}

/// A German voice from ElevenLabs' library.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryVoice {
    owner_id: String,
    voice_id: String,
    name: String,
    gender: String,
    age: String,
    accent: String,
    descriptive: String,
    use_case: String,
    /// Its German sample where there is one, else its own.
    preview: Option<String>,
    cloned_by: u64,
    /// Free accounts can use it.
    free: bool,
    /// Already in the user's account.
    added: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPage {
    voices: Vec<LibraryVoice>,
    has_more: bool,
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn text_of(voice: &Value, key: &str) -> String {
    voice[key].as_str().unwrap_or_default().chars().take(40).collect()
}

fn library_page(reply: &Value) -> LibraryPage {
    let voices = reply["voices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let (owner_id, voice_id) = (v["public_owner_id"].as_str()?, v["voice_id"].as_str()?);
            if !plain_id(owner_id) || !plain_id(voice_id) {
                return None;
            }
            // Its German sample: the one ElevenLabs checked it speaks German in.
            let german = v["verified_languages"].as_array().into_iter().flatten().find(|l| l["language"] == "de").and_then(|l| l["preview_url"].as_str());
            let preview = german.or(v["preview_url"].as_str()).filter(|url| preview_allowed(url)).map(str::to_string);
            Some(LibraryVoice {
                owner_id: owner_id.into(),
                voice_id: voice_id.into(),
                name: v["name"].as_str()?.chars().take(60).collect(),
                gender: text_of(v, "gender"),
                age: text_of(v, "age"),
                accent: text_of(v, "accent"),
                descriptive: text_of(v, "descriptive"),
                use_case: text_of(v, "use_case"),
                preview,
                cloned_by: v["cloned_by_count"].as_u64().unwrap_or(0),
                free: v["free_users_allowed"].as_bool().unwrap_or(true),
                added: v["is_added_by_user"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    LibraryPage { voices, has_more: reply["has_more"].as_bool().unwrap_or(false) }
}

/// What the library is asked for: German voices, the most used first.
fn library_query(gender: Option<&str>, conversational: bool, search: Option<&str>, page: u32) -> Vec<(&'static str, String)> {
    let mut query = vec![("language", "de".to_string()), ("page_size", LIBRARY_PAGE.to_string()), ("sort", "cloned_by_count".to_string()), ("page", page.min(50).to_string())];
    if let Some(gender) = gender.filter(|g| matches!(*g, "female" | "male" | "neutral")) {
        query.push(("gender", gender.to_string()));
    }
    if conversational {
        query.push(("use_cases", "conversational".to_string()));
    }
    if let Some(search) = search.map(str::trim).filter(|s| !s.is_empty()) {
        query.push(("search", search.chars().take(60).collect()));
    }
    query
}

/// German voices from ElevenLabs' library, to listen to and take.
#[tauri::command]
pub async fn elevenlabs_library(gender: Option<String>, conversational: bool, search: Option<String>, page: u32) -> CommandResult<LibraryPage> {
    let key = elevenlabs_key()?;
    let query = library_query(gender.as_deref(), conversational, search.as_deref(), page);
    let mut url = reqwest::Url::parse(&format!("{ELEVENLABS_URL}/shared-voices")).map_err(|e| e.to_string())?;
    url.query_pairs_mut().extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
    let response = crate::http::client().get(url).header("xi-api-key", key).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    let reply = checked(response).await?;
    Ok(library_page(&serde_json::from_slice(&reply).map_err(|_| "Die Antwort von ElevenLabs ließ sich nicht lesen".to_string())?))
}

/// Puts a library voice into the user's account, so NOVA can speak with it; its id there.
#[tauri::command]
pub async fn elevenlabs_add_voice(owner_id: String, voice_id: String, name: String) -> CommandResult<String> {
    if !plain_id(&owner_id) || !plain_id(&voice_id) {
        return Err("Diese Stimme gibt es nicht".into());
    }
    let key = elevenlabs_key()?;
    let name: String = name.trim().chars().take(60).collect();
    let url = format!("{ELEVENLABS_URL}/voices/add/{owner_id}/{voice_id}");
    let response = crate::http::client().post(url).header("xi-api-key", key).json(&json!({ "new_name": if name.is_empty() { "NOVA" } else { &name } })).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    let reply = checked(response).await?;
    let added = serde_json::from_slice::<Value>(&reply).ok().and_then(|r| r["voice_id"].as_str().map(str::to_string)).unwrap_or(voice_id);
    if plain_id(&added) { Ok(added) } else { Err("ElevenLabs hat eine unbekannte Stimme geschickt".into()) }
}

/// Only ElevenLabs' own sample files are fetched for listening.
fn preview_allowed(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else { return false };
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https" && (host == "elevenlabs.io" || host.ends_with(".elevenlabs.io") || (host == "storage.googleapis.com" && url.path().starts_with("/eleven-public")))
}

/// A voice's sample from ElevenLabs (no credits): MP3 for the page to play.
#[tauri::command]
pub async fn elevenlabs_preview(url: String) -> CommandResult<tauri::ipc::Response> {
    if !preview_allowed(&url) {
        return Err("Das ist keine Hörprobe von ElevenLabs".into());
    }
    let response = crate::http::client().get(&url).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    if !response.status().is_success() {
        return Err(format!("ElevenLabs hat keine Hörprobe geschickt ({})", response.status().as_u16()));
    }
    Ok(tauri::ipc::Response::new(crate::http::read_limited(response, LONGEST_PREVIEW).await?))
}

/// The voices this ElevenLabs account can use, the ones it added itself included.
#[tauri::command]
pub async fn elevenlabs_voices_list() -> CommandResult<Vec<OnlineVoice>> {
    let Some(key) = credentials::get(ELEVENLABS_KEY)? else { return Ok(Vec::new()) };
    let response = crate::http::client().get(format!("{ELEVENLABS_URL}/voices")).header("xi-api-key", key).timeout(REQUEST_LIMIT).send().await.map_err(crate::http::describe)?;
    let reply = checked(response).await?;
    Ok(elevenlabs_voices(&serde_json::from_slice(&reply).map_err(|_| "Die Antwort von ElevenLabs ließ sich nicht lesen".to_string())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the ElevenLabs key saved in NOVA (never printed): the account, the voice whose
    /// name starts with NOVA_ELEVEN_VOICE (default "Ela"), and how fast each quality starts.
    /// Costs about 90 characters. `cargo test --lib -- --ignored elevenlabs_live --nocapture`
    #[test]
    #[ignore]
    fn elevenlabs_live() {
        let key = credentials::get(ELEVENLABS_KEY).unwrap().expect("no ElevenLabs key saved");
        let wanted = std::env::var("NOVA_ELEVEN_VOICE").unwrap_or_else(|_| "Ela".into());
        let out = std::env::var_os("NOVA_VOICE_OUT").map(PathBuf::from);
        let client = reqwest::Client::new();
        tauri::async_runtime::block_on(async {
            let account = client.get(format!("{ELEVENLABS_URL}/user/subscription")).header("xi-api-key", &key).send().await.unwrap();
            let status = account.status();
            let account = serde_json::from_slice::<Value>(&account.bytes().await.unwrap()).unwrap_or_default();
            if !status.is_success() {
                eprintln!("account says: {}", account["detail"]);
            }
            eprintln!("account: {status} {:?}", eleven_account(&account));
            let voices = client.get(format!("{ELEVENLABS_URL}/voices")).header("xi-api-key", &key).send().await.unwrap();
            let voices = elevenlabs_voices(&serde_json::from_slice::<Value>(&voices.bytes().await.unwrap()).unwrap());
            eprintln!("voices: {}", voices.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", "));
            let text = "Hey Luca, ich bin NOVA. So klinge ich jetzt, wie gefällt dir das?";
            let both = std::env::var_os("NOVA_ELEVEN_BOTH").is_some();
            for name in wanted.split(',') {
            let Some(voice) = voices.iter().find(|v| v.name.starts_with(name.trim())) else { eprintln!("{name}: not in the account"); continue };
            eprintln!("using {} ({:?}, {:?})", voice.name, voice.category, voice.gender);
            for quality in if both { vec![VoiceQuality::Expressive, VoiceQuality::Best] } else { vec![VoiceQuality::Expressive] } {
                let started = Instant::now();
                let format = std::env::var("NOVA_ELEVEN_FORMAT").unwrap_or_else(|_| "mp3_44100_128".into());
                let url = format!("{ELEVENLABS_URL}/text-to-speech/{}/stream?output_format={format}", voice.id);
                let mut response = client.post(url).header("xi-api-key", &key).json(&elevenlabs_body(text, 1.0, Some("de"), quality.model())).send().await.unwrap();
                let status = response.status();
                let cost = response.headers().get("character-cost").and_then(|v| v.to_str().ok()).map(str::to_string);
                let mut audio = Vec::new();
                let mut first = None;
                while let Some(chunk) = response.chunk().await.unwrap() {
                    first.get_or_insert(started.elapsed().as_millis());
                    audio.extend_from_slice(&chunk);
                }
                let total = started.elapsed().as_millis();
                if !status.is_success() {
                    eprintln!("{:?} {}: {status} {}", quality, quality.model(), error_message(status, &String::from_utf8_lossy(&audio)));
                    eprintln!("  detail: {}", serde_json::from_slice::<Value>(&audio).unwrap_or_default()["detail"]);
                    continue;
                }
                eprintln!("{:?} {}: {status}, first sound after {} ms, all after {total} ms, {} KB, cost {:?}", quality, quality.model(), first.unwrap_or(0), audio.len() / 1024, cost);
                if let Some(dir) = &out {
                    let file: String = voice.name.split(' ').next().unwrap_or("voice").chars().filter(|c| c.is_alphanumeric()).collect();
                    let _ = std::fs::write(dir.join(format!("{file}-{}.mp3", quality.model())), &audio);
                }
            }
            }
        });
    }

    /// Times both Gemini voice models with the key saved in NOVA.
    /// `cargo test -- --ignored gemini_models --nocapture`
    #[test]
    #[ignore]
    fn gemini_models() {
        let key = Provider::Gemini.api_key().unwrap();
        let client = reqwest::Client::new();
        let out = std::env::var_os("NOVA_VOICE_OUT").map(PathBuf::from);
        tauri::async_runtime::block_on(async {
            for round in 0..2 {
                for model in ["gemini-3.8-flash-tts", "gemini-3.8-flash-lite-tts"] {
                    for (name, text) in [("kurz", "Alles klar, mach ich."), ("lang", "Klar, ich schaue mir das an und sage dir gleich Bescheid, was dein PC gerade so langsam macht.")] {
                        let mut body = gemini_body("Sulafat", text, 1.0);
                        body["model"] = json!(model);
                        let started = Instant::now();
                        let response = client.post(GEMINI_URL).header("x-goog-api-key", &key).json(&body).send().await.unwrap();
                        let status = response.status();
                        let bytes = response.bytes().await.unwrap();
                        let ms = started.elapsed().as_millis();
                        let audio = serde_json::from_slice::<Value>(&bytes).ok().and_then(|reply| gemini_audio(&reply).ok());
                        eprintln!("{round} {model} {name}: {status} {ms} ms, {} KB audio", audio.as_ref().map_or(0, |a| a.len() / 1024));
                        if let (Some(dir), Some(audio), 0) = (&out, audio, round) {
                            let _ = std::fs::write(dir.join(format!("{model}-{name}.wav")), audio);
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn voice_ids_are_plain() {
        assert_eq!(parse("online:gemini:Kore"), Some((Service::Gemini, "Kore")));
        assert_eq!(parse("online:elevenlabs:JBFqnCBsd6RMkjVDRZzb"), Some((Service::ElevenLabs, "JBFqnCBsd6RMkjVDRZzb")));
        assert_eq!(parse("online:elevenlabs:../../user"), None);
        assert_eq!(parse("online:elevenlabs:a?b=c"), None);
        assert_eq!(parse("online:other:x"), None);
        assert_eq!(parse("nova:thorsten"), None);
        assert!(is_online("online:gemini:Kore") && !is_online("nova:thorsten") && !is_online(""));
    }

    #[test]
    fn asks_gemini_as_documented() {
        let body = gemini_body("Kore", "Hallo", 1.0);
        assert_eq!(body["model"], GEMINI_MODEL);
        assert_eq!(body["input"][0]["content"][0], json!({ "type": "text", "text": "Hallo" }));
        assert_eq!(body["response_format"]["type"], "audio");
        assert_eq!(body["generation_config"]["speech_config"][0]["voice"], "Kore");
        assert_eq!(gemini_body("Kore", "Hallo", 1.5)["input"][0]["content"][0]["annotations"][0]["style"], "speak quickly");
    }

    #[test]
    fn takes_the_last_audio_of_the_model_output() {
        let reply = json!({ "steps": [
            { "type": "thought", "content": [{ "type": "audio", "data": "AAAA" }] },
            { "type": "model_output", "content": [{ "type": "text", "text": "x" }, { "type": "audio", "data": "UklGRg==" }] },
        ]});
        assert_eq!(gemini_audio(&reply).unwrap(), b"RIFF");
        assert!(gemini_audio(&json!({ "steps": [] })).is_err());
        assert!(gemini_audio(&json!({ "steps": [{ "type": "model_output", "content": [{ "type": "audio", "data": "%%" }] }] })).is_err());
    }

    #[test]
    fn asks_elevenlabs_with_language_and_speed_only_when_needed() {
        assert_eq!(elevenlabs_body("Hi", 1.0, None, "eleven_v4_turbo"), json!({ "text": "Hi", "model_id": "eleven_v4_turbo" }));
        let body = elevenlabs_body("Hallo", 2.0, Some("de"), "eleven_v4_turbo");
        assert_eq!(body["language_code"], "de");
        assert_eq!(body["voice_settings"]["speed"], 1.2);
    }

    #[test]
    fn reads_both_kinds_of_error() {
        let eleven = r#"{"detail":{"status":"quota_exceeded","message":"You have 3 credits left"}}"#;
        assert_eq!(error_message(reqwest::StatusCode::BAD_REQUEST, eleven), "You have 3 credits left");
        let google = r#"{"error":{"message":"Quota exceeded"}}"#;
        assert_eq!(error_message(reqwest::StatusCode::TOO_MANY_REQUESTS, google), "Zu viele Anfragen: Quota exceeded");
        // As Gemini really answers a wrong key.
        let listed = r#"[{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}]"#;
        assert_eq!(error_message(reqwest::StatusCode::BAD_REQUEST, listed), "API key not valid. Please pass a valid API key.");
        // ElevenLabs answers a wrong key without a body.
        assert_eq!(error_message(reqwest::StatusCode::UNAUTHORIZED, ""), "Der API-Schlüssel wurde abgelehnt");
    }

    #[test]
    fn lists_only_usable_elevenlabs_voices() {
        let reply = json!({ "voices": [
            { "voice_id": "abc123", "name": "George", "category": "premade", "preview_url": "https://storage.googleapis.com/eleven-public-prod/premade/voices/abc/preview.mp3", "labels": { "gender": "male", "accent": "british", "descriptive": "warm" } },
            { "voice_id": "../x", "name": "Bad" },
            { "name": "No id" },
            { "voice_id": "def456", "name": "Elsewhere", "preview_url": "https://example.com/x.mp3" },
        ] });
        assert_eq!(
            elevenlabs_voices(&reply),
            vec![
                OnlineVoice { id: "abc123".into(), name: "George".into(), preview: Some("https://storage.googleapis.com/eleven-public-prod/premade/voices/abc/preview.mp3".into()), category: Some("premade".into()), gender: Some("male".into()), accent: Some("british".into()), description: Some("warm".into()) },
                OnlineVoice { id: "def456".into(), name: "Elsewhere".into(), preview: None, category: None, gender: None, accent: None, description: None },
            ]
        );
    }

    #[test]
    fn streamed_audio_is_handed_on_in_whole_samples() {
        let mut carry = None;
        assert_eq!(whole_samples(&mut carry, &[1, 2, 3]), vec![1, 2]);
        assert_eq!(carry, Some(3));
        assert_eq!(whole_samples(&mut carry, &[4, 5, 6]), vec![3, 4, 5, 6]);
        assert_eq!(carry, None);
        assert_eq!(whole_samples(&mut carry, &[7]), Vec::<u8>::new());
        assert_eq!(whole_samples(&mut carry, &[]), Vec::<u8>::new());
        assert_eq!(carry, Some(7));
        assert!(streams("online:elevenlabs:abc123") && !streams("online:gemini:Kore") && !streams("nova:thorsten"));
    }

    #[test]
    fn each_quality_has_its_model_and_expressive_comes_first() {
        assert_eq!(VoiceQuality::default(), VoiceQuality::Expressive);
        assert_eq!([VoiceQuality::Expressive, VoiceQuality::Best].map(VoiceQuality::model), ["eleven_v4_turbo", "eleven_v4"]);
        assert_eq!(serde_json::to_value(VoiceQuality::Best).unwrap(), json!("best"));
        // "fast" (Flash) was dropped: a saved one is read as the voice that replaced it.
        assert_eq!(serde_json::from_value::<VoiceQuality>(json!("fast")).unwrap(), VoiceQuality::Expressive);
    }

    #[test]
    fn tells_what_elevenlabs_refused_as_it_really_answers() {
        assert_eq!(eleven_problem(r#"{"detail":{"status":"quota_exceeded","message":"You have 3 credits left"}}"#), Some(ElevenProblem::QuotaUsedUp));
        // Both as ElevenLabs answered NOVA on a free account (2026-12-09).
        let library = r#"{"detail":{"code":"paid_plan_required","message":"Free users cannot use library voices via the API. Please upgrade your subscription to use this voice.","status":"payment_required","type":"payment_required"}}"#;
        assert_eq!(eleven_problem(library), Some(ElevenProblem::LibraryNeedsPlan));
        let user = r#"{"detail":{"code":"unauthorized","message":"The API key you used is missing the permission user_read to execute this operation.","status":"missing_permissions","type":"authentication_error"}}"#;
        assert_eq!(eleven_problem(user), Some(ElevenProblem::MissingPermission("user_read".into())));
        assert!(missing_permission("user_read").contains("„User“ (Lesen)"));
        assert!(missing_permission("speech_history_read").contains("„speech_history_read“"));
        assert_eq!(eleven_problem(r#"{"detail":{"status":"invalid_api_key","message":"Invalid API key"}}"#), None);
        assert_eq!(eleven_problem("not json"), None);
    }

    #[test]
    fn reads_the_account_and_the_library() {
        let account = json!({ "tier": "free", "character_count": 1240, "character_limit": 10000, "next_character_count_reset_unix": 1798761600u64 });
        assert_eq!(eleven_account(&account), Some(ElevenAccount { tier: "free".into(), used: 1240, limit: 10000, resets_at: Some(1798761600) }));
        assert_eq!(eleven_account(&json!({ "tier": "free" })), None);

        let page = json!({ "has_more": true, "voices": [
            { "public_owner_id": "own1", "voice_id": "v1", "name": "Lena", "gender": "female", "age": "young", "accent": "standard", "descriptive": "calm", "use_case": "conversational",
              "preview_url": "https://storage.googleapis.com/eleven-public-prod/custom/en.mp3", "cloned_by_count": 5321, "free_users_allowed": true,
              "verified_languages": [{ "language": "en", "model_id": "eleven_v4", "preview_url": "https://storage.googleapis.com/eleven-public-prod/x/en.mp3" }, { "language": "de", "model_id": "eleven_v4", "preview_url": "https://storage.googleapis.com/eleven-public-prod/x/de.mp3" }] },
            { "public_owner_id": "../evil", "voice_id": "v2", "name": "Bad" },
            { "public_owner_id": "own3", "voice_id": "v3", "name": "Paid only", "free_users_allowed": false, "is_added_by_user": true },
        ] });
        let read = library_page(&page);
        assert!(read.has_more);
        assert_eq!(read.voices.len(), 2);
        assert_eq!(read.voices[0].preview.as_deref(), Some("https://storage.googleapis.com/eleven-public-prod/x/de.mp3"), "the German sample first");
        assert_eq!((read.voices[0].cloned_by, read.voices[0].free, read.voices[0].added), (5321, true, false));
        assert_eq!((read.voices[1].free, read.voices[1].added, read.voices[1].preview.is_none()), (false, true, true));
    }

    #[test]
    fn asks_the_library_for_german_voices_and_nothing_odd() {
        let query = library_query(Some("female"), true, Some("  warm "), 2);
        assert!(query.contains(&("language", "de".into())) && query.contains(&("gender", "female".into())) && query.contains(&("use_cases", "conversational".into())));
        assert!(query.contains(&("search", "warm".into())) && query.contains(&("page", "2".into())));
        let plain = library_query(Some("other"), false, Some(" "), 900);
        assert!(!plain.iter().any(|(k, _)| matches!(*k, "gender" | "use_cases" | "search")));
        assert!(plain.contains(&("page", "50".into())));
    }

    #[test]
    fn only_fetches_elevenlabs_samples() {
        assert!(preview_allowed("https://storage.googleapis.com/eleven-public-prod/premade/voices/x/y.mp3"));
        assert!(preview_allowed("https://cdn.elevenlabs.io/sample.mp3"));
        assert!(!preview_allowed("http://storage.googleapis.com/eleven-public-prod/x.mp3"));
        assert!(!preview_allowed("https://storage.googleapis.com/someone-else/x.mp3"));
        assert!(!preview_allowed("https://elevenlabs.io.evil.com/x.mp3"));
        assert!(!preview_allowed("file:///C:/x.mp3"));
    }
}
