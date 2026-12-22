//! The dock's own search and start panel, instead of Windows' (whose taskbar search box would
//! come up over the dock). Typed words find apps from the Start menu, files from NOVA Finder,
//! Windows' settings and NOVA's own pages. Before anything is typed, the panel shows the dock's
//! apps and the ones used most, what was opened last, and every app from A to Z. Like the shelf,
//! the page opens something only by the id this module gave it; it never names a path or a
//! program.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::apps::AppCatalog;
use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

const MOST_APPS: usize = 6;
const MOST_FILES: usize = 6;
const MOST_PLACES: usize = 4;
/// The start view's tiles: a page is three rows of six, two pages at most.
const PAGE: usize = 18;
const MOST_TILES: usize = 2 * PAGE;
/// "Empfohlen": files and apps opened last.
const MOST_RECENT: usize = 12;
const MOST_RECENT_APPS: usize = 3;
/// The size icons are asked of Windows in (px; the page draws them at 26–56 CSS px).
const ICON_PX: i32 = 64;
/// At most this many icons in one call.
pub const MOST_ICONS: usize = 60;
const MOST_ICONS_KEPT: usize = 2000;
/// The apps started from the panel (name → how often, when last).
const USED_KEY: &str = "nova.dock.find.used";
const MOST_USED_KEPT: usize = 150;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Only apps started within this time count as the ones used most …
const MOST_USED_WITHIN: i64 = 60 * DAY_MS;
/// … and within this time as opened lately.
const RECENT_WITHIN: i64 = 7 * DAY_MS;
/// The Start menu is read again when the panel opens, at most this often: apps installed or
/// removed while NOVA runs show up (NOVA reads it once otherwise).
const RESCAN_EVERY: Duration = Duration::from_secs(10 * 60);
/// The files handed out to the page, at most (the ones found last stay).
const MOST_FILES_KEPT: usize = 300;

/// Apps most PCs have (Start menu names, lower case): the start view's tiles while NOVA doesn't
/// know yet which ones are used.
const COMMON_APPS: &[&str] = &[
    "microsoft edge", "google chrome", "firefox", "file explorer", "datei-explorer", "einstellungen", "settings", "microsoft store", "fotos",
    "photos", "rechner", "calculator", "editor", "notepad", "paint", "snipping tool", "terminal", "outlook", "spotify", "discord", "steam",
];

/// One result: what it is, the id it is opened by, its name, a line about it and a symbol.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// "app" (Start menu or NOVA's own shortcut), "pin" (a dock app the Start menu doesn't
    /// have), "place" (a setting or NOVA page) or "file".
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    /// The folder of a file, what a setting is about.
    pub detail: String,
    /// A file's kind or extension ("pdf", "image" …), for its symbol.
    pub tag: String,
    /// An app's icon (PNG data URL); the start view's come with `icons`.
    pub icon: Option<String>,
    /// An app that is on the dock.
    pub pinned: bool,
    /// When it was opened last (ms since 1970): recent files and apps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    pub apps: Vec<Found>,
    pub places: Vec<Found>,
    pub files: Vec<Found>,
    /// Nothing typed yet: `files` are the ones opened last.
    pub recent: bool,
    /// Whose first result fits the words best ("app", "place", "file"); None: nothing found.
    pub best: Option<&'static str>,
}

/// The start view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    /// The name the user gave NOVA (Einstellungen), for the panel's corner.
    pub name: Option<String>,
    /// The tiles: the dock's apps, the ones used most, then ones most PCs have.
    pub pinned: Vec<Found>,
    /// Opened last: files and apps, the newest first.
    pub recent: Vec<Found>,
    /// Every app from A to Z.
    pub all: Vec<Found>,
    /// A shutdown or restart NOVA has planned.
    pub power: Option<Planned>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Planned {
    /// When it happens (ms since 1970).
    pub at: i64,
    /// "shutdown" or "restart".
    pub action: &'static str,
}

/// Windows' settings and NOVA's pages: id, name, the words they are found by, where they open
/// ("nova:<page>" in NOVA's window, "nova:<page>/<part>" for a part of it: the same parts the
/// command palette opens, see commands.ts).
const PLACES: &[(&str, &str, &str, &str)] = &[
    ("bluetooth", "Bluetooth & Geräte", "bluetooth geräte kopfhörer maus koppeln", "ms-settings:bluetooth"),
    ("wifi", "WLAN", "wlan wifi internet netzwerk", "ms-settings:network-wifi"),
    ("network", "Netzwerk & Internet", "netzwerk internet ethernet vpn proxy", "ms-settings:network"),
    ("display", "Bildschirm", "bildschirm anzeige auflösung monitor helligkeit skalierung", "ms-settings:display"),
    ("nightlight", "Nachtmodus", "nachtlicht nachtmodus blaulicht abends", "ms-settings:nightlight"),
    ("sound", "Sound", "sound ton lautstärke lautsprecher mikrofon audio", "ms-settings:sound"),
    ("notifications", "Benachrichtigungen", "benachrichtigungen mitteilungen nicht stören", "ms-settings:notifications"),
    ("power", "Energie & Akku", "energie akku strom batterie ruhezustand", "ms-settings:powersleep"),
    ("storage", "Speicher", "speicher festplatte platz aufräumen", "ms-settings:storagesense"),
    ("apps", "Installierte Apps", "apps programme deinstallieren entfernen", "ms-settings:appsfeatures"),
    ("defaultapps", "Standard-Apps", "standard apps browser öffnen mit", "ms-settings:defaultapps"),
    ("startup", "Autostart", "autostart start programme hochfahren", "ms-settings:startupapps"),
    ("personalization", "Personalisierung", "personalisierung design aussehen", "ms-settings:personalization"),
    ("background", "Hintergrundbild", "hintergrund hintergrundbild wallpaper desktop bild", "ms-settings:personalization-background"),
    ("colors", "Farben", "farben dunkel hell modus akzent", "ms-settings:colors"),
    ("mouse", "Maus", "maus zeiger touchpad", "ms-settings:mousetouchpad"),
    ("keyboard", "Tastatur & Eingabe", "tastatur eingabe tippen layout", "ms-settings:typing"),
    ("language", "Sprache & Region", "sprache region format", "ms-settings:regionlanguage"),
    ("datetime", "Datum & Uhrzeit", "datum uhrzeit zeitzone uhr", "ms-settings:dateandtime"),
    ("update", "Windows Update", "update aktualisieren updates", "ms-settings:windowsupdate"),
    ("privacy", "Datenschutz & Sicherheit", "datenschutz sicherheit berechtigungen kamera standort", "ms-settings:privacy"),
    ("printers", "Drucker & Scanner", "drucker scanner drucken", "ms-settings:printers"),
    ("accounts", "Konten", "konto konten anmeldung passwort pin", "ms-settings:accounts"),
    ("about", "Info zu diesem PC", "info pc name system version", "ms-settings:about"),
    ("gaming", "Spielen", "spielen gaming game bar aufnahme", "ms-settings:gaming-gamebar"),
    ("clipboard", "Zwischenablage", "zwischenablage kopieren verlauf", "ms-settings:clipboard"),
    ("multitasking", "Multitasking", "multitasking fenster andocken snap", "ms-settings:multitasking"),
    ("nova-design", "NOVA – Gestalten", "nova gestalten design dock island aussehen widgets", "nova:design"),
    ("nova-cleanup", "NOVA – Aufräumen", "nova aufräumen platz speicher autostart", "nova:cleanup"),
    ("nova-routines", "NOVA – Routinen", "nova routinen automatisch", "nova:routines"),
    ("nova-live", "NOVA – Live-Infos", "nova live infos wetter nachrichten", "nova:live"),
    ("nova-mail", "NOVA – Mail", "nova mail mails email e-mail post postfach gmail proton", "nova:mail"),
    ("nova-ai", "NOVA AI", "nova ai ki assistent chat fragen", "nova:ai"),
    ("nova-settings", "NOVA – Einstellungen", "nova einstellungen optionen name", "nova:settings"),
    ("nova-design-dock", "Dock gestalten", "nova dock gestalten anpassen design leiste symbole widgets customize", "nova:design/dock"),
    ("nova-design-island", "Island gestalten", "nova island gestalten anpassen design customize", "nova:design/island"),
    ("nova-design-desktop", "Desktop gestalten", "nova desktop gestalten anpassen design hintergrund widgets icons customize", "nova:design/desktop"),
    ("nova-design-taskbar", "Windows-Taskleiste anpassen", "nova windows taskleiste anpassen gestalten design leiste durchsichtig customize taskbar", "nova:design/taskbar"),
    ("nova-design-icons", "Glas-Icons", "nova glas icons glasicons symbole desktop design glass icon pack", "nova:design/icons"),
    ("nova-design-folders", "Ordner färben", "nova ordner färben ordnerfarben farbe bunt bunte desktop design color folders", "nova:design/folders"),
    ("nova-home-design", "Startseite: Design wählen", "nova startseite start design wählen aussehen home page", "nova:home/design"),
    ("nova-cleanup-duplicates", "Doppelte Dateien finden", "nova doppelte dateien finden duplikate kopien aufräumen platz duplicate files", "nova:cleanup/duplicates"),
    ("nova-cleanup-desktop", "Desktop aufräumen", "nova desktop aufräumen sortieren einsortieren ordnung tidy clean up", "nova:cleanup/desktop"),
    ("nova-cleanup-space", "Speicher ansehen", "nova speicher ansehen speicherplatz platz festplatte laufwerk storage space disk usage", "nova:cleanup/space"),
    ("nova-routines-new", "Neue Routine", "nova neue routine anlegen erstellen automatisch new automation", "nova:routines/new"),
    ("nova-discord-screenshot", "Screenshot an Discord", "nova screenshot an discord schicken senden bildschirmfoto send", "nova:discord/screenshot"),
];

/// What the last searches found, by id: only those files can be opened.
/// (id → path, the ids in the order they came: the oldest go first, never a whole search at once).
static FILES: Mutex<Option<(HashMap<String, PathBuf>, VecDeque<String>)>> = Mutex::new(None);
/// Icons made once, by the id the page knows the app by.
static ICONS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
/// When the start view had the Start menu read last.
static SCANNED_AT: Mutex<Option<Instant>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// Ranking
// ---------------------------------------------------------------------------

/// How well a name fits what was typed (0: not at all): the whole name, its start, a word's
/// start, the initials ("vsc": Visual Studio Code), anywhere.
pub fn score(name: &str, query: &str) -> u32 {
    let name = name.to_lowercase();
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return 0;
    }
    if name == query {
        return 100;
    }
    if name.starts_with(&query) {
        return 80;
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| w.starts_with(&query)) {
        return 60;
    }
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if query.chars().count() >= 2 && initials.starts_with(&query) {
        return 50;
    }
    if name.contains(&query) {
        return 40;
    }
    0
}

/// A setting or page: by its name, or every typed word among its words.
fn place_score(name: &str, words: &str, query: &str) -> u32 {
    let by_name = score(name, query);
    let typed: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let by_words = if !typed.is_empty() && typed.iter().all(|t| words.split(' ').any(|w| w.starts_with(t.as_str()))) { 45 } else { 0 };
    by_name.max(by_words)
}

/// The page of Windows' settings for a word ("Bluetooth", "Bildschirm", "Maus"): its link and name.
pub fn setting(about: &str) -> Option<(&'static str, &'static str)> {
    let about = about.trim().to_lowercase();
    if about.chars().count() < 3 {
        return None;
    }
    let windows = || PLACES.iter().filter(|(.., link)| link.starts_with("ms-settings:"));
    // What a page is about comes first in its words: the mouse can be a Bluetooth device as well.
    windows()
        .find(|(_, name, words, _)| name.to_lowercase() == about || words.split(' ').next() == Some(about.as_str()))
        .or_else(|| windows().find(|(_, _, words, _)| words.split(' ').any(|w| w == about)))
        .or_else(|| windows().find(|(_, _, words, _)| words.split(' ').any(|w| w.starts_with(&about))))
        .map(|(_, name, _, link)| (*link, *name))
}

/// Whose first result is the best match: the better of the top app and the top place (an app
/// on a tie), else the first file.
fn best_of(app: u32, place: u32, files: bool) -> Option<&'static str> {
    if app > 0 && app >= place {
        Some("app")
    } else if place > 0 {
        Some("place")
    } else if files {
        Some("file")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Apps: the catalog, the dock's pins, how they were used
// ---------------------------------------------------------------------------

/// An app NOVA can start: its id (as `AppCatalog` knows it), its name and what starts it.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: String,
    name: String,
    path: PathBuf,
}

/// Whether the start view should have the Start menu read again (`last`: when it did; the
/// first time it was read just now, by NOVA's start).
fn rescan_due(last: &mut Option<Instant>, now: Instant) -> bool {
    let due = last.is_some_and(|at| now.saturating_duration_since(at) >= RESCAN_EVERY);
    if due || last.is_none() {
        *last = Some(now);
    }
    due
}

/// Every app: the Start menu's and the ones added in NOVA, by name.
fn catalog<R: Runtime>(app: &AppHandle<R>) -> Vec<Entry> {
    let (entries, paths) = app.state::<AppCatalog>().scanned(false).unwrap_or_default();
    let mut all: Vec<Entry> = entries.into_iter().filter_map(|e| Some(Entry { path: paths.get(&e.id)?.clone(), id: e.id, name: e.name })).collect();
    if let Ok(custom) = app.state::<Database>().with(crate::storage::shortcuts::list) {
        for shortcut in custom {
            if !all.iter().any(|e| e.name.eq_ignore_ascii_case(&shortcut.name)) {
                all.push(Entry { id: shortcut.id, name: shortcut.name, path: PathBuf::from(shortcut.path) });
            }
        }
    }
    all.sort_by_key(|e| e.name.to_lowercase());
    all
}

fn app_found(entry: &Entry, pinned: bool) -> Found {
    Found { kind: "app", id: entry.id.clone(), name: entry.name.clone(), detail: "App".into(), pinned, ..Found::default() }
}

/// A shortcut's name, lower case ("…\TaskBar\Google Chrome.lnk" → "google chrome").
fn link_stem(path: &str) -> Option<String> {
    let file = path.rsplit(['\\', '/']).next()?;
    let (stem, ext) = file.rsplit_once('.')?;
    (ext.eq_ignore_ascii_case("lnk") && !stem.trim().is_empty()).then(|| stem.trim().to_lowercase())
}

/// The dock's pins as it keeps them (shortcuts, programs, `shell:AppsFolder\…`), and how a
/// Start menu app is known among them: the same file or packaged app, or a shortcut of the same
/// name (the taskbar keeps its own copies of the Start menu's shortcuts).
struct Pins {
    paths: Vec<String>,
    keys: Vec<(String, Option<String>)>,
}

impl Pins {
    fn new(paths: Vec<String>) -> Self {
        let keys = paths.iter().map(|p| (p.to_lowercase(), link_stem(p))).collect();
        Self { paths, keys }
    }

    fn now<R: Runtime>(app: &AppHandle<R>) -> Self {
        Self::new(super::pins_now(app))
    }

    /// The pin that stands for the app started by `path`.
    fn of(&self, path: &Path) -> Option<&String> {
        let text = path.to_string_lossy();
        let (lower, stem) = (text.to_lowercase(), link_stem(&text));
        self.keys.iter().position(|(pin, pin_stem)| *pin == lower || (stem.is_some() && *pin_stem == stem)).map(|i| &self.paths[i])
    }
}

fn pin_id(path: &str) -> String {
    crate::apps::stable_id("pin", path)
}

/// NOVA's own program (pinned to the dock, it opens NOVA's window instead of starting again).
fn is_nova(path: &str) -> bool {
    std::env::current_exe().is_ok_and(|me| me.to_string_lossy().eq_ignore_ascii_case(path))
}

/// A name for a pin the Start menu doesn't have: its file's, or a packaged app's own
/// ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App" → "WindowsCalculator").
fn name_of_path(path: &str) -> String {
    if let Some(aumid) = path.strip_prefix(crate::apps::PACKAGED_PREFIX) {
        let family = aumid.split(['_', '!']).next().unwrap_or(aumid);
        return family.rsplit('.').next().unwrap_or(family).to_string();
    }
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_string()
}

/// How often an app was started and when last (ms since 1970).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Use {
    count: u32,
    last: i64,
}

/// What a UserAssist value is about: a shortcut (by its name, lower case) or a packaged app.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UseKey {
    Link(String),
    Package(String),
}

fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'a'..='m' | 'A'..='M' => (c as u8 + 13) as char,
            'n'..='z' | 'N'..='Z' => (c as u8 - 13) as char,
            _ => c,
        })
        .collect()
}

/// Windows' file time (100 ns since 1601) as ms since 1970; 0 for none.
fn file_time_ms(time: u64) -> i64 {
    if time == 0 {
        0
    } else {
        ((time / 10_000) as i64 - 11_644_473_600_000).max(0)
    }
}

/// One of Windows' UserAssist values: its name in ROT13, its data with how often it was started
/// at byte 4 and when last (a FILETIME) at byte 60. Shortcuts and packaged apps only.
fn user_assist_entry(name: &str, data: &[u8]) -> Option<(UseKey, Use)> {
    let count = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
    let last = file_time_ms(u64::from_le_bytes(data.get(60..68)?.try_into().ok()?));
    if count == 0 {
        return None;
    }
    let name = rot13(name);
    let key = if let Some(stem) = link_stem(&name) {
        UseKey::Link(stem)
    } else if name.contains('!') && !name.contains(['\\', '/', ':']) {
        UseKey::Package(name)
    } else {
        return None;
    };
    Some((key, Use { count, last }))
}

/// Windows' own count of what was started (UserAssist, what Start's "most used" comes from):
/// read here, nothing leaves the PC. Empty when the user turned that tracking off.
#[cfg(windows)]
fn windows_usage() -> Vec<(UseKey, Use)> {
    use windows::core::{w, PWSTR};
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    let keys = [
        // Programs and packaged apps …
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count"),
        // … and shortcuts (Start menu, taskbar).
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}\\Count"),
    ];
    let mut found = Vec::new();
    for path in keys {
        let mut key = HKEY::default();
        // SAFETY: valid strings, out pointers and buffer sizes; the opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_READ, &mut key) != ERROR_SUCCESS {
                continue;
            }
            for index in 0..5000 {
                let mut name = [0u16; 512];
                let mut name_len = name.len() as u32;
                let mut data = [0u8; 128];
                let mut data_len = data.len() as u32;
                let result = RegEnumValueW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut name_len, None, None, Some(data.as_mut_ptr()), Some(&mut data_len));
                if result == ERROR_NO_MORE_ITEMS {
                    break;
                }
                if result != ERROR_SUCCESS {
                    continue;
                }
                let text = String::from_utf16_lossy(&name[..(name_len as usize).min(name.len())]);
                if let Some(entry) = user_assist_entry(&text, &data[..(data_len as usize).min(data.len())]) {
                    found.push(entry);
                }
            }
            let _ = RegCloseKey(key);
        }
    }
    found
}

#[cfg(not(windows))]
fn windows_usage() -> Vec<(UseKey, Use)> {
    Vec::new()
}

fn own_usage<R: Runtime>(app: &AppHandle<R>) -> HashMap<String, Use> {
    let raw = app.state::<Database>().with(|c| crate::storage::kv_get(c, USED_KEY)).ok().flatten();
    raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

/// The newest `MOST_USED_KEPT` of them.
fn kept(used: HashMap<String, Use>) -> HashMap<String, Use> {
    if used.len() <= MOST_USED_KEPT {
        return used;
    }
    let mut all: Vec<(String, Use)> = used.into_iter().collect();
    all.sort_by_key(|(_, u)| Reverse(u.last));
    all.truncate(MOST_USED_KEPT);
    all.into_iter().collect()
}

/// An app was started from the panel: it counts towards the ones used most.
fn note_use<R: Runtime>(app: &AppHandle<R>, name: &str) {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return;
    }
    let mut used = own_usage(app);
    let entry = used.entry(name).or_default();
    entry.count = entry.count.saturating_add(1);
    entry.last = crate::storage::now_millis();
    if let Ok(json) = serde_json::to_string(&kept(used)) {
        let _ = app.state::<Database>().with(|c| crate::storage::kv_set(c, USED_KEY, &json));
    }
}

/// How the apps were used, by name (lower case): Windows' count, and the starts from this panel
/// (thrice: chosen here on purpose).
fn usage(catalog: &[Entry], windows: Vec<(UseKey, Use)>, own: HashMap<String, Use>) -> HashMap<String, Use> {
    let mut usage: HashMap<String, Use> = HashMap::new();
    let mut add = |name: String, used: Use| {
        let entry = usage.entry(name).or_default();
        entry.count = entry.count.saturating_add(used.count);
        entry.last = entry.last.max(used.last);
    };
    for (key, used) in windows {
        let name = match key {
            UseKey::Link(stem) => stem,
            UseKey::Package(aumid) => {
                let id = crate::apps::stable_id("pkg", &aumid);
                match catalog.iter().find(|e| e.id == id) {
                    Some(entry) => entry.name.to_lowercase(),
                    None => continue,
                }
            }
        };
        add(name, used);
    }
    for (name, used) in own {
        add(name, Use { count: used.count.saturating_mul(3), last: used.last });
    }
    usage
}

/// The apps used most lately, the most used first.
fn most_used<'a>(catalog: &'a [Entry], usage: &HashMap<String, Use>, now: i64) -> Vec<&'a Entry> {
    let mut used: Vec<(&Entry, Use)> = catalog.iter().filter_map(|e| Some((e, *usage.get(&e.name.to_lowercase())?))).filter(|(_, u)| u.count > 0 && now - u.last < MOST_USED_WITHIN).collect();
    used.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(b.1.last.cmp(&a.1.last)));
    used.into_iter().map(|(e, _)| e).collect()
}

/// The apps started lately, the newest first, with when.
fn recent_apps<'a>(catalog: &'a [Entry], usage: &HashMap<String, Use>, now: i64) -> Vec<(&'a Entry, i64)> {
    let mut recent: Vec<(&Entry, i64)> = catalog.iter().filter_map(|e| Some((e, usage.get(&e.name.to_lowercase())?.last))).filter(|(_, last)| *last > 0 && now - last < RECENT_WITHIN).collect();
    recent.sort_by_key(|(_, last)| Reverse(*last));
    recent
}

/// The start view's tiles: the dock's apps (as the Start menu has them where it does), then the
/// ones used most, then ones most PCs have, until the first page is full (a second one when
/// the dock has many).
fn tiles(catalog: &[Entry], pins: &Pins, views: &[super::DockAppView], usage: &HashMap<String, Use>, now: i64) -> Vec<Found> {
    let mut tiles: Vec<Found> = Vec::new();
    let known = |tiles: &[Found], id: &str, name: &str| tiles.iter().any(|t| t.id == id || t.name.eq_ignore_ascii_case(name));
    for path in &pins.paths {
        let one = Pins::new(vec![path.clone()]);
        let tile = match catalog.iter().find(|e| one.of(&e.path).is_some()) {
            Some(entry) => app_found(entry, true),
            None => {
                let id = pin_id(path);
                let name = if is_nova(path) { "NOVA".to_string() } else { views.iter().find(|v| v.id == id).map(|v| v.name.clone()).unwrap_or_else(|| name_of_path(path)) };
                Found { kind: "pin", id, name, detail: "App".into(), pinned: true, ..Found::default() }
            }
        };
        if !known(&tiles, &tile.id, &tile.name) {
            tiles.push(tile);
        }
    }
    let wanted = if tiles.len() + 6 > PAGE { (tiles.len() + 6).min(MOST_TILES) } else { PAGE };
    for entry in most_used(catalog, usage, now) {
        if tiles.len() >= wanted {
            break;
        }
        if !known(&tiles, &entry.id, &entry.name) {
            tiles.push(app_found(entry, pins.of(&entry.path).is_some()));
        }
    }
    for name in COMMON_APPS {
        if tiles.len() >= PAGE {
            break;
        }
        if let Some(entry) = catalog.iter().find(|e| e.name.to_lowercase() == *name) {
            if !known(&tiles, &entry.id, &entry.name) {
                tiles.push(app_found(entry, pins.of(&entry.path).is_some()));
            }
        }
    }
    tiles.truncate(MOST_TILES);
    tiles
}

// ---------------------------------------------------------------------------
// Shortcuts, icons, recent files
// ---------------------------------------------------------------------------

/// What a shortcut starts and its own icon file (COM must be initialized).
#[cfg(windows)]
fn link_parts(link: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    let file_in = |buffer: &[u16]| {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        // A network share may hang when it is gone: never asked.
        (len > 0 && !path.to_string_lossy().starts_with("\\\\") && path.is_file()).then_some(path)
    };
    // SAFETY: COM is initialized by the caller; every buffer is passed with its size.
    unsafe {
        let Ok(shell_link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return (None, None) };
        let Ok(file) = shell_link.cast::<IPersistFile>() else { return (None, None) };
        if file.Load(&HSTRING::from(link.as_os_str()), STGM_READ).is_err() {
            return (None, None);
        }
        let mut target = [0u16; 1024];
        let target = shell_link.GetPath(&mut target, std::ptr::null_mut(), 0).ok().and_then(|_| file_in(&target));
        let mut icon = [0u16; 1024];
        let mut index = 0i32;
        let icon = (shell_link.GetIconLocation(&mut icon, &mut index).is_ok() && index == 0).then(|| file_in(&icon)).flatten();
        (target, icon)
    }
}

#[cfg(not(windows))]
fn link_parts(_link: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    (None, None)
}

/// An internet shortcut's own icon file ("IconFile=" in it; Steam's games have one).
fn url_icon(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 16 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let file = PathBuf::from(text.lines().find_map(|line| line.trim().strip_prefix("IconFile="))?.trim());
    (file.is_absolute() && !file.to_string_lossy().starts_with("\\\\") && file.is_file()).then_some(file)
}

/// An app's icon: a shortcut's own icon file or what it starts (asking for the shortcut itself
/// would paint Windows' arrow onto it), else the thing itself.
#[cfg(windows)]
fn icon_for(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    let source = if link_stem(&text).is_some() {
        let (target, own) = link_parts(path);
        own.or(target)
    } else if text.to_lowercase().ends_with(".url") {
        url_icon(path)
    } else {
        None
    };
    source.and_then(|s| crate::shell::icon_data_url(&s, ICON_PX).ok()).or_else(|| crate::shell::icon_data_url(path, ICON_PX).ok())
}

#[cfg(not(windows))]
fn icon_for(_path: &Path) -> Option<String> {
    None
}

/// An app's icon, made once.
fn icon_cached(id: &str, path: &Path) -> Option<String> {
    if let Some(known) = ICONS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(id) {
        return known.clone();
    }
    #[cfg(windows)]
    let icon = crate::shell::with_com(true, || Ok(icon_for(path))).ok().flatten();
    #[cfg(not(windows))]
    let icon = icon_for(path);
    let mut icons = ICONS.lock().unwrap_or_else(|p| p.into_inner());
    let icons = icons.get_or_insert_with(HashMap::new);
    if icons.len() > MOST_ICONS_KEPT {
        icons.clear();
    }
    icons.insert(id.to_string(), icon.clone());
    icon
}

/// The files opened last (Windows' list of recent items), each as what its shortcut points to,
/// with when.
fn recent_files(most: usize) -> Vec<(PathBuf, i64)> {
    let links = crate::files::recent_items(most * 3);
    let resolve = move || {
        let mut seen = HashSet::new();
        links
            .into_iter()
            .filter_map(|e| link_parts(Path::new(&e.path)).0.map(|target| (target, e.modified_ms as i64)))
            .filter(|(target, _)| seen.insert(target.to_string_lossy().to_lowercase()))
            .take(most)
            .collect::<Vec<_>>()
    };
    #[cfg(windows)]
    return crate::shell::with_com(true, || Ok(resolve())).unwrap_or_default();
    #[cfg(not(windows))]
    resolve()
}

fn recent_file_finds(most: usize) -> Vec<Found> {
    let files = recent_files(most);
    let at: Vec<i64> = files.iter().map(|(_, at)| *at).collect();
    let mut found = remember(
        files
            .into_iter()
            .map(|(path, _)| {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let (folder, tag) = (folder_of(&path.to_string_lossy()), extension_of(&name));
                (path, name, folder, tag)
            })
            .collect(),
    );
    for (found, at) in found.iter_mut().zip(at) {
        found.at = Some(at);
    }
    found
}

fn remember(files: Vec<(PathBuf, String, String, String)>) -> Vec<Found> {
    let mut known = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let (paths, order) = known.get_or_insert_with(Default::default);
    let found = files
        .into_iter()
        .map(|(path, name, detail, tag)| {
            let id = crate::apps::stable_id("find", &path.to_string_lossy());
            // Found again: it counts as new, so a file on screen (the recent ones, found on
            // every opening) is never the oldest that goes.
            if paths.insert(id.clone(), path).is_some() {
                order.retain(|known| *known != id);
            }
            order.push_back(id.clone());
            Found { kind: "file", id, name, detail, tag, ..Found::default() }
        })
        .collect();
    while order.len() > MOST_FILES_KEPT {
        if let Some(old) = order.pop_front() {
            paths.remove(&old);
        }
    }
    found
}

fn folder_of(path: &str) -> String {
    PathBuf::from(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn extension_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// What the page asks for
// ---------------------------------------------------------------------------

/// What fits `query` (blocking: the Start menu's list, NOVA Finder's index, icons once each).
pub fn find<R: Runtime>(app: &AppHandle<R>, query: &str) -> Findings {
    let query = query.trim();
    if query.is_empty() {
        let files = recent_file_finds(MOST_FILES);
        return Findings { best: (!files.is_empty()).then_some("file"), files, recent: true, ..Findings::default() };
    }
    let mut apps: Vec<(u32, Entry)> = catalog(app).into_iter().map(|e| (score(&e.name, query), e)).filter(|(s, _)| *s > 0).collect();
    apps.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.len().cmp(&b.1.name.len())));
    let top_app = apps.first().map_or(0, |(s, _)| *s);
    let pins = if apps.is_empty() { Pins::new(Vec::new()) } else { Pins::now(app) };
    let mut seen = HashSet::new();
    let apps = apps
        .into_iter()
        .filter(|(_, e)| seen.insert(e.name.to_lowercase()))
        .take(MOST_APPS)
        .map(|(_, e)| Found { icon: icon_cached(&e.id, &e.path), ..app_found(&e, pins.of(&e.path).is_some()) })
        .collect();
    let mut places: Vec<(u32, &(&str, &str, &str, &str))> = PLACES.iter().map(|p| (place_score(p.1, p.2, query), p)).filter(|(s, _)| *s > 0).collect();
    places.sort_by(|a, b| b.0.cmp(&a.0));
    let top_place = places.first().map_or(0, |(s, _)| *s);
    let places = places
        .into_iter()
        .take(MOST_PLACES)
        .map(|(_, p)| {
            let nova = p.3.starts_with("nova:");
            Found { kind: "place", id: p.0.into(), name: p.1.into(), detail: if nova { "In NOVA".into() } else { "Windows-Einstellung".into() }, tag: if nova { "nova".into() } else { "setting".into() }, ..Found::default() }
        })
        .collect();
    let files: Vec<Found> = if query.chars().count() >= 2 {
        let hits = crate::finder::search(app, &crate::finder::FinderQuery { text: query.to_string(), limit: Some(MOST_FILES), ..Default::default() }).map(|r| r.hits).unwrap_or_default();
        remember(hits.into_iter().map(|h| (PathBuf::from(&h.path), h.name, h.folder, h.kind)).collect())
    } else {
        Vec::new()
    };
    Findings { best: best_of(top_app, top_place, !files.is_empty()), apps, places, files, recent: false }
}

/// The start view (blocking: the Start menu's list, Windows' count of what was used, the
/// recent items). Icons come with `icons`, once each.
pub fn home<R: Runtime>(app: &AppHandle<R>) -> Home {
    let now = crate::storage::now_millis();
    if rescan_due(&mut SCANNED_AT.lock().unwrap_or_else(|p| p.into_inner()), Instant::now()) {
        let _ = app.state::<AppCatalog>().scanned(true);
    }
    let catalog = catalog(app);
    let pins = Pins::now(app);
    let views = super::state(app).lock().apps.clone();
    let usage = usage(&catalog, windows_usage(), own_usage(app));
    let pinned = tiles(&catalog, &pins, &views, &usage, now);
    let first_page: HashSet<String> = pinned.iter().take(PAGE).map(|t| t.name.to_lowercase()).collect();
    let mut recent: Vec<Found> = recent_apps(&catalog, &usage, now)
        .into_iter()
        .filter(|(e, _)| !first_page.contains(&e.name.to_lowercase()))
        .take(MOST_RECENT_APPS)
        .map(|(e, at)| Found { at: Some(at), ..app_found(e, pins.of(&e.path).is_some()) })
        .collect();
    recent.extend(recent_file_finds(MOST_RECENT));
    recent.sort_by_key(|f| Reverse(f.at));
    recent.truncate(MOST_RECENT);
    let all = catalog.iter().map(|e| app_found(e, pins.of(&e.path).is_some())).collect();
    let power = crate::agent::everyday::planned().and_then(|(at, action)| match action {
        crate::agent::everyday::Power::Shutdown => Some(Planned { at, action: "shutdown" }),
        crate::agent::everyday::Power::Restart => Some(Planned { at, action: "restart" }),
        _ => None,
    });
    Home { name: crate::agent::user_name(app), pinned, recent, all, power }
}

/// Icons of the panel's apps by their ids (Start menu apps, dock pins); unknown ids are left out.
pub fn icons<R: Runtime>(app: &AppHandle<R>, ids: &[String]) -> HashMap<String, Option<String>> {
    let catalog = catalog(app);
    let mut dock: Option<(Vec<String>, Vec<super::DockAppView>)> = None;
    let mut icons = HashMap::new();
    for id in ids.iter().take(MOST_ICONS).filter(|id| id.len() <= 80) {
        if let Some(entry) = catalog.iter().find(|e| &e.id == id) {
            icons.insert(id.clone(), icon_cached(id, &entry.path));
        } else if id.starts_with("pin-") {
            let (paths, views) = dock.get_or_insert_with(|| (super::pins_now(app), super::state(app).lock().apps.clone()));
            let Some(path) = paths.iter().find(|p| &pin_id(p) == id) else { continue };
            // The dock made it already.
            let icon = views.iter().find(|v| &v.id == id).and_then(|v| v.icon.clone()).or_else(|| icon_cached(id, Path::new(path)));
            icons.insert(id.clone(), icon);
        }
    }
    icons
}

/// "An Dock anheften" (`keep`) or "Vom Dock lösen" for an app of the panel.
pub fn pin<R: Runtime>(app: &AppHandle<R>, kind: &str, id: &str, keep: bool) -> CommandResult<()> {
    let pins = Pins::now(app);
    let next = match (kind, keep) {
        ("app", true) => {
            let path = app.state::<AppCatalog>().resolve(&app.state::<Database>(), id)?;
            if pins.of(&path).is_some() {
                return Ok(());
            }
            let next = super::apps::with(&pins.paths, path.to_string_lossy().into_owned());
            if next.len() == pins.paths.len() {
                return Err(format!("Im Dock ist kein Platz mehr (höchstens {} Apps).", super::apps::MOST_PINS));
            }
            next
        }
        ("app", false) => {
            let path = app.state::<AppCatalog>().resolve(&app.state::<Database>(), id)?;
            let Some(pin) = pins.of(&path) else { return Ok(()) };
            super::apps::without(&pins.paths, &pin_id(pin))
        }
        ("pin", false) => super::apps::without(&pins.paths, id),
        _ => return Err("Das lässt sich so nicht anheften.".into()),
    };
    super::arranged(app, Some(&next))
}

/// The power button: lock, sleep, restart or shut down (those two after half a minute, as NOVA
/// always does, so they can be called off: "cancel"). Returns when it happens, if later.
pub fn power(action: &str) -> CommandResult<Option<i64>> {
    use crate::agent::everyday::{self, Power};
    let power = match action {
        "lock" => Power::Lock,
        "sleep" => Power::Sleep,
        "restart" => Power::Restart,
        "shutdown" => Power::Shutdown,
        "cancel" => return everyday::cancel_power().map(|_| None),
        _ => return Err("Unbekannte Aktion".into()),
    };
    everyday::power(power, 0).map_err(|error| {
        if matches!(power, Power::Restart | Power::Shutdown) {
            // Mostly: something else planned one already (Windows takes one at a time).
            eprintln!("[NOVA] dock power {action}: {error}");
            "Windows hat abgelehnt – vielleicht ist schon ein Herunterfahren oder Neustart geplant.".to_string()
        } else {
            error
        }
    })
}

/// "a b+c" for a web address.
fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Opens a result by its id: an app (from the Start menu or the dock), a file (or its folder),
/// a setting or page, or the words on the web.
pub fn open<R: Runtime>(app: &AppHandle<R>, kind: &str, id: &str) -> CommandResult<()> {
    match kind {
        "app" => {
            let path = app.state::<AppCatalog>().resolve(&app.state::<Database>(), id)?;
            crate::shell::open_path(&path)?;
            if let Some(entry) = catalog(app).into_iter().find(|e| e.id == id) {
                note_use(app, &entry.name);
            }
            Ok(())
        }
        "pin" => {
            let pins = super::pins_now(app);
            let path = pins.iter().find(|p| pin_id(p) == id).ok_or("Diese App ist nicht mehr im Dock.")?;
            if is_nova(path) {
                crate::desktop::show_main_window(app);
                return Ok(());
            }
            if path.starts_with(crate::apps::PACKAGED_PREFIX) {
                crate::shell::run_program(path, "")?;
            } else {
                crate::shell::open_path(Path::new(path))?;
            }
            note_use(app, &link_stem(path).unwrap_or_else(|| name_of_path(path)));
            Ok(())
        }
        "file" | "folder" => {
            let path = FILES.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|(known, _)| known.get(id).cloned()).ok_or("Diese Datei ist nicht mehr in der Suche.")?;
            if kind == "file" {
                crate::shell::open_path(&path)
            } else {
                crate::shell::reveal_path(&path)
            }
        }
        "place" => {
            let place = PLACES.iter().find(|p| p.0 == id).ok_or("Unbekannte Einstellung")?;
            if let Some(page) = place.3.strip_prefix("nova:") {
                let (page, part) = page.split_once('/').unwrap_or((page, ""));
                // Also when NOVA's window isn't open yet: it opens on that page.
                crate::desktop::open_main_at(app, page, part);
                Ok(())
            } else {
                crate::shell::run_program(place.3, "")
            }
        }
        "web" => {
            let words = id.trim();
            if words.is_empty() || words.chars().count() > 300 {
                return Err("Nichts zu suchen".into());
            }
            crate::shell::open_url(&format!("https://www.google.com/search?q={}", url_encode(words)))
        }
        _ => Err("Unbekanntes Ergebnis".into()),
    }
}

// ---------------------------------------------------------------------------
// Commands (dock_find and dock_find_open are in dock.rs)
// ---------------------------------------------------------------------------

/// The start panel before anything is typed: the dock's apps and the ones used most, what was
/// opened last, every app from A to Z, the user's name.
#[tauri::command]
pub async fn dock_find_home<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Home> {
    super::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || home(&app)).await.map_err(|e| e.to_string())
}

/// The icons of the panel's apps, by the ids it was given (at most `MOST_ICONS` at a time).
#[tauri::command]
pub async fn dock_find_icons<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ids: Vec<String>) -> CommandResult<HashMap<String, Option<String>>> {
    super::only_dock(&window)?;
    if ids.len() > MOST_ICONS {
        return Err("Zu viele Symbole auf einmal".into());
    }
    tauri::async_runtime::spawn_blocking(move || icons(&app, &ids)).await.map_err(|e| e.to_string())
}

/// "An Dock anheften" / "Vom Dock lösen" from the panel ("app": a Start menu app, "pin": a dock app).
#[tauri::command]
pub async fn dock_find_pin<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, kind: String, id: String, pinned: bool) -> CommandResult<()> {
    super::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || pin(&app, &kind, &id, pinned)).await.map_err(|e| e.to_string())?
}

/// The panel's power button: "lock", "sleep", "restart", "shutdown" or "cancel".
#[tauri::command]
pub async fn dock_find_power<R: Runtime>(window: WebviewWindow<R>, action: String) -> CommandResult<Option<i64>> {
    super::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(move || power(&action)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_names_the_way_one_types_them() {
        assert_eq!(score("Spotify", "spotify"), 100);
        assert!(score("Spotify", "spo") > score("Microsoft Edge", "ed"));
        assert!(score("Visual Studio Code", "code") > 0);
        assert_eq!(score("Visual Studio Code", "vsc"), 50);
        assert!(score("Discord", "cord") > 0);
        assert_eq!(score("Discord", "xyz"), 0);
        assert_eq!(score("Discord", "  "), 0);
    }

    #[test]
    fn finds_settings_by_their_words() {
        assert!(place_score("Bluetooth & Geräte", "bluetooth geräte kopfhörer maus koppeln", "kopfh") > 0);
        assert!(place_score("Bildschirm", "bildschirm anzeige auflösung", "auflösung") > 0);
        assert_eq!(place_score("Sound", "sound ton", "drucker"), 0);
        // Every place has a known kind of target.
        assert!(PLACES.iter().all(|p| p.3.starts_with("ms-settings:") || p.3.starts_with("nova:")));
        let ids: std::collections::HashSet<&str> = PLACES.iter().map(|p| p.0).collect();
        assert_eq!(ids.len(), PLACES.len(), "an id opens one place");
    }

    /// The place a search shows first.
    fn first_place(query: &str) -> Option<&'static str> {
        let mut places: Vec<(u32, &str)> = PLACES.iter().map(|p| (place_score(p.1, p.2, query), p.3)).filter(|(s, _)| *s > 0).collect();
        places.sort_by(|a, b| b.0.cmp(&a.0));
        places.first().map(|(_, target)| *target)
    }

    #[test]
    fn finds_what_nova_can_do_in_german_and_english() {
        for (typed, target) in [
            ("dock gestalten", "nova:design/dock"),
            ("island gest", "nova:design/island"),
            ("desktop gestalten", "nova:design/desktop"),
            ("taskleiste", "nova:design/taskbar"),
            ("glas", "nova:design/icons"),
            ("ordner färben", "nova:design/folders"),
            ("startseite", "nova:home/design"),
            ("doppelte", "nova:cleanup/duplicates"),
            ("desktop aufräumen", "nova:cleanup/desktop"),
            ("speicher ansehen", "nova:cleanup/space"),
            ("neue routine", "nova:routines/new"),
            ("screenshot discord", "nova:discord/screenshot"),
            ("duplicate files", "nova:cleanup/duplicates"),
            ("color folders", "nova:design/folders"),
            ("taskbar", "nova:design/taskbar"),
        ] {
            assert_eq!(first_place(typed), Some(target), "{typed}");
        }
        // Windows' own settings stay first for their own words.
        assert_eq!(first_place("speicher"), Some("ms-settings:storagesense"));
    }

    #[test]
    fn picks_the_best_match_like_windows() {
        assert_eq!(best_of(80, 45, true), Some("app"));
        assert_eq!(best_of(40, 100, false), Some("place"));
        assert_eq!(best_of(60, 60, false), Some("app"), "an app on a tie");
        assert_eq!(best_of(0, 0, true), Some("file"));
        assert_eq!(best_of(0, 0, false), None);
    }

    #[test]
    fn puts_words_into_a_web_address_safely() {
        assert_eq!(url_encode("wetter morgen"), "wetter+morgen");
        assert_eq!(url_encode("a&b=c/ü"), "a%26b%3Dc%2F%C3%BC");
    }

    #[test]
    fn knows_a_start_menu_app_among_the_dock_pins() {
        let pins = Pins::new(vec![
            r"C:\Users\me\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Google Chrome.lnk".into(),
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
            r"C:\Tools\blender.exe".into(),
        ]);
        // The taskbar's copy of the Start menu's shortcut, by its name.
        assert!(pins.of(Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Google Chrome.lnk")).is_some());
        assert!(pins.of(Path::new(r"shell:AppsFolder\microsoft.windowscalculator_8wekyb3d8bbwe!App")).is_some());
        assert!(pins.of(Path::new(r"c:\tools\BLENDER.exe")).is_some());
        assert!(pins.of(Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Discord.lnk")).is_none());
        // A program is never taken for a shortcut of the same name.
        assert!(pins.of(Path::new(r"C:\Other\Google Chrome.exe")).is_none());
        assert_eq!(link_stem(r"C:\x\Visual Studio Code.LNK").as_deref(), Some("visual studio code"));
        assert_eq!(link_stem(r"C:\x\code.exe"), None);
        assert_eq!(name_of_path(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "WindowsCalculator");
        assert_eq!(name_of_path(r"C:\Tools\blender.exe"), "blender");
    }

    fn user_assist(count: u32, file_time: u64) -> Vec<u8> {
        let mut data = vec![0u8; 72];
        data[4..8].copy_from_slice(&count.to_le_bytes());
        data[60..68].copy_from_slice(&file_time.to_le_bytes());
        data
    }

    #[test]
    fn reads_windows_count_of_what_was_started() {
        assert_eq!(rot13("Tbbtyr Puebzr.yax"), "Google Chrome.lnk");
        assert_eq!(rot13(&rot13("{A77F5D77}\\Zubehör")), "{A77F5D77}\\Zubehör");
        // 2026-01-01 00:00 UTC as a FILETIME.
        let time = (1_767_225_600_000u64 + 11_644_473_600_000) * 10_000;
        assert_eq!(file_time_ms(time), 1_767_225_600_000);
        assert_eq!(file_time_ms(0), 0);
        let link = rot13(r"{A77F5D77-2E2B-44C3-A6A2-ABA601054A51}\Accessories\Paint.lnk");
        assert_eq!(user_assist_entry(&link, &user_assist(7, time)), Some((UseKey::Link("paint".into()), Use { count: 7, last: 1_767_225_600_000 })));
        let package = rot13("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert_eq!(user_assist_entry(&package, &user_assist(2, 0)), Some((UseKey::Package("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()), Use { count: 2, last: 0 })));
        // Programs by path, Windows' own counters, unused entries and short data count for nothing.
        assert_eq!(user_assist_entry(&rot13(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Google\Chrome\Application\chrome.exe"), &user_assist(9, time)), None);
        assert_eq!(user_assist_entry(&rot13("UEME_CTLSESSION"), &user_assist(9, time)), None);
        assert_eq!(user_assist_entry(&link, &user_assist(0, time)), None);
        assert_eq!(user_assist_entry(&link, &[0u8; 16]), None);
    }

    fn entry(name: &str, path: &str) -> Entry {
        Entry { id: crate::apps::stable_id("sm", path), name: name.into(), path: PathBuf::from(path) }
    }

    #[test]
    fn fills_the_tiles_with_the_dock_then_what_is_used_most() {
        let now = 100 * DAY_MS;
        let calculator = Entry { id: crate::apps::stable_id("pkg", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), name: "Rechner".into(), path: PathBuf::from(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App") };
        let catalog = vec![
            entry("Blender", r"C:\SM\Blender.lnk"),
            calculator,
            entry("Discord", r"C:\SM\Discord.lnk"),
            entry("Google Chrome", r"C:\SM\Google Chrome.lnk"),
            entry("Paint", r"C:\SM\Paint.lnk"),
            entry("Steam", r"C:\SM\Steam.lnk"),
        ];
        let windows = vec![
            (UseKey::Link("discord".into()), Use { count: 40, last: now - DAY_MS }),
            (UseKey::Link("google chrome".into()), Use { count: 90, last: now - 2 * DAY_MS }),
            (UseKey::Package("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()), Use { count: 5, last: now - 3 * 60 * 60 * 1000 }),
            // Long ago: not among the most used anymore.
            (UseKey::Link("blender".into()), Use { count: 500, last: now - 90 * DAY_MS }),
        ];
        let own = HashMap::from([("paint".to_string(), Use { count: 20, last: now - 60_000 })]);
        let usage = usage(&catalog, windows, own);
        assert_eq!(usage["rechner"].count, 5, "a packaged app by its id");
        assert_eq!(usage["paint"].count, 60, "started here: thrice");
        let most: Vec<&str> = most_used(&catalog, &usage, now).iter().map(|e| e.name.as_str()).collect();
        assert_eq!(most, vec!["Google Chrome", "Paint", "Discord", "Rechner"]);
        let recent: Vec<&str> = recent_apps(&catalog, &usage, now).iter().map(|(e, _)| e.name.as_str()).collect();
        assert_eq!(recent, vec!["Paint", "Rechner", "Discord", "Google Chrome"]);

        let pins = Pins::new(vec![r"C:\Pinned\TaskBar\Steam.lnk".into(), r"C:\Tools\obs64.exe".into()]);
        let tiles = tiles(&catalog, &pins, &[], &usage, now);
        let names: Vec<(&str, &str, bool)> = tiles.iter().map(|t| (t.kind, t.name.as_str(), t.pinned)).collect();
        assert_eq!(
            &names[..6],
            &[("app", "Steam", true), ("pin", "obs64", true), ("app", "Google Chrome", false), ("app", "Paint", false), ("app", "Discord", false), ("app", "Rechner", false)],
            "the dock's apps first (as the Start menu has them where it does), then the most used"
        );
        assert_eq!(tiles[1].id, pin_id(r"C:\Tools\obs64.exe"));
        // Then ones most PCs have, until a page is full; never one twice.
        assert_eq!(tiles.len(), 6, "Paint and Steam are there already, the rest isn't in this catalog");
        assert_eq!(tiles.iter().map(|t| &t.id).collect::<HashSet<_>>().len(), tiles.len());
    }

    #[test]
    fn keeps_only_the_newest_starts() {
        let used: HashMap<String, Use> = (0..(MOST_USED_KEPT as i64 + 20)).map(|i| (format!("app {i}"), Use { count: 1, last: i })).collect();
        let kept = kept(used);
        assert_eq!(kept.len(), MOST_USED_KEPT);
        assert!(!kept.contains_key("app 0"));
        assert!(kept.contains_key(&format!("app {}", MOST_USED_KEPT as i64 + 19)));
    }

    #[test]
    fn reads_the_start_menu_again_now_and_then() {
        let start = Instant::now();
        let mut last = None;
        assert!(!rescan_due(&mut last, start), "the first time: NOVA just read it");
        assert!(!rescan_due(&mut last, start + RESCAN_EVERY / 2));
        assert!(rescan_due(&mut last, start + RESCAN_EVERY));
        assert!(!rescan_due(&mut last, start + RESCAN_EVERY + Duration::from_secs(1)), "then not again at once");
    }

    #[test]
    fn keeps_the_files_on_screen_openable() {
        let file = |name: &str| (PathBuf::from(format!(r"C:\nova-find-test\{name}.pdf")), name.to_string(), String::new(), "pdf".to_string());
        let known = |id: &str| FILES.lock().unwrap().as_ref().is_some_and(|(paths, _)| paths.contains_key(id));
        let recent = remember(vec![file("recent")]).remove(0).id;
        let first_other = remember(vec![file("other-0")]).remove(0).id;
        // As many as are kept: the recent file is the oldest now.
        for i in 1..MOST_FILES_KEPT - 1 {
            remember(vec![file(&format!("other-{i}"))]);
        }
        assert!(known(&recent));
        // The recent file is found again (the panel opened again): it isn't the oldest anymore.
        remember(vec![file("recent")]);
        remember(vec![file("newest")]);
        assert!(known(&recent), "found again, it stays");
        assert!(!known(&first_other), "the oldest goes");
        let (paths, order) = FILES.lock().unwrap().clone().unwrap();
        assert!(order.len() <= MOST_FILES_KEPT && paths.len() == order.len());
    }

    #[test]
    fn knows_only_its_power_actions() {
        assert!(power("reboot-now").is_err());
        assert!(power("").is_err());
    }

    /// Windows' count on this PC, by hand: `cargo test --lib -- --ignored prints_the_most_used --nocapture`.
    #[test]
    #[ignore]
    fn prints_the_most_used() {
        let mut found = windows_usage();
        found.sort_by_key(|(_, u)| Reverse(u.count));
        for (key, used) in found.iter().take(30) {
            println!("{key:?} {used:?}");
        }
    }
}
