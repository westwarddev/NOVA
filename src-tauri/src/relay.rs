//! NOVA-Relay: a Discord bot on the user's server (server/relay). Every NOVA writes and speaks
//! through it with its own key, so friends share one bot without sharing its token.
//! Address and key live in Windows' Credential Manager; the names the user gives channels
//! ("die Jungs") live in NOVA's database. Messages and announcements always need a confirm.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};

use crate::credentials;
use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const URL_TARGET: &str = "NOVA:relay-url";
const KEY_TARGET: &str = "NOVA:relay-key";
const ALIASES_KEY: &str = "nova.relay.aliases";
/// Discord's limit for one message.
pub const MAX_MESSAGE: usize = 2000;
/// About 30 seconds of speech, the relay's limit for one announcement.
pub const MAX_ANNOUNCEMENT: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Voice,
}

/// A channel the user gave a name, e.g. "die Jungs" = #allgemein on "Zocken".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alias {
    pub name: String,
    pub channel_id: String,
    pub channel: String,
    pub server: String,
    pub kind: Kind,
}

/// Discord IDs are snowflakes: 17 to 20 digits.
fn valid_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// Only an https address without a login in it, and no path beyond "/".
pub fn valid_url(address: &str) -> bool {
    let Ok(parsed) = url::Url::parse(address.trim()) else { return false };
    parsed.scheme() == "https" && parsed.host_str().is_some_and(|h| !h.is_empty()) && parsed.username().is_empty() && parsed.password().is_none() && parsed.query().is_none()
}

/// The address without a trailing slash, so paths can be appended.
fn base_url(address: &str) -> String {
    address.trim().trim_end_matches('/').to_string()
}

/// Relay keys look like `nova_<8 hex>_<43 base64url>`.
pub fn plausible_key(key: &str) -> bool {
    let mut parts = key.trim().splitn(3, '_');
    let (Some("nova"), Some(id), Some(secret)) = (parts.next(), parts.next(), parts.next()) else { return false };
    id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) && secret.len() == 43 && secret.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn normalize(name: &str) -> String {
    name.trim().trim_start_matches('#').trim().to_lowercase()
}

/// Finds the channel the user means: by the name they gave it, then by the channel's own name.
/// With nothing asked for and only one channel of that kind, that one.
pub fn pick<'a>(aliases: &'a [Alias], wanted: &str, kind: Kind) -> Result<&'a Alias, String> {
    let of_kind: Vec<&Alias> = aliases.iter().filter(|a| a.kind == kind).collect();
    let what = if kind == Kind::Text { "Textkanal" } else { "Sprachkanal" };
    if of_kind.is_empty() {
        return Err(format!("In NOVA ist noch kein {what} eingerichtet. Das geht im Discord-Tab."));
    }
    let wanted = normalize(wanted);
    if wanted.is_empty() {
        return match of_kind.as_slice() {
            [only] => Ok(only),
            _ => Err(format!("Welcher {what}? Zur Wahl stehen: {}.", names(&of_kind))),
        };
    }
    of_kind
        .iter()
        .find(|a| normalize(&a.name) == wanted)
        .or_else(|| of_kind.iter().find(|a| normalize(&a.channel) == wanted))
        .copied()
        .ok_or_else(|| format!("Einen {what} „{wanted}“ gibt es nicht. Zur Wahl stehen: {}.", names(&of_kind)))
}

fn names(aliases: &[&Alias]) -> String {
    aliases.iter().map(|a| format!("„{}“", a.name)).collect::<Vec<_>>().join(", ")
}

/// Cleans what the settings page sends: names trimmed and unique, IDs valid.
fn clean_aliases(list: Vec<Alias>) -> Result<Vec<Alias>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for mut alias in list {
        alias.name = alias.name.trim().chars().take(40).collect();
        if alias.name.is_empty() {
            continue;
        }
        if !valid_id(&alias.channel_id) {
            return Err(format!("„{}“ hat keinen gültigen Kanal.", alias.name));
        }
        if !seen.insert((normalize(&alias.name), alias.kind)) {
            return Err(format!("Den Namen „{}“ gibt es doppelt.", alias.name));
        }
        alias.channel = alias.channel.trim().chars().take(100).collect();
        alias.server = alias.server.trim().chars().take(100).collect();
        out.push(alias);
    }
    Ok(out)
}

/// What went wrong at the relay, in the user's words. The relay speaks English except about
/// its pauses; a sentence NOVA has no words for is passed on as the relay's own.
fn explain(status: reqwest::StatusCode, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"].as_str().map(str::to_string));
    match (status.as_u16(), said) {
        (401, _) => "Das Relay kennt deinen Schlüssel nicht. Frag den, der es betreibt, nach einem neuen.".into(),
        (403, Some(message)) if missing_right(&message).is_some() => format!("{} Wer den Server verwaltet, kann es ihm geben.", missing_right(&message).unwrap_or_default()),
        (429, Some(message)) if message.contains("Schutz vor Spam") => message,
        (429, _) => "Das waren gerade viele Nachrichten. Warte eine Minute.".into(),
        (503, _) => "Der Bot ist gerade nicht mit Discord verbunden. Versuch es in einer Minute noch mal.".into(),
        (_, Some(message)) => format!("Das Relay sagt: {message}"),
        (code, None) => format!("Das Relay antwortet mit {code}."),
    }
}

/// "The bot needs “Speak” in #Lobby." → "Dem Bot fehlt das Recht „Speak“ in #Lobby."
fn missing_right(said: &str) -> Option<String> {
    let (right, rest) = said.split_once('“')?.1.split_once('”')?;
    Some(format!("Dem Bot fehlt das Recht „{right}“{}.", rest.trim_end_matches('.')))
}

fn saved() -> Option<(String, String)> {
    let address = credentials::get(URL_TARGET).ok().flatten()?;
    let key = credentials::get(KEY_TARGET).ok().flatten()?;
    Some((base_url(&address), key))
}

fn connection() -> Result<(String, String), String> {
    saved().ok_or_else(|| "NOVA-Relay ist noch nicht eingerichtet. Adresse und Schlüssel trägst du im Discord-Tab ein.".into())
}

/// Whether an address and a key are saved.
pub fn configured() -> bool {
    saved().is_some()
}

pub fn aliases<R: Runtime>(app: &AppHandle<R>) -> Vec<Alias> {
    app.state::<Database>()
        .with(|c| storage::kv_get(c, ALIASES_KEY))
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// How long the relay makes a key wait after a message and after an announcement, against
/// spam. The relay decides; NOVA keeps the same clock so it doesn't ask for an approval that
/// would only be refused. The developer key lifts both.
pub const COOLDOWN_TEXT: Duration = Duration::from_secs(20 * 60);
pub const COOLDOWN_VOICE: Duration = Duration::from_secs(30 * 60);

static LAST_USED: std::sync::Mutex<[Option<std::time::Instant>; 2]> = std::sync::Mutex::new([None, None]);

fn slot(kind: Kind) -> (usize, Duration) {
    match kind {
        Kind::Text => (0, COOLDOWN_TEXT),
        Kind::Voice => (1, COOLDOWN_VOICE),
    }
}

/// Minutes until `kind` is possible again from this PC; None when it is now.
pub fn cooling(kind: Kind) -> Option<u64> {
    if crate::devkey::unlocked() {
        return None;
    }
    let (index, cooldown) = slot(kind);
    let last = LAST_USED.lock().ok()?[index]?;
    let left = cooldown.checked_sub(last.elapsed())?;
    Some(left.as_secs().div_ceil(60).max(1))
}

/// What NOVA says while a cooldown runs.
pub fn cooling_message(kind: Kind, minutes: u64) -> String {
    let (what, every) = match kind {
        Kind::Text => ("Die nächste Nachricht an Discord", "eine alle 20 Minuten"),
        Kind::Voice => ("Die nächste Ansage in einem Anruf", "eine alle 30 Minuten"),
    };
    format!("{what} geht in {} (Schutz vor Spam: {every}). Es wurde nichts gesendet.", if minutes == 1 { "1 Minute".to_string() } else { format!("{minutes} Minuten") })
}

fn note_used(kind: Kind) {
    if let Ok(mut last) = LAST_USED.lock() {
        last[slot(kind).0] = Some(std::time::Instant::now());
    }
}

/// The developer key for the relay, which lets its holder skip the cooldowns.
fn dev_header() -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(value) = crate::devkey::key().and_then(|key| reqwest::header::HeaderValue::from_str(&key).ok()) {
        headers.insert("x-nova-dev", value);
    }
    headers
}

/// Address, key and headers for a picture, which discord_shot.rs sends itself.
pub(crate) fn picture_access() -> Option<(String, String, reqwest::header::HeaderMap)> {
    saved().map(|(base, key)| (base, key, dev_header()))
}

/// A picture went out: for the pause it counts as a message, as on the relay.
pub(crate) fn note_message() {
    note_used(Kind::Text);
}

async fn finish(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    let body = response.text().await.map_err(crate::http::describe)?;
    if !status.is_success() {
        return Err(explain(status, &body));
    }
    serde_json::from_str(&body).map_err(|_| "Das Relay hat etwas geantwortet, das NOVA nicht versteht.".to_string())
}

async fn get(path: &str) -> Result<Value, String> {
    request(reqwest::Method::GET, path).await
}

/// A request without a body.
async fn request(method: reqwest::Method, path: &str) -> Result<Value, String> {
    let (base, key) = connection()?;
    let mut call = crate::http::client()
        .request(method.clone(), format!("{base}{path}"))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
        .headers(dev_header())
        .timeout(Duration::from_secs(15));
    if method == reqwest::Method::POST {
        call = call.header(reqwest::header::CONTENT_TYPE, "application/json").body("{}");
    }
    finish(call.send().await.map_err(crate::http::describe)?).await
}

/// Posts `content` in a text channel. Returns where it went, e.g. "allgemein (Zocken)".
pub async fn send(channel_id: &str, content: &str) -> Result<String, String> {
    let (base, key) = connection()?;
    let response = crate::http::client()
        .post(format!("{base}/v1/messages"))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
        .headers(dev_header())
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(json!({ "channelId": channel_id, "content": content }).to_string())
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(crate::http::describe)?;
    let channel = finish(response).await?["channel"].as_str().unwrap_or("Discord").to_string();
    note_used(Kind::Text);
    Ok(channel)
}

/// Where an announcement played, and the closing round the bot keeps open after it (`stay`).
#[derive(Debug, Clone)]
pub struct Announced {
    /// "Lobby (Zocken)".
    pub place: String,
    pub session: Option<String>,
    pub server: String,
    pub channel: String,
}

/// Plays a WAV announcement in a call: `channel_id`, or the busiest call. With `stay` the bot
/// stays for a closing round (closing.rs) instead of leaving.
pub async fn announce_with(channel_id: Option<&str>, wav: Vec<u8>, stay: bool) -> Result<Announced, String> {
    let (base, key) = connection()?;
    let mut query: Vec<String> = channel_id.map(|id| format!("channelId={id}")).into_iter().collect();
    if stay {
        query.push("stay=1".into());
    }
    let query = if query.is_empty() { String::new() } else { format!("?{}", query.join("&")) };
    let response = crate::http::client()
        .post(format!("{base}/v1/voice/announce{query}"))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
        .headers(dev_header())
        .header(reqwest::header::CONTENT_TYPE, "audio/wav")
        .body(wav)
        // Joining, speaking up to 30 seconds and leaving.
        .timeout(Duration::from_secs(75))
        .send()
        .await
        .map_err(crate::http::describe)?;
    let answer = finish(response).await?;
    note_used(Kind::Voice);
    let text = |value: &Value| value.as_str().map(str::to_string);
    Ok(Announced {
        place: text(&answer["channel"]).unwrap_or_else(|| "dem Anruf".into()),
        // Only a session id the relay could really have made: 16 hex digits.
        session: text(&answer["session"]).filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        server: text(&answer["server"]["name"]).unwrap_or_default(),
        channel: text(&answer["voice"]["name"]).unwrap_or_default(),
    })
}

fn session_path(session: &str, action: &str) -> Result<String, String> {
    if session.len() != 16 || !session.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Das ist keine Abschlussrunde des Relays.".into());
    }
    Ok(format!("/v1/voice/sessions/{session}/{action}"))
}

/// Sends audio to a closing round's route and waits for the relay's answer.
async fn session_audio(session: &str, action: &str, query: &str, wav: Option<Vec<u8>>, timeout: Duration) -> Result<Value, String> {
    let (base, key) = connection()?;
    let path = session_path(session, action)?;
    let mut call = crate::http::client().post(format!("{base}{path}{query}")).header(reqwest::header::AUTHORIZATION, format!("Bearer {key}")).headers(dev_header()).timeout(timeout);
    call = match wav {
        Some(wav) => call.header(reqwest::header::CONTENT_TYPE, "audio/wav").body(wav),
        None => call.body(Vec::new()),
    };
    finish(call.send().await.map_err(crate::http::describe)?).await
}

/// Plays the closing question; from then on the relay records who heard it. Returns how many did.
pub async fn closing_ask(session: &str, wav: Vec<u8>, silence: u64, max: u64) -> Result<u64, String> {
    let answer = session_audio(session, "ask", &format!("?silence={silence}&max={max}"), Some(wav), Duration::from_secs(60)).await?;
    Ok(answer["informed"].as_u64().unwrap_or(0))
}

/// What was said since `after`, waiting up to `wait` seconds for something new.
pub async fn closing_poll(session: &str, after: u64, wait: u64) -> Result<Value, String> {
    let (base, key) = connection()?;
    let path = session_path(session, "poll")?;
    let response = crate::http::client()
        .get(format!("{base}{path}?after={after}&wait={wait}"))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
        .headers(dev_header())
        .timeout(Duration::from_secs(wait + 20))
        .send()
        .await
        .map_err(crate::http::describe)?;
    finish(response).await
}

/// Ends the round: the farewell if there is one, then the bot leaves.
pub async fn closing_end(session: &str, farewell: Option<Vec<u8>>) -> Result<(), String> {
    session_audio(session, "end", "", farewell, Duration::from_secs(60)).await.map(|_| ())
}

/// Address and key, for remote control (remote/mod.rs).
pub(crate) fn saved_connection() -> Option<(String, String)> {
    saved()
}

/// A key's id, the 8 hex digits after "nova_": the relay's mailbox for this PC.
pub fn key_id(key: &str) -> Option<String> {
    plausible_key(key).then(|| key.trim()[5..13].to_string())
}

/// A JSON request with this PC's key (remote control). `timeout` covers long polls.
pub(crate) async fn call(method: reqwest::Method, path: &str, body: Option<Value>, timeout: Duration) -> Result<Value, String> {
    let (base, key) = connection()?;
    let mut call = crate::http::client().request(method, format!("{base}{path}")).header(reqwest::header::AUTHORIZATION, format!("Bearer {key}")).timeout(timeout);
    if let Some(body) = body {
        call = call.header(reqwest::header::CONTENT_TYPE, "application/json").body(body.to_string());
    }
    finish(call.send().await.map_err(crate::http::describe)?).await
}

/// The calls with people in them, from the relay's channel list: "Lobby (Zocken)".
pub fn busy_calls(channels: &Value) -> Vec<String> {
    let mut calls = Vec::new();
    for server in channels["servers"].as_array().into_iter().flatten() {
        for voice in server["voice"].as_array().into_iter().flatten() {
            if voice["people"].as_u64().unwrap_or(0) > 0 {
                calls.push(format!("{} ({})", voice["name"].as_str().unwrap_or("?"), server["name"].as_str().unwrap_or("?")));
            }
        }
    }
    calls
}

/// The calls with people in them and how many: "Lobby (Zocken): 3 people".
pub async fn live_calls() -> Result<Vec<String>, String> {
    let channels = get("/v1/channels").await?;
    let mut calls = Vec::new();
    for server in channels["servers"].as_array().into_iter().flatten() {
        for voice in server["voice"].as_array().into_iter().flatten() {
            let people = voice["people"].as_u64().unwrap_or(0);
            if people > 0 {
                calls.push(format!("{} ({}): {people} {}", voice["name"].as_str().unwrap_or("?"), server["name"].as_str().unwrap_or("?"), if people == 1 { "person" } else { "people" }));
            }
        }
    }
    Ok(calls)
}

/// Before speaking into "the busiest call": with several calls going, the user has to say which.
pub async fn one_busy_call() -> Result<(), String> {
    let calls = busy_calls(&get("/v1/channels").await?);
    if calls.len() > 1 {
        return Err(format!(
            "In mehreren Discord-Anrufen sind Leute: {}. Es wurde nichts gesagt. Welcher ist gemeint? Es geht nur einer, der im Discord-Tab einen Namen hat.",
            calls.join(", ")
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatus {
    configured: bool,
    address: Option<String>,
    aliases: Vec<Alias>,
}

fn status<R: Runtime>(app: &AppHandle<R>) -> RelayStatus {
    RelayStatus { configured: configured(), address: credentials::get(URL_TARGET).ok().flatten(), aliases: aliases(app) }
}

#[tauri::command]
pub async fn relay_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<RelayStatus> {
    Ok(status(&app))
}

/// Saves the relay's address and the user's key, or forgets both when the address is empty.
#[tauri::command]
pub async fn relay_set<R: Runtime>(app: AppHandle<R>, address: String, key: String) -> CommandResult<RelayStatus> {
    let address = address.trim();
    let key = key.trim();
    if address.is_empty() {
        credentials::delete(URL_TARGET)?;
        credentials::delete(KEY_TARGET)?;
        crate::remote::changed(&app);
        return Ok(status(&app));
    }
    if !valid_url(address) {
        return Err("Das ist keine Adresse mit https, z. B. https://nova.example.com.".into());
    }
    if !plausible_key(key) {
        return Err("Das sieht nicht nach einem Relay-Schlüssel aus. Er beginnt mit nova_ und ist etwa 60 Zeichen lang.".into());
    }
    credentials::set(URL_TARGET, &base_url(address))?;
    credentials::set(KEY_TARGET, key)?;
    crate::remote::changed(&app);
    Ok(status(&app))
}

/// Asks the relay who this key belongs to: `{ name, shownAs, linked, avatar }`.
#[tauri::command]
pub async fn relay_check() -> CommandResult<Value> {
    get("/v1/me").await
}

/// The servers and channels this key may use, live from the relay.
#[tauri::command]
pub async fn relay_channels() -> CommandResult<Value> {
    get("/v1/channels").await
}

/// A short code that links this key to the user's Discord account: they type `/nova code:<code>`
/// in Discord, and messages then carry their profile picture. `{ code, expiresIn }`.
#[tauri::command]
pub async fn relay_link() -> CommandResult<Value> {
    request(reqwest::Method::POST, "/v1/me/link").await
}

/// Messages go back to the default picture.
#[tauri::command]
pub async fn relay_unlink() -> CommandResult<Value> {
    request(reqwest::Method::DELETE, "/v1/me/link").await
}

/// Saves the names the user gave channels.
#[tauri::command]
pub async fn relay_aliases_set<R: Runtime>(app: AppHandle<R>, aliases: Vec<Alias>) -> CommandResult<RelayStatus> {
    let clean = clean_aliases(aliases)?;
    let text = serde_json::to_string(&clean).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, ALIASES_KEY, &text))?;
    Ok(status(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alias(name: &str, channel: &str, kind: Kind) -> Alias {
        Alias { name: name.into(), channel_id: "123456789012345678".into(), channel: channel.into(), server: "Zocken".into(), kind }
    }

    #[test]
    fn only_https_addresses_without_logins() {
        assert!(valid_url("https://nova.example.com"));
        assert!(valid_url(" https://abc.203.0.113.7.sslip.io/ "));
        assert!(!valid_url("http://nova.example.com"));
        assert!(!valid_url("https://user:pw@nova.example.com"));
        assert!(!valid_url("https://nova.example.com/?x=1"));
        assert!(!valid_url("nova.example.com"));
        assert_eq!(base_url("https://nova.example.com/"), "https://nova.example.com");
    }

    #[test]
    fn the_mailbox_is_the_keys_id() {
        assert_eq!(key_id(&format!("nova_0123abcd_{}", "a".repeat(43))).as_deref(), Some("0123abcd"));
        assert_eq!(key_id("sk-123"), None);
        assert!(session_path("0123456789abcdef", "poll").unwrap().ends_with("/0123456789abcdef/poll"));
        assert!(session_path("../keys", "poll").is_err());
    }

    #[test]
    fn keys_have_the_relay_shape() {
        let key = format!("nova_0123abcd_{}", "a".repeat(43));
        assert!(plausible_key(&key));
        assert!(!plausible_key(&format!("nova_0123abcz_{}", "a".repeat(43))));
        assert!(!plausible_key(&format!("nova_0123abcd_{}", "a".repeat(42))));
        assert!(!plausible_key("sk-123"));
    }

    #[test]
    fn channels_are_found_by_name_then_channel_name() {
        let list = vec![alias("die Jungs", "allgemein", Kind::Text), alias("Mama", "familie", Kind::Text), alias("Zocken", "Lobby", Kind::Voice)];
        assert_eq!(pick(&list, "Die Jungs", Kind::Text).unwrap().name, "die Jungs");
        assert_eq!(pick(&list, "#familie", Kind::Text).unwrap().name, "Mama");
        assert_eq!(pick(&list, "", Kind::Voice).unwrap().name, "Zocken");
        assert!(pick(&list, "", Kind::Text).unwrap_err().contains("„die Jungs“, „Mama“"));
        assert!(pick(&list, "Oma", Kind::Text).unwrap_err().contains("Einen Textkanal „oma“ gibt es nicht"));
        // A voice channel isn't a text channel.
        assert!(pick(&list, "Zocken", Kind::Text).is_err());
        assert!(pick(&[], "x", Kind::Voice).unwrap_err().contains("kein Sprachkanal"));
    }

    #[test]
    fn names_are_cleaned_and_unique() {
        let clean = clean_aliases(vec![alias("  die Jungs ", "allgemein", Kind::Text), alias("", "x", Kind::Text)]).unwrap();
        assert_eq!(clean.len(), 1);
        assert_eq!(clean[0].name, "die Jungs");
        assert!(clean_aliases(vec![alias("A", "x", Kind::Text), alias("a", "y", Kind::Text)]).unwrap_err().contains("doppelt"));
        // The same name for a text and a voice channel is fine.
        assert!(clean_aliases(vec![alias("Jungs", "x", Kind::Text), alias("Jungs", "y", Kind::Voice)]).is_ok());
        let mut bad = alias("B", "x", Kind::Text);
        bad.channel_id = "12".into();
        assert!(clean_aliases(vec![bad]).is_err());
    }

    #[test]
    fn busy_calls_are_listed_with_their_server() {
        let channels = json!({ "servers": [
            { "name": "Zocken", "voice": [{ "name": "Lobby", "people": 2 }, { "name": "AFK", "people": 0 }] },
            { "name": "Test", "voice": [{ "name": "Talk", "people": 1 }] },
        ] });
        assert_eq!(busy_calls(&channels), vec!["Lobby (Zocken)", "Talk (Test)"]);
        assert!(busy_calls(&json!({ "servers": [] })).is_empty());
        assert!(busy_calls(&json!({})).is_empty());
    }

    #[test]
    fn errors_use_the_relays_sentence() {
        assert_eq!(explain(reqwest::StatusCode::FORBIDDEN, r#"{"error":"The bot needs “Speak” in #Lobby."}"#), "Dem Bot fehlt das Recht „Speak“ in #Lobby. Wer den Server verwaltet, kann es ihm geben.");
        assert_eq!(explain(reqwest::StatusCode::CONFLICT, r#"{"error":"Nobody is there."}"#), "Das Relay sagt: Nobody is there.", "its own words, when NOVA has none");
        assert_eq!(explain(reqwest::StatusCode::TOO_MANY_REQUESTS, r#"{"error":"Schutz vor Spam: noch 12 Minuten."}"#), "Schutz vor Spam: noch 12 Minuten.");
        assert!(explain(reqwest::StatusCode::UNAUTHORIZED, "{}").contains("kennt deinen Schlüssel nicht"));
        assert_eq!(explain(reqwest::StatusCode::BAD_GATEWAY, "<html>"), "Das Relay antwortet mit 502.");
    }
}
