//! Remote PC control (1.12.2): NOVA Companion shuts this PC down, restarts it, asks whether
//! it is on, and wakes it with Wake-on-LAN, also from outside the home network.
//!
//! Two ways in, one handler (`handle_command`):
//! - In the home network over the phone's encrypted connection (companion/server.rs).
//! - From anywhere through the user's NOVA-Relay: this PC long-polls its mailbox there
//!   (outbound HTTPS only, no open port, no router setup). The relay carries sealed boxes
//!   it can't read or forge (crypto.rs); only power commands are accepted that way.
//!
//! SECURITY: off by default. Shutdown and restart need the phone's fingerprint-bound
//! approval key (on by default), every command is refused when it is older than two
//! minutes or seen before, and Windows always gets at least 30 seconds, so someone at
//! the PC can still call it off. Waking needs a device that stays on in the home network
//! (the phone itself while it is there, or the wake helper in tools/nova-wake).

pub mod crypto;
pub mod wol;

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};

use crate::agent::everyday::{self, Power};
use crate::companion::protocol::{self, PcMessage, PhoneMessage, PowerAction, PowerState, WakeInfo};
use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const CONFIG_KEY: &str = "nova.remote";
/// Command ids of the last ten minutes, kept across restarts: a shutdown restarts NOVA too,
/// and a box replayed right after that must still count as seen.
const SEEN_KEY: &str = "nova.remote.seen";
/// SECURITY: a command older (or further ahead) than this is refused; the phone corrects
/// its clock by the PC's, so two minutes leave room for a slow network only.
const MAX_SKEW_MS: i64 = 120_000;
/// How long a command id is remembered against replays.
const SEEN_FOR_MS: i64 = 10 * 60_000;
/// The relay answers a waiting PC after at most this long.
const POLL_SECONDS: u64 = 25;
const SHORTEST_GRACE: u64 = 30;
const LONGEST_GRACE: u64 = 300;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub enabled: bool,
    /// Shutdown and restart only with the phone's fingerprint.
    pub require_fingerprint: bool,
    /// How long Windows waits before going down; someone at the PC can call it off meanwhile.
    pub grace_seconds: u64,
    /// SHA-256 of the wake helper's token (the token itself is shown once and never kept).
    pub wake_hash: Option<String>,
    /// The network card to wake, when NOVA picks the wrong one.
    pub mac_override: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: false, require_fingerprint: true, grace_seconds: SHORTEST_GRACE, wake_hash: None, mac_override: None }
    }
}

pub fn config<R: Runtime>(app: &AppHandle<R>) -> Config {
    let saved: Option<Config> = app.state::<Database>().with(|c| storage::kv_get(c, CONFIG_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok());
    let mut config = saved.unwrap_or_default();
    config.grace_seconds = config.grace_seconds.clamp(SHORTEST_GRACE, LONGEST_GRACE);
    config
}

fn save_config<R: Runtime>(app: &AppHandle<R>, config: &Config) -> CommandResult<()> {
    let raw = serde_json::to_string(config).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, CONFIG_KEY, &raw))
}

/// Where the magic packet goes: the chosen card, or the home network's own.
fn wake_info(config: &Config) -> Option<WakeInfo> {
    let adapter = wol::adapter();
    let mac = config.mac_override.clone().or_else(|| adapter.as_ref().map(|a| a.wake.mac.clone()))?;
    let mut broadcast = adapter.map(|a| a.wake.broadcast).unwrap_or_default();
    if broadcast.is_empty() {
        broadcast.push("255.255.255.255".into());
    }
    Some(WakeInfo { mac, broadcast })
}

/// Remote control can run: on, and the phone connection (the Companion plugin) is there.
fn usable<R: Runtime>(app: &AppHandle<R>, config: &Config) -> bool {
    config.enabled && crate::plugins::companion_unlocked(app)
}

/// The relay's address and this PC's mailbox there, when remote control may use the relay.
fn relay_route<R: Runtime>(app: &AppHandle<R>, config: &Config) -> Option<(String, String)> {
    if !usable(app, config) {
        return None;
    }
    let (base, key) = crate::relay::saved_connection()?;
    Some((base, crate::relay::key_id(&key)?))
}

/// What a phone learns after every connect.
pub fn config_message<R: Runtime>(app: &AppHandle<R>) -> PcMessage {
    let config = config(app);
    let enabled = usable(app, &config);
    let route = relay_route(app, &config);
    PcMessage::RemoteConfig {
        id: protocol::new_id(),
        ts: protocol::now(),
        enabled,
        relay: route.as_ref().map(|(base, _)| base.clone()),
        mailbox: route.map(|(_, mailbox)| mailbox),
        wake: if enabled { wake_info(&config) } else { None },
        needs_proof: config.require_fingerprint,
    }
}

/// Tells every connected phone about a change at once.
fn send_config_to_phones<R: Runtime>(app: &AppHandle<R>) {
    for device in crate::companion::connected_phones(app) {
        crate::companion::send_to(app, &device, config_message(app));
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Path {
    Local,
    Relay,
}

/// What happened, for the settings page. Never a key, never a box.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    at: i64,
    phone: String,
    action: &'static str,
    path: Path,
    ok: bool,
    message: String,
}

static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
/// Held while the seen ids are read and written.
static SEEN: Mutex<()> = Mutex::new(());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn note(event: Event) {
    eprintln!("[NOVA] remote: {} via {:?}: {} ({})", event.action, event.path, if event.ok { "done" } else { "refused" }, event.message);
    let mut events = lock(&EVENTS);
    events.push_front(event);
    events.truncate(20);
}

/// SECURITY: true the first time an id is seen within ten minutes; records it.
fn fresh(seen: &mut Vec<(String, i64)>, id: &str, now: i64) -> bool {
    seen.retain(|(_, at)| now - at < SEEN_FOR_MS);
    if seen.iter().any(|(known, _)| known == id) {
        return false;
    }
    seen.push((id.to_string(), now));
    seen.truncate(500);
    true
}

/// SECURITY: like `fresh`, with the list in NOVA's database. When it can't be saved the
/// command is refused: better no shutdown than one that could be replayed.
fn first_time<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let _held = lock(&SEEN);
    let db = app.state::<Database>();
    let mut seen: Vec<(String, i64)> = db.with(|c| storage::kv_get(c, SEEN_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
    if !fresh(&mut seen, id, storage::now_millis()) {
        return false;
    }
    serde_json::to_string(&seen).ok().is_some_and(|raw| db.with(|c| storage::kv_set(c, SEEN_KEY, &raw)).is_ok())
}

/// "2 Stunden 5 Minuten", "40 Sekunden".
fn uptime_words(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    let unit = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    match (hours, minutes) {
        (0, 0) => unit(seconds, "Sekunde", "Sekunden"),
        (0, m) => unit(m, "Minute", "Minuten"),
        (h, 0) => unit(h, "Stunde", "Stunden"),
        (h, m) => format!("{} {}", unit(h, "Stunde", "Stunden"), unit(m, "Minute", "Minuten")),
    }
}

/// The plan Windows has right now: state and seconds left.
fn power_state() -> (PowerState, u64) {
    match everyday::planned() {
        Some((at, kind)) => {
            let left = ((at - storage::now_millis()).max(0) / 1000) as u64;
            (if kind == Power::Restart { PowerState::Restarting } else { PowerState::Stopping }, left)
        }
        None => (PowerState::Online, 0),
    }
}

/// Why a command is refused before anything happens; `None` when it may run.
#[allow(clippy::too_many_arguments)]
pub fn refusal(enabled: bool, ts: u64, now: i64, first: bool, action: PowerAction, needs_proof: bool, proof_ok: bool, planned: PowerState) -> Option<String> {
    if !enabled {
        return Some("Die Fernsteuerung ist an diesem PC ausgeschaltet. Einschalten: NOVA → Einstellungen → Fernsteuerung.".into());
    }
    if (ts as i64 - now).abs() > MAX_SKEW_MS {
        return Some("Der Befehl kam zu spät an (oder die Uhr deines Handys geht falsch). Er wurde nicht ausgeführt.".into());
    }
    if !first {
        return Some("Diesen Befehl hat der PC schon bekommen; er wird nicht zweimal ausgeführt.".into());
    }
    let changes = matches!(action, PowerAction::Shutdown | PowerAction::Restart);
    if changes && needs_proof && !proof_ok {
        return Some("Für Herunterfahren und Neustart braucht dein PC die Bestätigung mit deinem Fingerabdruck.".into());
    }
    if changes && planned != PowerState::Online {
        return Some("Dein PC fährt schon herunter oder startet neu.".into());
    }
    None
}

/// Runs one power command from a phone and says honestly what happened.
pub fn handle_command<R: Runtime>(app: &AppHandle<R>, device_id: &str, id: &str, ts: u64, action: PowerAction, proof: Option<&str>, path: Path) -> PcMessage {
    let config = config(app);
    let phone = crate::companion::paired_phones(app).into_iter().find(|(d, _, _)| d == device_id).map(|(_, _, name)| name).unwrap_or_else(|| "Handy".into());
    let proof_ok = proof.is_some_and(|proof| crate::companion::device_approval_key(device_id).is_some_and(|key| crypto::verify_power_proof(&key, id, action.as_str(), ts, proof)));
    let (planned, _) = power_state();
    let refused = refusal(usable(app, &config), ts, storage::now_millis(), first_time(app, id), action, config.require_fingerprint, proof_ok, planned);
    let (ok, message) = match refused {
        Some(why) => (false, why),
        None => run(action, config.grace_seconds),
    };
    let (state, grace) = power_state();
    if ok && state != PowerState::Online {
        announce_state(app, state);
    } else if ok && action == PowerAction::Abort {
        announce_state(app, PowerState::Online);
    }
    note(Event { at: storage::now_millis(), phone, action: action.as_str(), path, ok, message: message.clone() });
    let uptime = sysinfo::System::uptime().unwrap_or(0);
    PcMessage::PowerResult { id: protocol::new_id(), ts: protocol::now(), reply_to: id.to_string(), action, ok, state, message, uptime, grace_seconds: grace, pc_name: crate::companion::pc_name() }
}

/// Asks Windows; `ok` only when it said yes.
fn run(action: PowerAction, grace: u64) -> (bool, String) {
    match action {
        PowerAction::Status => {
            let uptime = uptime_words(sysinfo::System::uptime().unwrap_or(0));
            match power_state() {
                (PowerState::Online, _) => (true, format!("Dein PC ist an. Er läuft seit {uptime}.")),
                (PowerState::Restarting, left) => (true, format!("Dein PC ist an und startet in {left} Sekunden neu.")),
                (PowerState::Stopping, left) => (true, format!("Dein PC ist noch an und fährt in {left} Sekunden herunter.")),
            }
        }
        PowerAction::Shutdown | PowerAction::Restart => {
            let kind = if action == PowerAction::Shutdown { Power::Shutdown } else { Power::Restart };
            match everyday::power(kind, grace) {
                Ok(_) if action == PowerAction::Shutdown => (true, format!("Dein PC fährt in {grace} Sekunden herunter. Am PC lässt es sich bis dahin noch abbrechen.")),
                Ok(_) => (true, format!("Dein PC startet in {grace} Sekunden neu. Am PC lässt es sich bis dahin noch abbrechen.")),
                Err(why) => (false, format!("Windows hat nicht mitgemacht: {why}")),
            }
        }
        PowerAction::Abort => match everyday::cancel_power() {
            Ok(true) => (true, "Abgebrochen: Dein PC bleibt an.".into()),
            Ok(false) => (true, "Es war kein Herunterfahren geplant. Dein PC bleibt an.".into()),
            Err(why) => (false, format!("Windows hat nicht mitgemacht: {why}")),
        },
    }
}

/// Tells the relay at once that the PC goes down, so phones see it even before it is gone.
fn announce_state<R: Runtime>(app: &AppHandle<R>, state: PowerState) {
    if relay_route(app, &config(app)).is_none() {
        return;
    }
    let state = match state {
        PowerState::Online => "online",
        PowerState::Stopping => "stopping",
        PowerState::Restarting => "restarting",
    };
    tauri::async_runtime::spawn(async move {
        if let Err(why) = crate::relay::call(reqwest::Method::POST, "/v1/remote/pc/state", Some(json!({ "state": state })), Duration::from_secs(10)).await {
            eprintln!("[NOVA] remote: couldn't tell the relay ({why})");
        }
    });
}

// ---------------------------------------------------------------------------
// The relay: this PC's mailbox
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayLink {
    /// "off", "connecting", "connected" or "error".
    state: &'static str,
    error: Option<String>,
    last_contact: Option<i64>,
    phones: usize,
}

static LINK: Mutex<RelayLink> = Mutex::new(RelayLink { state: "off", error: None, last_contact: None, phones: 0 });
static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// The relay's answers in the words of this page; an old relay knows no remote control yet.
fn relay_error(why: String) -> String {
    if why == "There's nothing here." {
        "Dein Relay kennt die Fernsteuerung noch nicht. Es braucht das Update aus server/relay (neu aufspielen).".into()
    } else {
        why
    }
}

fn set_link(state: &'static str, error: Option<String>) {
    let error = error.map(relay_error);
    let mut link = lock(&LINK);
    if error.is_some() && link.error != error {
        eprintln!("[NOVA] remote: relay {state}: {}", error.as_deref().unwrap_or_default());
    }
    link.state = state;
    link.error = error;
    if state == "connected" {
        link.last_contact = Some(storage::now_millis());
    }
}

/// What the relay is told: each phone's token hash, and the wake helper with its target.
fn registration<R: Runtime>(app: &AppHandle<R>, config: &Config) -> CommandResult<Value> {
    let pc = crate::companion::pc_keypair()?;
    let devices: Vec<Value> = crate::companion::paired_phones(app)
        .into_iter()
        .filter_map(|(id, key, _)| crypto::remote_keys(&pc, &key, &id).map(|keys| json!({ "id": id, "tokenHash": crypto::token_hash(&keys.token) })))
        .collect();
    let wake = match (&config.wake_hash, wake_info(config)) {
        (Some(hash), Some(info)) => json!({ "tokenHash": hash, "mac": info.mac, "broadcast": info.broadcast }),
        _ => Value::Null,
    };
    Ok(json!({ "devices": devices, "wake": wake }))
}

/// Opens one box from a phone, runs it, seals the answer. `None` for anything that isn't a
/// power command sealed by a paired phone.
fn answer_box<R: Runtime>(app: &AppHandle<R>, device: &str, sealed: &str) -> Option<String> {
    let pc = crate::companion::pc_keypair().ok()?;
    let (key, _) = crate::companion::device_for_session(app, device)?;
    let keys = crypto::remote_keys(&pc, &key, device)?;
    let Some(plain) = crypto::open_box(&keys.up, device, crypto::Direction::Up, sealed) else {
        eprintln!("[NOVA] remote: a box from the relay didn't open; ignored");
        return None;
    };
    let message = serde_json::from_slice::<Value>(&plain).ok().and_then(|v| PhoneMessage::parse(v).ok())?;
    let PhoneMessage::PowerCommand { id, ts, action, proof } = message else { return None };
    let result = handle_command(app, device, &id, ts, action, proof.as_deref(), Path::Relay);
    let plain = serde_json::to_vec(&result).ok()?;
    Some(crypto::seal_box(&keys.down, device, crypto::Direction::Down, &plain))
}

/// Keeps this PC's mailbox on the relay while remote control is on. Outbound only.
async fn relay_loop<R: Runtime>(app: AppHandle<R>) {
    let mut registered: Option<Value> = None;
    // Off when NOVA starts: whatever an earlier run registered goes, once.
    let mut cleaned = false;
    let mut boot = true;
    let mut pause = Duration::from_secs(5);
    loop {
        if relay_route(&app, &config(&app)).is_none() {
            if registered.take().is_some() || (!cleaned && crate::relay::configured()) {
                cleaned = true;
                // Off: the relay forgets the phones' tokens, so they stop working there too.
                let _ = crate::relay::call(reqwest::Method::DELETE, "/v1/remote/setup", None, Duration::from_secs(10)).await;
            }
            set_link("off", None);
            let _ = tokio::time::timeout(Duration::from_secs(30), CHANGED.notified()).await;
            continue;
        }
        let wanted = match tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || registration(&app, &config(&app))
        })
        .await
        {
            Ok(Ok(wanted)) => wanted,
            failed => {
                let why = match failed {
                    Ok(Err(why)) => why,
                    Err(why) => why.to_string(),
                    Ok(Ok(_)) => unreachable!(),
                };
                set_link("error", Some(why));
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
        };
        if registered.as_ref() != Some(&wanted) {
            set_link("connecting", None);
            match crate::relay::call(reqwest::Method::PUT, "/v1/remote/setup", Some(wanted.clone()), Duration::from_secs(15)).await {
                Ok(_) => {
                    lock(&LINK).phones = wanted["devices"].as_array().map_or(0, Vec::len);
                    registered = Some(wanted);
                }
                Err(why) => {
                    set_link("error", Some(why));
                    let _ = tokio::time::timeout(pause, CHANGED.notified()).await;
                    pause = (pause * 2).min(Duration::from_secs(120));
                    continue;
                }
            }
        }
        let path = format!("/v1/remote/pc/inbox?wait={POLL_SECONDS}&boot={}", u8::from(boot));
        let polled = tokio::select! {
            polled = crate::relay::call(reqwest::Method::GET, &path, None, Duration::from_secs(POLL_SECONDS + 15)) => Some(polled),
            // A setting changed: register again right away.
            _ = CHANGED.notified() => None,
        };
        match polled {
            None => {}
            Some(Ok(inbox)) => {
                boot = false;
                pause = Duration::from_secs(5);
                set_link("connected", None);
                for message in inbox["messages"].as_array().cloned().unwrap_or_default() {
                    let (Some(device), Some(sealed)) = (message["device"].as_str().map(str::to_string), message["box"].as_str().map(str::to_string)) else { continue };
                    let app2 = app.clone();
                    let device2 = device.clone();
                    let reply = tauri::async_runtime::spawn_blocking(move || answer_box(&app2, &device2, &sealed)).await.ok().flatten();
                    if let Some(reply) = reply {
                        if let Err(why) = crate::relay::call(reqwest::Method::POST, "/v1/remote/pc/outbox", Some(json!({ "device": device, "box": reply })), Duration::from_secs(15)).await {
                            eprintln!("[NOVA] remote: the answer didn't reach the relay ({why})");
                        }
                    }
                }
            }
            Some(Err(why)) => {
                // The relay was redeployed or lost its file: register again.
                registered = None;
                set_link("error", Some(why));
                let _ = tokio::time::timeout(pause, CHANGED.notified()).await;
                pause = (pause * 2).min(Duration::from_secs(120));
            }
        }
    }
}

/// Settings, phones or the relay changed: register again and tell the phones.
pub fn changed<R: Runtime>(app: &AppHandle<R>) {
    CHANGED.notify_waiters();
    CHANGED.notify_one();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || send_config_to_phones(&app));
}

pub fn start<R: Runtime>(app: &AppHandle<R>) {
    tauri::async_runtime::spawn(relay_loop(app.clone()));
}

// ---------------------------------------------------------------------------
// The settings page
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    enabled: bool,
    require_fingerprint: bool,
    grace_seconds: u64,
    /// The Companion plugin is installed, on and allowed.
    companion: bool,
    phones: usize,
    relay_configured: bool,
    relay: RelayLink,
    wake_helper: bool,
    mac: Option<String>,
    mac_override: Option<String>,
    broadcast: Vec<String>,
    events: Vec<Event>,
}

fn view<R: Runtime>(app: &AppHandle<R>) -> RemoteView {
    let config = config(app);
    let wake = wake_info(&config);
    RemoteView {
        enabled: config.enabled,
        require_fingerprint: config.require_fingerprint,
        grace_seconds: config.grace_seconds,
        companion: crate::plugins::companion_unlocked(app),
        phones: crate::companion::paired_phones(app).len(),
        relay_configured: crate::relay::configured(),
        relay: lock(&LINK).clone(),
        wake_helper: config.wake_hash.is_some(),
        mac: wake.as_ref().map(|w| w.mac.clone()),
        mac_override: config.mac_override.clone(),
        broadcast: wake.map(|w| w.broadcast).unwrap_or_default(),
        events: lock(&EVENTS).iter().cloned().collect(),
    }
}

#[tauri::command]
pub async fn remote_status<R: Runtime>(app: AppHandle<R>) -> CommandResult<RemoteView> {
    tauri::async_runtime::spawn_blocking(move || view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remote_configure<R: Runtime>(app: AppHandle<R>, enabled: Option<bool>, require_fingerprint: Option<bool>, grace_seconds: Option<u64>, mac_override: Option<String>) -> CommandResult<RemoteView> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut config = config(&app);
        if let Some(enabled) = enabled {
            config.enabled = enabled;
        }
        if let Some(require) = require_fingerprint {
            config.require_fingerprint = require;
        }
        if let Some(grace) = grace_seconds {
            config.grace_seconds = grace.clamp(SHORTEST_GRACE, LONGEST_GRACE);
        }
        if let Some(mac) = mac_override {
            config.mac_override = if mac.trim().is_empty() { None } else { Some(wol::parse_mac(&mac).ok_or("Das ist keine MAC-Adresse, z. B. AA:BB:CC:DD:EE:FF.")?) };
        }
        save_config(&app, &config)?;
        changed(&app);
        Ok(view(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Checks what Windows and the network card say about Wake-on-LAN.
#[tauri::command]
pub async fn remote_wol_check() -> CommandResult<wol::Check> {
    tauri::async_runtime::spawn_blocking(wol::check).await.map_err(|e| e.to_string())
}

/// A new key for the wake helper in the home network. Shown once; only its hash is kept.
#[tauri::command]
pub async fn remote_wake_key<R: Runtime>(app: AppHandle<R>) -> CommandResult<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut config = config(&app);
        let (base, mailbox) = relay_route(&app, &config).ok_or("Schalte zuerst die Fernsteuerung ein und richte NOVA-Relay ein (Discord-Tab).")?;
        let token = crate::companion::crypto::b64(&crate::companion::crypto::random::<32>());
        config.wake_hash = Some(crypto::token_hash(&token));
        save_config(&app, &config)?;
        changed(&app);
        let credential = format!("{mailbox}:{token}");
        Ok(json!({ "relay": base, "credential": credential, "command": format!("NOVA_RELAY={base} NOVA_WAKE={credential} node nova-wake.mjs") }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The wake helper's key stops working.
#[tauri::command]
pub async fn remote_wake_forget<R: Runtime>(app: AppHandle<R>) -> CommandResult<RemoteView> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut config = config(&app);
        config.wake_hash = None;
        save_config(&app, &config)?;
        changed(&app);
        Ok(view(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_762_600_000_000;

    #[test]
    fn commands_are_refused_for_the_right_reasons() {
        let ok = |action, proof_ok| refusal(true, NOW as u64, NOW, true, action, true, proof_ok, PowerState::Online);
        assert_eq!(ok(PowerAction::Status, false), None);
        assert_eq!(ok(PowerAction::Abort, false), None);
        assert_eq!(ok(PowerAction::Shutdown, true), None);
        assert!(ok(PowerAction::Shutdown, false).unwrap().contains("Fingerabdruck"));
        assert!(ok(PowerAction::Restart, false).unwrap().contains("Fingerabdruck"));
        // Without the fingerprint setting the device's own key is enough.
        assert_eq!(refusal(true, NOW as u64, NOW, true, PowerAction::Shutdown, false, false, PowerState::Online), None);
        assert!(refusal(false, NOW as u64, NOW, true, PowerAction::Status, true, true, PowerState::Online).unwrap().contains("ausgeschaltet"));
        assert!(refusal(true, (NOW - 121_000) as u64, NOW, true, PowerAction::Status, true, true, PowerState::Online).unwrap().contains("zu spät"));
        assert!(refusal(true, (NOW + 121_000) as u64, NOW, true, PowerAction::Status, true, true, PowerState::Online).is_some());
        assert_eq!(refusal(true, (NOW - 60_000) as u64, NOW, true, PowerAction::Status, true, true, PowerState::Online), None);
        assert!(refusal(true, NOW as u64, NOW, false, PowerAction::Status, true, true, PowerState::Online).unwrap().contains("schon bekommen"));
        assert!(refusal(true, NOW as u64, NOW, true, PowerAction::Shutdown, true, true, PowerState::Stopping).unwrap().contains("schon herunter"));
        // Calling off while it goes down is exactly what abort is for.
        assert_eq!(refusal(true, NOW as u64, NOW, true, PowerAction::Abort, true, false, PowerState::Stopping), None);
    }

    #[test]
    fn ids_count_once_for_ten_minutes() {
        let mut seen = Vec::new();
        assert!(fresh(&mut seen, "a", NOW));
        assert!(!fresh(&mut seen, "a", NOW + 1000));
        assert!(fresh(&mut seen, "b", NOW + 1000));
        assert!(fresh(&mut seen, "a", NOW + SEEN_FOR_MS + 1001));
        assert_eq!(seen.len(), 1, "old ids are forgotten");
    }

    #[test]
    fn uptime_reads_naturally() {
        assert_eq!(uptime_words(40), "40 Sekunden");
        assert_eq!(uptime_words(60), "1 Minute");
        assert_eq!(uptime_words(3600), "1 Stunde");
        assert_eq!(uptime_words(2 * 3600 + 5 * 60), "2 Stunden 5 Minuten");
    }
}
