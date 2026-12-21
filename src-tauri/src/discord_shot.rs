//! A screenshot for Discord: taken when the user asks, looked at, blacked out where nobody should
//! look, and only then sent. Nothing goes out that wasn't on the user's screen first: an id exists
//! only for a picture whose preview was handed over, and sending takes nothing but ids.
//!
//! Pictures stay in memory (never on disk) until they are sent, thrown away or ten minutes old.
//! Crops and black bars are burned in here, on the real pixels, before anything is encoded.
//!
//! The ways out: the NOVA-Relay (the channels the user named), the channel webhook or own bot
//! (discord.rs) and the clips' webhook (replay.rs). A relay from before pictures answers
//! "There's nothing here."; then a webhook or bot of that very channel takes over, or NOVA says
//! that the relay needs its update.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Runtime, WebviewWindow};

use crate::capture::{self, Target};
use crate::relay::{self, Kind};

type CommandResult<T> = Result<T, String>;

/// How long a picture waits in memory.
const KEEP: Duration = Duration::from_secs(10 * 60);
/// Pictures waiting at most (the oldest goes first).
const MOST_KEPT: usize = 4;
/// The relay takes 8 MB; a little below, so the rest of the request fits too.
const LIMIT: usize = 8 * 1024 * 1024 - 64 * 1024;
/// A line with the picture. It travels in the address, so it is kept short.
pub const MAX_TEXT: usize = 300;
const MOST_BARS: usize = 60;
/// A crop smaller than this (pixels) is a slip of the mouse.
const SMALLEST_CROP: u32 = 8;
/// The picture beside a question ("An die Jungs schicken?"): at most this much text (data URL).
const SMALL_LIMIT: usize = 150 * 1024;
const API: &str = "https://discord.com/api/v10";
/// What a relay from before pictures says to the new address.
const NOTHING_HERE: &str = "There's nothing here.";
/// NOVA's own windows beside the panel: the page this is asked from, the Island (it shows the
/// conversation) and the markers. The dock stays, it belongs to the user's desktop.
const LEFT_OUT: &[&str] = &[crate::desktop::MAIN_LABEL, crate::island::ISLAND_LABEL, crate::control::overlay::GUIDE_LABEL];
/// Tells the Discord page that a picture from the dock is waiting.
const EVENT_GIVEN: &str = "discord-shot://given";

const GONE: &str = "Das Bild ist nicht mehr da (nach 10 Minuten wirft NOVA es weg). Mach einfach ein neues.";

// ---------------------------------------------------------------------------
// Pictures in memory
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Kept {
    id: String,
    label: String,
    width: u32,
    height: u32,
    /// Lossless and quickly packed: a 4K desktop needs 33 MB as plain pixels.
    png: Arc<Vec<u8>>,
    /// A small JPEG data URL.
    small: String,
    at: Instant,
    sending: bool,
}

#[derive(Default)]
struct Shelf {
    pictures: Vec<Kept>,
    /// The one the Discord page shows, so it is still there after a look at another page.
    current: Option<String>,
    /// The one a question of the assistant shows right now.
    asked: Option<String>,
}

impl Shelf {
    fn prune(&mut self, now: Instant) {
        self.pictures.retain(|p| p.sending || now.duration_since(p.at) < KEEP);
        if self.current.as_ref().is_some_and(|id| !self.pictures.iter().any(|p| p.id == *id)) {
            self.current = None;
        }
    }

    fn put(&mut self, picture: Kept, now: Instant) {
        self.prune(now);
        while self.pictures.len() >= MOST_KEPT {
            let Some(oldest) = self.pictures.iter().position(|p| !p.sending) else { break };
            self.pictures.remove(oldest);
        }
        self.pictures.push(picture);
    }

    fn get(&mut self, id: &str, now: Instant) -> Option<Kept> {
        self.prune(now);
        self.pictures.iter().find(|p| p.id == id).cloned()
    }

    /// Takes a picture for sending; a second click on "Senden" finds it on its way.
    fn begin(&mut self, id: &str, now: Instant) -> Result<Kept, String> {
        self.prune(now);
        let picture = self.pictures.iter_mut().find(|p| p.id == id).ok_or(GONE)?;
        if picture.sending {
            return Err("Das Bild geht gerade schon raus.".into());
        }
        picture.sending = true;
        Ok(picture.clone())
    }

    fn finish(&mut self, id: &str, sent: bool) {
        if sent {
            self.forget(id);
        } else if let Some(picture) = self.pictures.iter_mut().find(|p| p.id == id) {
            picture.sending = false;
        }
    }

    fn forget(&mut self, id: &str) {
        self.pictures.retain(|p| p.id != id);
        self.current.take_if(|current| current == id);
    }

    /// The question was answered with no; true when the page shows its picture now.
    fn declined(&mut self, id: &str) -> bool {
        self.asked = None;
        let taken_along = self.current.as_deref() == Some(id);
        if !taken_along {
            self.forget(id);
        }
        taken_along
    }

    /// The page shows this one now; the one before isn't needed any more.
    fn show(&mut self, id: &str) {
        if let Some(before) = self.current.replace(id.to_string()).filter(|before| before != id) {
            self.pictures.retain(|p| p.id != before || p.sending);
        }
    }
}

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { pictures: Vec::new(), current: None, asked: None });

fn shelf() -> MutexGuard<'static, Shelf> {
    SHELF.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn new_id() -> CommandResult<String> {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|_| "Windows gibt gerade keine Zufallszahlen heraus.")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A picture as a page gets it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub id: String,
    /// What it shows: "Bildschirm 1", a window's title, a file's name.
    pub label: String,
    pub width: u32,
    pub height: u32,
    /// To look at closely (a JPEG data URL).
    preview: String,
    /// The small one, for "Ist raus".
    small: String,
}

fn data_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg))
}

/// Text keeps its colours sharp: no chroma subsampling.
fn jpeg(rgba: &[u8], width: u32, height: u32, quality: u8) -> CommandResult<Vec<u8>> {
    pack(rgba, width, height, quality, jpeg_encoder::SamplingFactor::F_1_1)
}

pub(crate) fn pack(rgba: &[u8], width: u32, height: u32, quality: u8, sampling: jpeg_encoder::SamplingFactor) -> CommandResult<Vec<u8>> {
    let mut out = Vec::with_capacity(rgba.len() / 12);
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    encoder.set_sampling_factor(sampling);
    let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else { return Err("Das Bild ist zu groß.".into()) };
    encoder.encode(rgba, w, h, jpeg_encoder::ColorType::Rgba).map_err(|_| "Das Bild ließ sich nicht verpacken.".to_string())?;
    Ok(out)
}

fn png_of(rgba: &[u8], width: u32, height: u32, compression: png::Compression) -> CommandResult<Vec<u8>> {
    let failed = |_| "Das Bild ließ sich nicht verpacken.".to_string();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(rgba).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

/// The pixels of a picture packed by `png_of`.
fn unpack(packed: &[u8]) -> CommandResult<(Vec<u8>, u32, u32)> {
    let failed = || "Das Bild ließ sich nicht lesen.".to_string();
    let mut reader = png::Decoder::new(std::io::Cursor::new(packed)).read_info().map_err(|_| failed())?;
    let mut rgba = vec![0u8; reader.output_buffer_size().ok_or_else(failed)?];
    let frame = reader.next_frame(&mut rgba).map_err(|_| failed())?;
    rgba.truncate(frame.buffer_size());
    Ok((rgba, frame.width, frame.height))
}

/// Transparent corners (a window cut out with the snipping tool) on Discord's dark grey: what
/// the preview shows is then what everybody sees, whatever the picture is packed as.
fn flatten(rgba: &mut [u8]) {
    const BEHIND: [u32; 3] = [0x31, 0x33, 0x38];
    for px in rgba.as_chunks_mut::<4>().0 {
        let alpha = px[3] as u32;
        if alpha == 255 {
            continue;
        }
        for (value, behind) in px.iter_mut().zip(BEHIND) {
            *value = ((*value as u32 * alpha + behind * (255 - alpha)) / 255) as u8;
        }
        px[3] = 255;
    }
}

/// The version to look at closely. Several displays side by side need more pixels, or their
/// text can't be checked.
fn seen_version(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    capture::downscale(rgba, width, height, if width > height * 2 { 3840 } else { 2560 })
}

/// A small version whose data URL stays below `SMALL_LIMIT`.
fn small_version(rgba: &[u8], width: u32, height: u32) -> CommandResult<String> {
    for (edge, quality) in [(720, 80), (640, 72), (520, 66), (400, 60), (280, 50)] {
        let (pixels, w, h) = capture::downscale(rgba, width, height, edge);
        let url = data_url(&jpeg(&pixels, w, h, quality)?);
        if url.len() <= SMALL_LIMIT {
            return Ok(url);
        }
    }
    Err("Das Bild ließ sich nicht verkleinern.".into())
}

/// Puts a picture on the shelf and hands out its id with the preview.
fn keep(label: String, mut rgba: Vec<u8>, width: u32, height: u32) -> CommandResult<Shot> {
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Err("Das Bild ist leer.".into());
    }
    flatten(&mut rgba);
    let (seen, w, h) = seen_version(&rgba, width, height);
    let preview = data_url(&jpeg(&seen, w, h, 84)?);
    let picture = Kept {
        id: new_id()?,
        label: label.chars().take(120).collect(),
        width,
        height,
        png: Arc::new(png_of(&rgba, width, height, png::Compression::Fast)?),
        small: small_version(&seen, w, h)?,
        at: Instant::now(),
        sending: false,
    };
    let shot = Shot { id: picture.id.clone(), label: picture.label.clone(), width, height, preview, small: picture.small.clone() };
    shelf().put(picture, Instant::now());
    // Not only when somebody asks again: after ten minutes the memory is free.
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(KEEP + Duration::from_secs(1)).await;
        shelf().prune(Instant::now());
    });
    Ok(shot)
}

/// A kept picture as a page gets it (the preview is made anew, it isn't worth the memory).
fn shown_again(picture: &Kept) -> CommandResult<Shot> {
    let (rgba, width, height) = unpack(&picture.png)?;
    let (seen, w, h) = seen_version(&rgba, width, height);
    Ok(Shot { id: picture.id.clone(), label: picture.label.clone(), width: picture.width, height: picture.height, preview: data_url(&jpeg(&seen, w, h, 84)?), small: picture.small.clone() })
}

/// The small picture for a question, while the picture is kept.
pub fn small_picture(id: &str) -> Option<String> {
    shelf().get(id, Instant::now()).map(|p| p.small)
}

/// The user said no, or threw it away.
pub fn forget(id: &str) {
    shelf().forget(id);
}

// ---------------------------------------------------------------------------
// Taking one
// ---------------------------------------------------------------------------

/// What to take.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Wanted {
    Screen { index: usize },
    All,
    Window,
    /// The newest file in Windows' screenshots folder.
    Newest,
}

fn file_label(path: &std::path::Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Screenshot".into())
}

fn keep_file(path: &std::path::Path) -> CommandResult<Shot> {
    let (width, height, rgba) = crate::dock::extras::shot_pixels(path)?;
    keep(file_label(path), rgba, width, height)
}

/// Takes the picture and keeps it. Blocking; call off the UI thread.
pub fn take<R: Runtime>(app: &AppHandle<R>, wanted: &Wanted) -> CommandResult<Shot> {
    let (target, label) = match wanted {
        Wanted::Newest => {
            let (path, ..) = crate::dock::extras::newest_shot().ok_or("Es gibt noch keinen Screenshot. Drück Windows + Druck, dann liegt einer bereit.")?;
            return keep_file(&path);
        }
        Wanted::Screen { index } => (Target::Screen { index: *index }, if capture::display_count(app) == 1 { "Dein Bildschirm".to_string() } else { format!("Bildschirm {}", index + 1) }),
        Wanted::All => (Target::All, "Alle Bildschirme".to_string()),
        Wanted::Window => (Target::Window, "Fenster".to_string()),
    };
    let pixels = capture::pixels_for_person(app, &target, LEFT_OUT)?;
    keep(pixels.title.filter(|t| !t.trim().is_empty()).unwrap_or(label), pixels.rgba, pixels.width, pixels.height)
}

// ---------------------------------------------------------------------------
// Crop and black bars
// ---------------------------------------------------------------------------

/// A part of the picture, 0 to 1 from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Edit {
    crop: Option<Area>,
    black: Vec<Area>,
}

impl Area {
    fn checked(&self) -> CommandResult<()> {
        let fine = [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite()) && self.width >= 0.0 && self.height >= 0.0;
        if fine { Ok(()) } else { Err("Die Auswahl im Bild ist ungültig.".into()) }
    }

    /// Left, top, right, bottom in pixels, kept inside the picture. `outward`: a pixel touched
    /// counts as inside (black bars); else only whole ones do (a crop shows no more than chosen).
    fn pixels(&self, width: u32, height: u32, outward: bool) -> (u32, u32, u32, u32) {
        let (w, h) = (width as f64, height as f64);
        // The tiny step keeps 0.1 + 0.2 from counting as a pixel more or less.
        let low = |v: f64| if outward { (v + 1e-6).floor() } else { (v - 1e-6).ceil() };
        let high = |v: f64| if outward { (v - 1e-6).ceil() } else { (v + 1e-6).floor() };
        (low(self.x * w).clamp(0.0, w) as u32, low(self.y * h).clamp(0.0, h) as u32, high((self.x + self.width) * w).clamp(0.0, w) as u32, high((self.y + self.height) * h).clamp(0.0, h) as u32)
    }
}

/// Burns the black bars into the pixels, then cuts. What was below a bar is gone afterwards.
fn burn(mut rgba: Vec<u8>, width: u32, height: u32, edit: &Edit) -> CommandResult<(Vec<u8>, u32, u32)> {
    if edit.black.len() > MOST_BARS {
        return Err(format!("Höchstens {MOST_BARS} schwarze Balken."));
    }
    let row = width as usize * 4;
    for bar in &edit.black {
        bar.checked()?;
        let (left, top, right, bottom) = bar.pixels(width, height, true);
        for y in top..bottom {
            let start = y as usize * row;
            for px in rgba[start + left as usize * 4..start + right.max(left) as usize * 4].as_chunks_mut::<4>().0 {
                *px = [0, 0, 0, 255];
            }
        }
    }
    let Some(crop) = edit.crop else { return Ok((rgba, width, height)) };
    crop.checked()?;
    let (left, top, right, bottom) = crop.pixels(width, height, false);
    let (w, h) = (right.saturating_sub(left), bottom.saturating_sub(top));
    if w < SMALLEST_CROP || h < SMALLEST_CROP {
        return Err("Der Ausschnitt ist zu klein.".into());
    }
    let mut cut = Vec::with_capacity(w as usize * h as usize * 4);
    for y in top..bottom {
        let start = y as usize * row + left as usize * 4;
        cut.extend_from_slice(&rgba[start..start + w as usize * 4]);
    }
    Ok((cut, w, h))
}

// ---------------------------------------------------------------------------
// Small enough, still readable
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Picture {
    bytes: Vec<u8>,
    mime: &'static str,
    ext: &'static str,
}

/// PNG while it fits (text stays exactly as it was), else a JPEG at full size, and only when
/// that is still too much a smaller picture.
fn fit(rgba: &[u8], width: u32, height: u32, limit: usize) -> CommandResult<Picture> {
    let as_png = |bytes: Vec<u8>| Picture { bytes, mime: "image/png", ext: "png" };
    let as_jpeg = |bytes: Vec<u8>| Picture { bytes, mime: "image/jpeg", ext: "jpg" };
    let quick = png_of(rgba, width, height, png::Compression::Fast)?;
    if quick.len() <= limit {
        return Ok(as_png(quick));
    }
    // Thorough packing saves a third or so: worth a try only when it can be enough.
    if quick.len() <= limit * 2 {
        let packed = png_of(rgba, width, height, png::Compression::Balanced)?;
        if packed.len() <= limit {
            return Ok(as_png(packed));
        }
    }
    let mut last = 0;
    for quality in [92, 84] {
        let packed = jpeg(rgba, width, height, quality)?;
        if packed.len() <= limit {
            return Ok(as_jpeg(packed));
        }
        last = packed.len();
    }
    let mut edge = width.max(height);
    for _ in 0..8 {
        // Half the bytes is roughly 0.7 of the edge.
        let scale = (limit as f64 / last.max(1) as f64).sqrt().clamp(0.4, 0.95) * 0.97;
        edge = (edge as f64 * scale) as u32;
        let (pixels, w, h) = capture::downscale(rgba, width, height, edge.max(1));
        let packed = jpeg(&pixels, w, h, 84)?;
        if packed.len() <= limit {
            return Ok(as_jpeg(packed));
        }
        last = packed.len();
    }
    Err("Das Bild bleibt zu groß für Discord. Schneide es kleiner zu.".into())
}

// ---------------------------------------------------------------------------
// Where it can go
// ---------------------------------------------------------------------------

/// A channel the user set up, and the way there.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// "relay:<channel id>", "chat" or "clips".
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// "#allgemein · Zocken", or how it is reached.
    pub detail: String,
    /// Through the relay: its pause between messages applies.
    pub relay: bool,
    #[serde(skip)]
    channel: String,
}

fn list_places(aliases: &[relay::Alias], chat: Option<(String, bool)>, clips: Option<String>) -> Vec<Place> {
    let mut places: Vec<Place> = aliases
        .iter()
        .filter(|a| a.kind == Kind::Text)
        .map(|a| Place { id: format!("relay:{}", a.channel_id), name: a.name.clone(), detail: format!("#{} · {}", a.channel, a.server), relay: true, channel: a.channel.clone() })
        .collect();
    if let Some((name, webhook)) = chat {
        places.push(Place { id: "chat".into(), name, detail: if webhook { "über deinen Webhook" } else { "über deinen eigenen Bot" }.into(), relay: false, channel: String::new() });
    }
    if let Some(name) = clips {
        places.push(Place { id: "clips".into(), name, detail: "wo deine Clips hingehen".into(), relay: false, channel: String::new() });
    }
    places
}

/// Every channel a picture can go to right now.
pub fn places<R: Runtime>(app: &AppHandle<R>) -> Vec<Place> {
    let aliases = if relay::configured() { relay::aliases(app) } else { Vec::new() };
    let chat = crate::discord::configured().then(|| (crate::discord::label().unwrap_or_else(|| "Dein Discord-Kanal".into()), crate::discord::as_user()));
    let clips = crate::replay::clip_webhook().map(|_| crate::replay::discord_name(app).unwrap_or_else(|| "Dein Clip-Kanal".into()));
    list_places(&aliases, chat, clips)
}

/// "Den Jungs", "die Jungs" and "#jungs" are the same people.
fn plain_name(text: &str) -> String {
    let text = text.trim().trim_start_matches('#').to_lowercase();
    ["die ", "den ", "der ", "das "].iter().find_map(|article| text.strip_prefix(article)).unwrap_or(&text).trim().to_string()
}

/// The channel the user means in a sentence ("an die Jungs"), for the assistant.
pub fn pick_place(places: &[Place], wanted: &str) -> CommandResult<Place> {
    let names = || places.iter().map(|p| format!("„{}“", p.name)).collect::<Vec<_>>().join(", ");
    if places.is_empty() {
        return Err("Es ist noch kein Discord-Kanal eingerichtet. Das geht in NOVA im Discord-Tab.".into());
    }
    let wanted = plain_name(wanted);
    if wanted.is_empty() {
        return match places {
            [only] => Ok(only.clone()),
            _ => Err(format!("In welchen Kanal? Zur Wahl stehen: {}.", names())),
        };
    }
    places
        .iter()
        .find(|p| plain_name(&p.name) == wanted)
        .or_else(|| places.iter().find(|p| !p.channel.is_empty() && plain_name(&p.channel) == wanted))
        .cloned()
        .ok_or_else(|| format!("Einen Kanal „{wanted}“ gibt es nicht. Zur Wahl stehen: {}.", names()))
}

// ---------------------------------------------------------------------------
// Sending
// ---------------------------------------------------------------------------

/// How it went. Everything but `Sent` keeps the picture, so the user can try again.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Sent {
    /// `detour`: the relay is too old for pictures, so the channel's webhook or bot took it.
    Sent { place: String, detour: bool },
    /// The relay doesn't take pictures yet.
    RelayOld { message: String },
    Cooldown { message: String },
    Failed { message: String },
}

const RELAY_OLD: &str = "Dein NOVA-Relay kennt noch keine Bilder: Es braucht einmal sein Update auf dem Server. Nachrichten und Ansagen gehen weiter wie immer.";

fn failed(message: impl Into<String>) -> Sent {
    Sent::Failed { message: message.into() }
}

/// SECURITY: never the error's own text: it can contain the webhook's address, which is a key.
fn unreachable(error: &reqwest::Error, who: &str) -> Sent {
    if error.is_timeout() {
        failed(format!("{who} hat zu lange nicht geantwortet. Schau kurz in Discord nach, ob das Bild schon da ist."))
    } else {
        failed(format!("{who} ist nicht erreichbar. Prüf deine Internetverbindung und versuch es nochmal."))
    }
}

/// The relay's answer to a picture, in the user's words.
fn read_relay(status: u16, body: &str) -> Sent {
    let answer: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let said = answer["error"].as_str().unwrap_or_default();
    match status {
        200..=299 => Sent::Sent { place: answer["channel"].as_str().unwrap_or("Discord").to_string(), detour: false },
        404 if said == NOTHING_HERE => Sent::RelayOld { message: RELAY_OLD.into() },
        404 if !said.is_empty() => failed("Diesen Kanal gibt es nicht mehr, oder dein Schlüssel darf dort nicht schreiben."),
        401 => failed("Das Relay kennt deinen Schlüssel nicht mehr. Frag den, der es betreibt, nach einem neuen."),
        403 => {
            // "The bot needs “Attach Files” in #allgemein."
            let right = said.split_once('“').and_then(|(_, rest)| rest.split_once('”')).map(|(name, _)| format!(" („{name}“)")).unwrap_or_default();
            failed(format!("Dem Bot fehlt in diesem Kanal ein Recht{right}. Wer den Server verwaltet, kann es ihm geben."))
        }
        409 => failed("In Discord hat sich der Kanal gerade geändert. Schick das Bild einfach nochmal."),
        413 => failed("Das Bild ist dem Relay zu groß. Schneide es kleiner zu."),
        // The relay's own sentence about the pause is German and says how long.
        429 if said.contains("Schutz vor Spam") => Sent::Cooldown { message: said.to_string() },
        429 => Sent::Cooldown { message: "Das waren gerade viele Nachrichten. Warte eine Minute.".into() },
        503 => failed("Der Bot ist gerade nicht mit Discord verbunden. Versuch es in einer Minute nochmal."),
        404 | 502 | 504 => failed("Dein NOVA-Relay ist gerade nicht erreichbar."),
        code => failed(format!("Das Relay hat das Bild nicht angenommen ({code}).")),
    }
}

type Headers = reqwest::header::HeaderMap;

/// How to reach the relay, read once per picture.
struct RelayDoor {
    base: String,
    key: String,
    headers: Headers,
}

impl RelayDoor {
    fn saved() -> Option<Self> {
        relay::picture_access().map(|(base, key, headers)| Self { base, key, headers })
    }

    fn post(&self, query: &[(&str, &str)]) -> Option<reqwest::RequestBuilder> {
        let mut address = url::Url::parse(&format!("{}/v1/messages/picture", self.base)).ok()?;
        if !query.is_empty() {
            address.query_pairs_mut().extend_pairs(query);
        }
        Some(crate::http::client().post(address).header(reqwest::header::AUTHORIZATION, format!("Bearer {}", self.key)).headers(self.headers.clone()))
    }

    async fn send(&self, channel_id: &str, text: &str, picture: &Picture) -> Sent {
        let mut query = vec![("channelId", channel_id)];
        if !text.is_empty() {
            query.push(("content", text));
        }
        let Some(request) = self.post(&query) else { return failed("Die Adresse deines Relays stimmt nicht.") };
        match request.header(reqwest::header::CONTENT_TYPE, picture.mime).body(picture.bytes.clone()).timeout(Duration::from_secs(120)).send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                read_relay(status, &response.text().await.unwrap_or_default())
            }
            Err(error) => unreachable(&error, "Dein NOVA-Relay"),
        }
    }

    /// Asks for a picture's address without a channel or a picture: a new relay says what is
    /// missing (400), an old one that there is nothing. Nothing is sent and no pause starts.
    /// `None`: it can't be told right now.
    async fn takes_pictures(&self) -> Option<bool> {
        let response = self.post(&[])?.header(reqwest::header::CONTENT_TYPE, "image/png").body(Vec::new()).timeout(Duration::from_secs(15)).send().await.ok()?;
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        match read_relay(status, &body) {
            Sent::RelayOld { .. } => Some(false),
            _ if status == 400 => Some(true),
            _ => None,
        }
    }
}

/// The other ways into a channel.
enum Door {
    Webhook(String),
    Bot { token: String, channel: String },
}

fn chat_door() -> Option<Door> {
    crate::discord::saved_webhook().map(Door::Webhook).or_else(|| crate::discord::saved_bot().map(|(token, channel)| Door::Bot { token, channel }))
}

fn clips_door() -> Option<Door> {
    crate::replay::clip_webhook().map(Door::Webhook)
}

fn doors() -> Vec<Door> {
    chat_door().into_iter().chain(clips_door()).collect()
}

/// Whether a door leads into this very channel. A webhook tells its channel when asked; the
/// same name alone would not do, the picture could end up with other people.
async fn leads_to(door: &Door, channel_id: &str) -> bool {
    match door {
        Door::Bot { channel, .. } => channel == channel_id,
        Door::Webhook(address) => {
            let Ok(response) = crate::http::client().get(address.trim()).timeout(Duration::from_secs(15)).send().await else { return false };
            if !response.status().is_success() {
                return false;
            }
            let text = response.text().await.unwrap_or_default();
            serde_json::from_str::<Value>(&text).is_ok_and(|hook| hook["channel_id"].as_str() == Some(channel_id))
        }
    }
}

/// The request's body for Discord itself: the message's JSON and the file.
fn multipart(boundary: &str, text: &str, username: Option<&str>, picture: &Picture) -> Vec<u8> {
    // `parse: []`: the text can't ping anyone (see discord.rs).
    let mut message = json!({ "content": text, "allowed_mentions": { "parse": [] } });
    if let Some(username) = username {
        message["username"] = json!(username);
    }
    let mut body = Vec::with_capacity(picture.bytes.len() + 1024);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{message}\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"screenshot.{}\"\r\nContent-Type: {}\r\n\r\n", picture.ext, picture.mime).as_bytes());
    body.extend_from_slice(&picture.bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Discord's answer in the user's words. `None`: it arrived.
fn read_discord(status: u16, webhook: bool) -> Option<Sent> {
    Some(match (status, webhook) {
        (200..=299, _) => return None,
        (401 | 404, true) => failed("Discord kennt diesen Webhook nicht mehr. Kopier dir in den Einstellungen des Kanals einen neuen."),
        (401, false) => failed("Discord nimmt den Token deines Bots nicht an. Hol dir im Developer Portal einen neuen."),
        (403, _) => failed("NOVA darf in diesem Kanal keine Bilder schicken. Gib der Rolle des Bots „Dateien anhängen“."),
        (404, false) => failed("Discord findet diesen Kanal nicht. Ist dein Bot noch auf dem Server?"),
        (413, _) => failed("Das Bild ist Discord zu groß. Schneide es kleiner zu."),
        (429, _) => Sent::Cooldown { message: "Discord bremst gerade. Versuch es in einer Minute nochmal.".into() },
        (code, _) => failed(format!("Discord hat das Bild nicht angenommen ({code}).")),
    })
}

/// Posts straight to Discord. `api`: Discord's address, for the own bot. `name`: the channel's.
async fn post_discord(api: &str, door: &Door, name: &str, user: Option<&str>, text: &str, picture: &Picture) -> Sent {
    let boundary = format!("nova{}", crate::storage::now_millis());
    let (request, username) = match door {
        Door::Webhook(address) => {
            let Ok(mut address) = url::Url::parse(address.trim()) else { return failed("Die gespeicherte Webhook-Adresse stimmt nicht.") };
            // Discord then answers once the message is really there.
            address.query_pairs_mut().append_pair("wait", "true");
            (crate::http::client().post(address), Some(crate::discord::sender_name(user)))
        }
        Door::Bot { token, channel } => (crate::http::client().post(format!("{api}/channels/{channel}/messages")).header(reqwest::header::AUTHORIZATION, format!("Bot {token}")), None),
    };
    let sent = request
        .header(reqwest::header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(multipart(&boundary, text, username.as_deref(), picture))
        .timeout(Duration::from_secs(120))
        .send()
        .await;
    match sent {
        Ok(response) => read_discord(response.status().as_u16(), matches!(door, Door::Webhook(_))).unwrap_or_else(|| Sent::Sent { place: name.to_string(), detour: false }),
        Err(error) => unreachable(&error, "Discord"),
    }
}

/// The relay first; when it is too old for pictures, another door into the same channel.
async fn relay_or_detour(door: &RelayDoor, channel_id: &str, others: &[Door], name: &str, user: Option<&str>, text: &str, picture: &Picture) -> Sent {
    let answer = door.send(channel_id, text, picture).await;
    if !matches!(answer, Sent::RelayOld { .. }) {
        return answer;
    }
    for other in others {
        if leads_to(other, channel_id).await {
            return match post_discord(API, other, name, user, text, picture).await {
                Sent::Sent { place, .. } => Sent::Sent { place, detour: true },
                refused => refused,
            };
        }
    }
    answer
}

async fn deliver<R: Runtime>(app: &AppHandle<R>, place: &Place, text: &str, picture: &Picture) -> Sent {
    let user = crate::agent::user_name(app);
    if let Some(channel_id) = place.id.strip_prefix("relay:") {
        if let Some(minutes) = relay::cooling(Kind::Text) {
            return Sent::Cooldown { message: pause_words(minutes) };
        }
        let Some(door) = RelayDoor::saved() else { return failed("NOVA-Relay ist nicht mehr eingerichtet.") };
        let answer = relay_or_detour(&door, channel_id, &doors(), &place.name, user.as_deref(), text, picture).await;
        if matches!(answer, Sent::Sent { detour: false, .. }) {
            relay::note_message();
        }
        return answer;
    }
    match if place.id == "chat" { chat_door() } else { clips_door() } {
        Some(door) => post_discord(API, &door, &place.name, user.as_deref(), text, picture).await,
        None => failed("Dieser Kanal ist nicht mehr eingerichtet."),
    }
}

/// "Die nächste Nachricht über NOVA-Relay geht in 12 Minuten …"
pub fn pause_words(minutes: u64) -> String {
    format!("Die nächste Nachricht über NOVA-Relay geht in {minutes} Minute{} (Schutz vor Spam: eine alle 20 Minuten).", if minutes == 1 { "" } else { "n" })
}

/// One line, without control characters.
pub fn clean_text(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect()
}

/// Sends a kept picture the way the user saw it, with their crop and black bars.
pub async fn send<R: Runtime>(app: &AppHandle<R>, id: &str, edit: Edit, place_id: &str, text: &str) -> CommandResult<Sent> {
    let place = places(app).into_iter().find(|p| p.id == place_id).ok_or("Diesen Kanal gibt es in NOVA nicht mehr.")?;
    let text = clean_text(text);
    let kept = shelf().begin(id, Instant::now())?;
    let png = kept.png.clone();
    let packed = tauri::async_runtime::spawn_blocking(move || {
        let (rgba, width, height) = unpack(&png)?;
        let (rgba, width, height) = burn(rgba, width, height, &edit)?;
        fit(&rgba, width, height, LIMIT)
    })
    .await
    .unwrap_or_else(|_| Err("Das Bild ließ sich nicht verpacken.".into()));
    let answer = match packed {
        Ok(picture) => deliver(app, &place, &text, &picture).await,
        Err(why) => failed(why),
    };
    shelf().finish(id, matches!(answer, Sent::Sent { .. }));
    Ok(answer)
}

// ---------------------------------------------------------------------------
// The assistant
// ---------------------------------------------------------------------------

/// A picture the assistant wants to send, ready to be shown in its question. Nothing is sent yet.
pub struct Ask {
    pub id: String,
    /// The place's id and the name the user gave it.
    pub place: String,
    pub name: String,
    pub text: String,
    pub title: String,
    pub detail: String,
}

/// A game only shows NOVA's questions as a line of text, so the picture waits.
const IN_A_GAME: &str = "Noch nicht gesendet: Du bist in einem Spiel, dort kann NOVA dir das Bild nicht erst zeigen. Es wartet 10 Minuten im Discord-Tab; dort kannst du es ansehen, etwas schwärzen und senden.";

/// "Schick einen Screenshot an die Jungs": finds the channel, then takes the picture. Blocking.
pub fn ask<R: Runtime>(app: &AppHandle<R>, wanted: &Wanted, channel: &str, text: &str) -> CommandResult<Ask> {
    let place = pick_place(&places(app), channel)?;
    if let Some(minutes) = relay::cooling(Kind::Text).filter(|_| place.relay) {
        return Err(relay::cooling_message(Kind::Text, minutes));
    }
    let text = clean_text(text);
    let shot = take(app, wanted)?;
    // SECURITY: nobody says yes to a picture they haven't seen.
    if crate::control::hud::playing(app) {
        hand_over(app, &shot.id);
        return Err(IN_A_GAME.into());
    }
    shelf().asked = Some(shot.id.clone());
    let detail = question_detail(&place, &shot.label, &text);
    Ok(Ask { id: shot.id, title: format!("Screenshot an {} schicken", place.name), detail, place: place.id, name: place.name, text })
}

/// What goes along comes first: the Island cuts long details off.
fn question_detail(place: &Place, label: &str, text: &str) -> String {
    let along = if text.is_empty() { String::new() } else { format!("Dazu: „{text}“ · ") };
    format!("{along}{label} · {}", place.detail)
}

/// The Discord page shows this one now, or when it opens next.
fn hand_over<R: Runtime>(app: &AppHandle<R>, id: &str) {
    shelf().show(id);
    let _ = app.emit_to(crate::desktop::MAIN_LABEL, EVENT_GIVEN, ());
}

/// The user didn't say yes. True when they took the picture to the Discord tab instead, where it
/// waits for them; otherwise it is thrown away.
pub fn declined(id: &str) -> bool {
    shelf().declined(id)
}

/// After the user's yes. A picture that didn't get through is forgotten, too: the next try takes
/// a new one and asks again.
pub async fn send_asked<R: Runtime>(app: &AppHandle<R>, id: &str, place: &str, text: &str) -> CommandResult<String> {
    let answer = send(app, id, Edit::default(), place, text).await;
    forget(id);
    match answer? {
        Sent::Sent { place, .. } => Ok(place),
        Sent::RelayOld { message } | Sent::Cooldown { message } | Sent::Failed { message } => Err(message),
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == crate::desktop::MAIN_LABEL { Ok(()) } else { Err("Das geht nur in NOVAs Fenster.".into()) }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> CommandResult<T> + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Newest {
    name: String,
    /// When it was taken (Unix ms).
    at: u64,
    thumb: Option<String>,
}

/// What the card offers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    targets: capture::Targets,
    newest: Option<Newest>,
    places: Vec<Place>,
    /// Minutes until the relay takes the next message, as far as this PC knows.
    pause: Option<u64>,
}

#[tauri::command]
pub async fn discord_shot_options<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Options> {
    only_main(&window)?;
    blocking(move || {
        let newest = crate::dock::extras::newest_shot().map(|(path, at, thumb)| Newest { name: file_label(&path), at, thumb });
        Ok(Options { targets: capture::targets(&app), newest, places: places(&app), pause: relay::cooling(Kind::Text) })
    })
    .await
}

/// Takes a picture for the page; the one it showed before goes.
#[tauri::command]
pub async fn discord_shot_take<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, wanted: Wanted) -> CommandResult<Shot> {
    only_main(&window)?;
    blocking(move || {
        let shot = take(&app, &wanted)?;
        shelf().show(&shot.id);
        Ok(shot)
    })
    .await
}

/// The picture the page was at, or the one the dock handed over; None once it is gone.
#[tauri::command]
pub async fn discord_shot_current<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Option<Shot>> {
    only_main(&window)?;
    blocking(move || {
        let picture = {
            let mut shelf = shelf();
            let id = shelf.current.clone();
            id.and_then(|id| shelf.get(&id, Instant::now()))
        };
        picture.as_ref().map(shown_again).transpose()
    })
    .await
}

#[tauri::command]
pub async fn discord_shot_drop<R: Runtime>(window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_main(&window)?;
    forget(&id);
    Ok(())
}

#[tauri::command]
pub async fn discord_shot_send<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, edit: Edit, place: String, text: String) -> CommandResult<Sent> {
    only_main(&window)?;
    send(&app, &id, edit, &place, &text).await
}

/// Whether the relay takes pictures, asked without sending anything.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayCheck {
    /// None: no relay, or it can't be told right now.
    takes_pictures: Option<bool>,
    /// The relay's channels that a saved webhook or bot reaches too (place ids).
    detours: Vec<String>,
}

#[tauri::command]
pub async fn discord_shot_check<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<RelayCheck> {
    only_main(&window)?;
    let Some(door) = RelayDoor::saved() else { return Ok(RelayCheck { takes_pictures: None, detours: Vec::new() }) };
    let takes_pictures = door.takes_pictures().await;
    let mut detours = Vec::new();
    if takes_pictures == Some(false) {
        let doors = doors();
        for place in places(&app) {
            let Some(channel_id) = place.id.strip_prefix("relay:") else { continue };
            for door in &doors {
                if leads_to(door, channel_id).await {
                    detours.push(place.id.clone());
                    break;
                }
            }
        }
    }
    Ok(RelayCheck { takes_pictures, detours })
}

/// "Schwärzen" in the assistant's question: the picture opens in the Discord tab, where things can
/// be blacked out. The question itself is answered with no right after.
#[tauri::command]
pub async fn discord_shot_edit_asked<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<()> {
    if window.label() != crate::assistant::PANEL_LABEL {
        return Err("Das geht nur aus NOVAs Frage heraus.".into());
    }
    let asked = {
        let mut shelf = shelf();
        shelf.asked.take().filter(|id| shelf.get(id, Instant::now()).is_some())
    };
    let id = asked.ok_or(GONE)?;
    crate::desktop::open_main_at(&app, "discord", "");
    hand_over(&app, &id);
    Ok(())
}

/// The dock's "An Discord": one of the screenshots it shows, opened in the Discord tab. Nothing
/// is sent from here.
#[tauri::command]
pub async fn dock_discord_shot<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let shot = blocking(move || keep_file(&crate::dock::extras::shot_file(&id)?)).await?;
    crate::desktop::open_main_at(&app, "discord", "");
    hand_over(&app, &shot.id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const CHANNEL: &str = "111111111111111111";

    fn solid(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        color.repeat((width * height) as usize)
    }

    /// Pixels nothing can pack: the worst case for a size limit.
    fn noise(width: u32, height: u32) -> Vec<u8> {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let b = state.to_le_bytes();
            out.extend_from_slice(&[b[0], b[1], b[2], 255]);
        }
        out
    }

    fn kept(id: &str, at: Instant) -> Kept {
        Kept { id: id.into(), label: "x".into(), width: 1, height: 1, png: Arc::new(Vec::new()), small: String::new(), at, sending: false }
    }

    #[test]
    fn the_question_names_the_words_the_picture_and_the_channel() {
        let place = Place { id: "chat".into(), name: "die Jungs".into(), channel: String::new(), detail: "über deinen Webhook".into(), relay: false };
        assert_eq!(question_detail(&place, "Bildschirm 1", ""), "Bildschirm 1 · über deinen Webhook");
        assert_eq!(question_detail(&place, "Bildschirm 1", "Schaut mal!"), "Dazu: „Schaut mal!“ · Bildschirm 1 · über deinen Webhook");
    }

    /// A picture the question can't show any more is not asked about (agent/mod.rs).
    #[test]
    fn a_forgotten_picture_has_nothing_to_show_and_cant_be_sent() {
        let shot = keep("x".into(), solid(8, 8, [10, 20, 30, 255]), 8, 8).unwrap();
        assert!(small_picture(&shot.id).is_some_and(|p| p.starts_with("data:image/jpeg;base64,")));
        forget(&shot.id);
        assert!(small_picture(&shot.id).is_none());
        assert!(shelf().begin(&shot.id, Instant::now()).is_err());
    }

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area { x, y, width, height }
    }

    fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        rgba[((y * width + x) * 4) as usize..][..4].try_into().unwrap()
    }

    fn picture() -> Picture {
        fit(&solid(40, 20, [10, 200, 30, 255]), 40, 20, LIMIT).unwrap()
    }

    // -- the shelf ----------------------------------------------------------

    #[test]
    fn pictures_go_after_ten_minutes_and_after_sending() {
        let start = Instant::now();
        let mut shelf = Shelf::default();
        shelf.put(kept("a", start), start);
        shelf.show("a");
        assert!(shelf.get("a", start + KEEP - Duration::from_secs(1)).is_some());
        assert!(shelf.get("a", start + KEEP).is_none());
        assert_eq!(shelf.current, None);

        shelf.put(kept("b", start), start);
        assert!(shelf.begin("b", start).is_ok());
        assert!(shelf.begin("b", start).err().unwrap().contains("schon raus"), "a second click sends nothing twice");
        shelf.finish("b", false);
        assert!(shelf.begin("b", start).is_ok(), "after a refusal it can be tried again");
        shelf.finish("b", true);
        assert_eq!(shelf.begin("b", start).err().unwrap(), GONE);
        assert!(shelf.begin("made up", start).is_err());
    }

    #[test]
    fn a_declined_picture_goes_unless_the_user_took_it_along() {
        let now = Instant::now();
        let mut shelf = Shelf { asked: Some("a".into()), ..Shelf::default() };
        shelf.put(kept("a", now), now);
        assert!(!shelf.declined("a"));
        assert!(shelf.get("a", now).is_none() && shelf.asked.is_none());
        shelf.put(kept("b", now), now);
        shelf.show("b");
        assert!(shelf.declined("b"), "it is open in the Discord tab");
        assert!(shelf.get("b", now).is_some());
    }

    #[test]
    fn only_a_few_pictures_are_kept_and_the_page_shows_one() {
        let now = Instant::now();
        let mut shelf = Shelf::default();
        for i in 0..MOST_KEPT + 2 {
            shelf.put(kept(&i.to_string(), now), now);
        }
        assert_eq!(shelf.pictures.len(), MOST_KEPT);
        assert!(shelf.get("0", now).is_none());
        shelf.show("4");
        shelf.show("4");
        assert!(shelf.get("4", now).is_some());
        shelf.show("5");
        assert!(shelf.get("4", now).is_none(), "a new one on the page: the old one goes");
        assert_eq!(shelf.current.as_deref(), Some("5"));
    }

    #[test]
    fn a_question_gets_a_small_picture_whatever_the_screen_shows() {
        let url = small_version(&noise(1600, 900), 1600, 900).unwrap();
        assert!(url.starts_with("data:image/jpeg;base64,"));
        assert!(url.len() <= SMALL_LIMIT, "{}", url.len());
    }

    // -- crop and black -----------------------------------------------------

    #[test]
    fn black_bars_cover_every_pixel_they_touch() {
        let white = solid(10, 10, [255, 255, 255, 255]);
        // 0.25 to 0.55 of ten pixels: half of pixel 2 and half of pixel 5 are touched.
        let (out, w, h) = burn(white, 10, 10, &Edit { crop: None, black: vec![area(0.25, 0.0, 0.3, 0.1)] }).unwrap();
        assert_eq!((w, h), (10, 10));
        assert_eq!(pixel(&out, w, 1, 0), [255, 255, 255, 255]);
        for x in 2..=5 {
            assert_eq!(pixel(&out, w, x, 0), [0, 0, 0, 255], "{x}");
        }
        assert_eq!(pixel(&out, w, 6, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&out, w, 3, 1), [255, 255, 255, 255]);
    }

    #[test]
    fn a_crop_shows_no_more_than_chosen_and_keeps_the_bars() {
        let white = solid(100, 50, [255, 255, 255, 255]);
        let edit = Edit { crop: Some(area(0.105, 0.1, 0.5, 0.5)), black: vec![area(0.2, 0.2, 0.1, 0.1)] };
        let (out, w, h) = burn(white, 100, 50, &edit).unwrap();
        assert_eq!((w, h), (49, 25), "pixels cut in half stay outside");
        assert_eq!(out.len(), (w * h * 4) as usize);
        // 0.2 of 100 is x 20, which is 9 after a crop that starts at 11; y 10 is 5.
        assert_eq!(pixel(&out, w, 9, 5), [0, 0, 0, 255]);
        assert_eq!(pixel(&out, w, 8, 5), [255, 255, 255, 255]);
    }

    #[test]
    fn odd_selections_are_refused_or_kept_inside() {
        let white = || solid(20, 20, [255, 255, 255, 255]);
        let black = |bar: Area| Edit { crop: None, black: vec![bar] };
        assert!(burn(white(), 20, 20, &Edit { crop: Some(area(0.5, 0.5, 0.01, 0.01)), black: vec![] }).is_err());
        assert!(burn(white(), 20, 20, &black(area(f64::NAN, 0.0, 1.0, 1.0))).is_err());
        assert!(burn(white(), 20, 20, &black(area(0.0, 0.0, -1.0, 1.0))).is_err());
        assert!(burn(white(), 20, 20, &Edit { crop: None, black: vec![area(0.0, 0.0, 0.1, 0.1); MOST_BARS + 1] }).is_err());
        // Dragged beyond the edge: everything is black, nothing breaks.
        let (out, ..) = burn(white(), 20, 20, &black(area(-3.0, -3.0, 9.0, 9.0))).unwrap();
        assert!(out.as_chunks::<4>().0.iter().all(|px| *px == [0, 0, 0, 255]));
        assert!(burn(white(), 20, 20, &black(area(7.0, 7.0, 1.0, 1.0))).is_ok());
    }

    #[test]
    fn what_was_below_a_bar_is_not_in_the_file() {
        let secret = [200, 30, 40, 255];
        let mut desktop = solid(64, 64, [255, 255, 255, 255]);
        for y in 10..20 {
            for x in 10..40 {
                desktop[(y * 64 + x) * 4..][..4].copy_from_slice(&secret);
            }
        }
        let packed = png_of(&desktop, 64, 64, png::Compression::Fast).unwrap();
        let (rgba, w, h) = unpack(&packed).unwrap();
        assert_eq!(rgba, desktop, "kept without loss");
        let (rgba, w, h) = burn(rgba, w, h, &Edit { crop: None, black: vec![area(0.1, 0.1, 0.6, 0.3)] }).unwrap();
        let (arrived, ..) = unpack(&fit(&rgba, w, h, LIMIT).unwrap().bytes).unwrap();
        assert!(!arrived.as_chunks::<4>().0.contains(&secret));
    }

    #[test]
    fn transparent_corners_get_discords_grey() {
        let mut rgba = vec![255, 0, 0, 0, 255, 0, 0, 255, 255, 255, 255, 128];
        flatten(&mut rgba);
        assert_eq!(rgba[..8], [0x31, 0x33, 0x38, 255, 255, 0, 0, 255]);
        assert_eq!(rgba[11], 255);
    }

    // -- size ---------------------------------------------------------------

    #[test]
    fn a_desktop_stays_a_png_and_a_noisy_picture_gets_smaller() {
        let plain = fit(&solid(1920, 1080, [30, 32, 40, 255]), 1920, 1080, LIMIT).unwrap();
        assert_eq!((plain.mime, plain.ext), ("image/png", "png"));
        let limit = 300_000;
        let heavy = fit(&noise(900, 600), 900, 600, limit).unwrap();
        assert_eq!((heavy.mime, heavy.ext), ("image/jpeg", "jpg"));
        assert!(heavy.bytes.len() <= limit, "{}", heavy.bytes.len());
        assert!(heavy.bytes.len() > limit / 4, "not smaller than needed: {}", heavy.bytes.len());
        assert_eq!(&heavy.bytes[..3], &[0xff, 0xd8, 0xff]);
    }

    // -- channels -----------------------------------------------------------

    fn alias(name: &str, channel: &str, kind: Kind) -> relay::Alias {
        relay::Alias { name: name.into(), channel_id: CHANNEL.into(), channel: channel.into(), server: "Zocken".into(), kind }
    }

    #[test]
    fn places_are_the_text_channels_and_the_webhooks() {
        let list = list_places(&[alias("die Jungs", "allgemein", Kind::Text), alias("Call", "Lobby", Kind::Voice)], Some(("Familie".into(), true)), Some("Clips".into()));
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), [&format!("relay:{CHANNEL}"), "chat", "clips"]);
        assert_eq!(list[0].detail, "#allgemein · Zocken");
        assert!(list[0].relay && !list[1].relay);

        assert_eq!(pick_place(&list, "den Jungs").unwrap().name, "die Jungs");
        assert_eq!(pick_place(&list, "Jungs").unwrap().name, "die Jungs");
        assert_eq!(pick_place(&list, "#allgemein").unwrap().name, "die Jungs");
        assert_eq!(pick_place(&list, "familie").unwrap().id, "chat");
        assert!(pick_place(&list, "").unwrap_err().contains("„die Jungs“, „Familie“"));
        assert!(pick_place(&list, "Oma").unwrap_err().contains("gibt es nicht"));
        assert_eq!(pick_place(&list[1..2], "").unwrap().id, "chat");
        assert!(pick_place(&[], "").unwrap_err().contains("Discord-Tab"));
    }

    #[test]
    fn the_line_with_it_is_one_line() {
        assert_eq!(clean_text("  Schaut\n mal  \u{7} "), "Schaut mal");
        assert_eq!(clean_text(&"ä".repeat(900)).chars().count(), MAX_TEXT);
        assert_eq!(clean_text(" \n "), "");
    }

    // -- sending, against a server on this PC ---------------------------------

    struct Seen {
        head: String,
        body: Vec<u8>,
    }

    /// Answers one request per entry on 127.0.0.1 and hands back what came in.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<Seen>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|(status, answer)| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                    let mut data = Vec::new();
                    let mut buffer = [0u8; 16 * 1024];
                    let (head, mut body) = loop {
                        let n = stream.read(&mut buffer).unwrap();
                        assert!(n > 0);
                        data.extend_from_slice(&buffer[..n]);
                        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                            break (String::from_utf8_lossy(&data[..end]).into_owned(), data[end + 4..].to_vec());
                        }
                    };
                    let length: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
                    while body.len() < length {
                        let n = stream.read(&mut buffer).unwrap();
                        assert!(n > 0);
                        body.extend_from_slice(&buffer[..n]);
                    }
                    write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
                    Seen { head, body }
                })
                .collect()
        });
        (address, handle)
    }

    fn run<T>(work: impl std::future::Future<Output = T>) -> T {
        tauri::async_runtime::block_on(work)
    }

    fn relay_at(base: &str) -> RelayDoor {
        let mut headers = Headers::new();
        headers.insert("x-test", "1".parse().unwrap());
        RelayDoor { base: base.into(), key: "nova_test".into(), headers }
    }

    const OLD: &str = r#"{"error":"There's nothing here."}"#;

    #[test]
    fn the_relay_gets_the_raw_picture_and_the_line() {
        let (base, seen) = server(vec![(200, r#"{"ok":true,"channel":"allgemein (Zocken)"}"#)]);
        let picture = picture();
        let sent = run(relay_at(&base).send(CHANNEL, "Schau & staune: 100 %", &picture));
        assert_eq!(sent, Sent::Sent { place: "allgemein (Zocken)".into(), detour: false });
        let seen = seen.join().unwrap();
        assert_eq!(seen[0].head.lines().next().unwrap(), "POST /v1/messages/picture?channelId=111111111111111111&content=Schau+%26+staune%3A+100+%25 HTTP/1.1");
        let head = seen[0].head.to_lowercase();
        assert!(head.contains("content-type: image/png") && head.contains("authorization: bearer nova_test") && head.contains("x-test: 1"));
        assert_eq!(seen[0].body, picture.bytes);
    }

    #[test]
    fn an_old_relay_is_noticed_without_sending() {
        let (base, seen) = server(vec![(404, OLD), (400, r#"{"error":"Pick a channel."}"#), (503, "{}")]);
        let relay = relay_at(&base);
        assert_eq!(run(relay.takes_pictures()), Some(false));
        assert_eq!(run(relay.takes_pictures()), Some(true));
        assert_eq!(run(relay.takes_pictures()), None);
        for request in seen.join().unwrap() {
            assert!(request.body.is_empty());
            assert!(request.head.starts_with("POST /v1/messages/picture HTTP"));
        }
    }

    #[test]
    fn an_old_relay_without_another_way_in_says_so() {
        let (base, _relay) = server(vec![(404, OLD)]);
        // This webhook belongs to another channel: the picture must not go there.
        let (hook, hook_seen) = server(vec![(200, r#"{"channel_id":"999999999999999999"}"#)]);
        let others = [Door::Webhook(format!("{hook}/api/webhooks/1/x")), Door::Bot { token: "t".into(), channel: "222222222222222222".into() }];
        let sent = run(relay_or_detour(&relay_at(&base), CHANNEL, &others, "die Jungs", None, "", &picture()));
        let Sent::RelayOld { message } = sent else { panic!("{sent:?}") };
        assert!(message.contains("Update"));
        assert!(hook_seen.join().unwrap()[0].head.starts_with("GET /api/webhooks/1/x "));
    }

    #[test]
    fn an_old_relay_hands_over_to_the_channels_webhook() {
        let (base, _relay) = server(vec![(404, OLD)]);
        let (hook, hook_seen) = server(vec![(200, r#"{"channel_id":"111111111111111111"}"#), (200, "{}")]);
        let others = [Door::Webhook(format!("{hook}/api/webhooks/1/x"))];
        let picture = picture();
        let sent = run(relay_or_detour(&relay_at(&base), CHANNEL, &others, "die Jungs", Some("Luca"), "@everyone hi", &picture));
        assert_eq!(sent, Sent::Sent { place: "die Jungs".into(), detour: true });
        let seen = hook_seen.join().unwrap();
        assert!(seen[1].head.starts_with("POST /api/webhooks/1/x?wait=true "));
        let body = String::from_utf8_lossy(&seen[1].body);
        assert!(body.contains(r#""parse":[]"#) && body.contains("Luca · via Nova") && body.contains("@everyone hi"));
        assert!(body.contains("filename=\"screenshot.png\"") && body.contains("Content-Type: image/png"));
        assert!(seen[1].body.windows(picture.bytes.len()).any(|w| w == picture.bytes));
    }

    #[test]
    fn an_own_bot_posts_into_its_channel() {
        let (api, seen) = server(vec![(403, "{}")]);
        let door = Door::Bot { token: "token".into(), channel: CHANNEL.into() };
        let sent = run(post_discord(&api, &door, "Familie", Some("Luca"), "", &picture()));
        assert_eq!(sent, failed("NOVA darf in diesem Kanal keine Bilder schicken. Gib der Rolle des Bots „Dateien anhängen“."));
        let seen = seen.join().unwrap();
        assert!(seen[0].head.starts_with("POST /channels/111111111111111111/messages "));
        assert!(!String::from_utf8_lossy(&seen[0].body).contains("username"), "a bot writes under its own name");
    }

    #[test]
    fn refusals_are_german_and_never_show_an_address() {
        let pause = "Die nächste Discord-Nachricht geht erst in 14 Minuten (Schutz vor Spam: eine alle 20 Minuten).";
        assert_eq!(read_relay(429, &json!({ "error": pause }).to_string()), Sent::Cooldown { message: pause.into() });
        assert!(matches!(read_relay(429, r#"{"error":"That's a lot of messages. Wait a minute."}"#), Sent::Cooldown { message } if message.contains("Warte")));
        assert!(matches!(read_relay(403, r#"{"error":"The bot needs “Attach Files” in #allgemein."}"#), Sent::Failed { message } if message.contains("„Attach Files“")));
        assert!(matches!(read_relay(404, r#"{"error":"There's no such text channel you may use."}"#), Sent::Failed { message } if message.contains("Kanal")));
        assert!(matches!(read_relay(404, "<html>"), Sent::Failed { message } if message.contains("nicht erreichbar")));
        assert!(matches!(read_relay(401, "{}"), Sent::Failed { message } if message.contains("Schlüssel")));
        assert_eq!(pause_words(1), "Die nächste Nachricht über NOVA-Relay geht in 1 Minute (Schutz vor Spam: eine alle 20 Minuten).");

        // Nobody listens there: the sentence must not give the webhook away.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let door = Door::Webhook(format!("http://{closed}/api/webhooks/1/geheim"));
        let Sent::Failed { message } = run(post_discord(API, &door, "x", None, "", &picture())) else { panic!() };
        assert!(message.contains("nicht erreichbar") && !message.contains("geheim"));
    }

    #[test]
    fn what_the_page_sends_and_gets() {
        assert_eq!(serde_json::from_value::<Wanted>(json!({ "kind": "screen", "index": 1 })).unwrap(), Wanted::Screen { index: 1 });
        assert_eq!(serde_json::from_value::<Wanted>(json!({ "kind": "newest" })).unwrap(), Wanted::Newest);
        assert!(serde_json::from_value::<Wanted>(json!({ "kind": "file", "path": "C:/x" })).is_err());
        let edit: Edit = serde_json::from_value(json!({ "crop": null, "black": [{ "x": 0.1, "y": 0.2, "width": 0.3, "height": 0.4 }] })).unwrap();
        assert_eq!(edit.black, vec![area(0.1, 0.2, 0.3, 0.4)]);
        assert_eq!(serde_json::to_value(Sent::RelayOld { message: "m".into() }).unwrap(), json!({ "state": "relayOld", "message": "m" }));
        assert_eq!(serde_json::to_value(Sent::Sent { place: "p".into(), detour: true }).unwrap(), json!({ "state": "sent", "place": "p", "detour": true }));
    }
}
