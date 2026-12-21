//! The clipboard history of the dock's "Zwischenablage" widget: texts and pictures copied while
//! the widget is in the dock, newest first, at most 30. In memory only (gone when NOVA ends or the
//! widget leaves the dock) – except pinned texts, which NOVA's database keeps over a restart when
//! the user switches "Angeheftete behalten" on in the card (off by default, texts only).
//! What a password manager marks as not for a history or monitoring (Windows' own conventions)
//! is left out, texts and pictures alike.
//!
//! A picture is kept twice: a small PNG for the list, and the whole picture (as Windows gave it,
//! a DIB) only up to a sane size, so "use" can put it back. Over the budget the oldest pictures
//! keep only their small one.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::storage::Database;

/// One copied text or picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: u64,
    /// The text (empty for a picture).
    pub text: String,
    /// When it was copied (ms since 1970).
    pub at: u64,
    pub pinned: bool,
    /// Longer than kept: only its start is here.
    pub cut: bool,
    /// A picture: its small version and size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ClipImage>,
}

/// What the list shows of a picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipImage {
    /// A small PNG of it (a data URL).
    pub thumb: String,
    pub width: u32,
    pub height: u32,
    /// The whole picture is still here: it can go back onto the clipboard.
    pub full: bool,
}

/// The history, and whether pinned texts outlive NOVA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clips {
    pub clips: Vec<Clip>,
    pub keep: bool,
}

/// What is on the clipboard now.
pub enum Content {
    Text(String),
    /// A DIB (`CF_DIB` or `CF_DIBV5`) as Windows gave it.
    Picture { format: u32, bytes: Vec<u8> },
}

pub const CF_DIB: u32 = 8;
pub const CF_DIBV5: u32 = 17;

const MOST: usize = 30;
const LONGEST: usize = 4000;
/// Pictures in the history at most.
const MOST_PICTURES: usize = 10;
/// The whole picture is kept up to this size (a 4K screenshot fits)…
const PICTURE_MOST: usize = 36 << 20;
/// …and all of them together up to this; beyond, the oldest keep only their small version.
const PICTURES_MOST: usize = 64 << 20;
/// Bigger than this is not even read.
const PICTURE_READ_MOST: usize = 160 << 20;
/// The small version fits in this (twice what the list draws).
const THUMB_W: u32 = 120;
const THUMB_H: u32 = 80;
/// Where pinned texts are kept when the user wants them kept.
const KEPT_KEY: &str = "nova.dock.clipboard.pinned";

/// A whole picture, by the id of its clip.
struct Picture {
    id: u64,
    format: u32,
    bytes: Arc<Vec<u8>>,
}

struct Store {
    clips: Vec<Clip>,
    pictures: Vec<Picture>,
    keep: bool,
}

static STORE: Mutex<Store> = Mutex::new(Store { clips: Vec::new(), pictures: Vec::new(), keep: false });
static NEXT: AtomicU64 = AtomicU64::new(1);
static SEEN: AtomicU32 = AtomicU32::new(0);
/// What was kept from before has been read (once per time the widget is in the dock).
static RESTORED: AtomicBool = AtomicBool::new(false);
/// The widget left the dock: what was kept goes from the database too.
static DROP_KEPT: AtomicBool = AtomicBool::new(false);

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|p| p.into_inner())
}

fn sorted(mut all: Vec<Clip>) -> Vec<Clip> {
    // Pinned ones first, each part newest first.
    all.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.at.cmp(&a.at)));
    all
}

#[cfg(test)]
fn list() -> Vec<Clip> {
    sorted(store().clips.clone())
}

/// The history as the card shows it.
pub fn state() -> Clips {
    let store = store();
    Clips { clips: sorted(store.clips.clone()), keep: store.keep }
}

/// Over the limits: the oldest unpinned ones go (pictures first beyond their own limit), and the
/// oldest pictures keep only their small version beyond the memory budget.
fn trim(store: &mut Store) {
    let pictures = |s: &Store| s.clips.iter().filter(|c| c.image.is_some()).count();
    while store.clips.len() > MOST || pictures(store) > MOST_PICTURES {
        let only_pictures = store.clips.len() <= MOST;
        match store.clips.iter().rposition(|c| !c.pinned && (!only_pictures || c.image.is_some())) {
            Some(i) => {
                let gone = store.clips.remove(i);
                store.pictures.retain(|p| p.id != gone.id);
            }
            None => break,
        }
    }
    loop {
        let total: usize = store.pictures.iter().map(|p| p.bytes.len()).sum();
        if total <= PICTURES_MOST {
            break;
        }
        // The oldest whole picture (by its clip's time) lets go of it.
        let Some(oldest) = store.pictures.iter().map(|p| p.id).min_by_key(|id| store.clips.iter().find(|c| c.id == *id).map(|c| c.at).unwrap_or(0)) else { break };
        store.pictures.retain(|p| p.id != oldest);
        if let Some(image) = store.clips.iter_mut().find(|c| c.id == oldest).and_then(|c| c.image.as_mut()) {
            image.full = false;
        }
    }
}

/// A copied text, newest first; the same text again moves to the top. Over the limit the oldest
/// unpinned one goes. False for an empty text.
pub fn add(text: &str, now: u64) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let cut = text.chars().count() > LONGEST;
    let text: String = if cut { text.chars().take(LONGEST).collect() } else { text.to_string() };
    let mut store = store();
    if let Some(i) = store.clips.iter().position(|c| c.image.is_none() && c.text == text) {
        let mut clip = store.clips.remove(i);
        clip.at = now;
        store.clips.insert(0, clip);
        return true;
    }
    store.clips.insert(0, Clip { id: NEXT.fetch_add(1, Ordering::Relaxed), text, at: now, pinned: false, cut, image: None });
    trim(&mut store);
    true
}

/// A copied picture (a DIB): its small version for the list, the whole one if it isn't too big.
/// The same picture again moves to the top. False for what isn't a picture we can read.
pub fn add_picture(format: u32, bytes: Vec<u8>, now: u64) -> bool {
    if format != CF_DIB && format != CF_DIBV5 {
        return false;
    }
    let Some(dib) = parse_dib(&bytes) else { return false };
    let (width, height, length) = (dib.width as u32, dib.height as u32, dib.length);
    let Some(thumb) = thumbnail(&dib, THUMB_W, THUMB_H).and_then(|(w, h, rgba)| encode_png(w, h, &rgba)) else { return false };
    let thumb = format!("data:image/png;base64,{}", base64_of(&thumb));
    // Only the picture itself is kept (a clipboard block can be far bigger), and with it the colour
    // profile a V5 header points to after the pixels.
    let mut keep = length;
    if bytes.len() >= 124 && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) >= 124 {
        let data = u32::from_le_bytes([bytes[112], bytes[113], bytes[114], bytes[115]]) as usize;
        let size = u32::from_le_bytes([bytes[116], bytes[117], bytes[118], bytes[119]]) as usize;
        if size > 0 {
            if let Some(end) = data.checked_add(size).filter(|end| *end <= bytes.len()) {
                keep = keep.max(end);
            }
        }
    }
    let mut bytes = bytes;
    bytes.truncate(keep);
    bytes.shrink_to_fit();
    let mut store = store();
    // The same picture: the same size and the same pixels (or, where only the small one is
    // left, the same small one).
    let same = store.clips.iter().position(|c| {
        c.image.as_ref().is_some_and(|image| {
            image.width == width
                && image.height == height
                && match store.pictures.iter().find(|p| p.id == c.id) {
                    Some(picture) => picture.bytes.as_slice() == bytes.as_slice(),
                    None => image.thumb == thumb,
                }
        })
    });
    if let Some(i) = same {
        let mut clip = store.clips.remove(i);
        clip.at = now;
        store.clips.insert(0, clip);
        return true;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let full = bytes.len() <= PICTURE_MOST;
    if full {
        store.pictures.push(Picture { id, format, bytes: Arc::new(bytes) });
    }
    store.clips.insert(0, Clip { id, text: String::new(), at: now, pinned: false, cut: false, image: Some(ClipImage { thumb, width, height, full }) });
    trim(&mut store);
    true
}

pub fn text_of(id: u64) -> Option<String> {
    store().clips.iter().find(|c| c.id == id && c.image.is_none()).map(|c| c.text.clone())
}

pub fn is_picture(id: u64) -> bool {
    store().clips.iter().any(|c| c.id == id && c.image.is_some())
}

/// The whole picture of a clip (its format and bytes), while it is kept.
pub fn picture_of(id: u64) -> Option<(u32, Arc<Vec<u8>>)> {
    store().pictures.iter().find(|p| p.id == id).map(|p| (p.format, Arc::clone(&p.bytes)))
}

/// A clip used again: to the top.
pub fn to_top(id: u64, now: u64) {
    let mut store = store();
    if let Some(i) = store.clips.iter().position(|c| c.id == id) {
        let mut clip = store.clips.remove(i);
        clip.at = now;
        store.clips.insert(0, clip);
    }
}

pub fn pin(id: u64, pinned: bool) {
    if let Some(clip) = store().clips.iter_mut().find(|c| c.id == id) {
        clip.pinned = pinned;
    }
}

pub fn remove(id: u64) {
    let mut store = store();
    store.clips.retain(|c| c.id != id);
    store.pictures.retain(|p| p.id != id);
}

/// Everything but the pinned ones.
pub fn clear() {
    let mut store = store();
    store.clips.retain(|c| c.pinned);
    let left: Vec<u64> = store.clips.iter().map(|c| c.id).collect();
    store.pictures.retain(|p| left.contains(&p.id));
}

/// Everything (the widget left the dock): what was kept in the database goes, too.
pub fn forget() {
    let mut store = store();
    store.clips.clear();
    store.pictures.clear();
    store.keep = false;
    SEEN.store(0, Ordering::SeqCst);
    RESTORED.store(false, Ordering::SeqCst);
    DROP_KEPT.store(true, Ordering::SeqCst);
}

/// "Angeheftete behalten": pinned texts outlive NOVA (or not).
pub fn set_keep(on: bool) {
    store().keep = on;
}

/// A pinned text as the database keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    text: String,
    at: u64,
}

/// What the database keeps: the pinned texts (never pictures), or None when nothing is to be kept.
fn kept_json() -> Option<String> {
    let store = store();
    if !store.keep {
        return None;
    }
    let kept: Vec<Kept> = store.clips.iter().filter(|c| c.pinned && c.image.is_none()).take(MOST).map(|c| Kept { text: c.text.clone(), at: c.at }).collect();
    serde_json::to_string(&kept).ok()
}

/// What was kept, back in the history (pinned) – and keeping stays on.
fn restore_from(json: &str) {
    let Ok(mut kept) = serde_json::from_str::<Vec<Kept>>(json) else { return };
    kept.sort_by_key(|k| k.at);
    let mut store = store();
    store.keep = true;
    for k in kept.into_iter().take(MOST) {
        if k.text.trim().is_empty() {
            continue;
        }
        let text: String = k.text.chars().take(LONGEST).collect();
        if let Some(clip) = store.clips.iter_mut().find(|c| c.image.is_none() && c.text == text) {
            clip.pinned = true;
            continue;
        }
        store.clips.insert(0, Clip { id: NEXT.fetch_add(1, Ordering::Relaxed), text, at: k.at, pinned: true, cut: false, image: None });
    }
    trim(&mut store);
}

/// Once while the widget is in the dock: what the database kept, back in the history.
pub fn restore<R: Runtime>(app: &AppHandle<R>) {
    if RESTORED.swap(true, Ordering::SeqCst) {
        return;
    }
    DROP_KEPT.store(false, Ordering::SeqCst);
    let Some(db) = app.try_state::<Database>() else { return };
    if let Ok(Some(json)) = db.with(|conn| crate::storage::kv_get(conn, KEPT_KEY)) {
        restore_from(&json);
    }
}

/// The pinned texts into the database while keeping is on; else nothing is kept there.
pub fn save<R: Runtime>(app: &AppHandle<R>) {
    let Some(db) = app.try_state::<Database>() else { return };
    let _ = match kept_json() {
        Some(json) => db.with(|conn| crate::storage::kv_set(conn, KEPT_KEY, &json)),
        None => db.with(|conn| crate::storage::kv_delete(conn, KEPT_KEY)),
    };
}

/// The widget left the dock: what was kept goes from the database (once).
pub fn drop_kept<R: Runtime>(app: &AppHandle<R>) {
    if !DROP_KEPT.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Some(db) = app.try_state::<Database>() {
        let _ = db.with(|conn| crate::storage::kv_delete(conn, KEPT_KEY));
    }
}

// ---------------------------------------------------------------------------
// Pictures: a DIB read, made small, as a PNG
// ---------------------------------------------------------------------------

/// A DIB's header and where its pixels are.
struct Dib<'a> {
    width: usize,
    height: usize,
    top_down: bool,
    bits: u16,
    /// Red, green, blue and alpha (0: none) for 16 and 32 bits.
    masks: [u32; 4],
    palette: &'a [u8],
    pixels: &'a [u8],
    stride: usize,
    /// Header, masks, palette and pixels: the DIB's own length.
    length: usize,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Reads a DIB (BITMAPINFOHEADER up to BITMAPV5HEADER): 32, 24 and 16 bits, plain or with
/// bit masks, and 8 bits with a palette. None for anything else (compressed, broken, huge).
fn parse_dib(dib: &[u8]) -> Option<Dib<'_>> {
    const BI_RGB: u32 = 0;
    const BI_BITFIELDS: u32 = 3;
    const BI_ALPHABITFIELDS: u32 = 6;
    let size = u32_at(dib, 0)? as usize;
    if !(40..=124).contains(&size) || dib.len() < size {
        return None;
    }
    let width = u32_at(dib, 4)? as i32;
    let height = u32_at(dib, 8)? as i32;
    let bits = u16_at(dib, 14)?;
    let compression = u32_at(dib, 16)?;
    let colors = u32_at(dib, 32)? as usize;
    if width <= 0 || height == 0 || width > 20_000 || height.unsigned_abs() > 20_000 {
        return None;
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let mut offset = size;
    let masks = match (compression, bits) {
        (BI_RGB, 32) => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000],
        (BI_RGB, 24) => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0],
        (BI_RGB, 16) => [0x7c00, 0x03e0, 0x001f, 0],
        (BI_RGB, 8) => [0; 4],
        (BI_BITFIELDS | BI_ALPHABITFIELDS, 16 | 32) => {
            // In a V4/V5 header the masks are part of it; after a plain one they follow it.
            let at = if size >= 52 { 40 } else { size };
            let masks = [u32_at(dib, at)?, u32_at(dib, at + 4)?, u32_at(dib, at + 8)?, if size >= 56 || compression == BI_ALPHABITFIELDS { u32_at(dib, at + 12)? } else { 0 }];
            if size < 52 {
                offset += if compression == BI_ALPHABITFIELDS { 16 } else { 12 };
            }
            masks
        }
        _ => return None,
    };
    let mut palette: &[u8] = &[];
    if bits == 8 {
        let entries = if colors == 0 { 256 } else { colors.min(256) };
        palette = dib.get(offset..offset + entries * 4)?;
        offset += entries * 4;
    }
    let stride = (w * bits as usize).div_ceil(32) * 4;
    let length = offset.checked_add(stride.checked_mul(h)?)?;
    let pixels = dib.get(offset..length)?;
    Some(Dib { width: w, height: h, top_down: height < 0, bits, masks, palette, pixels, stride, length })
}

/// A channel out of a pixel by its mask, as 0–255.
fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let width = (mask >> shift).count_ones();
    let v = (value & mask) >> shift;
    if width >= 8 {
        (v >> (width - 8)) as u8
    } else {
        ((v * 255) / ((1 << width) - 1)) as u8
    }
}

/// The pixel at (x, y), counted from the top left, as RGBA.
fn pixel(dib: &Dib, x: usize, y: usize) -> [u8; 4] {
    let row = if dib.top_down { y } else { dib.height - 1 - y };
    let line = &dib.pixels[row * dib.stride..];
    match dib.bits {
        32 | 16 => {
            let value = if dib.bits == 32 { u32::from_le_bytes([line[x * 4], line[x * 4 + 1], line[x * 4 + 2], line[x * 4 + 3]]) } else { u16::from_le_bytes([line[x * 2], line[x * 2 + 1]]) as u32 };
            let [r, g, b, a] = dib.masks;
            [channel(value, r), channel(value, g), channel(value, b), channel(value, a)]
        }
        24 => [line[x * 3 + 2], line[x * 3 + 1], line[x * 3], 0],
        _ => {
            let at = line[x] as usize * 4;
            match dib.palette.get(at..at + 3) {
                Some(c) => [c[2], c[1], c[0], 0],
                None => [0, 0, 0, 0],
            }
        }
    }
}

/// The picture made small to fit `max_w`×`max_h` (never larger than it is), as RGBA: each small
/// pixel the mean of a few of the big ones it covers. A picture whose alpha is 0 everywhere has
/// none (most DIBs leave that byte empty).
fn thumbnail(dib: &Dib, max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let scale = (max_w as f64 / dib.width as f64).min(max_h as f64 / dib.height as f64).min(1.0);
    let tw = ((dib.width as f64 * scale).round() as usize).max(1);
    let th = ((dib.height as f64 * scale).round() as usize).max(1);
    let mut out = Vec::with_capacity(tw * th * 4);
    let mut any_alpha = false;
    for ty in 0..th {
        let y0 = ty * dib.height / th;
        let y1 = ((ty + 1) * dib.height / th).max(y0 + 1).min(dib.height);
        let sy = ((y1 - y0) / 4).max(1);
        for tx in 0..tw {
            let x0 = tx * dib.width / tw;
            let x1 = ((tx + 1) * dib.width / tw).max(x0 + 1).min(dib.width);
            let sx = ((x1 - x0) / 4).max(1);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in (y0..y1).step_by(sy) {
                for x in (x0..x1).step_by(sx) {
                    let p = pixel(dib, x, y);
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v as u32;
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            let px = sum.map(|s| ((s + n / 2) / n) as u8);
            any_alpha |= px[3] != 0;
            out.extend_from_slice(&px);
        }
    }
    if !any_alpha {
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Some((tw as u32, th as u32, out))
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

// ---------------------------------------------------------------------------
// Windows' clipboard
// ---------------------------------------------------------------------------

/// Whether the clipboard changed since the last look (a counter: cheap enough to ask often).
#[cfg(windows)]
pub fn changed() -> bool {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    // SAFETY: a plain query.
    let now = unsafe { GetClipboardSequenceNumber() };
    SEEN.swap(now, Ordering::SeqCst) != now
}

#[cfg(not(windows))]
pub fn changed() -> bool {
    false
}

/// What the dock itself just put on the clipboard is not news.
#[cfg(windows)]
pub fn mark_seen() {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    // SAFETY: a plain query.
    SEEN.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
}

#[cfg(not(windows))]
pub fn mark_seen() {}

#[cfg(windows)]
fn open_clipboard() -> bool {
    use windows::Win32::System::DataExchange::OpenClipboard;
    for _ in 0..5 {
        // SAFETY: opened by no window; the caller closes it.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// The text on the clipboard now – or, without one, the picture – unless it is marked as not for
/// a history.
#[cfg(windows)]
pub fn read() -> Option<Content> {
    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, RegisterClipboardFormatW};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is opened (by no window) and closed below; clipboard memory is only
    // read while locked and within the size Windows reports for it.
    unsafe {
        let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
        if !has(CF_UNICODETEXT) && !has(CF_DIBV5) && !has(CF_DIB) {
            return None;
        }
        if !open_clipboard() {
            return None;
        }
        let marked = |format: u32| format != 0 && IsClipboardFormatAvailable(format).is_ok();
        // Password managers say "not for monitors or a history" this way.
        let hidden = marked(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))) || marked(RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"))) || {
            let format = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            marked(format)
                && GetClipboardData(format).ok().is_some_and(|data: HANDLE| {
                    let memory = HGLOBAL(data.0);
                    let value = GlobalLock(memory) as *const u32;
                    let allowed = value.is_null() || GlobalSize(memory) < 4 || *value != 0;
                    let _ = GlobalUnlock(memory);
                    !allowed
                })
        };
        let text = if hidden || !has(CF_UNICODETEXT) {
            None
        } else {
            GetClipboardData(CF_UNICODETEXT).ok().and_then(|data: HANDLE| {
                let memory = HGLOBAL(data.0);
                let start = GlobalLock(memory) as *const u16;
                if start.is_null() {
                    return None;
                }
                let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
                let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
                let text = String::from_utf16_lossy(&units[..end]);
                let _ = GlobalUnlock(memory);
                Some(text)
            })
        };
        // No text (or only blanks): the picture, if there is one (V5 first: it keeps alpha).
        let content = match text {
            Some(text) if !text.trim().is_empty() => Some(Content::Text(text)),
            _ if hidden => None,
            _ => [CF_DIBV5, CF_DIB].into_iter().filter(|f| has(*f)).find_map(|format| {
                let data: HANDLE = GetClipboardData(format).ok()?;
                let memory = HGLOBAL(data.0);
                let size = GlobalSize(memory);
                if size < 40 || size > PICTURE_READ_MOST {
                    return None;
                }
                let start = GlobalLock(memory) as *const u8;
                if start.is_null() {
                    return None;
                }
                let bytes = std::slice::from_raw_parts(start, size).to_vec();
                let _ = GlobalUnlock(memory);
                Some(Content::Picture { format, bytes })
            }),
        };
        let _ = CloseClipboard();
        content
    }
}

#[cfg(not(windows))]
pub fn read() -> Option<Content> {
    None
}

/// A kept picture back onto the clipboard, in the format it came in.
#[cfg(windows)]
pub fn write_picture(format: u32, bytes: &[u8]) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    if (format != CF_DIB && format != CF_DIBV5) || parse_dib(bytes).is_none() {
        return Err("Das ist kein Bild, das ich zurücklegen kann.".into());
    }
    if !open_clipboard() {
        return Err("Ein anderes Programm hält die Zwischenablage gerade fest.".into());
    }
    // SAFETY: the copy stays within the allocation made for it; once SetClipboardData has
    // succeeded the memory belongs to Windows, otherwise it is freed here.
    let result = unsafe {
        (|| {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
            let target = GlobalLock(memory) as *mut u8;
            if target.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err("Kein Speicher für die Zwischenablage".to_string());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            let _ = GlobalUnlock(memory);
            let _ = EmptyClipboard();
            SetClipboardData(format, Some(HANDLE(memory.0))).map(|_| ()).map_err(|e| {
                let _ = GlobalFree(Some(memory));
                e.to_string()
            })
        })()
    };
    // SAFETY: opened above.
    let _ = unsafe { CloseClipboard() };
    result.map_err(|e| format!("Das Bild ließ sich nicht kopieren: {e}"))
}

#[cfg(not(windows))]
pub fn write_picture(_: u32, _: &[u8]) -> Result<(), String> {
    Err("Das geht nur unter Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The history is one for the whole process: its tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    /// A plain 32-bit DIB, bottom-up, `w`×`h`, every pixel from `color(x, y)` (top-left origin)
    /// as BGRA.
    fn dib32(w: usize, h: usize, color: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        let mut out = vec![0u8; 40];
        out[0..4].copy_from_slice(&40u32.to_le_bytes());
        out[4..8].copy_from_slice(&(w as i32).to_le_bytes());
        out[8..12].copy_from_slice(&(h as i32).to_le_bytes());
        out[12..14].copy_from_slice(&1u16.to_le_bytes());
        out[14..16].copy_from_slice(&32u16.to_le_bytes());
        for row in (0..h).rev() {
            for x in 0..w {
                out.extend_from_slice(&color(x, row));
            }
        }
        out
    }

    #[test]
    fn keeps_the_newest_texts_once_and_the_pinned_ones() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        forget();
        assert!(add("eins", 1));
        assert!(add("zwei", 2));
        assert!(!add("   ", 3), "nothing to keep");
        assert!(add("eins", 4), "again: to the top, once");
        assert_eq!(list().iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["eins", "zwei"]);
        let zwei = list().iter().find(|c| c.text == "zwei").unwrap().id;
        pin(zwei, true);
        for n in 0..40 {
            add(&format!("text {n}"), 10 + n);
        }
        let all = list();
        assert_eq!(all.len(), MOST);
        assert_eq!(all[0].text, "zwei", "pinned ones first, and never pushed out");
        clear();
        assert_eq!(list().len(), 1);
        let long = "x".repeat(LONGEST + 10);
        add(&long, 99);
        assert!(list().iter().any(|c| c.cut && c.text.len() == LONGEST));
        forget();
        assert!(list().is_empty());
    }

    #[test]
    fn reads_dibs_of_every_common_kind_the_right_way_up() {
        // 2×2, bottom-up: red, green on top; blue, white below.
        let colors = |x: usize, y: usize| match (x, y) {
            (0, 0) => [0, 0, 255, 0],
            (1, 0) => [0, 255, 0, 0],
            (0, 1) => [255, 0, 0, 0],
            _ => [255, 255, 255, 0],
        };
        let bytes = dib32(2, 2, colors);
        let dib = parse_dib(&bytes).expect("a plain 32-bit DIB");
        assert_eq!((dib.width, dib.height, dib.length), (2, 2, 40 + 16));
        let (w, h, rgba) = thumbnail(&dib, 120, 80).unwrap();
        assert_eq!((w, h), (2, 2), "never larger than it is");
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255], "top left is red, opaque without alpha");
        assert_eq!(&rgba[4..8], &[0, 255, 0, 255]);
        assert_eq!(&rgba[8..12], &[0, 0, 255, 255]);

        // 24 bits, top-down (negative height), rows padded to four bytes.
        let mut v24 = dib32(1, 1, |_, _| [0, 0, 0, 0])[..40].to_vec();
        v24[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        v24[14..16].copy_from_slice(&24u16.to_le_bytes());
        v24.extend_from_slice(&[10, 20, 30, 0, 40, 50, 60, 0]);
        let dib = parse_dib(&v24).unwrap();
        assert_eq!(pixel(&dib, 0, 0), [30, 20, 10, 0]);
        assert_eq!(pixel(&dib, 0, 1), [60, 50, 40, 0]);

        // 16 bits 5-6-5 with masks after a plain header.
        let mut v16 = dib32(1, 1, |_, _| [0, 0, 0, 0])[..40].to_vec();
        v16[14..16].copy_from_slice(&16u16.to_le_bytes());
        v16[16..20].copy_from_slice(&3u32.to_le_bytes());
        for mask in [0xf800u32, 0x07e0, 0x001f] {
            v16.extend_from_slice(&mask.to_le_bytes());
        }
        v16.extend_from_slice(&0xf800u16.to_le_bytes());
        v16.extend_from_slice(&[0, 0]);
        assert_eq!(pixel(&parse_dib(&v16).unwrap(), 0, 0), [255, 0, 0, 0]);

        // 8 bits with a palette of two.
        let mut v8 = dib32(1, 1, |_, _| [0, 0, 0, 0])[..40].to_vec();
        v8[14..16].copy_from_slice(&8u16.to_le_bytes());
        v8[32..36].copy_from_slice(&2u32.to_le_bytes());
        v8.extend_from_slice(&[0, 0, 0, 0, 200, 100, 50, 0]);
        v8.extend_from_slice(&[1, 0, 0, 0]);
        assert_eq!(pixel(&parse_dib(&v8).unwrap(), 0, 0), [50, 100, 200, 0]);

        // Compressed, broken or cut short: not a picture.
        let mut jpeg = bytes.clone();
        jpeg[16..20].copy_from_slice(&4u32.to_le_bytes());
        assert!(parse_dib(&jpeg).is_none());
        assert!(parse_dib(&bytes[..50]).is_none());
        assert!(parse_dib(&[1, 2, 3]).is_none());
    }

    #[test]
    fn makes_big_pictures_small_and_keeps_their_alpha() {
        let bytes = dib32(300, 100, |x, _| if x < 150 { [0, 0, 255, 128] } else { [255, 0, 0, 128] });
        let dib = parse_dib(&bytes).unwrap();
        let (w, h, rgba) = thumbnail(&dib, 120, 80).unwrap();
        assert_eq!((w, h), (120, 40), "fits, the same shape");
        assert_eq!(&rgba[0..4], &[255, 0, 0, 128], "alpha kept where it is used");
        assert_eq!(&rgba[(119 * 4)..(120 * 4)], &[0, 0, 255, 128]);
    }

    #[test]
    fn keeps_pictures_with_a_small_version_once_and_puts_whole_ones_back() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        forget();
        let red = dib32(4, 3, |_, _| [0, 0, 255, 0]);
        assert!(add_picture(CF_DIB, red.clone(), 1));
        assert!(add("ein Text", 2));
        assert!(add_picture(CF_DIB, red.clone(), 3), "the same picture: to the top, once");
        assert!(!add_picture(CF_DIB, vec![1, 2, 3], 4), "not a picture");
        assert!(!add_picture(2, red.clone(), 4), "not a DIB");
        let all = list();
        assert_eq!(all.len(), 2);
        let image = all[0].image.as_ref().expect("a picture first");
        assert!(image.thumb.starts_with("data:image/png;base64,"));
        assert_eq!((image.width, image.height, image.full), (4, 3, true));
        let (format, whole) = picture_of(all[0].id).unwrap();
        assert_eq!((format, whole.as_slice()), (CF_DIB, red.as_slice()));
        assert!(is_picture(all[0].id) && text_of(all[0].id).is_none());
        // Pictures beyond their limit go (the oldest first), texts stay.
        for n in 0..(MOST_PICTURES as u8 + 2) {
            add_picture(CF_DIB, dib32(2, 2, |_, _| [n, n, n, 0]), 10 + n as u64);
        }
        let all = list();
        assert_eq!(all.iter().filter(|c| c.image.is_some()).count(), MOST_PICTURES);
        assert!(all.iter().any(|c| c.text == "ein Text"));
        remove(all[0].id);
        assert!(picture_of(all[0].id).is_none(), "its whole picture goes with it");
        clear();
        assert!(list().is_empty());
        forget();
    }

    #[test]
    fn keeps_only_small_versions_of_huge_pictures_and_within_the_budget() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        forget();
        // 3200×3000 at 32 bits is over the limit for one picture.
        let huge = dib32(3200, 3000, |_, _| [9, 9, 9, 0]);
        assert!(huge.len() > PICTURE_MOST);
        assert!(add_picture(CF_DIB, huge, 1));
        let first = list()[0].clone();
        assert!(!first.image.as_ref().unwrap().full, "only its small version");
        assert!(picture_of(first.id).is_none());
        // Three of 24 MB are over the budget: the oldest lets go of its whole picture.
        for n in 0..3u8 {
            assert!(add_picture(CF_DIB, dib32(2500, 2500, |_, _| [n, 1, 1, 0]), 10 + n as u64));
        }
        let all = list();
        let full: Vec<bool> = all.iter().filter_map(|c| c.image.as_ref().map(|i| i.full)).collect();
        assert_eq!(full, [true, true, false, false], "newest first; the oldest two only small");
        forget();
    }

    #[test]
    fn keeps_pinned_texts_only_when_asked_and_brings_them_back() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        forget();
        add("Adresse: Hauptstraße 1", 1);
        add("nur so", 2);
        add_picture(CF_DIB, dib32(2, 2, |_, _| [1, 2, 3, 0]), 3);
        for clip in list() {
            if clip.text != "nur so" {
                pin(clip.id, true);
            }
        }
        assert_eq!(kept_json(), None, "off by default: nothing for the database");
        set_keep(true);
        let json = kept_json().expect("on: the pinned texts");
        assert!(json.contains("Hauptstraße") && !json.contains("nur so") && !json.contains("base64"), "pinned texts only, never pictures: {json}");
        assert!(state().keep);
        forget();
        assert!(!state().keep && list().is_empty());
        restore_from(&json);
        let back = state();
        assert!(back.keep, "keeping stays on");
        assert_eq!(back.clips.len(), 1);
        assert!(back.clips[0].pinned && back.clips[0].text == "Adresse: Hauptstraße 1" && back.clips[0].at == 1);
        restore_from(&json);
        assert_eq!(list().len(), 1, "never twice");
        restore_from("kaputt");
        assert_eq!(list().len(), 1);
        forget();
    }
}
