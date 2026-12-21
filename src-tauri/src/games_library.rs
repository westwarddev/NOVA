//! The games behind NOVA's Start screen: what is installed through Steam, Epic, the EA app,
//! Ubisoft Connect, GOG, the Rockstar Games Launcher, the Xbox app or Microsoft Store, Roblox
//! and Minecraft (Modrinth or the classic launcher), with their covers, when each was played
//! last and how long, which of them runs right now, and the user's favourites. A click starts a
//! game the way its launcher would, or brings it to the front when it runs already.
//!
//! Everything is read from files and registry entries the launchers write for themselves; no
//! network, no sign-in data. Steam: its libraries, appmanifests and, of each account's
//! localconfig.vdf, only the `apps` block (see `dock::steam`). Epic: its `.item` manifests
//! (through `agent::games`). EA: the uninstall entries of its games and their
//! `__Installer\installerdata.xml`. Ubisoft: its Installs registry key and the names in its
//! configuration cache. GOG: the `goggame-*.info` file in each game folder. Rockstar: its
//! uninstall entries. Xbox and Store: the packages registered for this user (see `xbox`).
//! Roblox: its uninstall entry and the names of its log files.
//!
//! Covers come from Steam's picture cache, or a Store package's own square logo, shrunk by
//! Windows' thumbnailer and kept in memory. Games without art get their program's icon; the
//! page draws the rest.
//!
//! Running: a program inside a game's folder (see `running`), looked at while the Start screen
//! asks. Starting: only games this module handed out, by the link, program or package it found
//! itself. A program must still lie inside the folder it was found in.

mod running;
mod xbox;

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

/// Favourites and when NOVA started a game, in NOVA's own settings store.
const RECORD_KEY: &str = "nova.games";
/// Covers sent along: the games played last, plus the favourites played last (a Start shelf
/// shows at most this many games, favourites first), so the answer stays small.
const MOST_COVERS: usize = 16;
/// A second start of the same game this soon is the same click twice (a double click, a key
/// held down); the game is already on its way.
const SAME_START: std::time::Duration = std::time::Duration::from_millis(2500);
const MOST_FAVOURITES: usize = 60;
const MOST_LAUNCHES: usize = 200;
/// A portrait cover is shrunk to fit this (px): sharp on the Start screen's largest shelf.
const COVER_BOX: (i32, i32) = (300, 450);
/// Steam's wide header (when a game has no portrait art).
const WIDE_BOX: (i32, i32) = (460, 215);
/// A Store package's square logo (a PNG: some keep their transparency).
const SQUARE_BOX: (i32, i32) = (300, 300);
/// The wide hero picture behind a game; blurred or shown large.
const HERO_BOX: (i32, i32) = (1280, 520);
/// The game's logo (transparent PNG) drawn over its hero.
const LOGO_BOX: (i32, i32) = (440, 200);
const ICON_SIZE: i32 = 128;
/// localconfig.vdf can grow with an account's history; larger ones aren't read.
const LONGEST_CONFIG: u64 = 32 * 1024 * 1024;
/// Ubisoft's configuration cache (a few hundred KB normally).
const LONGEST_UBISOFT_CACHE: u64 = 16 * 1024 * 1024;
const LONGEST_MANIFEST: u64 = 4 * 1024 * 1024;
/// Programs Steam installs like games that aren't games to play (lower-case starts).
const STEAM_TOOLS: &[&str] = &["wallpaper engine", "soundpad", "obs studio", "blender", "aseprite", "spacewar", "steamvr", "virtual desktop", "fps monitor", "lossless scaling", "voicemod", "rpg maker", "rpgmaker"];

// ---------------------------------------------------------------------------
// What the page gets
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryGame {
    /// `steam:730`, `epic:Fortnite`, `ubisoft:4740`, `roblox`, …; what `games_launch` takes.
    pub id: String,
    pub name: String,
    /// steam, epic, ea, ubisoft, gog, rockstar, xbox, roblox, minecraft.
    pub source: &'static str,
    /// A portrait cover (JPEG data URL), Steam's wide header when `wide`, or a Store package's
    /// square logo (PNG data URL) when `square`.
    pub cover: Option<String>,
    pub wide: bool,
    pub square: bool,
    /// The program's icon (PNG data URL) for games without art.
    pub icon: Option<String>,
    /// `games_art` has a hero picture or logo for it.
    pub has_art: bool,
    /// Unix milliseconds; None: never (as far as anything on this PC tells).
    pub last_played: Option<i64>,
    /// Minutes played in all, when the launcher notes it.
    pub playtime: Option<u64>,
    pub installed: bool,
    /// Ready to play; false while its launcher updates or downloads it.
    pub ready: bool,
    pub favourite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameArt {
    /// The wide hero picture (JPEG data URL).
    pub hero: Option<String>,
    /// The logo with its transparency (PNG data URL).
    pub logo: Option<String>,
}

// ---------------------------------------------------------------------------
// What was found
// ---------------------------------------------------------------------------

/// How a game starts; built here from what its launcher wrote, never from the page.
#[derive(Debug, Clone, PartialEq)]
enum Launch {
    /// A launcher link NOVA built itself from checked parts.
    Link(String),
    /// A program inside the game's folder (`root`), started in `dir` with the manifest's arguments.
    Program { exe: PathBuf, dir: PathBuf, root: PathBuf, args: String },
    /// A Store package's app, by its id (`family!app`, see `xbox::aumid_allowed`).
    App(String),
}

/// What a click on a game did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// It is starting (or was a moment ago: the same click twice).
    Started,
    /// It ran already; its window is in front now.
    Focused,
    /// It runs already, without a window NOVA could bring to the front (it is still loading,
    /// or Windows refused); nothing was started twice.
    Running,
}

#[derive(Debug, Clone, PartialEq)]
struct Found {
    id: String,
    name: String,
    source: &'static str,
    launch: Launch,
    /// Unix milliseconds.
    last_played: Option<i64>,
    playtime: Option<u64>,
    ready: bool,
    /// Steam's picture cache and the game's appid there.
    steam_art: Option<(PathBuf, String)>,
    /// The program whose icon stands in when there is no art.
    icon_from: Option<PathBuf>,
    /// The folders whose programs are this game running (its install folder, and where a
    /// launcher keeps the game's own runtime).
    roots: Vec<PathBuf>,
    /// A Store package's largest square logo: its cover.
    logo: Option<PathBuf>,
}

/// The games handed out last, by id: `games_launch` and `games_art` only take these.
static KNOWN: Mutex<Option<HashMap<String, Found>>> = Mutex::new(None);

/// `[A-Za-z0-9:._-]{1,80}` with a source before a colon (or a bare word like `roblox`).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-')) && id.matches(':').count() <= 1
}

/// A part of an id: letters, digits, `.`, `_`, `-` only.
fn id_part(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(60).collect()
}

/// A name as people read it: without ™ ® ©, quotes or doubled spaces.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !matches!(c, '™' | '®' | '©' | '\u{fffd}')).collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words.join(" ").trim_matches(|c| c == '"' || c == '\'').chars().take(80).collect()
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.len() <= 12 && text.bytes().all(|b| b.is_ascii_digit())
}

fn millis(time: std::time::SystemTime) -> Option<i64> {
    time.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
}

fn now_millis() -> i64 {
    millis(std::time::SystemTime::now()).unwrap_or(0)
}

/// `relative` joined to `root`, only when it stays inside (no `..`, no drive or root of its own).
pub fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let relative = relative.trim().trim_matches('"').replace('/', "\\");
    if relative.is_empty() {
        return None;
    }
    let path = Path::new(&relative);
    if !path.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    Some(root.join(path))
}

fn is_exe(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

// ---------------------------------------------------------------------------
// Steam
// ---------------------------------------------------------------------------

/// Blocks inside blocks a Steam text file may have before it isn't read. Valve's reader
/// (`dock::steam::vdf`) goes one call deeper per block, so a broken or planted file of nothing
/// but `{` would run it out of stack and take NOVA down. Real files stay below a dozen.
const DEEPEST_BLOCKS: usize = 64;

/// Whether `text`'s blocks stay within `DEEPEST_BLOCKS`. Braces in quoted text (names, the JSON
/// Steam keeps in some values) are text, as for the reader.
fn shallow(text: &str) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for byte in text.bytes() {
        if quoted {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'{' => {
                depth += 1;
                if depth > DEEPEST_BLOCKS {
                    return false;
                }
            }
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}

/// What every account on this PC played (the latest play of a game wins): seconds, minutes.
fn steam_play_times(steam: &Path) -> HashMap<String, (Option<i64>, Option<u64>)> {
    let mut merged: HashMap<String, (Option<i64>, Option<u64>)> = HashMap::new();
    let Ok(accounts) = std::fs::read_dir(steam.join("userdata")) else { return merged };
    for account in accounts.flatten() {
        if !digits(&account.file_name().to_string_lossy()) {
            continue;
        }
        let file = account.path().join("config").join("localconfig.vdf");
        if std::fs::metadata(&file).map_or(true, |m| m.len() > LONGEST_CONFIG) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        if !shallow(&text) {
            continue;
        }
        for (appid, (last, minutes)) in crate::dock::steam::play_times(&text) {
            let entry = merged.entry(appid).or_insert((None, None));
            if last > entry.0 {
                entry.0 = last;
            }
            entry.1 = match (entry.1, minutes) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
        }
    }
    merged
}

fn steam_games() -> Vec<Found> {
    // Steam notes its folder as c:/program files (x86)/steam; Windows' shell wants backslashes.
    let Some(steam) = crate::agent::pc::steam_folder().map(|folder| PathBuf::from(folder.to_string_lossy().replace('/', "\\"))).filter(|folder| folder.is_dir()) else { return Vec::new() };
    steam_games_in(&steam)
}

fn steam_games_in(steam: &Path) -> Vec<Found> {
    let mut libraries = vec![steam.to_path_buf()];
    let folders = steam.join("steamapps").join("libraryfolders.vdf");
    if let Some(text) = std::fs::metadata(&folders).ok().filter(|m| m.len() <= LONGEST_MANIFEST).and_then(|_| std::fs::read_to_string(&folders).ok()).filter(|text| shallow(text)) {
        libraries.extend(crate::dock::steam::library_folders(&text));
    }
    let mut seen = HashSet::new();
    libraries.retain(|library| seen.insert(library.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()));
    let played = steam_play_times(steam);
    let cache = steam.join("appcache").join("librarycache");
    let mut games: Vec<Found> = Vec::new();
    for library in libraries {
        let Ok(files) = std::fs::read_dir(library.join("steamapps")) else { continue };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) || file.metadata().map_or(true, |m| m.len() > LONGEST_MANIFEST) {
                continue;
            }
            let Some(text) = std::fs::read(file.path()).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).filter(|text| shallow(text)) else { continue };
            let Some(game) = crate::dock::steam::parse_manifest(&text) else { continue };
            let id = format!("steam:{}", game.appid);
            let lower = game.name.to_lowercase();
            if games.iter().any(|g| g.id == id) || STEAM_TOOLS.iter().any(|tool| lower.starts_with(tool)) {
                continue;
            }
            let (last, minutes) = played.get(&game.appid).copied().unwrap_or((None, None));
            let last_seconds = last.max(game.last_played);
            games.push(Found {
                id,
                name: clean_name(&game.name),
                source: "steam",
                launch: Launch::Link(format!("steam://rungameid/{}", game.appid)),
                // A broken file's huge number is no time (and mustn't overflow).
                last_played: last_seconds.filter(|&s| s > 0).and_then(|s| s.checked_mul(1000)),
                playtime: minutes.filter(|&m| m > 0),
                ready: game.ready,
                steam_art: Some((cache.clone(), game.appid.clone())),
                icon_from: None,
                roots: steam_install_dir(&text).and_then(|dir| inside(&library.join("steamapps").join("common"), &dir)).into_iter().collect(),
                logo: None,
            });
        }
    }
    games
}

/// The folder (under `steamapps\common`) an appmanifest's game is installed in.
fn steam_install_dir(text: &str) -> Option<String> {
    crate::dock::steam::vdf::parse(text).get("AppState")?.text("installdir").map(str::trim).filter(|dir| !dir.is_empty()).map(str::to_string)
}

/// One of Steam's pictures for a game (`library_hero`, `logo`): directly in its folder, one
/// folder deeper (Steam's newer layout), in a language (`_german` first), or the older flat
/// `<appid>_<name>.<ext>`.
pub fn find_art(cache: &Path, appid: &str, start: &str, extension: &str) -> Option<PathBuf> {
    if !digits(appid) {
        return None;
    }
    let folder = cache.join(appid);
    let named = |dir: &Path| -> Option<PathBuf> {
        let exact = dir.join(format!("{start}.{extension}"));
        if exact.is_file() {
            return Some(exact);
        }
        let prefix = format!("{start}_");
        let suffix = format!(".{extension}");
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n.starts_with(&prefix) && n.ends_with(&suffix) && !n.contains("blur"))).collect();
        found.sort_by_key(|p| (!p.to_string_lossy().to_lowercase().contains("german"), p.clone()));
        found.into_iter().next()
    };
    if let Some(path) = named(&folder) {
        return Some(path);
    }
    let mut inner: Vec<PathBuf> = std::fs::read_dir(&folder).map(|entries| entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()).unwrap_or_default();
    inner.sort();
    inner.iter().find_map(|dir| named(dir)).or_else(|| Some(cache.join(format!("{appid}_{start}.{extension}"))).filter(|p| p.is_file()))
}

// ---------------------------------------------------------------------------
// Epic
// ---------------------------------------------------------------------------

/// Where an Epic game lies and what it starts, from one `.item` manifest: name, app, folder, program.
pub fn epic_install(text: &str) -> Option<(String, String, PathBuf, String)> {
    let item: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let name = item["DisplayName"].as_str()?.trim().to_string();
    let app = item["AppName"].as_str()?.to_string();
    let folder = PathBuf::from(item["InstallLocation"].as_str()?);
    let exe = item["LaunchExecutable"].as_str().unwrap_or_default().to_string();
    Some((name, app, folder, exe))
}

fn epic_games() -> Vec<Found> {
    let installs: Vec<(String, String, PathBuf, String)> = std::env::var_os("ProgramData")
        .map(|data| Path::new(&data).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests"))
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .map(|files| files.flatten().filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("item")) && f.metadata().is_ok_and(|m| m.len() < LONGEST_MANIFEST)).filter_map(|f| epic_install(&std::fs::read_to_string(f.path()).ok()?)).collect())
        .unwrap_or_default();
    crate::agent::games::library()
        .into_iter()
        .filter(|game| game.launcher == "Epic Games" && game.link.starts_with("com.epicgames.launcher://apps/"))
        .map(|game| {
            let install = installs.iter().find(|(name, ..)| *name == game.name);
            let exe = install.and_then(|(_, _, folder, exe)| inside(folder, exe)).filter(|p| p.is_file());
            let last_played = install.and_then(|(name, _, folder, exe)| game_log_time(folder, exe, name));
            let id = install.map(|(_, app, ..)| id_part(app)).filter(|app| !app.is_empty()).unwrap_or_else(|| id_part(&game.name));
            let roots = install.map(|(_, _, folder, _)| folder.clone()).filter(|folder| folder.is_dir()).into_iter().collect();
            Found { id: format!("epic:{id}"), name: clean_name(&game.name), source: "epic", launch: Launch::Link(game.link), last_played, playtime: None, ready: game.ready, steam_art: None, icon_from: exe, roots, logo: None }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Unreal games' logs: when a game without its own record was played last
// ---------------------------------------------------------------------------

/// Unreal projects a game may write logs for: the first part of `<Project>/Binaries/…` and the
/// folders beside it that have `Binaries` (except the engine's own).
pub fn unreal_projects(exe: &str, folders_with_binaries: &[String]) -> Vec<String> {
    let mut projects: Vec<String> = Vec::new();
    let parts: Vec<&str> = exe.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.len() >= 3 && parts[1].eq_ignore_ascii_case("binaries") {
        projects.push(parts[0].to_string());
    }
    for folder in folders_with_binaries {
        if !folder.eq_ignore_ascii_case("engine") && !projects.iter().any(|p| p.eq_ignore_ascii_case(folder)) {
            projects.push(folder.clone());
        }
    }
    projects.retain(|p| !p.contains(['.', ':']) && p.len() <= 60);
    projects.truncate(6);
    projects
}

/// Files looked at in one log folder. NTFS lists names in order, so dated logs
/// (`2026-12-14-1.log.gz`, then `latest.log`) come newest last: a small limit would see only the
/// oldest. Windows hands the times along with the names, so many cost little.
const MOST_LOGS: usize = 20_000;

/// The newest file directly in `dir`.
fn newest_file(dir: &Path) -> Option<i64> {
    std::fs::read_dir(dir).ok()?.flatten().take(MOST_LOGS).filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok()).and_then(millis)).max()
}

fn documents() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for var in ["USERPROFILE", "OneDrive"] {
        if let Some(base) = std::env::var_os(var) {
            for name in ["Documents", "Dokumente"] {
                let dir = Path::new(&base).join(name);
                if dir.is_dir() && !found.contains(&dir) {
                    found.push(dir);
                }
            }
        }
    }
    found
}

/// When a game last wrote its logs: Unreal's `%LOCALAPPDATA%\<Project>\Saved\Logs`, or a
/// `Logs` folder up to two levels under `Documents\My Games\<name>`.
fn game_log_time(folder: &Path, exe: &str, name: &str) -> Option<i64> {
    let with_binaries: Vec<String> = std::fs::read_dir(folder).map(|entries| entries.flatten().take(60).filter(|e| e.path().join("Binaries").is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    let mut times: Vec<i64> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        for project in unreal_projects(exe, &with_binaries) {
            times.extend(newest_file(&Path::new(&local).join(&project).join("Saved").join("Logs")));
        }
    }
    let clean = clean_name(name);
    if !clean.is_empty() && !clean.contains(['\\', '/', ':', '.']) {
        for docs in documents() {
            let base = docs.join("My Games").join(&clean);
            times.extend(newest_file(&base.join("Logs")));
            if let Ok(entries) = std::fs::read_dir(&base) {
                for entry in entries.flatten().take(20) {
                    times.extend(newest_file(&entry.path().join("Logs")));
                }
            }
        }
    }
    times.into_iter().max()
}

// ---------------------------------------------------------------------------
// The Windows uninstall list (EA, GOG, Rockstar, Roblox, Ubisoft's names)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Uninstall {
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub location: String,
    pub icon: String,
}

#[cfg(windows)]
mod registry {
    use super::Uninstall;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};

    fn read(key: HKEY, name: PCWSTR) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer and its size in bytes are passed together.
        let result = unsafe { RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
    }

    fn subkeys(root: HKEY) -> Vec<Vec<u16>> {
        let mut names = Vec::new();
        for index in 0..4000 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: the name buffer and its length in characters are passed together.
            if unsafe { RegEnumKeyExW(root, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, Some(PWSTR::null()), None, None) } != ERROR_SUCCESS {
                break;
            }
            names.push(name[..len as usize].iter().copied().chain([0]).collect());
        }
        names
    }

    /// Every program in the uninstall lists (machine 64/32 bit, user).
    pub fn uninstall_entries() -> Vec<Uninstall> {
        let roots = [
            (HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
            (HKEY_LOCAL_MACHINE, w!("SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
            (HKEY_CURRENT_USER, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
        ];
        let mut entries = Vec::new();
        for (hive, path) in roots {
            let mut root = HKEY::default();
            // SAFETY: valid strings and out pointers; every opened key is closed.
            unsafe {
                if RegOpenKeyExW(hive, path, None, KEY_READ | KEY_WOW64_64KEY, &mut root) != ERROR_SUCCESS {
                    continue;
                }
                for name in subkeys(root) {
                    let mut entry = HKEY::default();
                    if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut entry) != ERROR_SUCCESS {
                        continue;
                    }
                    entries.push(Uninstall {
                        key: String::from_utf16_lossy(&name[..name.len() - 1]),
                        name: read(entry, w!("DisplayName")).unwrap_or_default(),
                        publisher: read(entry, w!("Publisher")).unwrap_or_default(),
                        location: read(entry, w!("InstallLocation")).unwrap_or_default(),
                        icon: read(entry, w!("DisplayIcon")).unwrap_or_default(),
                    });
                    let _ = RegCloseKey(entry);
                }
                let _ = RegCloseKey(root);
            }
        }
        entries
    }

    /// Ubisoft Connect's installed games: id and folder.
    pub fn ubisoft_installs() -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut root = HKEY::default();
        // SAFETY: valid strings and out pointers; every opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs"), None, KEY_READ | KEY_WOW64_64KEY, &mut root) != ERROR_SUCCESS {
                return found;
            }
            for name in subkeys(root) {
                let mut entry = HKEY::default();
                if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut entry) != ERROR_SUCCESS {
                    continue;
                }
                if let Some(dir) = read(entry, w!("InstallDir")) {
                    found.push((String::from_utf16_lossy(&name[..name.len() - 1]), dir));
                }
                let _ = RegCloseKey(entry);
            }
            let _ = RegCloseKey(root);
        }
        found
    }

    /// The packages (Store, Xbox app) registered for this user: full name, folder, display
    /// name (maybe a reference, `@{…}`). Read only.
    pub fn packages() -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        let mut root = HKEY::default();
        // SAFETY: valid strings and out pointers; every opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages"), None, KEY_READ, &mut root) != ERROR_SUCCESS {
                return found;
            }
            for name in subkeys(root) {
                let mut entry = HKEY::default();
                if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut entry) != ERROR_SUCCESS {
                    continue;
                }
                if let Some(folder) = read(entry, w!("PackageRootFolder")) {
                    found.push((String::from_utf16_lossy(&name[..name.len() - 1]), folder, read(entry, w!("DisplayName")).unwrap_or_default()));
                }
                let _ = RegCloseKey(entry);
            }
            let _ = RegCloseKey(root);
        }
        found
    }
}

#[cfg(not(windows))]
mod registry {
    use super::Uninstall;
    pub fn uninstall_entries() -> Vec<Uninstall> {
        Vec::new()
    }
    pub fn ubisoft_installs() -> Vec<(String, String)> {
        Vec::new()
    }
    pub fn packages() -> Vec<(String, String, String)> {
        Vec::new()
    }
}

/// A folder from the registry (`E:/AFOP/`, `"C:\Games\X\"`) as a path, when it exists.
fn folder(text: &str) -> Option<PathBuf> {
    let trimmed = text.trim().trim_matches('"').replace('/', "\\");
    let trimmed = trimmed.trim_end_matches('\\');
    (trimmed.len() > 2).then(|| PathBuf::from(if trimmed.ends_with(':') { format!("{trimmed}\\") } else { trimmed.to_string() })).filter(|p| p.is_dir())
}

/// The program of a `DisplayIcon` value (`"C:\x\game.exe",0`).
pub fn icon_program(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let path = match text.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => text.rsplit_once(',').filter(|(_, index)| index.trim().trim_start_matches('-').bytes().all(|b| b.is_ascii_digit())).map_or(text, |(path, _)| path),
    };
    let path = PathBuf::from(path.trim().replace('/', "\\"));
    (path.is_absolute() && (is_exe(&path) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico")))).then_some(path)
}

// ---------------------------------------------------------------------------
// EA app
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct EaManifest {
    pub title: Option<String>,
    /// Relative to the game's folder.
    pub exe: String,
    pub args: String,
}

fn tag_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = text.find(&format!("<{tag}"))?;
    let start = open + text[open..].find('>')? + 1;
    if text[open..start].ends_with("/>") {
        return Some("");
    }
    let end = start + text[start..].find(&format!("</{tag}>"))?;
    Some(&text[start..end])
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// An EA game's `__Installer\installerdata.xml`: its title and the program its full (not trial) launcher starts.
pub fn parse_ea_manifest(text: &str) -> Option<EaManifest> {
    let title = ["de_DE", "en_US", "en_GB"]
        .iter()
        .find_map(|locale| {
            let marker = format!("<gameTitle locale=\"{locale}\">");
            let start = text.find(&marker)? + marker.len();
            Some(xml_unescape(text[start..start + text[start..].find("</gameTitle>")?].trim()))
        })
        .filter(|t| !t.is_empty());
    let runtime = tag_text(text, "runtime")?;
    let mut rest = runtime;
    let mut chosen: Option<(String, String)> = None;
    while let Some(at) = rest.find("<launcher") {
        let block_end = rest[at..].find("</launcher>").map_or(rest.len(), |end| at + end);
        let block = &rest[at..block_end];
        rest = &rest[block_end.min(rest.len())..];
        if rest.starts_with("</launcher>") {
            rest = &rest["</launcher>".len()..];
        }
        let trial = tag_text(block, "trial").map(str::trim);
        let Some(path) = tag_text(block, "filePath") else { continue };
        let path = xml_unescape(path.trim());
        // `[HKEY_LOCAL_MACHINE\SOFTWARE\…\Install Dir]Game\Bin\game.exe`: relative to the game folder.
        let relative = match path.strip_prefix('[') {
            Some(rest) => rest.split_once(']').map(|(_, r)| r.to_string()).unwrap_or_default(),
            None => path,
        };
        let args = tag_text(block, "parameters").map(|a| xml_unescape(a.trim())).unwrap_or_default();
        if relative.is_empty() || !relative.to_lowercase().ends_with(".exe") {
            continue;
        }
        if trial != Some("1") {
            chosen = Some((relative, args));
            break;
        }
        chosen.get_or_insert((relative, args));
    }
    let (exe, args) = chosen?;
    Some(EaManifest { title, exe, args })
}

fn ea_games(entries: &[Uninstall]) -> Vec<Found> {
    let mut games = Vec::new();
    for entry in entries {
        let Some(root) = folder(&entry.location) else { continue };
        // Older games (from Origin's days) write it in UTF-16.
        let Some(parsed) = xbox::read_manifest(&root.join("__Installer").join("installerdata.xml")).and_then(|text| parse_ea_manifest(&text)) else { continue };
        let Some(exe) = inside(&root, &parsed.exe).filter(|p| p.is_file() && is_exe(p)) else { continue };
        let name = clean_name(if entry.name.trim().is_empty() { parsed.title.as_deref().unwrap_or_default() } else { &entry.name });
        if name.is_empty() {
            continue;
        }
        let id = format!("ea:{}", id_part(&entry.key.replace(['{', '}'], "")));
        let relative = parsed.exe.replace('\\', "/");
        let last_played = game_log_time(&root, &relative, &name);
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone());
        games.push(Found { id, name, source: "ea", launch: Launch::Program { exe: exe.clone(), dir, root: root.clone(), args: parsed.args }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots: vec![root], logo: None });
    }
    games
}

// ---------------------------------------------------------------------------
// Ubisoft Connect
// ---------------------------------------------------------------------------

fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

/// The fields of one protobuf message: number → varint or bytes. Fixed-size numbers are passed
/// over; group wire types end it.
fn proto_fields(bytes: &[u8]) -> Vec<(u64, Result<u64, &[u8]>)> {
    let mut fields = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some(tag) = varint(bytes, &mut at) else { break };
        if let 1 | 5 = tag & 7 {
            // fixed64, fixed32: nothing this module reads, but what follows still counts.
            match at.checked_add(if tag & 7 == 1 { 8 } else { 4 }).filter(|&end| end <= bytes.len()) {
                Some(end) => at = end,
                None => break,
            }
            continue;
        }
        let field = match tag & 7 {
            0 => match varint(bytes, &mut at) {
                Some(value) => Ok(value),
                None => break,
            },
            2 => {
                let Some(len) = varint(bytes, &mut at) else { break };
                let Some(end) = at.checked_add(len as usize).filter(|&end| end <= bytes.len()) else { break };
                let part = &bytes[at..end];
                at = end;
                Err(part)
            }
            _ => break,
        };
        fields.push((tag >> 3, field));
    }
    fields
}

/// A YAML scalar as written (`'It''s'`, `"x"`, `plain`).
fn yaml_scalar(text: &str) -> String {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        return inner.replace("\\\"", "\"");
    }
    text.to_string()
}

/// The game's name in one of Ubisoft's configuration texts: `root: name:`, or, when that is a
/// key like `l1`, its default text under `localizations:`, or the `sort_string`.
pub fn ubisoft_yaml_name(yaml: &str) -> Option<String> {
    let lines: Vec<&str> = yaml.lines().collect();
    let block = |head: &str| -> Vec<&str> {
        let Some(start) = lines.iter().position(|l| l.trim_end() == head) else { return Vec::new() };
        lines[start + 1..].iter().take_while(|l| l.is_empty() || l.starts_with(' ')).copied().collect()
    };
    let root = block("root:");
    let field = |name: &str| root.iter().find_map(|l| l.strip_prefix(&format!("  {name}:")).map(yaml_scalar)).filter(|v| !v.is_empty());
    let name = field("name");
    let is_key = |v: &str| v.len() <= 4 && v.starts_with('l') && v[1..].bytes().all(|b| b.is_ascii_digit());
    match name {
        Some(name) if !is_key(&name) => Some(name),
        Some(key) => {
            let localized = block("localizations:");
            let start = localized.iter().position(|l| l.trim_end() == "  default:");
            start
                .and_then(|start| localized[start + 1..].iter().take_while(|l| l.starts_with("    ")).find_map(|l| l.trim_start().strip_prefix(&format!("{key}:")).map(yaml_scalar)))
                .filter(|v| !v.is_empty())
                .or_else(|| field("sort_string"))
        }
        None => field("sort_string"),
    }
}

/// Ubisoft's configuration cache: game id → name.
pub fn ubisoft_names(bytes: &[u8]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for (number, value) in proto_fields(bytes) {
        let (1, Err(message)) = (number, value) else { continue };
        let fields = proto_fields(message);
        let id = fields.iter().find_map(|(n, v)| (*n == 1).then(|| v.as_ref().ok().copied()).flatten());
        let yaml = fields.iter().find_map(|(n, v)| (*n == 3).then(|| v.as_ref().err().copied()).flatten());
        if let (Some(id), Some(yaml)) = (id, yaml) {
            if let Some(name) = ubisoft_yaml_name(&String::from_utf8_lossy(yaml)) {
                names.insert(id.to_string(), name);
            }
        }
    }
    names
}

fn ubisoft_games(entries: &[Uninstall]) -> Vec<Found> {
    let installs = registry::ubisoft_installs();
    if installs.is_empty() {
        return Vec::new();
    }
    let cache = std::env::var_os("LOCALAPPDATA").map(|l| Path::new(&l).join("Ubisoft Game Launcher").join("cache").join("configuration").join("configurations"));
    let names = cache.filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() <= LONGEST_UBISOFT_CACHE)).and_then(|f| std::fs::read(f).ok()).map(|bytes| ubisoft_names(&bytes)).unwrap_or_default();
    let mut games = Vec::new();
    for (id, dir) in installs {
        let Some(root) = folder(&dir).filter(|_| digits(&id)) else { continue };
        let entry = entries.iter().find(|e| e.key.eq_ignore_ascii_case(&format!("Uplay Install {id}")));
        let name = names.get(&id).cloned().or_else(|| entry.map(|e| e.name.clone())).map(|n| clean_name(&n)).filter(|n| !n.is_empty());
        let Some(name) = name else { continue };
        let icon = entry.and_then(|e| icon_program(&e.icon)).filter(|p| p.is_file());
        games.push(Found { id: format!("ubisoft:{id}"), name, source: "ubisoft", launch: Launch::Link(format!("uplay://launch/{id}/0")), last_played: None, playtime: None, ready: true, steam_art: None, icon_from: icon, roots: vec![root], logo: None });
    }
    games
}

// ---------------------------------------------------------------------------
// GOG
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct GogInfo {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub args: String,
    pub dir: String,
}

/// A GOG game's `goggame-<id>.info`: its primary play task.
pub fn parse_gog_info(text: &str) -> Option<GogInfo> {
    let info: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let id = info["gameId"].as_str().filter(|id| digits(id))?.to_string();
    let name = info["name"].as_str()?.trim().to_string();
    let tasks = info["playTasks"].as_array()?;
    let task = tasks.iter().filter(|t| t["type"].as_str().is_none_or(|kind| kind == "FileTask")).find(|t| t["isPrimary"].as_bool() == Some(true)).or_else(|| tasks.iter().find(|t| t["type"].as_str().is_none_or(|kind| kind == "FileTask")))?;
    let exe = task["path"].as_str()?.to_string();
    if !exe.to_lowercase().ends_with(".exe") {
        return None;
    }
    Some(GogInfo { id, name, exe, args: task["arguments"].as_str().unwrap_or_default().to_string(), dir: task["workingDir"].as_str().unwrap_or_default().to_string() })
}

fn gog_games(entries: &[Uninstall]) -> Vec<Found> {
    let mut games: Vec<Found> = Vec::new();
    for entry in entries {
        let Some(root) = folder(&entry.location) else { continue };
        let Ok(files) = std::fs::read_dir(&root) else { continue };
        for file in files.flatten().take(400) {
            let name = file.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("goggame-") && name.ends_with(".info")) || file.metadata().map_or(true, |m| m.len() > LONGEST_MANIFEST) {
                continue;
            }
            let Some(info) = std::fs::read_to_string(file.path()).ok().and_then(|text| parse_gog_info(&text)) else { continue };
            let Some(exe) = inside(&root, &info.exe).filter(|p| p.is_file() && is_exe(p)) else { continue };
            let dir = inside(&root, &info.dir).filter(|d| d.is_dir()).or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_else(|| root.clone());
            let id = format!("gog:{}", info.id);
            if games.iter().any(|g| g.id == id) {
                continue;
            }
            let name = clean_name(&info.name);
            let last_played = game_log_time(&root, &info.exe, &name);
            games.push(Found { id, name, source: "gog", launch: Launch::Program { exe: exe.clone(), dir, root: root.clone(), args: info.args }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots: vec![root.clone()], logo: None });
        }
    }
    games
}

// ---------------------------------------------------------------------------
// Rockstar Games Launcher
// ---------------------------------------------------------------------------

/// Rockstar's own starter in a game folder (`PlayGTAV.exe`, `PlayRDR2.exe`), else the
/// program its uninstall entry shows, when that lies in the folder.
pub fn rockstar_program(files: &[String], icon: Option<&Path>, root: &Path) -> Option<String> {
    let mut starters: Vec<&String> = files.iter().filter(|f| {
        let lower = f.to_lowercase();
        lower.starts_with("play") && lower.ends_with(".exe")
    }).collect();
    starters.sort();
    if let Some(first) = starters.first() {
        return Some((*first).clone());
    }
    let icon = icon?;
    let relative = icon.strip_prefix(root).ok()?;
    (is_exe(icon) && relative.components().count() >= 1).then(|| relative.to_string_lossy().to_string())
}

fn rockstar_games(entries: &[Uninstall]) -> Vec<Found> {
    let mut games = Vec::new();
    for entry in entries {
        let lower = entry.name.to_lowercase();
        if !entry.publisher.to_lowercase().contains("rockstar games") || lower.contains("launcher") || lower.contains("social club") || lower.trim().is_empty() {
            continue;
        }
        let Some(root) = folder(&entry.location) else { continue };
        let files: Vec<String> = std::fs::read_dir(&root).map(|e| e.flatten().take(400).filter(|f| f.path().is_file()).map(|f| f.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        let Some(program) = rockstar_program(&files, icon_program(&entry.icon).as_deref(), &root) else { continue };
        let Some(exe) = inside(&root, &program).filter(|p| p.is_file() && is_exe(p)) else { continue };
        let name = clean_name(&entry.name);
        let id = format!("rockstar:{}", id_part(&name.replace(' ', "-")));
        let last_played = game_log_time(&root, &program, &name);
        games.push(Found { id, name, source: "rockstar", launch: Launch::Program { exe: exe.clone(), dir: root.clone(), root: root.clone(), args: String::new() }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots: vec![root], logo: None });
    }
    games
}

// ---------------------------------------------------------------------------
// Roblox and Minecraft
// ---------------------------------------------------------------------------

/// When a Roblox player log began, from its name (`0.750.0.7502041_20261214T155130Z_Player_4DE22_last.log`).
pub fn roblox_log_time(name: &str) -> Option<i64> {
    if !name.contains("_Player_") || name.contains("CrashHandler") {
        return None;
    }
    let stamp = name.split('_').find(|part| part.len() == 16 && part.ends_with('Z') && part.as_bytes()[8] == b'T')?;
    let number = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (year, month, day, hour, minute, second) = (number(0..4)?, number(4..6)?, number(6..8)?, number(9..11)?, number(11..13)?, number(13..15)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days since 1970 (civil calendar, Howard Hinnant's algorithm).
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000)
}

fn roblox_games(entries: &[Uninstall]) -> Vec<Found> {
    let Some(entry) = entries.iter().find(|e| e.key.eq_ignore_ascii_case("roblox-player")) else { return Vec::new() };
    let Some(root) = folder(&entry.location) else { return Vec::new() };
    let exe = root.join("RobloxPlayerBeta.exe");
    if !exe.is_file() {
        return Vec::new();
    }
    let last_played = std::env::var_os("LOCALAPPDATA").and_then(|local| std::fs::read_dir(Path::new(&local).join("Roblox").join("logs")).ok()).and_then(|files| files.flatten().take(MOST_LOGS).filter_map(|f| roblox_log_time(&f.file_name().to_string_lossy())).max());
    vec![Found { id: "roblox".into(), name: "Roblox".into(), source: "roblox", launch: Launch::Program { exe: exe.clone(), dir: root.clone(), root: root.clone(), args: String::new() }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots: vec![root], logo: None }]
}

fn minecraft_games() -> Vec<Found> {
    let mut games = Vec::new();
    let (Some(local), Some(roaming)) = (std::env::var_os("LOCALAPPDATA"), std::env::var_os("APPDATA")) else { return games };
    // Modrinth: its instances keep their own logs.
    let modrinth = Path::new(&local).join("Modrinth App");
    let exe = modrinth.join("Modrinth App.exe");
    if exe.is_file() {
        let profiles = Path::new(&roaming).join("ModrinthApp").join("profiles");
        let last_played = std::fs::read_dir(&profiles).ok().and_then(|dirs| dirs.flatten().take(100).filter_map(|d| newest_file(&d.path().join("logs"))).max());
        // The game itself runs on the Java Modrinth keeps in its data folder.
        let roots = vec![modrinth.clone(), Path::new(&roaming).join("ModrinthApp")];
        games.push(Found { id: "minecraft:modrinth".into(), name: "Minecraft".into(), source: "minecraft", launch: Launch::Program { exe: exe.clone(), dir: modrinth.clone(), root: modrinth, args: String::new() }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots, logo: None });
    }
    // The classic launcher (the Store's is a packaged app and starts differently).
    for base in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(base) = std::env::var_os(base) else { continue };
        let root = Path::new(&base).join("Minecraft Launcher");
        let exe = root.join("MinecraftLauncher.exe");
        if exe.is_file() && !games.iter().any(|g: &Found| g.id == "minecraft:launcher") {
            let last_played = newest_file(&Path::new(&roaming).join(".minecraft").join("logs"));
            // The launcher's Java for the game lies in .minecraft\runtime.
            let roots = vec![root.clone(), Path::new(&roaming).join(".minecraft")];
            games.push(Found { id: "minecraft:launcher".into(), name: if games.is_empty() { "Minecraft".into() } else { "Minecraft Launcher".into() }, source: "minecraft", launch: Launch::Program { exe: exe.clone(), dir: root.clone(), root, args: String::new() }, last_played, playtime: None, ready: true, steam_art: None, icon_from: Some(exe), roots, logo: None });
        }
    }
    games
}

// ---------------------------------------------------------------------------
// Favourites and what NOVA started
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    favourites: Vec<String>,
    /// id → Unix milliseconds of the last start through NOVA.
    #[serde(default)]
    launched: HashMap<String, i64>,
}

/// Held while the record is read, changed and written back: a start and a favourite at the
/// same moment would otherwise each write over the other's change.
static RECORD_LOCK: Mutex<()> = Mutex::new(());

/// The last game started through NOVA, and when.
static LAST_START: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

/// Whether starting `id` now repeats the start before it (see `SAME_START`).
fn repeated_start(last: Option<&(String, std::time::Instant)>, id: &str, now: std::time::Instant) -> bool {
    last.is_some_and(|(started, at)| started == id && now.saturating_duration_since(*at) < SAME_START)
}

fn read_record<R: Runtime>(app: &AppHandle<R>) -> Record {
    app.state::<Database>().with(|conn| crate::storage::kv_get(conn, RECORD_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn write_record<R: Runtime>(app: &AppHandle<R>, record: &Record) -> CommandResult<()> {
    let raw = serde_json::to_string(record).map_err(|e| e.to_string())?;
    app.state::<Database>().with(|conn| crate::storage::kv_set(conn, RECORD_KEY, &raw))
}

/// Favourites without doubles or junk, at most a few dozen.
fn tidy_favourites(list: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    list.iter().filter(|id| valid_id(id) && seen.insert(id.to_string())).take(MOST_FAVOURITES).cloned().collect()
}

fn set_favourite(record: &mut Record, id: &str, on: bool) {
    record.favourites.retain(|f| f != id);
    if on {
        record.favourites.insert(0, id.to_string());
    }
    record.favourites = tidy_favourites(&record.favourites);
}

fn note_launch(record: &mut Record, id: &str, at: i64) {
    record.launched.insert(id.to_string(), at);
    if record.launched.len() > MOST_LAUNCHES {
        let mut by_age: Vec<(String, i64)> = record.launched.iter().map(|(k, v)| (k.clone(), *v)).collect();
        by_age.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
        record.launched = by_age.into_iter().take(MOST_LAUNCHES).collect();
    }
}

// ---------------------------------------------------------------------------
// The whole library
// ---------------------------------------------------------------------------

/// Played last first (never played: by name after them).
fn sort_found(games: &mut [Found]) {
    games.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// Whether this game is in the list already, found through another launcher: in the same folder.
/// A Rockstar, EA or Ubisoft game bought on Steam or Epic also leaves its maker's own entry.
fn found_before(games: &[Found], game: &Found) -> bool {
    let folders = |of: &Found| of.roots.iter().filter_map(|root| running::folder_key(root)).collect::<Vec<_>>();
    let own = folders(game);
    games.iter().any(|other| other.source != game.source && folders(other).iter().any(|key| own.contains(key)))
}

/// A game's folders, and where they really lie when one is a link to another drive: Windows
/// names running programs by their real place.
fn with_real_folders(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut all = roots.clone();
    for root in roots {
        let Ok(real) = root.canonicalize() else { continue };
        let text = real.to_string_lossy().to_string();
        let real = PathBuf::from(match text.strip_prefix(r"\\?\UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => text.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(text),
        });
        if !all.iter().any(|known| running::folder_key(known) == running::folder_key(&real)) {
            all.push(real);
        }
    }
    all
}

/// Everything installed, NOVA's own starts merged in, played last first.
fn scan(launched: &HashMap<String, i64>) -> Vec<Found> {
    let entries = registry::uninstall_entries();
    let mut games: Vec<Found> = Vec::new();
    let mut add = |found: Vec<Found>| {
        for mut game in found {
            game.roots = with_real_folders(game.roots);
            if valid_id(&game.id) && !games.iter().any(|g| g.id == game.id) && !found_before(&games, &game) {
                games.push(game);
            }
        }
    };
    add(steam_games());
    add(epic_games());
    add(ea_games(&entries));
    add(ubisoft_games(&entries));
    add(gog_games(&entries));
    add(rockstar_games(&entries));
    add(xbox::games());
    add(roblox_games(&entries));
    add(minecraft_games());
    for game in &mut games {
        if let Some(&at) = launched.get(&game.id) {
            game.last_played = game.last_played.max(Some(at));
        }
    }
    sort_found(&mut games);
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    *known = Some(games.iter().map(|g| (g.id.clone(), g.clone())).collect());
    games
}

/// A game handed out before, else after a fresh look (NOVA restarted since the page asked).
fn known(id: &str) -> Option<Found> {
    if !valid_id(id) {
        return None;
    }
    if let Some(game) = KNOWN.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|k| k.get(id).cloned()) {
        return Some(game);
    }
    scan(&HashMap::new()).into_iter().find(|g| g.id == id)
}

/// The games handed out last.
fn known_games() -> Vec<Found> {
    KNOWN.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|known| known.values().cloned().collect()).unwrap_or_default()
}

/// A game as `known`, looked for again when its program is gone: an update may have moved it
/// since (each version of Roblox has its own folder) while NOVA stayed open.
fn known_now(id: &str) -> Option<Found> {
    let game = known(id)?;
    if matches!(&game.launch, Launch::Program { exe, .. } if !exe.is_file()) {
        return scan(&HashMap::new()).into_iter().find(|g| g.id == id).or(Some(game));
    }
    Some(game)
}

/// Which games (played last first; whether each is a favourite, and runs) get a cover: what a
/// shelf can show (see `shelf` in the page), the first games, what runs, and the first favourites,
/// which it puts in place of older games. Not every favourite: there can be dozens, each cover
/// tens of KB.
fn with_covers(games: impl IntoIterator<Item = (bool, bool)>) -> Vec<bool> {
    let mut favourites_before = 0;
    games
        .into_iter()
        .enumerate()
        .map(|(index, (favourite, runs))| {
            let covered = index < MOST_COVERS || runs || (favourite && favourites_before < MOST_COVERS);
            favourites_before += usize::from(favourite);
            covered
        })
        .collect()
}

fn library<R: Runtime>(app: &AppHandle<R>) -> Vec<LibraryGame> {
    let record = read_record(app);
    let favourites: HashSet<&String> = record.favourites.iter().collect();
    let games = scan(&record.launched);
    let running = running_now(&games);
    let covered = with_covers(games.iter().map(|game| (favourites.contains(&game.id), running.contains_key(&game.id))));
    games
        .into_iter()
        .enumerate()
        .map(|(index, game)| {
            let favourite = favourites.contains(&game.id);
            let with_cover = covered[index];
            let (mut cover, mut wide, mut square, mut has_art) = (None, false, false, false);
            if let Some((cache, appid)) = &game.steam_art {
                if with_cover {
                    if let Some((path, is_wide)) = crate::dock::steam::find_cover(cache, appid) {
                        cover = art_url(&path, if is_wide { WIDE_BOX } else { COVER_BOX }, Format::Jpeg);
                        wide = is_wide && cover.is_some();
                    }
                }
                has_art = find_art(cache, appid, "library_hero", "jpg").is_some() || find_art(cache, appid, "logo", "png").is_some();
            }
            if let (None, true, Some(logo)) = (&cover, with_cover, &game.logo) {
                cover = art_url(logo, SQUARE_BOX, Format::Png);
                square = cover.is_some();
            }
            let icon = if cover.is_none() && with_cover { game.icon_from.as_deref().and_then(|p| icon_url(p)) } else { None };
            LibraryGame { id: game.id, name: game.name, source: game.source, cover, wide, square, icon, has_art, last_played: game.last_played, playtime: game.playtime, installed: true, ready: game.ready, favourite }
        })
        .collect()
}

fn art(game: &Found) -> GameArt {
    let Some((cache, appid)) = &game.steam_art else { return GameArt { hero: None, logo: None } };
    let hero = find_art(cache, appid, "library_hero", "jpg").and_then(|path| art_url(&path, HERO_BOX, Format::Jpeg));
    let logo = find_art(cache, appid, "logo", "png").and_then(|path| art_url(&path, LOGO_BOX, Format::Png));
    GameArt { hero, logo }
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Format {
    Jpeg,
    Png,
}

/// Pictures made before: (file, box, format) → (when the file changed, the data URL).
type ArtCache = HashMap<(PathBuf, (i32, i32), Format), (i64, String)>;
static ART: Mutex<Option<ArtCache>> = Mutex::new(None);
static ICONS: Mutex<Option<HashMap<PathBuf, Option<String>>>> = Mutex::new(None);

fn art_url(path: &Path, size: (i32, i32), format: Format) -> Option<String> {
    let changed = millis(std::fs::metadata(path).ok()?.modified().ok()?)?;
    let key = (path.to_path_buf(), size, format);
    if let Some((at, url)) = ART.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        if *at == changed {
            return Some(url.clone());
        }
    }
    let url = thumbnail(path, size.0, size.1, format).ok()?;
    let mut cache = ART.lock().unwrap_or_else(|p| p.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    if cache.len() > 160 {
        cache.clear();
    }
    cache.insert(key, (changed, url.clone()));
    Some(url)
}

fn icon_url(path: &Path) -> Option<String> {
    if let Some(url) = ICONS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(path) {
        return url.clone();
    }
    let url = if path.is_file() { crate::shell::icon_data_url(path, ICON_SIZE).ok() } else { None };
    ICONS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).insert(path.to_path_buf(), url.clone());
    url
}

/// A picture shrunk by Windows' thumbnailer to fit `width`×`height`: a JPEG, or a PNG that
/// keeps its transparency (logos).
#[cfg(windows)]
fn thumbnail(path: &Path, width: i32, height: i32, format: Format) -> Result<String, String> {
    use base64::Engine;
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

    let (w, h, mut pixels) = crate::shell::with_com(true, || {
        // SAFETY: COM is initialized for this closure; the HBITMAP GetImage hands out is ours and
        // deleted below; the pixel buffer is as large as the bitmap GetDIBits copies into it.
        unsafe {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.to_string_lossy().replace('/', "\\")), None).map_err(|e| e.message().to_string())?;
            let bitmap = factory.GetImage(SIZE { cx: width, cy: height }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).map_err(|e| e.message().to_string())?;
            let mut info_bitmap = BITMAP::default();
            let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info_bitmap as *mut BITMAP as *mut c_void));
            let (w, h) = (info_bitmap.bmWidth, info_bitmap.bmHeight.abs());
            if read == 0 || w <= 0 || h <= 0 || w > 4096 || h > 4096 {
                let _ = DeleteObject(bitmap.into());
                return Err("Kein Bild".into());
            }
            let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            if lines == 0 {
                return Err("Kein Bild".into());
            }
            Ok((w as u32, h as u32, pixels))
        }
    })?;
    let data = match format {
        Format::Jpeg => {
            // BGRA → RGB (a photo: its alpha says nothing).
            let rgb: Vec<u8> = pixels.chunks_exact(4).flat_map(|px| [px[2], px[1], px[0]]).collect();
            let mut jpeg = Vec::with_capacity(rgb.len() / 10);
            jpeg_encoder::Encoder::new(&mut jpeg, if width > 600 { 74 } else { 78 }).encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| e.to_string())?;
            format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg))
        }
        Format::Png => {
            crate::shell::bgra_premultiplied_to_rgba(&mut pixels);
            let png = crate::shell::encode_png(w, h, &pixels)?;
            format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
        }
    };
    Ok(data)
}

#[cfg(not(windows))]
fn thumbnail(_path: &Path, _width: i32, _height: i32, _format: Format) -> Result<String, String> {
    Err("Bilder brauchen Windows".into())
}

// ---------------------------------------------------------------------------
// Starting a game
// ---------------------------------------------------------------------------

/// A launcher link of the shapes NOVA builds, and nothing else.
pub fn link_allowed(link: &str) -> bool {
    if let Some(appid) = link.strip_prefix("steam://rungameid/") {
        return digits(appid);
    }
    if let Some(rest) = link.strip_prefix("uplay://launch/") {
        return rest.strip_suffix("/0").is_some_and(digits);
    }
    if let Some(rest) = link.strip_prefix("com.epicgames.launcher://apps/") {
        return rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'%' | b'-' | b'_' | b'.' | b'?' | b'=' | b'&')) && !rest.is_empty();
    }
    false
}

/// The program still lies inside its game's folder (after resolving links and `..`).
fn program_allowed(exe: &Path, root: &Path) -> bool {
    let (Ok(exe), Ok(root)) = (exe.canonicalize(), root.canonicalize()) else { return false };
    exe.is_file() && is_exe(&exe) && exe.starts_with(&root)
}

fn start(launch: &Launch) -> CommandResult<()> {
    match launch {
        Launch::Link(link) if link_allowed(link) => {
            if link.starts_with("uplay://") {
                crate::shell::run_program(link, "")
            } else {
                crate::shell::open_system_link_owned(link)
            }
        }
        Launch::Link(_) => Err("Dieses Spiel lässt sich so nicht starten".into()),
        Launch::App(aumid) if xbox::aumid_allowed(aumid) => crate::shell::open_path(Path::new(&format!("{}{aumid}", crate::apps::PACKAGED_PREFIX))).map_err(|_| "Windows konnte das Spiel nicht starten".to_string()),
        Launch::App(_) => Err("Dieses Spiel lässt sich so nicht starten".into()),
        Launch::Program { exe, dir, root, args } => {
            if !program_allowed(exe, root) {
                return Err("Das Spiel ist nicht mehr da, wo es war".into());
            }
            run_in(exe, args, if dir.is_dir() { dir } else { root })
        }
    }
}

/// Starts a program in its own folder, the way Explorer would (games look for their files
/// next to them). Doesn't wait for it.
#[cfg(windows)]
fn run_in(exe: &Path, args: &str, dir: &Path) -> CommandResult<()> {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    crate::shell::with_com(true, || {
        // SAFETY: valid NUL-terminated wide strings for the duration of the call.
        let result = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(exe.as_os_str()), &HSTRING::from(args), &HSTRING::from(dir.as_os_str()), SW_SHOWNORMAL) };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Windows konnte das Spiel nicht starten (Fehler {})", result.0 as isize))
        }
    })
}

#[cfg(not(windows))]
fn run_in(_exe: &Path, _args: &str, _dir: &Path) -> CommandResult<()> {
    Err("Spiele starten braucht Windows".into())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("Nur im Hauptfenster".into())
    }
}

/// The installed games of every launcher found, played last first, with covers for the first
/// ones and every favourite.
#[tauri::command]
pub async fn games_library<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Vec<LibraryGame>> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || library(&app)).await.map_err(|e| e.to_string())
}

/// A game's hero picture and logo (Steam's cache), for the one in focus.
#[tauri::command]
pub async fn games_art<R: Runtime>(window: WebviewWindow<R>, id: String) -> CommandResult<GameArt> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || known(&id).map(|game| art(&game)).ok_or_else(|| "Unbekanntes Spiel".to_string())).await.map_err(|e| e.to_string())?
}

/// The processes of the games given that run now: id → process ids. Always with every game
/// known, also when only one matters: a game inside another's folder is not the other one.
fn running_now(games: &[Found]) -> HashMap<String, Vec<u32>> {
    let roots: Vec<(String, Vec<PathBuf>)> = games.iter().map(|game| (game.id.clone(), game.roots.clone())).collect();
    let folders = running::game_folders(&roots, &running::wide_folders());
    if folders.is_empty() {
        return HashMap::new();
    }
    let found = running::match_processes(&running::processes(), &folders);
    if found.is_empty() {
        return found;
    }
    let packaged: HashSet<String> = games.iter().filter(|game| matches!(game.launch, Launch::App(_))).map(|game| game.id.clone()).collect();
    running::awake(found, &packaged, &running::windowed(), running::loading)
}

/// Which of the games handed out run right now (ids, sorted). Cheap enough to ask every few
/// seconds while the Start screen is open: one look at the process list.
#[tauri::command]
pub async fn games_running<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Vec<String>> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(|| running::ids(&running_now(&known_games()))).await.map_err(|e| e.to_string())
}

/// Starts a game handed out by `games_library`, through its launcher or its own program. When
/// it runs already, its window comes to the front instead: never a second copy.
#[tauri::command]
pub async fn games_launch<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<Outcome> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let game = known_now(&id).ok_or_else(|| "Unbekanntes Spiel".to_string())?;
        if let Some(pids) = running_now(&known_games()).remove(&game.id) {
            return Ok(if running::bring_forward(&pids) { Outcome::Focused } else { Outcome::Running });
        }
        {
            // Checked and noted in one go: two starts at the same moment can't both pass.
            let mut last = LAST_START.lock().unwrap_or_else(|p| p.into_inner());
            let now = std::time::Instant::now();
            if repeated_start(last.as_ref(), &game.id, now) {
                return Ok(Outcome::Started);
            }
            *last = Some((game.id.clone(), now));
        }
        if let Err(error) = start(&game.launch) {
            let mut last = LAST_START.lock().unwrap_or_else(|p| p.into_inner());
            if last.as_ref().is_some_and(|(started, _)| *started == game.id) {
                *last = None;
            }
            return Err(error);
        }
        let _record = RECORD_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut record = read_record(&app);
        note_launch(&mut record, &game.id, now_millis());
        if let Some(known) = KNOWN.lock().unwrap_or_else(|p| p.into_inner()).as_mut().and_then(|k| k.get_mut(&game.id)) {
            known.last_played = Some(now_millis());
        }
        // The game runs either way; a full settings store only costs its "played last".
        let _ = write_record(&app, &record);
        Ok(Outcome::Started)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Marks a game as a favourite (or not); returns the favourites, newest first.
#[tauri::command]
pub async fn games_favourite<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, on: bool) -> CommandResult<Vec<String>> {
    only_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !valid_id(&id) {
            return Err("Unbekanntes Spiel".to_string());
        }
        // Taking one away always works; adding needs a game NOVA knows.
        if on && known(&id).is_none() {
            return Err("Unbekanntes Spiel".to_string());
        }
        let _record = RECORD_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut record = read_record(&app);
        set_favourite(&mut record, &id, on);
        write_record(&app, &record)?;
        Ok(record.favourites)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nova-games-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ids_and_names() {
        assert!(valid_id("steam:730") && valid_id("epic:Fortnite") && valid_id("roblox") && valid_id("ea:E8D752CF-2FCC-470D"));
        assert!(!valid_id("") && !valid_id("steam:7 30") && !valid_id("a:b:c") && !valid_id("x/../y") && !valid_id(&"a".repeat(81)));
        assert_eq!(id_part("{E8D752CF-2FCC}"), "E8D752CF-2FCC");
        assert_eq!(clean_name("Rocket League®"), "Rocket League");
        assert_eq!(clean_name("South Park™:  The Fractured But Whole™ "), "South Park: The Fractured But Whole");
        assert_eq!(clean_name("'AFOP'"), "AFOP");
    }

    #[test]
    fn keeps_relative_paths_inside_their_folder() {
        let root = Path::new("E:\\Games\\X");
        assert_eq!(inside(root, "Bin/Win64/game.exe"), Some(root.join("Bin\\Win64\\game.exe")));
        assert_eq!(inside(root, "\"game.exe\""), Some(root.join("game.exe")));
        assert_eq!(inside(root, "../evil.exe"), None);
        assert_eq!(inside(root, "C:\\Windows\\notepad.exe"), None);
        assert_eq!(inside(root, "\\Windows\\x.exe"), None);
        assert_eq!(inside(root, ""), None);
    }

    #[test]
    fn allows_only_the_links_nova_builds() {
        assert!(link_allowed("steam://rungameid/730"));
        assert!(link_allowed("uplay://launch/4740/0"));
        assert!(link_allowed("com.epicgames.launcher://apps/fn%3A4fe75bbc5a674f4f9b356b5c90567da5%3AFortnite?action=launch&silent=true"));
        assert!(!link_allowed("steam://rungameid/730;calc"));
        assert!(!link_allowed("uplay://launch/4740/1"));
        assert!(!link_allowed("uplay://launch/x/0"));
        assert!(!link_allowed("com.epicgames.launcher://apps/fn x"));
        assert!(!link_allowed("file:///C:/Windows/System32/calc.exe"));
        assert!(!link_allowed("https://example.com"));
    }

    #[test]
    fn reads_the_ea_installer_manifest() {
        let xml = r#"<?xml version='1.0' encoding='utf-8'?>
<DiPManifest version="4.0">
  <gameTitles>
    <gameTitle locale="en_US">A Way Out</gameTitle>
    <gameTitle locale="de_DE">A Way Out &amp; Friends</gameTitle>
  </gameTitles>
  <runtime>
    <launcher uid="2-2">
      <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\Hazelight\AWayOut\Install Dir]Haze1\Binaries\Win64\AWayOut_friend.exe</filePath>
      <parameters />
      <trial>1</trial>
    </launcher>
    <launcher uid="1-2">
      <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\Hazelight\AWayOut\Install Dir]Haze1\Binaries\Win64\AWayOut.exe</filePath>
      <parameters>-nosplash</parameters>
      <trial>0</trial>
    </launcher>
  </runtime>
</DiPManifest>"#;
        let manifest = parse_ea_manifest(xml).unwrap();
        assert_eq!(manifest, EaManifest { title: Some("A Way Out & Friends".into()), exe: "Haze1\\Binaries\\Win64\\AWayOut.exe".into(), args: "-nosplash".into() });
        // Only a trial: still the one to start.
        let only_trial = xml.replace("<trial>0</trial>", "<trial>1</trial>");
        assert_eq!(parse_ea_manifest(&only_trial).unwrap().exe, "Haze1\\Binaries\\Win64\\AWayOut_friend.exe");
        // Older manifests: no trial tag, a plain path.
        assert_eq!(parse_ea_manifest("<runtime><launcher><filePath>Game.exe</filePath></launcher></runtime>").unwrap().exe, "Game.exe");
        assert!(parse_ea_manifest("<runtime><launcher><filePath>readme.txt</filePath></launcher></runtime>").is_none());
        assert!(parse_ea_manifest("kaputt").is_none());
    }

    fn proto_message(fields: &[(u64, Result<u64, &[u8]>)]) -> Vec<u8> {
        fn put(out: &mut Vec<u8>, mut value: u64) {
            while value >= 0x80 {
                out.push((value as u8) | 0x80);
                value >>= 7;
            }
            out.push(value as u8);
        }
        let mut out = Vec::new();
        for (number, value) in fields {
            match value {
                Ok(v) => {
                    put(&mut out, number << 3);
                    put(&mut out, *v);
                }
                Err(bytes) => {
                    put(&mut out, (number << 3) | 2);
                    put(&mut out, bytes.len() as u64);
                    out.extend_from_slice(bytes);
                }
            }
        }
        out
    }

    #[test]
    fn reads_ubisofts_configuration_cache() {
        let plain = "version: 2.0\r\nroot:\r\n  name: 'South Park™: The Fractured But Whole™'\r\n  thumb_image: l1\r\n  start_game:\r\n    online:\r\n      name: nope\r\n";
        let keyed = "version: 2.0\nroot:\n  name: l1\n  sort_string: 'Avatar: Frontiers of Pandora™'\n  thumb_image: x.jpg\nlocalizations:\n  default:\n    l1: Avatar Frontiers of Pandora™\n  zh-CN:\n    l1: 阿凡达\n";
        assert_eq!(ubisoft_yaml_name(plain).as_deref(), Some("South Park™: The Fractured But Whole™"));
        assert_eq!(ubisoft_yaml_name(keyed).as_deref(), Some("Avatar Frontiers of Pandora™"));
        assert_eq!(ubisoft_yaml_name(&keyed.replace("    l1: Avatar Frontiers of Pandora™\n", "")).as_deref(), Some("Avatar: Frontiers of Pandora™"));
        assert_eq!(ubisoft_yaml_name("root:\n  name: 'It''s Me'\n").as_deref(), Some("It's Me"));
        assert_eq!(ubisoft_yaml_name("nothing: here"), None);
        let first = proto_message(&[(1, Ok(3088)), (2, Ok(3088)), (3, Err(plain.as_bytes()))]);
        let second = proto_message(&[(1, Ok(4740)), (3, Err(keyed.as_bytes()))]);
        let cache = proto_message(&[(1, Err(&first)), (1, Err(&second)), (2, Ok(7))]);
        let names = ubisoft_names(&cache);
        assert_eq!(names.get("3088").map(|n| clean_name(n)).as_deref(), Some("South Park: The Fractured But Whole"));
        assert_eq!(names.get("4740").map(|n| clean_name(n)).as_deref(), Some("Avatar Frontiers of Pandora"));
        // Broken bytes: what came before stays, nothing panics.
        let mut broken = cache.clone();
        broken.truncate(cache.len() - 30);
        assert!(ubisoft_names(&broken).contains_key("3088"));
        assert!(ubisoft_names(&[0xff, 0xff, 0xff]).is_empty());
    }

    #[test]
    fn reads_gog_play_tasks() {
        let info = r#"{"gameId":"1207658924","name":"The Witcher: Enhanced Edition","playTasks":[{"category":"document","path":"manual.pdf","type":"FileTask"},{"isPrimary":true,"path":"System/witcher.exe","arguments":"-dx11","workingDir":"System","type":"FileTask"},{"type":"URLTask","link":"https://gog.com","isPrimary":false}]}"#;
        assert_eq!(parse_gog_info(info), Some(GogInfo { id: "1207658924".into(), name: "The Witcher: Enhanced Edition".into(), exe: "System/witcher.exe".into(), args: "-dx11".into(), dir: "System".into() }));
        assert!(parse_gog_info(&info.replace("System/witcher.exe", "manual.txt")).is_none());
        assert!(parse_gog_info(&info.replace("1207658924", "12a")).is_none());
        assert!(parse_gog_info("{}").is_none());
    }

    #[test]
    fn picks_rockstars_own_starter() {
        let root = Path::new("D:\\Rockstar\\GTAV");
        let files = vec!["GTA5.exe".to_string(), "PlayGTAV.exe".to_string(), "x64a.rpf".to_string()];
        assert_eq!(rockstar_program(&files, None, root).as_deref(), Some("PlayGTAV.exe"));
        let icon = root.join("GTA5.exe");
        assert_eq!(rockstar_program(&files[..1], Some(&icon), root).as_deref(), Some("GTA5.exe"));
        assert_eq!(rockstar_program(&files[..1], Some(Path::new("C:\\Other\\x.exe")), root), None);
        assert_eq!(rockstar_program(&[], None, root), None);
        assert_eq!(icon_program("\"E:\\AWayOut\\Haze1\\AWayOut.exe\",0"), Some(PathBuf::from("E:\\AWayOut\\Haze1\\AWayOut.exe")));
        assert_eq!(icon_program("C:\\x\\Roblox.exe,0"), Some(PathBuf::from("C:\\x\\Roblox.exe")));
        assert_eq!(icon_program("C:/Ubi/data/6d03.ico"), Some(PathBuf::from("C:\\Ubi\\data\\6d03.ico")));
        assert_eq!(icon_program("MsiExec.exe /X{1}"), None);
    }

    #[test]
    fn reads_when_roblox_was_played() {
        // 2026-12-14 15:51:30 UTC.
        assert_eq!(roblox_log_time("0.750.0.7502041_20261214T155130Z_Player_4DE22_last.log"), Some(1_797_263_490_000));
        assert_eq!(roblox_log_time("0.750.0.7502041_19700101T000001Z_Player_4DE22_last.log"), Some(1000));
        assert_eq!(roblox_log_time("0.750.0.7502041_20261214T155131Z_Player_CFE89_CrashHandler_last.log"), None);
        assert_eq!(roblox_log_time("0.750.0.7502041_20261214T155131Z_Studio_CFE89_last.log"), None);
        assert_eq!(roblox_log_time("0.750_20261314T155130Z_Player_x.log"), None);
        assert_eq!(roblox_log_time("nonsense_Player_.log"), None);
    }

    #[test]
    fn finds_unreal_projects() {
        assert_eq!(unreal_projects("FortniteGame/Binaries/Win64/FortniteBootstrapper.exe", &[]), vec!["FortniteGame"]);
        assert_eq!(unreal_projects("Launch_HLL.exe", &["Engine".into(), "HLL".into()]), vec!["HLL"]);
        assert_eq!(unreal_projects("Haze1\\Binaries\\Win64\\AWayOut.exe", &["Haze1".into(), "Engine".into()]), vec!["Haze1"]);
        assert!(unreal_projects("Binaries/Win64/Launcher.exe", &[]).is_empty());
    }

    #[test]
    fn reads_steam_art_in_both_layouts() {
        let cache = temp("art");
        std::fs::create_dir_all(cache.join("10").join("abc")).unwrap();
        std::fs::create_dir_all(cache.join("20")).unwrap();
        std::fs::write(cache.join("10").join("abc").join("library_hero.jpg"), b"x").unwrap();
        std::fs::write(cache.join("10").join("abc").join("library_hero_blur.jpg"), b"x").unwrap();
        std::fs::write(cache.join("20").join("library_hero_blur.jpg"), b"x").unwrap();
        std::fs::write(cache.join("20").join("logo_german.png"), b"x").unwrap();
        std::fs::write(cache.join("30_library_hero.jpg"), b"x").unwrap();
        assert_eq!(find_art(&cache, "10", "library_hero", "jpg"), Some(cache.join("10").join("abc").join("library_hero.jpg")));
        assert_eq!(find_art(&cache, "20", "library_hero", "jpg"), None, "the blurred copy isn't the picture");
        assert_eq!(find_art(&cache, "20", "logo", "png"), Some(cache.join("20").join("logo_german.png")));
        assert_eq!(find_art(&cache, "30", "library_hero", "jpg"), Some(cache.join("30_library_hero.jpg")));
        assert_eq!(find_art(&cache, "../10", "library_hero", "jpg"), None);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn reads_a_steam_library_with_play_times() {
        let steam = temp("steam");
        let apps = steam.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(steam.join("userdata").join("123").join("config")).unwrap();
        std::fs::write(apps.join("appmanifest_730.acf"), "\"AppState\" { \"appid\" \"730\" \"name\" \"Counter-Strike 2\" \"StateFlags\" \"4\" \"installdir\" \"Counter-Strike Global Offensive\" \"LastPlayed\" \"100\" }").unwrap();
        std::fs::write(apps.join("appmanifest_228980.acf"), "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" \"StateFlags\" \"4\" }").unwrap();
        std::fs::write(apps.join("appmanifest_440.acf"), "\"AppState\" { \"appid\" \"440\" \"name\" \"Team Fortress 2\" \"StateFlags\" \"6\" }").unwrap();
        std::fs::write(steam.join("userdata").join("123").join("config").join("localconfig.vdf"), "\"UserLocalConfigStore\" { \"apptickets\" { \"730\" \"SECRET\" } \"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"730\" { \"LastPlayed\" \"1790449232\" \"Playtime\" \"2606\" } } } } } }").unwrap();
        let mut games = steam_games_in(&steam);
        sort_found(&mut games);
        assert_eq!(games.len(), 2);
        let cs = &games[0];
        assert_eq!((cs.id.as_str(), cs.name.as_str(), cs.last_played, cs.playtime, cs.ready), ("steam:730", "Counter-Strike 2", Some(1_790_449_232_000), Some(2606), true));
        assert_eq!(cs.launch, Launch::Link("steam://rungameid/730".into()));
        assert_eq!(cs.roots, vec![apps.join("common").join("Counter-Strike Global Offensive")], "its folder: what runs from there is the game");
        assert!(!format!("{games:?}").contains("SECRET"));
        assert!(!games[1].ready, "an update is waiting");
        assert!(games[1].roots.is_empty(), "no installdir, no folder");
        assert_eq!(steam_install_dir("\"AppState\" { \"installdir\" \"..\\\\evil\" }").and_then(|dir| inside(&apps, &dir)), None, "never outside steamapps\\common");
        let _ = std::fs::remove_dir_all(&steam);
    }

    #[test]
    fn reads_epic_install_folders() {
        let item = r#"{"DisplayName":"Fortnite","AppName":"Fortnite","InstallLocation":"E:\\Fortnite","LaunchExecutable":"FortniteGame/Binaries/Win64/FortniteBootstrapper.exe"}"#;
        assert_eq!(epic_install(item), Some(("Fortnite".into(), "Fortnite".into(), PathBuf::from("E:\\Fortnite"), "FortniteGame/Binaries/Win64/FortniteBootstrapper.exe".into())));
        assert_eq!(epic_install("{}"), None);
    }

    #[test]
    fn programs_must_stay_in_their_folder() {
        let root = temp("program");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("game.exe"), b"MZ").unwrap();
        std::fs::write(root.join("readme.txt"), b"x").unwrap();
        assert!(program_allowed(&root.join("bin").join("game.exe"), &root));
        assert!(!program_allowed(&root.join("readme.txt"), &root));
        assert!(!program_allowed(&root.join("bin").join("missing.exe"), &root));
        assert!(!program_allowed(&root.join("bin").join("..").join("..").join("x.exe"), &root));
        let other = temp("program-other");
        std::fs::write(other.join("evil.exe"), b"MZ").unwrap();
        assert!(!program_allowed(&other.join("evil.exe"), &root));
        // A refused start never reaches Windows.
        let refused = Launch::Program { exe: other.join("evil.exe"), dir: root.clone(), root: root.clone(), args: String::new() };
        assert!(start(&refused).is_err());
        assert!(start(&Launch::Link("file:///C:/Windows/notepad.exe".into())).is_err());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn keeps_favourites_and_launches_tidy() {
        let mut record = Record::default();
        set_favourite(&mut record, "steam:730", true);
        set_favourite(&mut record, "epic:Fortnite", true);
        set_favourite(&mut record, "steam:730", true);
        assert_eq!(record.favourites, vec!["steam:730", "epic:Fortnite"]);
        set_favourite(&mut record, "epic:Fortnite", false);
        assert_eq!(record.favourites, vec!["steam:730"]);
        record.favourites.push("bad id!".into());
        assert_eq!(tidy_favourites(&record.favourites), vec!["steam:730"]);
        for i in 0..(MOST_LAUNCHES as i64 + 20) {
            note_launch(&mut record, &format!("steam:{i}"), i);
        }
        assert_eq!(record.launched.len(), MOST_LAUNCHES);
        assert!(record.launched.contains_key(&format!("steam:{}", MOST_LAUNCHES + 19)) && !record.launched.contains_key("steam:0"));
        let parsed: Record = serde_json::from_str("{\"favourites\":[\"roblox\"]}").unwrap();
        assert_eq!(parsed.favourites, vec!["roblox"]);
    }

    #[test]
    fn sorts_the_last_played_first() {
        let game = |name: &str, last: Option<i64>| Found { id: name.into(), name: name.into(), source: "steam", launch: Launch::Link(String::new()), last_played: last, playtime: None, ready: true, steam_art: None, icon_from: None, roots: Vec::new(), logo: None };
        let mut games = vec![game("b", None), game("Zelda", Some(5)), game("a", None), game("Portal", Some(9))];
        sort_found(&mut games);
        assert_eq!(games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), vec!["Portal", "Zelda", "a", "b"]);
    }

    #[test]
    fn covers_only_what_a_shelf_can_show() {
        // 20 games; favourites at 3, 17 and 18: the first 16 and the two old favourites.
        let mut games = vec![(false, false); 20];
        for i in [3, 17, 18] {
            games[i].0 = true;
        }
        let covered = with_covers(games.clone());
        assert!(covered[..16].iter().all(|&c| c) && !covered[16] && covered[17] && covered[18] && !covered[19]);
        // Forty old favourites: covers for the first sixteen of them only.
        let covered = with_covers((0..60).map(|i| (i >= 20, false)));
        assert_eq!(covered.iter().filter(|&&c| c).count(), MOST_COVERS * 2);
        assert!(covered[35] && !covered[36]);
        // One that runs stands first on the shelf, however long ago it was played.
        games[19].1 = true;
        assert!(with_covers(games)[19]);
    }

    fn found(id: &str, source: &'static str, roots: Vec<PathBuf>) -> Found {
        Found { id: id.into(), name: id.into(), source, launch: Launch::Link(String::new()), last_played: None, playtime: None, ready: true, steam_art: None, icon_from: None, roots, logo: None }
    }

    #[test]
    fn reads_an_old_ea_manifest_in_utf_16() {
        let root = temp("ea-utf16");
        std::fs::create_dir_all(root.join("__Installer")).unwrap();
        std::fs::write(root.join("Game.exe"), b"MZ").unwrap();
        let text = "<?xml version=\"1.0\" encoding=\"utf-16\"?><game><runtime><launcher uid=\"1\"><filePath>[HKEY_LOCAL_MACHINE\\SOFTWARE\\EA Games\\Old\\Install Dir]Game.exe</filePath></launcher></runtime></game>";
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(root.join("__Installer").join("installerdata.xml"), bytes).unwrap();
        let entry = Uninstall { key: "{AAAA-1}".into(), name: "Altes Spiel".into(), publisher: "Electronic Arts".into(), location: root.to_string_lossy().into_owned(), icon: String::new() };
        let games = ea_games(&[entry]);
        assert_eq!(games.iter().map(|g| (g.id.as_str(), g.name.as_str())).collect::<Vec<_>>(), vec![("ea:AAAA-1", "Altes Spiel")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_game_with_two_launchers_is_one_game() {
        let steam = found("steam:271590", "steam", vec![PathBuf::from("D:\\Steam\\steamapps\\common\\Grand Theft Auto V")]);
        let gog = found("gog:1", "gog", vec![PathBuf::from("D:\\GOG\\Collection")]);
        let games = vec![steam, gog];
        assert!(found_before(&games, &found("rockstar:Grand-Theft-Auto-V", "rockstar", vec![PathBuf::from("d:/steam/steamapps/common/Grand Theft Auto V/")])));
        assert!(!found_before(&games, &found("rockstar:Red-Dead-Redemption-2", "rockstar", vec![PathBuf::from("D:\\Games\\RDR2")])));
        // Two games of one launcher may share a folder (GOG's collections).
        assert!(!found_before(&games, &found("gog:2", "gog", vec![PathBuf::from("D:\\GOG\\Collection")])));
        assert!(!found_before(&games, &found("roblox", "roblox", Vec::new())));
    }

    #[test]
    fn knows_a_games_real_folder_behind_a_link() {
        let dir = temp("links");
        let real = dir.join("real").join("Game");
        std::fs::create_dir_all(&real).unwrap();
        // Nothing to add for a plain folder (the temporary folder itself may be a short name), …
        let plain = with_real_folders(with_real_folders(vec![real.clone()]));
        assert_eq!(plain, with_real_folders(vec![real.clone()]));
        assert!(plain.iter().all(|root| !root.to_string_lossy().starts_with(r"\\?\")));
        // … the real one beside a link to it, and no trouble with one that is gone.
        #[cfg(windows)]
        {
            let link = dir.join("link");
            let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(dir.join("real")).output().is_ok_and(|out| out.status.success());
            if made {
                let roots = with_real_folders(vec![link.join("Game")]);
                assert_eq!(roots.len(), 2, "{roots:?}");
                assert!(running::folder_key(&roots[1]).unwrap().ends_with("\\real\\game\\"), "{roots:?}");
                let _ = std::fs::remove_dir(&link);
            }
        }
        assert_eq!(with_real_folders(vec![dir.join("gone")]), vec![dir.join("gone")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_right_after_the_same_start_is_the_same_click() {
        let now = std::time::Instant::now();
        let last = ("steam:730".to_string(), now);
        assert!(repeated_start(Some(&last), "steam:730", now + std::time::Duration::from_millis(300)));
        assert!(!repeated_start(Some(&last), "steam:730", now + SAME_START));
        assert!(!repeated_start(Some(&last), "roblox", now));
        assert!(!repeated_start(None, "steam:730", now));
    }

    #[test]
    fn survives_impossible_steam_times() {
        let steam = temp("steam-times");
        let apps = steam.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(steam.join("userdata").join("7").join("config")).unwrap();
        std::fs::write(apps.join("appmanifest_10.acf"), "\"AppState\" { \"appid\" \"10\" \"name\" \"Huge\" \"StateFlags\" \"4\" \"LastPlayed\" \"18446744073709551615\" }").unwrap();
        std::fs::write(apps.join("appmanifest_20.acf"), "\"AppState\" { \"appid\" \"20\" \"name\" \"Big\" \"StateFlags\" \"4\" }").unwrap();
        std::fs::write(steam.join("userdata").join("7").join("config").join("localconfig.vdf"), "\"UserLocalConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"20\" { \"LastPlayed\" \"9223372036854775807\" } } } } } }").unwrap();
        let games = steam_games_in(&steam);
        assert_eq!(games.len(), 2);
        assert!(games.iter().all(|g| g.last_played.is_none()), "{games:?}");
        let _ = std::fs::remove_dir_all(&steam);
    }

    #[test]
    fn passes_over_steam_files_nested_too_deep_to_read() {
        assert!(shallow("\"AppState\" { \"appid\" \"10\" \"UserConfig\" { \"x\" \"{{{{\" } }"));
        assert!(shallow(&format!("\"a\" \"{}\"", "{".repeat(500))), "braces in quoted text are text");
        assert!(shallow(&format!("\"a\" \"\\\"{}\"", "{".repeat(500))), "an escaped quote doesn't end the text");
        assert!(!shallow(&"{".repeat(DEEPEST_BLOCKS + 1)));
        // A planted manifest of nothing but blocks: passed over, not read until the stack runs out.
        let steam = temp("steam-deep");
        let apps = steam.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("appmanifest_10.acf"), format!("\"AppState\" {{ \"appid\" \"10\" \"name\" \"Deep\" {}", "{".repeat(1_000_000))).unwrap();
        std::fs::write(apps.join("appmanifest_20.acf"), "\"AppState\" { \"appid\" \"20\" \"name\" \"Fine\" \"StateFlags\" \"4\" }").unwrap();
        let games = steam_games_in(&steam);
        assert_eq!(games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), vec!["Fine"]);
        let _ = std::fs::remove_dir_all(&steam);
    }

    #[test]
    fn finds_the_newest_log_among_many() {
        let dir = temp("logs");
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for i in 0..450 {
            let file = std::fs::File::create(dir.join(format!("2024-01-{:04}-1.log.gz", i))).unwrap();
            file.set_modified(old + std::time::Duration::from_secs(i)).unwrap();
        }
        let newest = old + std::time::Duration::from_secs(90_000);
        std::fs::File::create(dir.join("latest.log")).unwrap().set_modified(newest).unwrap();
        assert_eq!(newest_file(&dir), millis(newest));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn passes_over_fixed_size_numbers_in_ubisofts_cache() {
        let yaml = "root:\n  name: Far Cry 6\n";
        let mut game = proto_message(&[(1, Ok(5266))]);
        // A fixed32 (field 4) and a fixed64 (field 5) before the text.
        game.extend_from_slice(&[(4 << 3) | 5, 1, 2, 3, 4, (5 << 3) | 1, 1, 2, 3, 4, 5, 6, 7, 8]);
        game.extend(proto_message(&[(3, Err(yaml.as_bytes()))]));
        let cache = proto_message(&[(1, Err(&game))]);
        assert_eq!(ubisoft_names(&cache).get("5266").map(String::as_str), Some("Far Cry 6"));
        // Cut inside a fixed number: what came before stays, nothing panics.
        assert!(proto_fields(&[(4 << 3) | 1, 1, 2]).is_empty());
    }

    /// On this PC: the real library (no starting), how long it takes and how big the answer is.
    /// `NOVA_GAMES_DUMP=<file>` writes it, with the first game's art, as JSON for picture tests.
    #[test]
    #[ignore]
    fn reads_the_real_library() {
        let started = std::time::Instant::now();
        let games = scan(&HashMap::new());
        println!("scan: {} games in {:?}", games.len(), started.elapsed());
        let looked = std::time::Instant::now();
        println!("running now: {:?} in {:?}", running::ids(&running_now(&games)), looked.elapsed());
        let mut out = Vec::new();
        for (index, game) in games.iter().enumerate() {
            let (mut cover, mut wide) = (None, false);
            if let Some((cache, appid)) = &game.steam_art {
                if index < MOST_COVERS {
                    if let Some((path, is_wide)) = crate::dock::steam::find_cover(cache, appid) {
                        cover = art_url(&path, if is_wide { WIDE_BOX } else { COVER_BOX }, Format::Jpeg);
                        wide = is_wide;
                    }
                }
            }
            let icon = if cover.is_none() { game.icon_from.as_deref().and_then(icon_url) } else { None };
            println!("{:<44} {:<9} last={:?} min={:?} ready={} cover={} icon={} launch={:?}", game.name, game.source, game.last_played, game.playtime, game.ready, cover.as_ref().map_or(0, |c| c.len()), icon.as_ref().map_or(0, |c| c.len()), game.launch);
            let art = if index < 6 { Some(art(game)) } else { None };
            out.push(serde_json::json!({ "id": game.id, "name": game.name, "source": game.source, "cover": cover, "wide": wide, "icon": icon, "hasArt": game.steam_art.is_some(), "lastPlayed": game.last_played, "playtime": game.playtime, "installed": true, "ready": game.ready, "favourite": false, "art": art.map(|a| serde_json::json!({ "hero": a.hero, "logo": a.logo })) }));
        }
        println!("with pictures: {:?}", started.elapsed());
        let json = serde_json::to_string(&out).unwrap();
        println!("{} KB", json.len() / 1024);
        if let Some(file) = std::env::var_os("NOVA_GAMES_DUMP") {
            std::fs::write(file, &json).unwrap();
        }
    }
}
