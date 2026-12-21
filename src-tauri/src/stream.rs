//! NOVA Stream (1.14): the PC's screen live in the phone's browser, with mouse and keyboard,
//! like a small TeamViewer for the home network. It needs no new phone app: NOVA serves the
//! page itself on the phone connection's port (companion/server.rs routes to it), and the
//! browser keeps the access it got from a one-time link.
//!
//! SECURITY:
//! - Only from the local network and only while the phone connection is on: the companion
//!   server lets nothing else in.
//! - Access starts with a one-time link (10 minutes, used once) that NOVA makes when the
//!   user asks for it (tool `stream`; from the phone under the phone's approval mode).
//!   Opening it gives that browser a secret of its own and uses the link up.
//! - Every frame both ways is AES-GCM encrypted with keys from that secret and fresh nonces
//!   of both sides (the phone's channel, companion/crypto.rs): nobody else on the network
//!   sees the screen or can send a click, and a recorded session can't be replayed.
//! - One viewer at a time. The PC shows a notice and a banner while someone watches;
//!   "beende den Stream" or `forget` end it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use crate::companion::crypto::{self, SecureChannel};
use crate::control::input::{self, Button, Key};
use crate::storage::{self, Database};

/// The page, built from tools/stream-page by scripts/build-stream-page.mjs.
const PAGE: &str = include_str!("../assets/stream-page.html");
const LINK_LIFETIME: Duration = Duration::from_secs(10 * 60);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The page pings every 5 s; silence this long ends the session.
const IDLE: Duration = Duration::from_secs(30);
/// Frames the browser hasn't shown yet, at most: a slow network gets fewer, not later ones.
const MOST_IN_FLIGHT: u32 = 2;
/// 25 pictures a second at most, while something happens.
const FRAME_INTERVAL: Duration = Duration::from_millis(40);
/// After this long without a change on the screen or input from the page, NOVA looks five
/// times a second instead: a still screen costs next to nothing.
const QUIET_AFTER: Duration = Duration::from_secs(2);
const QUIET_INTERVAL: Duration = Duration::from_millis(200);
const MOST_DEVICES: usize = 10;
const MOST_LINKS: usize = 5;
const MOST_MESSAGE: usize = 16 * 1024;
const MOST_TEXT: usize = 1000;
const CONFIG_KEY: &str = "nova.stream";
/// SECURITY: each browser's secret lives only in Windows Credential Manager.
#[cfg(not(test))]
const DEVICE_TARGET: &str = "NOVA:stream:device:";
#[cfg(test)]
const DEVICE_TARGET: &str = "NOVA:stream-test:device:";

#[derive(Debug, Clone, Copy)]
struct Quality {
    edge: u32,
    jpeg: u8,
}

/// Niedrig, Mittel, Hoch on the page.
const QUALITIES: [Quality; 3] = [Quality { edge: 960, jpeg: 55 }, Quality { edge: 1280, jpeg: 68 }, Quality { edge: 1920, jpeg: 78 }];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------
// Browsers that may watch, and one-time links
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Config {
    devices: Vec<Device>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    created: i64,
    last_used: Option<i64>,
}

fn config<R: Runtime>(app: &AppHandle<R>) -> Config {
    app.state::<Database>().with(|c| storage::kv_get(c, CONFIG_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save_config<R: Runtime>(app: &AppHandle<R>, config: &Config) -> Result<(), String> {
    let raw = serde_json::to_string(config).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|c| storage::kv_set(c, CONFIG_KEY, &raw))
}

fn device_secret(id: &str) -> Option<[u8; 32]> {
    crate::credentials::get(&format!("{DEVICE_TARGET}{id}")).ok().flatten().as_deref().and_then(crypto::unb64_32)
}

struct Link {
    id: String,
    secret: [u8; 32],
    /// Who it is for, shown on the PC ("Pixel 9 (Browser)").
    name: String,
    expires: Instant,
}

static LINKS: Mutex<Vec<Link>> = Mutex::new(Vec::new());

/// Who watches right now.
struct Active {
    session: u64,
    name: String,
    stop: Arc<AtomicBool>,
    since: Instant,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

/// What the `stream` tool does.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A one-time link for `name` (who asked).
    Start { name: String },
    Stop,
    Status,
    /// Every browser loses its access.
    Forget,
}

/// "http://192.168.178.20:47621/#s=<id>.<secret>": the secret stays in the fragment, which
/// the browser never sends anywhere.
fn link_url(host: &str, port: u16, id: &str, secret: &[u8; 32]) -> String {
    format!("http://{host}:{port}/#s={id}.{}", crypto::b64(secret))
}

/// A new one-time link: 10 minutes, used once.
pub fn create_link<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<String, String> {
    let port = crate::companion::listening_port(app).ok_or("Die Verbindung zum Handy ist aus, und NOVA Stream läuft darüber. Schalte sie am PC auf der Seite „Handy“ ein (NOVA Companion, Schalter „Verbindung“) und versuch es dann noch mal.")?;
    let host = crate::companion::mdns_address().ok_or("Dieser PC hat gerade keine Adresse im Heimnetz, darum kann ihn kein Handy erreichen.")?;
    Ok(add_link(name, &host.to_string(), port))
}

fn add_link(name: &str, host: &str, port: u16) -> String {
    let link = Link { id: crypto::b64(&crypto::random::<12>()), secret: crypto::random::<32>(), name: name.chars().take(60).collect(), expires: Instant::now() + LINK_LIFETIME };
    let url = link_url(host, port, &link.id, &link.secret);
    let mut links = lock(&LINKS);
    links.retain(|l| l.expires > Instant::now());
    while links.len() >= MOST_LINKS {
        links.remove(0);
    }
    links.push(link);
    url
}

/// Ends the stream someone is watching; `false` if nobody was.
pub fn stop_viewing() -> bool {
    match lock(&ACTIVE).take() {
        Some(active) => {
            active.stop.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

pub fn status<R: Runtime>(app: &AppHandle<R>) -> String {
    let devices = config(app).devices;
    let watching = lock(&ACTIVE).as_ref().map(|a| format!("{} sieht gerade zu (seit {} min).", a.name, a.since.elapsed().as_secs() / 60));
    let names = devices.iter().map(|d| d.name.clone()).collect::<Vec<_>>().join(", ");
    let port = crate::companion::listening_port(app);
    format!(
        "{} {} {}",
        watching.unwrap_or_else(|| "Gerade sieht niemand zu.".into()),
        if devices.is_empty() { "Noch hat kein Browser Zugang.".to_string() } else { format!("Browser mit Zugang: {names}.") },
        if port.is_some() { "Die Verbindung zum Handy ist an, der Stream lässt sich öffnen." } else { "Die Verbindung zum Handy ist aus, darum lässt sich der Stream nicht öffnen." }
    )
}

/// Every browser loses its access, links included, and a running stream ends.
pub fn forget<R: Runtime>(app: &AppHandle<R>) -> Result<usize, String> {
    let mut config = config(app);
    let count = config.devices.len();
    for device in config.devices.drain(..) {
        let _ = crate::credentials::delete(&format!("{DEVICE_TARGET}{}", device.id));
    }
    save_config(app, &config)?;
    lock(&LINKS).clear();
    stop_viewing();
    Ok(count)
}

/// SECURITY: a new browser's own secret; the oldest beyond `MOST_DEVICES` lose theirs.
fn enroll<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<(String, [u8; 32]), String> {
    let id = crypto::b64(&crypto::random::<12>());
    let secret = crypto::random::<32>();
    crate::credentials::set(&format!("{DEVICE_TARGET}{id}"), &crypto::b64(&secret))?;
    let mut config = config(app);
    config.devices.push(Device { id: id.clone(), name: name.to_string(), created: storage::now_millis(), last_used: Some(storage::now_millis()) });
    while config.devices.len() > MOST_DEVICES {
        let old = config.devices.remove(0);
        let _ = crate::credentials::delete(&format!("{DEVICE_TARGET}{}", old.id));
    }
    save_config(app, &config)?;
    Ok((id, secret))
}

// ---------------------------------------------------------------------------
// Routing on the phone connection's port
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// NOVA Companion's WebSocket.
    Companion,
    /// A browser asking for the stream page.
    Page,
    /// The stream page's WebSocket.
    Stream,
    Other,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Looks at the request head without taking it off the socket.
pub fn route(stream: &TcpStream) -> Route {
    let mut buffer = [0u8; 4096];
    let started = Instant::now();
    loop {
        let Ok(n) = stream.peek(&mut buffer) else { return Route::Other };
        if n == 0 {
            return Route::Other;
        }
        if let Some(end) = find(&buffer[..n], b"\r\n\r\n") {
            return classify(&String::from_utf8_lossy(&buffer[..end]));
        }
        if n == buffer.len() || started.elapsed() > HANDSHAKE_TIMEOUT {
            return Route::Other;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn classify(head: &str) -> Route {
    let head = head.to_ascii_lowercase();
    let mut lines = head.lines();
    let mut request = lines.next().unwrap_or("").split_whitespace();
    if request.next() != Some("get") {
        return Route::Other;
    }
    let path = request.next().unwrap_or("").split(['?', '#']).next().unwrap_or("");
    let upgrade = lines.any(|line| line.starts_with("upgrade:") && line.contains("websocket"));
    match (path, upgrade) {
        ("/stream", true) => Route::Stream,
        (_, true) => Route::Companion,
        ("/", false) => Route::Page,
        _ => Route::Other,
    }
}

fn read_head(stream: &mut TcpStream) -> Result<(), String> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 8192 || stream.read(&mut byte).map_err(|e| e.to_string())? == 0 {
            return Err("request head too long or cut off".into());
        }
        head.push(byte[0]);
    }
    Ok(())
}

/// The page. It holds no secret: those come from the link and stay in the browser.
pub fn serve_page(mut stream: TcpStream) -> Result<(), String> {
    read_head(&mut stream)?;
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'self' ws:; base-uri 'none'; form-action 'none'\r\nConnection: close\r\n\r\n",
        PAGE.len()
    );
    stream.write_all(headers.as_bytes()).and_then(|_| stream.write_all(PAGE.as_bytes())).and_then(|_| stream.flush()).map_err(|e| e.to_string())
}

pub fn not_found(mut stream: TcpStream) {
    let _ = read_head(&mut stream);
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

// ---------------------------------------------------------------------------
// A session
// ---------------------------------------------------------------------------

type Socket = WebSocket<TcpStream>;

fn waiting(error: &tungstenite::Error) -> bool {
    matches!(error, tungstenite::Error::Io(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

fn is_id(value: &str) -> bool {
    (1..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn send_json(ws: &mut Socket, channel: &mut SecureChannel, value: &Value) -> Result<(), String> {
    let plain = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    ws.send(Message::binary(channel.frame(&plain))).map_err(|e| e.to_string())
}

/// What a session uses to open: a link (then the browser gets a secret of its own) or a browser's secret.
enum Access {
    Link { secret: [u8; 32] },
    Device { secret: [u8; 32], name: String },
}

fn access<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<Access> {
    if let Some(link) = lock(&LINKS).iter().find(|l| l.id == id && l.expires > Instant::now()) {
        return Some(Access::Link { secret: link.secret });
    }
    let device = config(app).devices.into_iter().find(|d| d.id == id)?;
    Some(Access::Device { secret: device_secret(id)?, name: device.name })
}

/// SECURITY: a link counts once and only before it expired.
fn take_link(id: &str) -> Option<String> {
    let mut links = lock(&LINKS);
    let index = links.iter().position(|l| l.id == id && l.expires > Instant::now())?;
    Some(links.remove(index).name)
}

/// The stream page's WebSocket (`GET /stream`).
pub fn serve_stream<R: Runtime>(app: &AppHandle<R>, stream: TcpStream, server_stop: &AtomicBool) -> Result<(), String> {
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(Duration::from_secs(15))).map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    let config = WebSocketConfig::default().max_message_size(Some(MOST_MESSAGE)).max_frame_size(Some(MOST_MESSAGE));
    let mut ws = tungstenite::accept_with_config(stream, Some(config)).map_err(|e| e.to_string())?;
    let result = session(app, &mut ws, server_stop);
    let _ = ws.close(None);
    let _ = ws.flush();
    result
}

fn session<R: Runtime>(app: &AppHandle<R>, ws: &mut Socket, server_stop: &AtomicBool) -> Result<(), String> {
    let Message::Text(text) = ws.read().map_err(|e| e.to_string())? else { return Err("expected a hello".into()) };
    let hello: Value = serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
    let id = hello["id"].as_str().filter(|id| is_id(id)).ok_or("bad id")?.to_string();
    let page_nonce = hello["nonce"].as_str().and_then(crypto::unb64).filter(|n| n.len() == 16).ok_or("bad nonce")?;
    if hello["v"] != 1 {
        return Err("unsupported version".into());
    }
    // SECURITY: an unknown or used-up id gets no answer at all.
    let access = access(app, &id).ok_or("unknown id")?;
    let secret = match &access {
        Access::Link { secret } | Access::Device { secret, .. } => *secret,
    };
    let pc_nonce = crypto::random::<16>();
    ws.send(Message::text(json!({ "v": 1, "nonce": crypto::b64(&pc_nonce) }).to_string())).map_err(|e| e.to_string())?;
    let mut channel = SecureChannel::pc(crypto::stream_keys(&secret, &page_nonce, &pc_nonce, &id));

    // SECURITY: the first frame has to decrypt, which proves the browser holds the secret.
    let Message::Binary(frame) = ws.read().map_err(|e| e.to_string())? else { return Err("expected an encrypted frame".into()) };
    let first: Value = serde_json::from_slice(&channel.unframe(&frame)?).map_err(|e| e.to_string())?;
    if first["t"] != "hi" {
        return Err("expected hi".into());
    }
    let name = match access {
        Access::Link { .. } => {
            let name = take_link(&id).ok_or("the link was used in the meantime")?;
            let (device, device_secret) = enroll(app, &name)?;
            send_json(ws, &mut channel, &json!({ "t": "enroll", "id": device, "secret": crypto::b64(&device_secret) }))?;
            name
        }
        Access::Device { name, .. } => {
            let mut config = config(app);
            if let Some(device) = config.devices.iter_mut().find(|d| d.id == id) {
                device.last_used = Some(storage::now_millis());
            }
            let _ = save_config(app, &config);
            name
        }
    };
    let (session, stop) = begin(app, &name);
    let result = run(app, ws, &mut channel, server_stop, &stop, &name);
    end(app, session);
    result
}

#[cfg_attr(test, allow(dead_code))]
fn banner_for(name: &str) -> String {
    format!("{name} sieht deinen Bildschirm live (NOVA Stream)")
}

/// One viewer at a time: a new one ends the old session.
fn begin<R: Runtime>(app: &AppHandle<R>, name: &str) -> (u64, Arc<AtomicBool>) {
    let session = NEXT_SESSION.fetch_add(1, Ordering::SeqCst);
    let stop = Arc::new(AtomicBool::new(false));
    if let Some(old) = lock(&ACTIVE).replace(Active { session, name: name.to_string(), stop: stop.clone(), since: Instant::now() }) {
        old.stop.store(true, Ordering::SeqCst);
    }
    // Decided 2026-11-08 for the phone: the PC shows when a phone does something.
    crate::assistant::notify(app, "NOVA Stream", &format!("{name} sieht jetzt deinen Bildschirm und kann Maus und Tastatur benutzen. Beenden: „NOVA, beende den Stream“."));
    show_banner(app, name);
    (session, stop)
}

fn end<R: Runtime>(app: &AppHandle<R>, session: u64) {
    let mut active = lock(&ACTIVE);
    if active.as_ref().is_some_and(|a| a.session == session) {
        let name = active.take().map(|a| a.name).unwrap_or_default();
        drop(active);
        hide_banner(app, &name);
    }
}

// The overlay is a real window; the mock runtime of the tests has none.
#[cfg(not(test))]
fn show_banner<R: Runtime>(app: &AppHandle<R>, name: &str) {
    crate::control::overlay::banner(app, Some(banner_for(name)));
}

#[cfg(test)]
fn show_banner<R: Runtime>(_app: &AppHandle<R>, _name: &str) {}

#[cfg(not(test))]
fn hide_banner<R: Runtime>(app: &AppHandle<R>, name: &str) {
    if crate::control::overlay::banner_text().as_deref() == Some(banner_for(name).as_str()) {
        crate::control::overlay::banner(app, None);
    }
}

#[cfg(test)]
fn hide_banner<R: Runtime>(_app: &AppHandle<R>, _name: &str) {}

/// Shared between the session and its capture thread.
struct Shared {
    display: AtomicUsize,
    quality: AtomicUsize,
    in_flight: AtomicU32,
    stop: AtomicBool,
    /// Something to look at soon: the page sent input or a setting.
    nudged: AtomicBool,
}

fn one_less(count: &AtomicU32) {
    let _ = count.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| Some(n.saturating_sub(1)));
}

/// Mouse buttons and modifier keys the browser holds down, let go when the session ends.
#[derive(Default)]
struct Held {
    buttons: Vec<Button>,
    keys: Vec<Key>,
}

impl Held {
    fn release(&mut self) {
        for button in self.buttons.drain(..) {
            let _ = input::remote_button(button, false);
        }
        for key in self.keys.drain(..) {
            let _ = input::remote_key(key, false);
        }
    }
}

fn run<R: Runtime>(app: &AppHandle<R>, ws: &mut Socket, channel: &mut SecureChannel, server_stop: &AtomicBool, stop: &AtomicBool, name: &str) -> Result<(), String> {
    let shared = Arc::new(Shared { display: AtomicUsize::new(0), quality: AtomicUsize::new(1), in_flight: AtomicU32::new(0), stop: AtomicBool::new(false), nudged: AtomicBool::new(true) });
    let (tx, rx) = sync_channel::<Vec<u8>>(2);
    {
        let (app, shared) = (app.clone(), shared.clone());
        std::thread::Builder::new().name("nova-stream-capture".into()).spawn(move || capture_loop(&app, &shared, &tx)).map_err(|e| e.to_string())?;
    }
    let screens: Vec<Value> = displays(app).iter().map(|(_, _, w, h)| json!({ "w": w, "h": h })).collect();
    send_json(ws, channel, &json!({ "t": "ready", "pc": crate::companion::pc_name(), "displays": screens, "display": 0, "quality": 1 }))?;
    ws.get_mut().set_read_timeout(Some(Duration::from_millis(5))).map_err(|e| e.to_string())?;
    let mut held = Held::default();
    let mut heard = Instant::now();
    let mut banner_checked = Instant::now();
    let result: Result<(), String> = loop {
        if stop.load(Ordering::SeqCst) || server_stop.load(Ordering::SeqCst) {
            let _ = send_json(ws, channel, &json!({ "t": "ended", "why": "Der Stream wurde am PC beendet." }));
            break Ok(());
        }
        if heard.elapsed() > IDLE {
            break Ok(());
        }
        match ws.read() {
            Ok(Message::Binary(frame)) => {
                heard = Instant::now();
                let plain = match channel.unframe(&frame) {
                    Ok(plain) => plain,
                    Err(e) => break Err(e.to_string()),
                };
                match handle(app, &plain, &shared, &mut held) {
                    Handled::Go => {}
                    Handled::Bye => break Ok(()),
                    Handled::Note(note) => {
                        if let Err(e) = send_json(ws, channel, &json!({ "t": "note", "text": note })) {
                            break Err(e);
                        }
                    }
                }
            }
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => heard = Instant::now(),
            Ok(Message::Text(_) | Message::Close(_)) => break Ok(()),
            Err(error) if waiting(&error) => {}
            Err(error) => break Err(error.to_string()),
        }
        let mut failed = None;
        for out in rx.try_iter() {
            if let Err(e) = ws.send(Message::binary(channel.frame(&out))) {
                failed = Some(e.to_string());
                break;
            }
        }
        if let Some(e) = failed {
            break Err(e);
        }
        // NOVA's own requests may take the banner over and clear it; then it comes back.
        if banner_checked.elapsed() > Duration::from_secs(2) {
            banner_checked = Instant::now();
            #[cfg(not(test))]
            if crate::control::overlay::banner_text().is_none() {
                show_banner(app, name);
            }
            #[cfg(test)]
            let _ = name;
        }
    };
    shared.stop.store(true, Ordering::SeqCst);
    held.release();
    result
}

enum Handled {
    Go,
    Bye,
    /// Something to tell the person on the phone.
    Note(String),
}

/// A point the page sends (0..1 on the display it shows) in virtual-screen pixels.
fn point(value: &Value, rect: (i32, i32, i32, i32)) -> Option<(i32, i32)> {
    let (x, y, w, h) = rect;
    let u = value["x"].as_f64().filter(|u| u.is_finite())?.clamp(0.0, 1.0);
    let v = value["y"].as_f64().filter(|v| v.is_finite())?.clamp(0.0, 1.0);
    Some((x + (u * (w - 1).max(0) as f64).round() as i32, y + (v * (h - 1).max(0) as f64).round() as i32))
}

fn button(name: Option<&str>) -> Option<Button> {
    match name? {
        "left" => Some(Button::Left),
        "right" => Some(Button::Right),
        "middle" => Some(Button::Middle),
        _ => None,
    }
}

/// The left Shift, Ctrl and Alt keys by scan code.
fn modifier(name: Option<&str>) -> Option<Key> {
    match name? {
        "shift" => Some(Key { scan: 0x2A, extended: false }),
        "ctrl" => Some(Key { scan: 0x1D, extended: false }),
        "alt" => Some(Key { scan: 0x38, extended: false }),
        _ => None,
    }
}

fn handle<R: Runtime>(app: &AppHandle<R>, plain: &[u8], shared: &Shared, held: &mut Held) -> Handled {
    let Ok(value) = serde_json::from_slice::<Value>(plain) else { return Handled::Go };
    if !matches!(value["t"].as_str(), Some("ack" | "ping")) {
        shared.nudged.store(true, Ordering::SeqCst);
    }
    let rects = || displays(app);
    let current = |rects: &[(i32, i32, i32, i32)]| rects.get(shared.display.load(Ordering::SeqCst).min(rects.len().saturating_sub(1))).copied();
    let at = |value: &Value| {
        let rects = rects();
        current(&rects).and_then(|rect| point(value, rect))
    };
    let result: Result<(), String> = match value["t"].as_str().unwrap_or("") {
        "ack" => {
            one_less(&shared.in_flight);
            Ok(())
        }
        "ping" => Ok(()),
        "bye" => return Handled::Bye,
        "display" => {
            let count = rects().len().max(1);
            shared.display.store((value["i"].as_u64().unwrap_or(0) as usize).min(count - 1), Ordering::SeqCst);
            Ok(())
        }
        "quality" => {
            shared.quality.store((value["q"].as_u64().unwrap_or(1) as usize).min(QUALITIES.len() - 1), Ordering::SeqCst);
            Ok(())
        }
        "move" => at(&value).map_or(Ok(()), |(x, y)| input::remote_move(x, y)),
        "button" => match (button(value["b"].as_str()), value["down"].as_bool()) {
            (Some(b), Some(down)) => {
                let moved = at(&value).map_or(Ok(()), |(x, y)| input::remote_move(x, y));
                held.buttons.retain(|h| *h != b);
                if down {
                    held.buttons.push(b);
                }
                moved.and_then(|_| input::remote_button(b, down))
            }
            _ => Ok(()),
        },
        "click" => match (button(value["b"].as_str()), at(&value)) {
            (Some(b), Some((x, y))) => {
                let count = value["n"].as_u64().unwrap_or(1).clamp(1, 3);
                let mut result = input::remote_move(x, y);
                for i in 0..count {
                    if i > 0 {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    result = result.and_then(|_| input::remote_button(b, true));
                    std::thread::sleep(Duration::from_millis(25));
                    result = result.and_then(|_| input::remote_button(b, false));
                }
                result
            }
            _ => Ok(()),
        },
        "wheel" => {
            let moved = at(&value).map_or(Ok(()), |(x, y)| input::remote_move(x, y));
            let notches = value["n"].as_i64().unwrap_or(0).clamp(-20, 20) as i32;
            moved.and_then(|_| input::remote_wheel(notches, value["side"].as_bool().unwrap_or(false)))
        }
        "key" => match value["k"].as_str().map(crate::agent::pc::parse_combo) {
            Some(Ok(combo)) => crate::agent::pc::press_combo(&combo),
            Some(Err(why)) => Err(why),
            None => Ok(()),
        },
        "mod" => match (modifier(value["k"].as_str()), value["down"].as_bool()) {
            (Some(key), Some(down)) => {
                held.keys.retain(|k| *k != key);
                if down {
                    held.keys.push(key);
                }
                input::remote_key(key, down)
            }
            _ => Ok(()),
        },
        "text" => match value["s"].as_str() {
            Some(text) if text.chars().count() <= MOST_TEXT => crate::agent::pc::type_text(text),
            Some(_) => Err(format!("Höchstens {MOST_TEXT} Zeichen auf einmal.")),
            None => Ok(()),
        },
        _ => Ok(()),
    };
    match result {
        Ok(()) => Handled::Go,
        Err(why) => Handled::Note(why),
    }
}

/// Every display, the main one first: (x, y, width, height) in virtual-screen pixels.
/// Straight from Windows: the same pixels the screen copy and the mouse use.
fn displays<R: Runtime>(_app: &AppHandle<R>) -> Vec<(i32, i32, i32, i32)> {
    monitors()
}

#[cfg(windows)]
fn monitors() -> Vec<(i32, i32, i32, i32)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    type Found = Vec<(i32, i32, i32, i32, bool)>;
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: `list` is the Vec below, alive for the whole EnumDisplayMonitors call.
        unsafe {
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let r = info.rcMonitor;
                (*(list.0 as *mut Found)).push((r.left, r.top, r.right - r.left, r.bottom - r.top, info.dwFlags & 1 != 0));
            }
        }
        BOOL(1)
    }
    let mut found: Found = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut Found as isize)) };
    // Stable: the main display first, the others in Windows' order.
    found.sort_by_key(|m| !m.4);
    found.into_iter().filter(|m| m.2 > 0 && m.3 > 0).map(|(x, y, w, h, _)| (x, y, w, h)).collect()
}

#[cfg(not(windows))]
fn monitors() -> Vec<(i32, i32, i32, i32)> {
    Vec::new()
}

fn encode_jpeg(rgba: &[u8], width: u32, height: u32, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rgba.len() / 12);
    let encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    encoder.encode(rgba, width.min(u16::MAX as u32) as u16, height.min(u16::MAX as u32) as u16, jpeg_encoder::ColorType::Rgba).map_err(|e| e.to_string())?;
    Ok(out)
}

/// A picture: 0x01, the header's length (u32, big-endian), the header as JSON, the JPEG.
/// Everything else the page gets is plain JSON (it starts with `{`).
fn frame_message(header: &Value, jpeg: &[u8]) -> Vec<u8> {
    let head = serde_json::to_vec(header).unwrap_or_default();
    let mut out = Vec::with_capacity(5 + head.len() + jpeg.len());
    out.push(1);
    out.extend_from_slice(&(head.len() as u32).to_be_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(jpeg);
    out
}

/// Takes a picture whenever the browser is ready for one and the screen changed; between
/// pictures only where the pointer is.
fn capture_loop<R: Runtime>(app: &AppHandle<R>, shared: &Shared, tx: &SyncSender<Vec<u8>>) {
    let mut last: Option<(usize, usize, Vec<u8>)> = None;
    let mut last_cursor: Option<(f64, f64)> = None;
    let mut seq: u64 = 0;
    let mut lively = Instant::now();
    while !shared.stop.load(Ordering::SeqCst) {
        let started = Instant::now();
        if shared.in_flight.load(Ordering::SeqCst) >= MOST_IN_FLIGHT {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let rects = displays(app);
        let index = shared.display.load(Ordering::SeqCst).min(rects.len().saturating_sub(1));
        let Some(&(x, y, w, h)) = rects.get(index) else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let level = shared.quality.load(Ordering::SeqCst).min(QUALITIES.len() - 1);
        let quality = QUALITIES[level];
        let cursor = input::cursor().map(|(cx, cy)| ((cx - x) as f64 / w.max(1) as f64, (cy - y) as f64 / h.max(1) as f64)).filter(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v));
        let Ok(rgba) = crate::capture::grab(x, y, w, h) else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let (scaled, sw, sh) = crate::capture::downscale(&rgba, w.max(0) as u32, h.max(0) as u32, quality.edge);
        let unchanged = last.as_ref().is_some_and(|(d, q, pixels)| *d == index && *q == level && *pixels == scaled);
        let message = if unchanged {
            (cursor != last_cursor).then(|| serde_json::to_vec(&json!({ "t": "cursor", "x": cursor.map(|c| c.0), "y": cursor.map(|c| c.1) })).unwrap_or_default())
        } else {
            match encode_jpeg(&scaled, sw, sh, quality.jpeg) {
                Ok(jpeg) => {
                    seq += 1;
                    let header = json!({ "s": seq, "w": sw, "h": sh, "d": index, "x": cursor.map(|c| c.0), "y": cursor.map(|c| c.1) });
                    shared.in_flight.fetch_add(1, Ordering::SeqCst);
                    Some(frame_message(&header, &jpeg))
                }
                Err(_) => None,
            }
        };
        if let Some(message) = message {
            let picture = !unchanged;
            match tx.try_send(message) {
                Ok(()) => {
                    if picture {
                        last = Some((index, level, scaled));
                    }
                    last_cursor = cursor;
                }
                Err(TrySendError::Full(_)) => {
                    if picture {
                        one_less(&shared.in_flight);
                    }
                }
                Err(TrySendError::Disconnected(_)) => return,
            }
        }
        if !unchanged || shared.nudged.swap(false, Ordering::SeqCst) {
            lively = Instant::now();
        }
        let interval = if lively.elapsed() < QUIET_AFTER { FRAME_INTERVAL } else { QUIET_INTERVAL };
        // A nudge from the page ends a quiet pause early.
        while started.elapsed() < interval && !shared.stop.load(Ordering::SeqCst) {
            if interval == QUIET_INTERVAL && shared.nudged.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_routed_by_path_and_upgrade() {
        let ws = "Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: x";
        assert_eq!(classify(&format!("GET / HTTP/1.1\r\nHost: pc\r\n{ws}")), Route::Companion);
        assert_eq!(classify(&format!("GET /stream HTTP/1.1\r\nHost: pc\r\n{ws}")), Route::Stream);
        assert_eq!(classify("GET / HTTP/1.1\r\nHost: 192.168.1.5:47621\r\nAccept: text/html"), Route::Page);
        assert_eq!(classify("GET /?x=1 HTTP/1.1\r\nHost: pc"), Route::Page);
        assert_eq!(classify("GET /favicon.ico HTTP/1.1\r\nHost: pc"), Route::Other);
        assert_eq!(classify("POST / HTTP/1.1\r\nHost: pc"), Route::Other);
        assert_eq!(classify(""), Route::Other);
    }

    #[test]
    fn the_link_keeps_its_secret_in_the_fragment() {
        let url = link_url("192.168.178.20", 47621, "abc", &[7u8; 32]);
        assert!(url.starts_with("http://192.168.178.20:47621/#s=abc."));
        assert_eq!(crypto::unb64_32(url.rsplit('.').next().unwrap()), Some([7u8; 32]));
    }

    #[test]
    fn a_link_counts_once_and_only_in_time() {
        let url = add_link("Test", "127.0.0.1", 1);
        let id = url.split("#s=").nth(1).unwrap().split('.').next().unwrap().to_string();
        assert_eq!(take_link(&id).as_deref(), Some("Test"));
        assert_eq!(take_link(&id), None);
        let url = add_link("Old", "127.0.0.1", 1);
        let id = url.split("#s=").nth(1).unwrap().split('.').next().unwrap().to_string();
        lock(&LINKS).iter_mut().filter(|l| l.id == id).for_each(|l| l.expires = Instant::now() - Duration::from_secs(1));
        assert_eq!(take_link(&id), None);
    }

    #[test]
    fn points_land_on_the_shown_display() {
        let rect = (1920, 0, 2560, 1440);
        assert_eq!(point(&json!({ "x": 0.0, "y": 0.0 }), rect), Some((1920, 0)));
        assert_eq!(point(&json!({ "x": 1.0, "y": 1.0 }), rect), Some((1920 + 2559, 1439)));
        assert_eq!(point(&json!({ "x": 2.0, "y": -1.0 }), rect), Some((1920 + 2559, 0)));
        assert_eq!(point(&json!({ "x": "a" }), rect), None);
    }

    /// By hand, against a real browser: serves the page and the stream of this PC's main
    /// display on 127.0.0.1 and prints a one-time link to open (input from the page moves
    /// the real mouse). Runs for NOVA_STREAM_TEST_SECS (180) seconds:
    /// `cargo test --lib --features companion-e2e stream::tests::streams_to_a_real_browser -- --ignored --nocapture`
    #[cfg(all(windows, feature = "companion-e2e"))]
    #[test]
    #[ignore]
    fn streams_to_a_real_browser() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let app = mock_builder().manage(Database::in_memory_for_tests()).build(mock_context(noop_assets())).unwrap();
        let handle = app.handle().clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let url = add_link("Test-Browser", "127.0.0.1", port);
        println!("NOVA_STREAM_TEST_URL {url}");
        let _ = std::fs::write(std::env::temp_dir().join("nova-stream-test-url.txt"), &url);
        static STOP: AtomicBool = AtomicBool::new(false);
        let seconds = std::env::var("NOVA_STREAM_TEST_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(180);
        let until = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < until {
            match listener.accept() {
                Ok((stream, _)) => {
                    let handle = handle.clone();
                    std::thread::spawn(move || {
                        stream.set_nonblocking(false).unwrap();
                        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).unwrap();
                        let served = match route(&stream) {
                            Route::Page => serve_page(stream),
                            Route::Stream => serve_stream(&handle, stream, &STOP),
                            _ => {
                                not_found(stream);
                                Ok(())
                            }
                        };
                        println!("connection: {served:?}");
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        STOP.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(300));
        // The test browser's access goes again (test credential names only).
        println!("forgot {:?}", forget(&handle));
    }

    /// By hand, in the optimized build: how long one picture of the main display takes.
    /// `cargo test --release --lib stream::tests::measures_a_picture -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn measures_a_picture() {
        let (x, y, w, h) = monitors()[0];
        for quality in QUALITIES {
            let started = Instant::now();
            let rgba = crate::capture::grab(x, y, w, h).unwrap();
            let grabbed = started.elapsed();
            let (scaled, sw, sh) = crate::capture::downscale(&rgba, w as u32, h as u32, quality.edge);
            let scaled_at = started.elapsed();
            let jpeg = encode_jpeg(&scaled, sw, sh, quality.jpeg).unwrap();
            println!("{w}×{h} → {sw}×{sh} q{}: grab {grabbed:?}, scale {:?}, jpeg {:?} ({} KB)", quality.jpeg, scaled_at - grabbed, started.elapsed() - scaled_at, jpeg.len() / 1024);
        }
    }

    #[test]
    fn a_picture_is_jpeg_behind_its_header() {
        let rgba = vec![200u8; 16 * 8 * 4];
        let jpeg = encode_jpeg(&rgba, 16, 8, 70).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let message = frame_message(&json!({ "s": 1 }), &jpeg);
        let length = u32::from_be_bytes(message[1..5].try_into().unwrap()) as usize;
        assert_eq!(message[0], 1);
        assert_eq!(&message[5..5 + length], br#"{"s":1}"#);
        assert_eq!(&message[5 + length..], &jpeg[..]);
    }
}
