//! The dock's Steam widget: the games installed through Steam, the one played last first, with
//! their covers from Steam's own picture cache; a click starts one through Steam's link.
//!
//! Read: Steam's folder (HKCU\Software\Valve\Steam\SteamPath), its libraries
//! (steamapps\libraryfolders.vdf), each game's appmanifest_<id>.acf (name, size) and, when there,
//! when it was played last and for how long from userdata\<account>\config\localconfig.vdf. Of
//! that file only its `apps` block is taken: the rest holds the account's sign-in tickets, which
//! are skipped without being kept. Covers come from appcache\librarycache (both of Steam's
//! layouts), shrunk by Windows' thumbnailer to small JPEGs and kept in memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

type CommandResult<T> = Result<T, String>;

/// Covers sent along: the games played last (the card's grid and the tile).
const MOST_COVERS: usize = 11;
/// A portrait cover is shrunk to fit this (px): sharp at the card's size on a 150 % screen.
const COVER_BOX: (i32, i32) = (124, 186);
/// Steam's wide header, when there is no portrait art.
const WIDE_BOX: (i32, i32) = (232, 109);
/// localconfig.vdf can grow with an account's history; larger ones aren't read.
const LONGEST_CONFIG: u64 = 32 * 1024 * 1024;
/// Steam's own parts that show up beside the games.
const NOT_GAMES: &[&str] = &["steamworks common redistributables", "steam linux runtime", "steamvr", "proton ", "proton-", "steam controller configs"];

// ---------------------------------------------------------------------------
// Steam's text files (KeyValues, "VDF")
// ---------------------------------------------------------------------------

pub mod vdf {
    //! A tolerant reader of Valve's KeyValues text: `"key" "value"` and `"key" { … }`, keys and
    //! values quoted or not, `//` comments, `[$WIN32]` conditions (ignored). Broken text gives
    //! what could be read up to the break.

    use std::iter::Peekable;
    use std::str::CharIndices;

    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Text(String),
        Block(Vec<(String, Value)>),
    }

    impl Value {
        /// The first entry called `key` (any case).
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Block(entries) => entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
                Value::Text(_) => None,
            }
        }

        pub fn text(&self, key: &str) -> Option<&str> {
            match self.get(key)? {
                Value::Text(text) => Some(text),
                Value::Block(_) => None,
            }
        }

        #[cfg(test)]
        pub fn path(&self, keys: &[&str]) -> Option<&Value> {
            keys.iter().try_fold(self, |value, key| value.get(key))
        }

        pub fn entries(&self) -> &[(String, Value)] {
            match self {
                Value::Block(entries) => entries,
                Value::Text(_) => &[],
            }
        }
    }

    #[derive(Debug, PartialEq)]
    enum Token {
        Text(String),
        Open,
        Close,
    }

    struct Tokens<'a> {
        text: &'a str,
        chars: Peekable<CharIndices<'a>>,
    }

    impl<'a> Tokens<'a> {
        fn new(text: &'a str) -> Self {
            let text = text.strip_prefix('\u{feff}').unwrap_or(text);
            Tokens { text, chars: text.char_indices().peekable() }
        }
    }

    impl Iterator for Tokens<'_> {
        type Item = Token;

        fn next(&mut self) -> Option<Token> {
            loop {
                let (at, c) = self.chars.next()?;
                match c {
                    c if c.is_whitespace() => continue,
                    '{' => return Some(Token::Open),
                    '}' => return Some(Token::Close),
                    '/' if self.chars.peek().is_some_and(|(_, n)| *n == '/') => {
                        for (_, n) in self.chars.by_ref() {
                            if n == '\n' {
                                break;
                            }
                        }
                    }
                    '[' => {
                        for (_, n) in self.chars.by_ref() {
                            if n == ']' || n == '\n' {
                                break;
                            }
                        }
                    }
                    '"' => {
                        let mut text = String::new();
                        while let Some((_, n)) = self.chars.next() {
                            match n {
                                '"' => break,
                                '\\' => match self.chars.next() {
                                    Some((_, 'n')) => text.push('\n'),
                                    Some((_, 't')) => text.push('\t'),
                                    Some((_, e @ ('\\' | '"'))) => text.push(e),
                                    Some((_, other)) => {
                                        text.push('\\');
                                        text.push(other);
                                    }
                                    None => break,
                                },
                                n => text.push(n),
                            }
                        }
                        return Some(Token::Text(text));
                    }
                    _ => {
                        let mut end = at + c.len_utf8();
                        while let Some(&(i, n)) = self.chars.peek() {
                            if n.is_whitespace() || matches!(n, '{' | '}' | '"') {
                                break;
                            }
                            end = i + n.len_utf8();
                            self.chars.next();
                        }
                        return Some(Token::Text(self.text[at..end].to_string()));
                    }
                }
            }
        }
    }

    /// How deep blocks are read; deeper ones are passed over. A broken or planted file of nothing
    /// but `{` would otherwise use up the stack, which ends NOVA outright (no panic to catch).
    const DEEPEST: usize = 64;

    fn block(tokens: &mut Tokens, depth: usize) -> Vec<(String, Value)> {
        let mut entries = Vec::new();
        while let Some(token) = tokens.next() {
            match token {
                Token::Close => break,
                // A block without a key: read past it.
                Token::Open => skip(tokens),
                Token::Text(key) => match tokens.next() {
                    Some(Token::Text(value)) => entries.push((key, Value::Text(value))),
                    Some(Token::Open) if depth < DEEPEST => {
                        let inner = block(tokens, depth + 1);
                        entries.push((key, Value::Block(inner)));
                    }
                    Some(Token::Open) => skip(tokens),
                    Some(Token::Close) | None => break,
                },
            }
        }
        entries
    }

    /// Skips the rest of a block whose `{` was just read.
    fn skip(tokens: &mut Tokens) {
        let mut depth = 1usize;
        for token in tokens.by_ref() {
            match token {
                Token::Open => depth += 1,
                Token::Close => {
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
                Token::Text(_) => {}
            }
        }
    }

    /// The whole text, as a block.
    pub fn parse(text: &str) -> Value {
        let mut tokens = Tokens::new(text);
        let mut entries = Vec::new();
        // A stray `}` at the top doesn't end what follows.
        loop {
            entries.extend(block(&mut tokens, 0));
            if tokens.chars.peek().is_none() {
                break;
            }
        }
        Value::Block(entries)
    }

    /// Only the block at `path` (keys in any case, the first that fits at each level). The rest of
    /// the text is passed over without keeping any of it.
    pub fn parse_at(text: &str, path: &[&str]) -> Option<Value> {
        let mut tokens = Tokens::new(text);
        let mut depth = 0;
        while depth < path.len() {
            match tokens.next()? {
                Token::Close => return None,
                Token::Open => skip(&mut tokens),
                Token::Text(key) => match tokens.next()? {
                    Token::Open if key.eq_ignore_ascii_case(path[depth]) => depth += 1,
                    Token::Open => skip(&mut tokens),
                    Token::Text(_) => {}
                    Token::Close => return None,
                },
            }
        }
        Some(Value::Block(block(&mut tokens, path.len())))
    }
}

// ---------------------------------------------------------------------------
// The library
// ---------------------------------------------------------------------------

/// One installed game.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamGame {
    pub appid: String,
    pub name: String,
    /// On disk (bytes).
    pub size: u64,
    /// Unix seconds; None: never played.
    pub last_played: Option<i64>,
    /// Played in all, in minutes (when Steam notes it).
    pub minutes: Option<u64>,
    /// Ready to play (not waiting for an update or a download).
    pub ready: bool,
    /// A small JPEG data URL.
    pub cover: Option<String>,
    /// The cover is Steam's wide header (no portrait art in the cache).
    pub wide: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamLibrary {
    /// Steam is installed.
    pub found: bool,
    /// Played last first, then the rest by name.
    pub games: Vec<SteamGame>,
    pub total_size: u64,
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.len() <= 10 && text.bytes().all(|b| b.is_ascii_digit())
}

/// A game from its `appmanifest_*.acf` (Steam's own parts: None).
pub fn parse_manifest(text: &str) -> Option<SteamGame> {
    let root = vdf::parse(text);
    let state = root.get("AppState")?;
    let appid = state.text("appid").filter(|id| digits(id))?.to_string();
    let name = state.text("name")?.trim().to_string();
    let lower = name.to_lowercase();
    if name.is_empty() || NOT_GAMES.iter().any(|part| lower.starts_with(part)) || lower == "proton" {
        return None;
    }
    let number = |key: &str| state.text(key).and_then(|v| v.trim().parse::<u64>().ok());
    // StateFlags: 4 fully installed; 2 an update is waiting; 256, 512, 1024, 1048576 updating, paused, starting, downloading.
    let ready = number("StateFlags").is_some_and(|flags| flags & 4 != 0 && flags & (2 | 256 | 512 | 1024 | 1_048_576) == 0);
    Some(SteamGame { appid, name: name.chars().take(80).collect(), size: number("SizeOnDisk").unwrap_or(0), last_played: number("LastPlayed").filter(|&t| t > 0).map(|t| t as i64), minutes: None, ready, cover: None, wide: false })
}

/// The libraries of `libraryfolders.vdf` (its newer and its older shape).
pub fn library_folders(text: &str) -> Vec<PathBuf> {
    let root = vdf::parse(text);
    let Some(folders) = root.get("libraryfolders") else { return Vec::new() };
    folders
        .entries()
        .iter()
        .filter(|(key, _)| digits(key))
        .filter_map(|(_, value)| match value {
            vdf::Value::Block(_) => value.text("path").map(str::to_string),
            vdf::Value::Text(path) => Some(path.clone()),
        })
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Per game: when it was played last (Unix seconds) and for how many minutes, from an
/// account's `localconfig.vdf`.
pub fn play_times(text: &str) -> HashMap<String, (Option<i64>, Option<u64>)> {
    let Some(apps) = vdf::parse_at(text, &["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]) else { return HashMap::new() };
    apps.entries()
        .iter()
        .filter(|(appid, _)| digits(appid))
        .map(|(appid, app)| {
            let last = app.text("LastPlayed").and_then(|v| v.parse::<i64>().ok()).filter(|&t| t > 0);
            let minutes = app.text("Playtime").and_then(|v| v.parse::<u64>().ok());
            (appid.clone(), (last, minutes))
        })
        .filter(|(_, (last, minutes))| last.is_some() || minutes.is_some())
        .collect()
}

/// What every account on this PC played (the latest play of a game wins).
fn all_play_times(steam: &Path) -> HashMap<String, (Option<i64>, Option<u64>)> {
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
        for (appid, (last, minutes)) in play_times(&String::from_utf8_lossy(&bytes)) {
            let entry = merged.entry(appid).or_insert((None, None));
            if last > entry.0 || entry.0.is_none() {
                *entry = (last.or(entry.0), minutes.or(entry.1));
            }
        }
    }
    merged
}

/// Where Steam keeps a game's picture: its portrait art (`<appid>\library_600x900.jpg`, also
/// one folder deeper, in a language, as the newer `library_capsule.jpg`, or the older
/// `<appid>_library_600x900.jpg`), else its wide header. Returns the file and whether it is wide.
pub fn find_cover(cache: &Path, appid: &str) -> Option<(PathBuf, bool)> {
    let folder = cache.join(appid);
    let mut inner: Vec<PathBuf> = std::fs::read_dir(&folder).map(|entries| entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()).unwrap_or_default();
    inner.sort();
    let named = |dir: &Path, start: &str| -> Option<PathBuf> {
        let exact = dir.join(format!("{start}.jpg"));
        if exact.is_file() {
            return Some(exact);
        }
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n.starts_with(&format!("{start}_")) && n.ends_with(".jpg"))).collect();
        found.sort_by_key(|p| !p.to_string_lossy().to_lowercase().contains("german"));
        found.into_iter().next()
    };
    for (start, wide) in [("library_600x900", false), ("library_capsule", false), ("header", true), ("library_header", true)] {
        let at = named(&folder, start).or_else(|| inner.iter().find_map(|dir| named(dir, start))).or_else(|| Some(cache.join(format!("{appid}_{start}.jpg"))).filter(|p| p.is_file()));
        if let Some(path) = at {
            return Some((path, wide));
        }
    }
    None
}

/// Covers made before: path → (when the file changed, the data URL).
static COVERS: Mutex<Option<HashMap<PathBuf, (i64, String)>>> = Mutex::new(None);

fn cover_url(path: &Path, wide: bool) -> Option<String> {
    let changed = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    if let Some((at, url)) = COVERS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(path) {
        if *at == changed {
            return Some(url.clone());
        }
    }
    let (width, height) = if wide { WIDE_BOX } else { COVER_BOX };
    let url = thumbnail(path, width, height).ok()?;
    let mut covers = COVERS.lock().unwrap_or_else(|p| p.into_inner());
    let covers = covers.get_or_insert_with(HashMap::new);
    if covers.len() > 120 {
        covers.clear();
    }
    covers.insert(path.to_path_buf(), (changed, url.clone()));
    Some(url)
}

/// A picture shrunk by Windows' thumbnailer to fit `width`×`height`, as a JPEG data URL.
#[cfg(windows)]
fn thumbnail(path: &Path, width: i32, height: i32) -> Result<String, String> {
    use base64::Engine;
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

    let (w, h, rgb) = crate::shell::with_com(true, || {
        // SAFETY: COM is initialized for this closure; the HBITMAP GetImage hands out is ours and
        // deleted below; the pixel buffer is as large as the bitmap GetDIBits copies into it.
        unsafe {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.to_string_lossy().replace('/', "\\")), None).map_err(|e| e.message().to_string())?;
            let bitmap = factory.GetImage(SIZE { cx: width, cy: height }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).map_err(|e| e.message().to_string())?;
            let mut info_bitmap = BITMAP::default();
            let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info_bitmap as *mut BITMAP as *mut c_void));
            let (w, h) = (info_bitmap.bmWidth, info_bitmap.bmHeight.abs());
            if read == 0 || w <= 0 || h <= 0 || w > 2048 || h > 2048 {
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
            // BGRA → RGB (a photo: its alpha says nothing).
            let rgb: Vec<u8> = pixels.chunks_exact(4).flat_map(|px| [px[2], px[1], px[0]]).collect();
            Ok((w as u16, h as u16, rgb))
        }
    })?;
    let mut jpeg = Vec::with_capacity(rgb.len() / 10);
    jpeg_encoder::Encoder::new(&mut jpeg, 78).encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb).map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}

#[cfg(not(windows))]
fn thumbnail(_path: &Path, _width: i32, _height: i32) -> Result<String, String> {
    Err("Titelbilder gibt es nur unter Windows".into())
}

/// Played last first (never played: by name after them).
pub fn sort_games(games: &mut [SteamGame]) {
    games.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// Everything installed, from Steam's folder.
pub fn library_in(steam: &Path) -> SteamLibrary {
    let mut libraries = vec![steam.to_path_buf()];
    if let Ok(text) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
        libraries.extend(library_folders(&text));
    }
    let mut seen = std::collections::HashSet::new();
    // Steam writes the same folder as c:/program files and as C:\Program Files.
    libraries.retain(|library| seen.insert(library.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()));
    let mut games: Vec<SteamGame> = Vec::new();
    for library in libraries {
        let Ok(files) = std::fs::read_dir(library.join("steamapps")) else { continue };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Some(game) = std::fs::read(file.path()).ok().and_then(|bytes| parse_manifest(&String::from_utf8_lossy(&bytes))) else { continue };
            if !games.iter().any(|g| g.appid == game.appid) {
                games.push(game);
            }
        }
    }
    let played = all_play_times(steam);
    for game in &mut games {
        if let Some((last, minutes)) = played.get(&game.appid) {
            game.last_played = (*last).max(game.last_played);
            game.minutes = *minutes;
        }
    }
    sort_games(&mut games);
    let cache = steam.join("appcache").join("librarycache");
    for game in games.iter_mut().take(MOST_COVERS) {
        if let Some((path, wide)) = find_cover(&cache, &game.appid) {
            game.cover = cover_url(&path, wide);
            game.wide = wide && game.cover.is_some();
        }
    }
    let total_size = games.iter().map(|g| g.size).sum();
    SteamLibrary { found: true, games, total_size }
}

fn library() -> SteamLibrary {
    // Steam notes its folder as c:/program files (x86)/steam; Windows' shell wants backslashes.
    match crate::agent::pc::steam_folder().map(|folder| PathBuf::from(folder.to_string_lossy().replace('/', "\\"))).filter(|folder| folder.is_dir()) {
        Some(steam) => library_in(&steam),
        None => SteamLibrary { found: false, games: Vec::new(), total_size: 0 },
    }
}

/// The Steam widget: the installed games, played last first, the first ones with covers.
#[tauri::command]
pub async fn dock_steam_library<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<SteamLibrary> {
    crate::dock::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(library).await.map_err(|e| e.to_string())
}

/// Starts a game through Steam (Steam starts first if it isn't running).
#[tauri::command]
pub async fn dock_steam_play<R: Runtime>(window: WebviewWindow<R>, appid: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    if !digits(&appid) {
        return Err("Unbekanntes Spiel".into());
    }
    tauri::async_runtime::spawn_blocking(move || crate::shell::open_system_link_owned(&format!("steam://rungameid/{appid}"))).await.map_err(|e| e.to_string())?
}

/// Opens one of Steam's own pages: "library", "store", "downloads" or "friends".
#[tauri::command]
pub async fn dock_steam_open<R: Runtime>(window: WebviewWindow<R>, page: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let link: &'static str = match page.as_str() {
        "library" => "steam://open/games",
        "store" => "steam://store",
        "downloads" => "steam://open/downloads",
        "friends" => "steam://open/friends",
        _ => return Err("Unbekannte Steam-Seite".into()),
    };
    tauri::async_runtime::spawn_blocking(move || crate::shell::open_system_link(link)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARIES: &str = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"228980\"\t\t\"220693400\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\SteamLibrary\"\n\t}\n}";

    #[test]
    fn passes_over_blocks_nested_too_deep_without_running_out_of_stack() {
        // Hundreds of thousands of levels: read recursively, this would end the process.
        let deep = format!("\"a\" {{ \"b\" \"1\" \"c\" {}", "{".repeat(300_000));
        let parsed = vdf::parse(&deep);
        assert_eq!(parsed.get("a").and_then(|a| a.text("b")), Some("1"));
        let keyless = "{".repeat(300_000);
        let _ = vdf::parse(&keyless);
        let _ = vdf::parse_at(&deep, &["a"]);
    }

    #[test]
    fn reads_valves_text_tolerantly() {
        let root = vdf::parse("// a comment\n\"A\" { \"b\" \"1\" c 2 \"d\" { \"e\" \"x \\\"y\\\" \\\\z\" } [$WIN32] }");
        assert_eq!(root.path(&["a", "B"]), Some(&vdf::Value::Text("1".into())));
        assert_eq!(root.path(&["A", "c"]), Some(&vdf::Value::Text("2".into())));
        assert_eq!(root.path(&["A", "d", "e"]), Some(&vdf::Value::Text("x \"y\" \\z".into())));
        // Broken: what came before the break stays.
        let broken = vdf::parse("\"A\" { \"b\" \"1\" \"c\" { \"d\" \"2\"");
        assert_eq!(broken.path(&["A", "c", "d"]), Some(&vdf::Value::Text("2".into())));
        assert_eq!(vdf::parse("}}} \"x\" \"1\"").text("x"), Some("1"));
        assert_eq!(vdf::parse(""), vdf::Value::Block(Vec::new()));
        assert_eq!(vdf::parse("\u{feff}\"k\" \"v\"").text("k"), Some("v"));
    }

    #[test]
    fn takes_only_the_block_it_was_asked_for() {
        let text = "\"UserLocalConfigStore\"\n{\n\t\"apptickets\"\n\t{\n\t\t\"730\"\t\t\"SECRET\"\n\t}\n\t\"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"730\" { \"LastPlayed\" \"1790449232\" \"Playtime\" \"2606\" } \"440\" { \"cloud\" { \"x\" \"y\" } } \"x\" { \"Playtime\" \"5\" } } } } }\n}";
        let apps = vdf::parse_at(text, &["userlocalconfigstore", "software", "valve", "steam", "apps"]).unwrap();
        assert!(!format!("{apps:?}").contains("SECRET"));
        let times = play_times(text);
        assert_eq!(times.get("730"), Some(&(Some(1_790_449_232), Some(2606))));
        assert!(!times.contains_key("440") && !times.contains_key("x"));
        assert!(vdf::parse_at(text, &["UserLocalConfigStore", "Nothing"]).is_none());
        assert!(play_times("kaputt {{").is_empty());
    }

    #[test]
    fn reads_libraries_and_manifests() {
        assert_eq!(library_folders(LIBRARIES), vec![PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("E:\\SteamLibrary")]);
        // The older shape: the number and the path directly.
        assert_eq!(library_folders("\"LibraryFolders\" { \"TimeNextStatsReport\" \"1\" \"1\" \"D:\\\\Games\" }"), vec![PathBuf::from("D:\\Games")]);
        let manifest = "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"LastPlayed\"\t\t\"1790449232\"\n\t\"SizeOnDisk\"\t\t\"71783308697\"\n}";
        let game = parse_manifest(manifest).unwrap();
        assert_eq!((game.appid.as_str(), game.name.as_str(), game.size, game.last_played, game.ready), ("730", "Counter-Strike 2", 71_783_308_697, Some(1_790_449_232), true));
        assert!(!parse_manifest(&manifest.replace("\"4\"", "\"6\"")).unwrap().ready, "an update is waiting");
        assert!(parse_manifest(&manifest.replace("Counter-Strike 2", "Steamworks Common Redistributables")).is_none());
        assert!(parse_manifest(&manifest.replace("\"730\"", "\"7a0\"")).is_none());
        assert!(parse_manifest("nichts").is_none());
    }

    #[test]
    fn sorts_the_last_played_first() {
        let game = |name: &str, last: Option<i64>| SteamGame { appid: "1".into(), name: name.into(), size: 0, last_played: last, minutes: None, ready: true, cover: None, wide: false };
        let mut games = vec![game("b", None), game("Zelda", Some(5)), game("a", None), game("Portal", Some(9))];
        sort_games(&mut games);
        assert_eq!(games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), vec!["Portal", "Zelda", "a", "b"]);
    }

    #[test]
    fn finds_covers_in_both_of_steams_layouts() {
        let cache = std::env::temp_dir().join(format!("nova-steam-covers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(cache.join("10").join("abc")).unwrap();
        std::fs::create_dir_all(cache.join("20")).unwrap();
        std::fs::create_dir_all(cache.join("40")).unwrap();
        std::fs::write(cache.join("10").join("abc").join("library_600x900.jpg"), b"x").unwrap();
        std::fs::write(cache.join("10").join("header.jpg"), b"x").unwrap();
        std::fs::write(cache.join("20").join("library_600x900_german.jpg"), b"x").unwrap();
        std::fs::write(cache.join("30_library_600x900.jpg"), b"x").unwrap();
        std::fs::write(cache.join("40").join("header.jpg"), b"x").unwrap();
        std::fs::create_dir_all(cache.join("60").join("f00")).unwrap();
        std::fs::write(cache.join("60").join("f00").join("library_capsule.jpg"), b"x").unwrap();
        assert_eq!(find_cover(&cache, "10"), Some((cache.join("10").join("abc").join("library_600x900.jpg"), false)));
        assert_eq!(find_cover(&cache, "20"), Some((cache.join("20").join("library_600x900_german.jpg"), false)));
        assert_eq!(find_cover(&cache, "30"), Some((cache.join("30_library_600x900.jpg"), false)));
        assert_eq!(find_cover(&cache, "40"), Some((cache.join("40").join("header.jpg"), true)));
        assert_eq!(find_cover(&cache, "60"), Some((cache.join("60").join("f00").join("library_capsule.jpg"), false)));
        assert_eq!(find_cover(&cache, "50"), None);
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// On this PC with Steam: the real library, how long it takes, how big the answer is.
    #[test]
    #[ignore]
    fn reads_the_real_library() {
        let started = std::time::Instant::now();
        let library = library();
        let json = serde_json::to_string(&library).unwrap();
        if let Some(file) = std::env::var_os("NOVA_STEAM_DUMP") {
            std::fs::write(file, &json).unwrap();
        }
        println!("{} games, {} with covers, {} KB, {:?}", library.games.len(), library.games.iter().filter(|g| g.cover.is_some()).count(), json.len() / 1024, started.elapsed());
        let cache = crate::agent::pc::steam_folder().unwrap().join("appcache").join("librarycache");
        if let Some((path, wide)) = library.games.first().and_then(|g| find_cover(&cache, &g.appid)) {
            println!("first cover: {} wide={wide} → {:?}", path.display(), thumbnail(&path, COVER_BOX.0, COVER_BOX.1).map(|u| u.len()));
        }
        for game in library.games.iter().take(14) {
            println!("{} {:?} {:?} min={:?} cover={} wide={}", game.name, game.appid, game.last_played, game.minutes, game.cover.as_ref().map_or(0, |c| c.len()), game.wide);
        }
    }
}
