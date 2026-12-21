//! Windows' notification area — the tray icons of WhatsApp, Discord, Steam, OneDrive … — in
//! the dock's corner, while the dock stands in for the taskbar (which is hidden then).
//!
//! Windows 11 (measured on 26200) has no API that lists the tray's icons: `ITrayNotify`, which
//! did, still answers but lists nothing. So the list comes from two places:
//! - the taskbar's own buttons for the icons, read with UI Automation (as a screen reader
//!   does): the icons on the taskbar, with their tooltips as they are now (unread counts).
//!   Windows' overflow ("Ausgeblendete Symbole") has such buttons only once it was opened;
//!   when its window is there, its buttons are read too;
//! - Windows' own memory of every icon it ever showed (`HKCU\Control Panel\NotifyIconSettings`:
//!   the program, its first tooltip, a picture of the icon, whether it is on the taskbar),
//!   with the programs running now: the pictures, and the icons in the overflow ("hidden",
//!   not "live": likely there, their tooltips aren't known).
//!
//! Clicks press the icon's button the same way (Invoke, or ShowContextMenu for the app's
//! menu) and Explorer tells the app as it would for the mouse. An icon in the overflow has a
//! button only while Windows' overflow is open, so it is opened for that (Windows' "^").
//! Nothing here changes a setting, a window or the taskbar.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

type CommandResult<T> = Result<T, String>;

/// One icon of the notification area, for the dock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayItem {
    /// Stable across polls and Explorer restarts.
    pub id: String,
    /// Short: the tooltip's first part ("WhatsApp"), else the program's name.
    pub name: String,
    /// The whole tooltip (may have several lines).
    pub tooltip: String,
    /// A PNG data URL of the icon.
    pub icon: Option<String>,
    /// A count read from the tooltip ("3 ungelesene Nachrichten" → 3).
    pub badge: Option<u32>,
    /// In Windows' overflow ("Ausgeblendete Symbole"), not on the taskbar itself.
    pub hidden: bool,
    /// Seen as a button just now: name, tooltip and badge are current. Else from Windows'
    /// memory of the icon and the running app: likely there, tooltip from when it first came.
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayButton {
    Left,
    Right,
    Double,
}

impl TrayButton {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "double" => Some(Self::Double),
            _ => None,
        }
    }
}

/// How long one look stays good: the dock polls every two or three seconds; two docks or a
/// re-render must not each ask Explorer again.
const FRESH: Duration = Duration::from_millis(1500);
/// How long the last list still stands in while Explorer doesn't answer (restarting).
const STALE_OK: Duration = Duration::from_secs(10);
/// Longest wait for a look; a hung Explorer must not hang the dock.
const LOOK_WAIT: Duration = Duration::from_millis(2500);
/// Windows' memory of the icons and the running programs change slowly: read this often.
const MEMORY_EVERY: Duration = Duration::from_secs(10);
const PROCESSES_EVERY: Duration = Duration::from_secs(4);

/// One icon with how to find its button again for a click.
#[derive(Debug, Clone)]
struct Known {
    item: TrayItem,
    /// The button's name when it was last seen.
    button: Option<String>,
    /// Windows' memory of the icon, if it is known which one it is.
    remembered: Option<Remembered>,
}

struct Snapshot {
    at: Instant,
    known: Vec<Known>,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
/// One look at a time; who comes meanwhile waits and takes that look's result.
static LOOKING: Mutex<()> = Mutex::new(());
/// A look still under way (one that outlasted `LOOK_WAIT`): no second one beside it.
static LOOK_RUNNING: AtomicBool = AtomicBool::new(false);

/// The tray icons: on the taskbar first (left to right), then the overflow's.
#[tauri::command]
pub async fn dock_tray<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Vec<TrayItem>> {
    crate::dock::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(current).await.map_err(|e| e.to_string())
}

/// Clicks a tray icon as the mouse would on the taskbar: `button` is "left", "right" (the
/// app's menu) or "double" (UI Automation knows one click only: the same as "left").
#[tauri::command]
pub async fn dock_tray_click<R: Runtime>(window: WebviewWindow<R>, id: String, button: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let button = TrayButton::parse(&button).ok_or("Unbekannte Maustaste")?;
    if !valid_id(&id) {
        return Err("Unbekanntes Symbol".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Only an icon of the list the dock was given, never something made up.
        let known = lookup(&id).ok_or("Dieses Symbol gibt es im Infobereich nicht mehr")?;
        click(known, button)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn find_known(id: &str) -> Option<Known> {
    lock(&SNAPSHOT).as_ref().and_then(|snapshot| snapshot.known.iter().find(|known| known.item.id == id).cloned())
}

fn lookup(id: &str) -> Option<Known> {
    find_known(id).or_else(|| {
        // Not in the last list (it is older than the dock's): one fresh look.
        current();
        find_known(id)
    })
}

/// The list: the last one while fresh, else a new look (bounded in time).
fn current() -> Vec<TrayItem> {
    let items = |snapshot: &Snapshot| snapshot.known.iter().map(|known| known.item.clone()).collect::<Vec<_>>();
    let fresh = || lock(&SNAPSHOT).as_ref().filter(|s| s.at.elapsed() < FRESH).map(items);
    if let Some(list) = fresh() {
        return list;
    }
    let _looking = lock(&LOOKING);
    if let Some(list) = fresh() {
        return list;
    }
    let stale = || lock(&SNAPSHOT).as_ref().filter(|s| s.at.elapsed() < STALE_OK).map(items).unwrap_or_default();
    if LOOK_RUNNING.swap(true, Ordering::SeqCst) {
        return stale();
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    // On its own thread: Explorer may hang, the dock must not.
    std::thread::spawn(move || {
        /// Lets the next look happen however this one ends (a panic too).
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                LOOK_RUNNING.store(false, Ordering::SeqCst);
            }
        }
        let done = Done;
        // Kept here, not by the caller: a look that took longer than the caller waits still counts.
        let found = look().map(|known| {
            let snapshot = Snapshot { at: Instant::now(), known };
            let list = items(&snapshot);
            *lock(&SNAPSHOT) = Some(snapshot);
            list
        });
        drop(done);
        let _ = sender.send(found);
    });
    match receiver.recv_timeout(LOOK_WAIT) {
        Ok(Ok(list)) => list,
        // Explorer restarting or hung: the last list for a while, then nothing.
        _ => stale(),
    }
}

#[cfg(windows)]
fn look() -> Result<Vec<Known>, String> {
    crate::shell::with_com(false, win::look)
}

#[cfg(not(windows))]
fn look() -> Result<Vec<Known>, String> {
    Ok(Vec::new())
}

#[cfg(windows)]
fn click(known: Known, button: TrayButton) -> CommandResult<()> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(crate::shell::with_com(false, || win::click(&known, button)));
    });
    // Opening the overflow first takes a moment more.
    let done = receiver.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Err("Die Windows-Taskleiste antwortet nicht".into()));
    // What was clicked may change at once (a count read): the next poll looks again.
    if let Some(snapshot) = lock(&SNAPSHOT).as_mut() {
        snapshot.at = Instant::now().checked_sub(FRESH).unwrap_or(snapshot.at);
    }
    done
}

#[cfg(not(windows))]
fn click(_known: Known, _button: TrayButton) -> CommandResult<()> {
    Err("Das geht nur unter Windows".into())
}

// ---------------------------------------------------------------------------------------------
// What can be worked out without Windows (tested below)
// ---------------------------------------------------------------------------------------------

/// FNV-1a: small and stable across runs and Rust versions (unlike `DefaultHasher`).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x0100_0000_01b3))
}

/// An icon Windows remembers: by Windows' own key for it (the program and its icon number).
pub fn remembered_id(key: &str) -> String {
    format!("t{:016x}", fnv1a(key.as_bytes()))
}

/// An icon only its button is known of: by the name without counts.
pub fn button_id(name: &str) -> String {
    let plain: String = display_name(name, "").to_lowercase();
    format!("u{:016x}", fnv1a(plain.as_bytes()))
}

/// The ids this module hands out: a letter and sixteen lower-case hex digits.
pub fn valid_id(id: &str) -> bool {
    id.len() == 17 && (id.starts_with('t') || id.starts_with('u')) && id[1..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// For comparing names: one line, single spaces, lower case.
pub fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A tooltip as shown: trimmed lines, at most 300 characters.
pub fn clean_tooltip(tip: &str) -> String {
    let text = tip.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    if text.chars().count() > 300 { format!("{}…", text.chars().take(299).collect::<String>().trim_end()) } else { text }
}

/// A short name: the tooltip's first part ("WhatsApp - 3 ungelesene Nachrichten" → "WhatsApp"),
/// else the program's ("WhatsApp.Root.exe" → "WhatsApp").
pub fn display_name(tip: &str, exe: &str) -> String {
    let mut name = tip.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    for separator in [" - ", " – ", " — ", ": ", " | "] {
        if let Some((head, _)) = name.split_once(separator) {
            if head.trim().chars().count() >= 2 {
                name = head;
            }
        }
    }
    let name = strip_count(name.trim());
    let name = if name.is_empty() { program_name(exe) } else { name.to_string() };
    if name.chars().count() > 40 { format!("{}…", name.chars().take(39).collect::<String>().trim_end()) } else { name }
}

/// "Telegram (5)" → "Telegram".
fn strip_count(name: &str) -> &str {
    if let Some(open) = name.rfind(['(', '[']) {
        let inner = name[open + 1..].trim_end_matches([')', ']']);
        if open > 0 && name.ends_with([')', ']']) && !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
            return name[..open].trim_end();
        }
    }
    name
}

/// "C:\…\WhatsApp.Root.exe" → "WhatsApp"; "EADesktop.exe" → "EADesktop".
pub fn program_name(exe: &str) -> String {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = if file.to_lowercase().ends_with(".exe") { &file[..file.len() - 4] } else { file };
    let first = stem.split('.').next().unwrap_or(stem).trim();
    if first.is_empty() { "App".into() } else { first.to_string() }
}

/// A program's own description as a name: without "notification icon" and the like, and
/// nothing when it is only the file's name again ("WhatsApp.Root").
pub fn friendly_description(description: &str, exe: &str) -> String {
    let mut text = description.trim().to_string();
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = if file.to_lowercase().ends_with(".exe") { &file[..file.len() - 4] } else { file };
    // A file's name, not a description: the program's name does better ("WhatsApp").
    if text.contains('.') && normalized(&text) == normalized(stem) {
        return String::new();
    }
    for suffix in [" notification area icon", " notification icon", " tray icon", " tray application", " tray app", " systray", " tray"] {
        if text.to_lowercase().ends_with(suffix) && text.len() > suffix.len() + 1 {
            text.truncate(text.len() - suffix.len());
            break;
        }
    }
    text.trim().to_string()
}

/// Words after (or before, with a colon) a number that make it a count worth a badge.
const COUNT_WORDS: &[&str] = &[
    "ungelesen", "unread", "neu", "new", "nachricht", "message", "benachrichtigung", "notification", "mitteilung", "e-mail", "email", "mail", "erwähnung", "mention", "verpasst",
    "missed", "anruf", "call", "chat", "dm",
];

fn is_count_word(word: &str) -> bool {
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    COUNT_WORDS.iter().any(|count| word.starts_with(count))
}

/// A count the tooltip tells of, for a badge: "3 ungelesene Nachrichten", "12 unread",
/// "Ungelesen: 4", "Telegram (5)". Not a percentage, a version, a time or a year.
pub fn badge_hint(tooltip: &str) -> Option<u32> {
    let chars: Vec<char> = tooltip.to_lowercase().chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let end = i;
        let Ok(number) = chars[start..end].iter().collect::<String>().parse::<u32>() else { continue };
        let before = start.checked_sub(1).map(|at| chars[at]);
        let after = chars.get(end).copied();
        // Part of a word, a version or a time: "v1.2", "app-1.0", "12:30", "3,5" (a colon
        // before is fine: "Ungelesen:4").
        let glued_after = after.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | ',' | ':' | '_' | '/'));
        let glued_before = before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | ',' | '_' | '/' | '-'));
        if glued_after || glued_before {
            continue;
        }
        let count = (number > 0).then_some(number);
        // "(5)" or "[12]": a count, unless it looks like a year.
        if matches!(before, Some('(' | '[')) && matches!(after, Some(')' | ']')) {
            if number <= 999 {
                return count;
            }
            continue;
        }
        let rest: String = chars[end..].iter().collect();
        let rest = rest.trim_start();
        if rest.starts_with('%') || number > 99_999 {
            continue;
        }
        // "3 ungelesene Nachrichten", "1 new message".
        if rest.split_whitespace().next().is_some_and(is_count_word) {
            return count;
        }
        // "Ungelesen: 4", "Nachrichten: 2".
        let head: String = chars[..start].iter().collect();
        if let Some(head) = head.trim_end().strip_suffix(':') {
            if head.split_whitespace().last().is_some_and(is_count_word) {
                return count;
            }
        }
    }
    None
}

/// Windows' memory of one icon (`HKCU\Control Panel\NotifyIconSettings\<key>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Remembered {
    /// Windows' own key for the icon.
    key: String,
    /// The program's full path.
    exe: String,
    /// The tooltip it had when it first came (often empty).
    tip: String,
    /// The program's own description ("Discord"), when the tooltip is empty.
    description: String,
    /// On the taskbar itself (else in the overflow).
    promoted: bool,
    /// Its program runs now.
    running: bool,
    /// The picture Windows keeps of it (a PNG data URL).
    icon: Option<String>,
}

/// A button of the taskbar (or the overflow) for an icon: its name and place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    name: String,
    rect: (i32, i32, i32, i32),
}

/// Programs that host icons for others (scripts, Windows' own): which icon is which can't be
/// told from them, so they are never guessed into the overflow.
pub fn host_program(exe: &str) -> bool {
    const HOSTS: &[&str] = &[
        "explorer.exe", "powershell.exe", "pwsh.exe", "cmd.exe", "conhost.exe", "rundll32.exe", "wscript.exe", "cscript.exe", "mshta.exe", "dllhost.exe", "svchost.exe", "taskhostw.exe",
        "sihost.exe", "wlrmdr.exe", "msiexec.exe", "python.exe", "pythonw.exe", "node.exe", "java.exe", "javaw.exe",
    ];
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_lowercase();
    HOSTS.contains(&file.as_str())
}

/// How well a button's name fits an icon Windows remembers: 0 (not at all) or more. The
/// first tooltip or the program's name must be in the button's name.
fn fit(button: &str, remembered: &Remembered, on_taskbar: bool) -> u32 {
    let name = normalized(button);
    let tip = normalized(&remembered.tip);
    let program = normalized(&program_name(&remembered.exe));
    // The description's short form: "AMD Software: Host Application" → "amd software".
    let friendly = friendly_description(&remembered.description, &remembered.exe);
    let description = if friendly.is_empty() { String::new() } else { normalized(&display_name(&friendly, "")) };
    let mut score = 0;
    if tip.chars().count() >= 3 && name.starts_with(&tip) {
        score += 4;
    } else if tip.chars().count() >= 3 && name.contains(&tip) {
        score += 3;
    }
    if program.chars().count() >= 3 && name.contains(&program) {
        score += 3;
    } else if description.chars().count() >= 3 && name.contains(&description) {
        score += 2;
    }
    if score == 0 {
        return 0;
    }
    if remembered.running {
        score += 2;
    }
    if remembered.promoted == on_taskbar {
        score += 1;
    }
    score
}

/// Which remembered icon each button is (by index), best fits first, each at most once.
fn assign(buttons: &[(&Seen, bool)], remembered: &[Remembered]) -> Vec<Option<usize>> {
    let mut pairs: Vec<(u32, usize, usize)> = Vec::new();
    for (b, (seen, on_taskbar)) in buttons.iter().enumerate() {
        for (r, entry) in remembered.iter().enumerate() {
            let score = fit(&seen.name, entry, *on_taskbar);
            if score >= 3 {
                pairs.push((score, b, r));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut chosen = vec![None; buttons.len()];
    let mut taken = HashSet::new();
    for (_, b, r) in pairs {
        if chosen[b].is_none() && !taken.contains(&r) {
            chosen[b] = Some(r);
            taken.insert(r);
        }
    }
    chosen
}

/// The dock's list: the taskbar's buttons (left to right), the overflow's buttons when its
/// window could be read, else the overflow guessed from Windows' memory (icons not on the
/// taskbar whose program runs; when the taskbar showed no buttons at all, its icons too).
/// NOVA's own icon is left out (`own` is its program's path).
fn merge(shown: &[Seen], overflow: &[Seen], remembered: &[Remembered], own: &str) -> Vec<Known> {
    let own = own.to_lowercase();
    let is_own = |exe: &str| !own.is_empty() && exe.to_lowercase() == own;
    // NOVA's own icon (its tooltip is its name) when its program isn't known from memory.
    let own_name = own.ends_with("nova.exe").then_some("nova");
    let mut shown: Vec<&Seen> = shown.iter().filter(|s| !s.name.trim().is_empty()).collect();
    shown.sort_by_key(|s| (s.rect.1 / 8, s.rect.0));
    let overflow: Vec<&Seen> = overflow.iter().filter(|s| !s.name.trim().is_empty()).collect();
    let buttons: Vec<(&Seen, bool)> = shown.iter().map(|s| (*s, true)).chain(overflow.iter().map(|s| (*s, false))).collect();
    let fits = assign(&buttons, &remembered);
    let mut ids = HashSet::new();
    let mut known = Vec::new();
    for ((seen, on_taskbar), fit) in buttons.iter().zip(&fits) {
        let entry = fit.map(|r| &remembered[r]);
        if entry.is_some_and(|e| is_own(&e.exe)) || (entry.is_none() && own_name.is_some_and(|name| display_name(&seen.name, "").to_lowercase() == name)) {
            continue;
        }
        let id = entry.map(|e| remembered_id(&e.key)).unwrap_or_else(|| button_id(&seen.name));
        if !ids.insert(id.clone()) {
            continue;
        }
        let tooltip = clean_tooltip(&seen.name);
        known.push(Known {
            item: TrayItem {
                id,
                name: display_name(&tooltip, entry.map(|e| e.exe.as_str()).unwrap_or("")),
                badge: badge_hint(&tooltip),
                icon: entry.and_then(|e| e.icon.clone()),
                hidden: !on_taskbar,
                live: true,
                tooltip,
            },
            button: Some(seen.name.clone()),
            remembered: entry.map(|e| Remembered { icon: None, ..e.clone() }),
        });
    }
    if overflow.is_empty() {
        let used: HashSet<usize> = fits.iter().flatten().copied().collect();
        let mut guessed: Vec<Known> = remembered
            .iter()
            .enumerate()
            .filter(|(r, entry)| !used.contains(r) && entry.running && (!entry.promoted || shown.is_empty()) && !host_program(&entry.exe) && !is_own(&entry.exe))
            .filter_map(|(_, entry)| {
                let id = remembered_id(&entry.key);
                ids.insert(id.clone()).then(|| {
                    let description = friendly_description(&entry.description, &entry.exe);
                    let name = display_name(if entry.tip.trim().is_empty() { &description } else { &entry.tip }, &entry.exe);
                    let tooltip = if entry.tip.trim().is_empty() { name.clone() } else { clean_tooltip(&entry.tip) };
                    Known {
                        item: TrayItem { id, name, tooltip, icon: entry.icon.clone(), badge: None, hidden: !entry.promoted, live: false },
                        button: None,
                        remembered: Some(Remembered { icon: None, ..entry.clone() }),
                    }
                })
            })
            .collect();
        guessed.sort_by_key(|known| (known.item.hidden, known.item.name.to_lowercase()));
        known.extend(guessed);
    }
    known
}

/// The button to press for an icon among `buttons`: the one it was seen as, else one with the
/// same short name (its count changed), else the best fit for Windows' memory of it.
fn choose(buttons: &[Seen], known: &Known, on_taskbar: bool) -> Option<usize> {
    if let Some(name) = known.button.as_deref().map(normalized) {
        if let Some(at) = buttons.iter().position(|b| normalized(&b.name) == name) {
            return Some(at);
        }
    }
    if known.item.live {
        let short = known.item.name.to_lowercase();
        if let Some(at) = buttons.iter().position(|b| display_name(&b.name, "").to_lowercase() == short) {
            return Some(at);
        }
    }
    let remembered = known.remembered.as_ref()?;
    buttons.iter().enumerate().map(|(at, b)| (fit(&b.name, remembered, on_taskbar), at)).filter(|(score, _)| *score >= 3).max_by_key(|(score, at)| (*score, usize::MAX - at)).map(|(_, at)| at)
}

/// "{6D809377-…}\WindowsApps\…" → the known folder's path and the rest; paths without one stay.
pub fn resolve_folder(path: &str, folder: impl Fn(&str) -> Option<String>) -> Option<String> {
    let Some(rest) = path.strip_prefix('{') else { return Some(path.to_string()) };
    let (guid, rest) = rest.split_once('}')?;
    let base = folder(guid)?;
    Some(format!("{}\\{}", base.trim_end_matches('\\'), rest.trim_start_matches('\\')))
}

/// A picture from Windows' memory, if it is a small PNG.
pub fn snapshot_url(bytes: &[u8]) -> Option<String> {
    use base64::Engine;
    (bytes.len() <= 64 * 1024 && crate::app_icons::picture_kind(bytes) == Some("png")).then(|| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

// ---------------------------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use std::collections::{HashMap, HashSet};
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows::core::{w, Interface, GUID, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationElement3, IUIAutomationInvokePattern, TreeScope_Descendants, UIA_AutomationIdPropertyId,
        UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_InvokePatternId, UIA_NamePropertyId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IsWindowVisible};

    use super::{lock, Known, Remembered, Seen, TrayButton};

    pub(super) fn automation() -> Result<IUIAutomation, String> {
        // SAFETY: standard COM activation on a thread with COM initialized.
        let automation: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("Windows lässt NOVA die Taskleiste nicht lesen: {e}"))?;
        // A hung Explorer answers nothing: the dock waits a moment, not twenty seconds.
        if let Ok(two) = automation.cast::<IUIAutomation2>() {
            // SAFETY: setters on an interface owned here.
            unsafe {
                let _ = two.SetConnectionTimeout(1500);
                let _ = two.SetTransactionTimeout(1500);
            }
        }
        Ok(automation)
    }

    pub(super) fn taskbar() -> Option<HWND> {
        crate::dock::taskbar::tray()
    }

    /// The overflow's window ("Ausgeblendete Symbole"), once Windows made it.
    pub(super) fn overflow() -> Option<HWND> {
        // SAFETY: looks up a window by its class name.
        unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok() }
    }

    /// The overflow's window while it is open.
    fn open_overflow() -> Option<HWND> {
        // SAFETY: a plain query about a window.
        overflow().filter(|&window| unsafe { IsWindowVisible(window).as_bool() })
    }

    /// The icon buttons in a window of the taskbar: name and place, and the element to press.
    pub(super) fn buttons(automation: &IUIAutomation, window: HWND) -> Result<Vec<(Seen, IUIAutomationElement)>, String> {
        let fail = |e: windows::core::Error| format!("Die Taskleiste ließ sich nicht lesen: {e}");
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let root = automation.ElementFromHandle(window).map_err(fail)?;
            let condition = automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("NotifyItemIcon")).map_err(fail)?;
            let cache = automation.CreateCacheRequest().map_err(fail)?;
            cache.AddProperty(UIA_NamePropertyId).map_err(fail)?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId).map_err(fail)?;
            let all = root.FindAllBuildCache(TreeScope_Descendants, &condition, &cache).map_err(fail)?;
            let mut found = Vec::new();
            for index in 0..all.Length().map_err(fail)? {
                let Ok(element) = all.GetElement(index) else { continue };
                let name = element.CachedName().map(|n| n.to_string()).unwrap_or_default();
                let rect = element.CachedBoundingRectangle().unwrap_or_default();
                found.push((Seen { name, rect: (rect.left, rect.top, rect.right, rect.bottom) }, element));
            }
            Ok(found)
        }
    }

    /// The taskbar's "^" that opens the overflow: a plain tray button that isn't an app's icon,
    /// told by its chevron glyph (its name is in the user's language).
    fn chevron(automation: &IUIAutomation, window: HWND) -> Option<IUIAutomationElement> {
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let root = automation.ElementFromHandle(window).ok()?;
            let id = automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("SystemTrayIcon")).ok()?;
            let class = automation.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("SystemTray.NormalButton")).ok()?;
            let all = root.FindAll(TreeScope_Descendants, &automation.CreateAndCondition(&id, &class).ok()?).ok()?;
            let everything = automation.CreateTrueCondition().ok()?;
            let mut first = None;
            for index in 0..all.Length().ok()? {
                let Ok(element) = all.GetElement(index) else { continue };
                let inner = element.FindAll(TreeScope_Descendants, &everything).ok();
                let chevron = inner.is_some_and(|inner| {
                    (0..inner.Length().unwrap_or(0)).filter_map(|i| inner.GetElement(i).ok()).any(|e| e.CurrentName().is_ok_and(|n| n.to_string().chars().any(super::chevron_glyph)))
                });
                if chevron {
                    return Some(element);
                }
                first.get_or_insert(element);
            }
            first
        }
    }

    /// Windows' memory of the icons, with pictures; read again every `MEMORY_EVERY`.
    fn remembered() -> Vec<Remembered> {
        static KEPT: std::sync::Mutex<Option<(Instant, Vec<Remembered>)>> = std::sync::Mutex::new(None);
        let mut kept = lock(&KEPT);
        if let Some((at, list)) = kept.as_ref() {
            if at.elapsed() < super::MEMORY_EVERY {
                return list.clone();
            }
        }
        let list = read_memory();
        *kept = Some((Instant::now(), list.clone()));
        list
    }

    fn read_memory() -> Vec<Remembered> {
        let mut list = Vec::new();
        let mut root = HKEY::default();
        // SAFETY: registry reads with valid strings and sized buffers; every opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), None, KEY_READ, &mut root) != ERROR_SUCCESS {
                return list;
            }
            for index in 0..512 {
                let mut name = [0u16; 128];
                let mut len = name.len() as u32;
                if RegEnumKeyExW(root, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, Some(PWSTR::null()), None, None) != ERROR_SUCCESS {
                    break;
                }
                let key = String::from_utf16_lossy(&name[..len as usize]);
                let mut entry = HKEY::default();
                if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut entry) != ERROR_SUCCESS {
                    continue;
                }
                let exe = read_string(entry, w!("ExecutablePath")).and_then(|path| super::resolve_folder(&path, known_folder));
                let tip = read_string(entry, w!("InitialTooltip")).unwrap_or_default();
                let promoted = read_dword(entry, w!("IsPromoted")) == Some(1);
                let snapshot = read_binary(entry, w!("IconSnapshot"));
                let _ = RegCloseKey(entry);
                let Some(exe) = exe else { continue };
                list.push(Remembered { icon: snapshot.as_deref().and_then(picture_of(&key)), key, exe, tip, promoted, ..Default::default() });
            }
            let _ = RegCloseKey(root);
        }
        list
    }

    /// The picture of a snapshot, made once per key and content.
    fn picture_of(key: &str) -> impl Fn(&[u8]) -> Option<String> + '_ {
        move |bytes| {
            static PICTURES: std::sync::Mutex<Option<HashMap<String, (u64, Option<String>)>>> = std::sync::Mutex::new(None);
            let hash = super::fnv1a(bytes);
            let mut pictures = lock(&PICTURES);
            let pictures = pictures.get_or_insert_with(HashMap::new);
            if let Some((known, picture)) = pictures.get(key) {
                if *known == hash {
                    return picture.clone();
                }
            }
            let picture = super::snapshot_url(bytes);
            pictures.insert(key.to_string(), (hash, picture.clone()));
            picture
        }
    }

    unsafe fn read_string(key: HKEY, name: PCWSTR) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer and its size in bytes go together.
        let result = unsafe { RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
    }

    unsafe fn read_dword(key: HKEY, name: PCWSTR) -> Option<u32> {
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: a u32 and its size.
        let result = unsafe { RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then_some(value)
    }

    unsafe fn read_binary(key: HKEY, name: PCWSTR) -> Option<Vec<u8>> {
        let mut size = 0u32;
        // SAFETY: first the size, then a buffer of that size.
        unsafe {
            if RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_BINARY, None, None, Some(&mut size)) != ERROR_SUCCESS || size == 0 || size > 256 * 1024 {
                return None;
            }
            let mut bytes = vec![0u8; size as usize];
            if RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_BINARY, None, Some(bytes.as_mut_ptr().cast()), Some(&mut size)) != ERROR_SUCCESS {
                return None;
            }
            bytes.truncate(size as usize);
            Some(bytes)
        }
    }

    /// A known folder's path by its GUID ("6D809377-6AF0-444B-8957-A3773F02200E").
    fn known_folder(guid: &str) -> Option<String> {
        static FOLDERS: std::sync::Mutex<Option<HashMap<String, Option<String>>>> = std::sync::Mutex::new(None);
        let mut folders = lock(&FOLDERS);
        let folders = folders.get_or_insert_with(HashMap::new);
        folders
            .entry(guid.to_uppercase())
            .or_insert_with(|| {
                let id = GUID::try_from(guid).ok()?;
                // SAFETY: the returned string is freed with CoTaskMemFree.
                unsafe {
                    let path = windows::Win32::UI::Shell::SHGetKnownFolderPath(&id, windows::Win32::UI::Shell::KF_FLAG_DEFAULT, None).ok()?;
                    let text = path.to_string().ok();
                    CoTaskMemFree(Some(path.0 as *const c_void));
                    text
                }
            })
            .clone()
    }

    /// The paths of the programs running now (lower case); read again every `PROCESSES_EVERY`.
    fn running() -> HashSet<String> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        static KEPT: std::sync::Mutex<Option<(Instant, HashSet<String>)>> = std::sync::Mutex::new(None);
        let mut kept = lock(&KEPT);
        if let Some((at, set)) = kept.as_ref() {
            if at.elapsed() < super::PROCESSES_EVERY {
                return set.clone();
            }
        }
        let Ok(mut system) = System::new() else { return HashSet::new() };
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
        let set: HashSet<String> = system.processes().values().filter_map(|p| p.exe()).map(|path| path.to_string_lossy().to_lowercase()).collect();
        *kept = Some((Instant::now(), set.clone()));
        set
    }

    /// A program's own description ("Discord"), from its file.
    fn description(exe: &str) -> String {
        static KEPT: std::sync::Mutex<Option<HashMap<String, String>>> = std::sync::Mutex::new(None);
        use windows::core::HSTRING;
        use windows::Win32::Foundation::PROPERTYKEY;
        use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
        // PKEY_FileDescription.
        const FILE_DESCRIPTION: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee), pid: 3 };
        let mut kept = lock(&KEPT);
        kept.get_or_insert_with(HashMap::new)
            .entry(exe.to_lowercase())
            .or_insert_with(|| {
                // SAFETY: COM on this thread; the returned string is freed.
                unsafe {
                    let item: windows::core::Result<IShellItem2> = SHCreateItemFromParsingName(&HSTRING::from(exe), None);
                    let Ok(item) = item else { return String::new() };
                    let Ok(text) = item.GetString(&FILE_DESCRIPTION) else { return String::new() };
                    let description = text.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(text.0 as *const c_void));
                    description.trim().chars().take(60).collect()
                }
            })
            .clone()
    }

    /// The processes of a program (by its path), for the foreground grant.
    fn pids_of(exe: &str) -> Vec<u32> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let Ok(mut system) = System::new() else { return Vec::new() };
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
        let exe = exe.to_lowercase();
        system.processes().iter().filter(|(_, p)| p.exe().is_some_and(|path| path.to_string_lossy().to_lowercase() == exe)).map(|(pid, _)| pid.as_u32()).take(8).collect()
    }

    /// The list now.
    pub(super) fn look() -> Result<Vec<Known>, String> {
        let automation = automation()?;
        let tray = taskbar().ok_or("Die Windows-Taskleiste ist nicht da")?;
        // Unreadable (the hidden taskbar may not answer): its icons are guessed like the overflow's.
        let shown: Vec<Seen> = buttons(&automation, tray).map(|list| list.into_iter().map(|(seen, _)| seen).collect()).unwrap_or_default();
        // The overflow's buttons, if its window is there and has them.
        let overflow: Vec<Seen> = overflow().and_then(|window| buttons(&automation, window).ok()).map(|list| list.into_iter().map(|(seen, _)| seen).collect()).unwrap_or_default();
        let running = running();
        let mut memory = remembered();
        for entry in &mut memory {
            entry.running = running.contains(&entry.exe.to_lowercase());
            if entry.running && entry.tip.trim().is_empty() {
                entry.description = description(&entry.exe);
            }
        }
        let own = std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(super::merge(&shown, &overflow, &memory, &own))
    }

    /// Finds the icon's button in a window of the taskbar.
    fn find(automation: &IUIAutomation, window: HWND, known: &Known, on_taskbar: bool) -> Option<IUIAutomationElement> {
        let mut list = buttons(automation, window).ok()?;
        let seen: Vec<Seen> = list.iter().map(|(seen, _)| seen.clone()).collect();
        let at = super::choose(&seen, known, on_taskbar)?;
        Some(list.swap_remove(at).1)
    }

    fn invoke(element: &IUIAutomationElement) -> Result<(), String> {
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let pattern: IUIAutomationInvokePattern = element.GetCurrentPatternAs(UIA_InvokePatternId).map_err(|e| format!("Das Symbol lässt sich nicht anklicken: {e}"))?;
            pattern.Invoke().map_err(|e| format!("Das Symbol lässt sich nicht anklicken: {e}"))
        }
    }

    /// Presses the icon's button: on the taskbar, or in the overflow (opened for it if needed).
    pub(super) fn click(known: &Known, button: TrayButton) -> Result<(), String> {
        let automation = automation()?;
        let tray = taskbar().ok_or("Die Windows-Taskleiste ist nicht da")?;
        let mut element = find(&automation, tray, known, true).or_else(|| open_overflow().and_then(|window| find(&automation, window, known, false)));
        let mut opened = None;
        if element.is_none() {
            // In the overflow, which isn't open: Windows' own "^" opens it.
            let chevron = chevron(&automation, tray).ok_or("Der Pfeil für ausgeblendete Symbole ist nicht da")?;
            invoke(&chevron).map_err(|e| format!("Die ausgeblendeten Symbole ließen sich nicht öffnen: {e}"))?;
            let until = Instant::now() + Duration::from_millis(1500);
            while element.is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(60));
                element = open_overflow().and_then(|window| find(&automation, window, known, false));
            }
            if element.is_none() {
                // Not there after all (the app shows no icon now): the overflow closes again.
                if open_overflow().is_some() {
                    let _ = invoke(&chevron);
                }
                return Err(format!("{} zeigt gerade kein Symbol im Infobereich", known.item.name));
            }
            opened = Some(chevron);
        }
        let element = element.ok_or("Dieses Symbol gibt es im Infobereich nicht mehr")?;
        // The app may bring its window to the front: the dock was clicked just now, so NOVA may
        // pass that on, to Explorer (which tells the app) and to the app's processes if known.
        let mut grant = Vec::new();
        let mut explorer = 0u32;
        // SAFETY: a plain query about the taskbar's window.
        unsafe { GetWindowThreadProcessId(tray, Some(&mut explorer)) };
        grant.push(explorer);
        if let Some(remembered) = &known.remembered {
            grant.extend(pids_of(&remembered.exe));
        }
        for pid in grant.into_iter().filter(|&pid| pid != 0) {
            // SAFETY: a grant only; it fails harmlessly when NOVA has nothing to give.
            let _ = unsafe { AllowSetForegroundWindow(pid) };
        }
        match button {
            TrayButton::Left | TrayButton::Double => {
                invoke(&element)?;
                // Opened for this click: closed again once the app took over, unless it closed itself.
                if let Some(chevron) = opened {
                    std::thread::sleep(Duration::from_millis(350));
                    if open_overflow().is_some() {
                        let _ = invoke(&chevron);
                    }
                }
                Ok(())
            }
            TrayButton::Right => {
                let three: IUIAutomationElement3 = element.cast().map_err(|e| format!("Das Menü des Symbols ist nicht erreichbar: {e}"))?;
                // SAFETY: a COM call on an interface owned here.
                unsafe { three.ShowContextMenu() }.map_err(|e| format!("Das Menü des Symbols ist nicht erreichbar: {e}"))
            }
        }
    }

    #[cfg(test)]
    pub(super) fn chevron_found() -> Option<String> {
        let automation = automation().ok()?;
        let element = chevron(&automation, taskbar()?)?;
        // SAFETY: a COM call on an interface owned here.
        unsafe { element.CurrentName().ok().map(|n| n.to_string()) }
    }

    #[cfg(test)]
    pub(super) fn memory_now() -> Vec<Remembered> {
        let running = running();
        let mut memory = remembered();
        for entry in &mut memory {
            entry.running = running.contains(&entry.exe.to_lowercase());
            if entry.running && entry.tip.trim().is_empty() {
                entry.description = description(&entry.exe);
            }
        }
        memory
    }
}

/// Segoe Fluent's chevrons (up, down, left, right): the overflow button's glyph.
#[cfg_attr(not(windows), allow(dead_code))]
fn chevron_glyph(c: char) -> bool {
    matches!(c, '\u{E70D}' | '\u{E70E}' | '\u{E76B}' | '\u{E76C}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_counts_from_tooltips() {
        assert_eq!(badge_hint("WhatsApp - 3 ungelesene Nachrichten"), Some(3));
        assert_eq!(badge_hint("Discord - 12 unread messages"), Some(12));
        assert_eq!(badge_hint("Telegram (5)"), Some(5));
        assert_eq!(badge_hint("Outlook: 2 neue E-Mails"), Some(2));
        assert_eq!(badge_hint("Ungelesen: 7"), Some(7));
        assert_eq!(badge_hint("Unread:4"), Some(4));
        assert_eq!(badge_hint("Signal (1 neue Nachricht)"), Some(1));
        assert_eq!(badge_hint("1 new message"), Some(1));
        assert_eq!(badge_hint("Microsoft Teams\n4 Erwähnungen"), Some(4));
        assert_eq!(badge_hint("Updates (2)"), Some(2));
        assert_eq!(badge_hint("Thunderbird - 1.234 ungelesene"), None);
    }

    #[test]
    fn ignores_numbers_that_are_no_counts() {
        for tip in [
            "Steam - synchronisiert",
            "Akku: 92 %",
            "Lautstärke 92%",
            " OneDrive - Persönlich\nNicht angemeldet",
            "Version 1.2.3",
            "Discord",
            "Thunderbird (0)",
            "12:30 Uhr",
            "NVIDIA (64-bit)",
            "Spotify (2024)",
            "Wallpaper Engine 2.5",
            "app-1.0.9273",
            "3 Freunde online",
            "",
        ] {
            assert_eq!(badge_hint(tip), None, "{tip:?}");
        }
    }

    #[test]
    fn names_icons_shortly() {
        assert_eq!(display_name("WhatsApp - 3 ungelesene Nachrichten", "WhatsApp.Root.exe"), "WhatsApp");
        assert_eq!(display_name(" OneDrive - Persönlich\nNicht angemeldet", "OneDrive.exe"), "OneDrive");
        assert_eq!(display_name("Telegram (5)", "Telegram.exe"), "Telegram");
        assert_eq!(display_name("", r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.2648\WhatsApp.Root.exe"), "WhatsApp");
        assert_eq!(display_name("", r"C:\Users\me\AppData\Local\Discord\app-1.0.9273\Discord.EXE"), "Discord");
        assert_eq!(display_name("Steam", "steam.exe"), "Steam");
        assert_eq!(display_name("- odd", "x.exe"), "- odd");
        assert_eq!(display_name(&"x".repeat(60), "x.exe").chars().count(), 40);
        assert_eq!(program_name(""), "App");
    }

    #[test]
    fn ids_are_stable_and_checked() {
        let steam = remembered_id("12387293122186051718");
        assert_eq!(steam, remembered_id("12387293122186051718"));
        assert_ne!(steam, remembered_id("12387293122186051719"));
        assert!(valid_id(&steam));
        // A changed count keeps the id.
        assert_eq!(button_id("Mail - 3 neue"), button_id("Mail - 4 neue"));
        assert_eq!(button_id("Telegram (3)"), button_id("Telegram (12)"));
        assert!(valid_id(&button_id("OneDrive")));
        for bad in ["", "t123", "x0123456789abcdef", "t0123456789ABCDEF", "t0123456789abcdeg", "t0123456789abcdef0", "../../etc", "tö123456789abcde"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn tooltips_are_tidied() {
        assert_eq!(clean_tooltip("  OneDrive - Persönlich \r\n\r\n Nicht angemeldet "), "OneDrive - Persönlich\nNicht angemeldet");
        assert_eq!(clean_tooltip(&"a".repeat(400)).chars().count(), 300);
        assert_eq!(normalized(" OneDrive - Persönlich\nNicht  angemeldet"), "onedrive - persönlich nicht angemeldet");
    }

    #[test]
    fn mouse_buttons() {
        assert_eq!(TrayButton::parse("left"), Some(TrayButton::Left));
        assert_eq!(TrayButton::parse("right"), Some(TrayButton::Right));
        assert_eq!(TrayButton::parse("double"), Some(TrayButton::Double));
        assert_eq!(TrayButton::parse("middle"), None);
    }

    #[test]
    fn known_folders_resolve() {
        let folder = |guid: &str| (guid == "6D809377-6AF0-444B-8957-A3773F02200E").then(|| r"C:\Program Files".to_string());
        assert_eq!(resolve_folder(r"{6D809377-6AF0-444B-8957-A3773F02200E}\WindowsApps\WhatsApp.Root.exe", folder).as_deref(), Some(r"C:\Program Files\WindowsApps\WhatsApp.Root.exe"));
        assert_eq!(resolve_folder(r"C:\Users\me\Discord.exe", folder).as_deref(), Some(r"C:\Users\me\Discord.exe"));
        assert_eq!(resolve_folder(r"{00000000-0000-0000-0000-000000000000}\x.exe", folder), None);
        assert_eq!(resolve_folder(r"{broken", folder), None);
    }

    #[test]
    fn snapshots_must_be_pngs() {
        let png = crate::shell::encode_png(1, 1, &[255, 0, 0, 255]).unwrap();
        assert!(snapshot_url(&png).unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(snapshot_url(b"GIF89a....."), None);
        assert_eq!(snapshot_url(&[]), None);
    }

    #[test]
    fn descriptions_become_names() {
        assert_eq!(friendly_description("Windows Security notification icon", r"C:\Windows\System32\SecurityHealthSystray.exe"), "Windows Security");
        assert_eq!(friendly_description("WhatsApp.Root", r"C:\WindowsApps\WhatsApp.Root.exe"), "");
        assert_eq!(friendly_description(" Microsoft OneDrive ", "OneDrive.exe"), "Microsoft OneDrive");
        assert_eq!(friendly_description("Claude", r"C:\WindowsApps\claude.exe"), "Claude");
        assert_eq!(friendly_description("Tray", "x.exe"), "Tray");
        assert_eq!(display_name(&friendly_description("AMD Software: Host Application", "RadeonSoftware.exe"), "RadeonSoftware.exe"), "AMD Software");
    }

    #[test]
    fn hosts_are_never_guessed() {
        assert!(host_program(r"C:\Windows\explorer.exe"));
        assert!(host_program(r"C:\Windows\System32\WindowsPowerShell\v1.0\PowerShell.exe"));
        assert!(!host_program(r"C:\Users\me\AppData\Local\Discord\app-1.0.9273\Discord.exe"));
    }

    fn remembered(key: &str, exe: &str, tip: &str, promoted: bool, running: bool) -> Remembered {
        Remembered { key: key.into(), exe: exe.into(), tip: tip.into(), promoted, running, icon: Some(format!("pic:{key}")), ..Default::default() }
    }

    fn seen(name: &str, left: i32) -> Seen {
        Seen { name: name.into(), rect: (left, 1032, left + 32, 1080) }
    }

    /// This PC's tray as measured: OneDrive on the taskbar, the rest in the overflow.
    fn memory() -> Vec<Remembered> {
        vec![
            remembered("1", r"C:\Users\me\AppData\Local\Microsoft\OneDrive\OneDrive.exe", "", true, true),
            remembered("2", r"C:\Program Files\WindowsApps\WhatsApp_2.2648\WhatsApp.Root.exe", "", false, true),
            remembered("3", r"C:\Program Files\WindowsApps\WhatsApp_2.2641\WhatsApp.Root.exe", "", false, false),
            remembered("4", r"C:\Program Files (x86)\Steam\steam.exe", "Steam - synchronisiert", false, true),
            remembered("5", r"C:\Users\me\AppData\Local\Discord\app-1.0.9273\Discord.exe", "", false, true),
            remembered("6", r"C:\Users\me\AppData\Local\Roblox\Versions\v1\RobloxPlayerBeta.exe", "Roblox", false, false),
            remembered("7", r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", "", false, true),
            remembered("8", r"C:\Windows\explorer.exe", "", false, true),
            remembered("9", r"C:\Users\me\AppData\Local\NOVA\nova.exe", "NOVA", false, true),
        ]
    }

    #[test]
    fn taskbar_first_then_the_overflow_guessed() {
        let shown = [seen(" OneDrive - Persönlich\nNicht angemeldet", 1683)];
        let known = merge(&shown, &[], &memory(), r"C:\Users\me\AppData\Local\NOVA\nova.exe");
        let list: Vec<_> = known.iter().map(|k| (k.item.name.as_str(), k.item.hidden, k.item.live, k.item.icon.as_deref())).collect();
        assert_eq!(
            list,
            vec![
                ("OneDrive", false, true, Some("pic:1")),
                ("Discord", true, false, Some("pic:5")),
                ("Steam", true, false, Some("pic:4")),
                ("WhatsApp", true, false, Some("pic:2")),
            ]
        );
        assert_eq!(known[0].item.tooltip, "OneDrive - Persönlich\nNicht angemeldet");
        assert_eq!(known[2].item.tooltip, "Steam - synchronisiert");
        assert_eq!(known[0].item.id, remembered_id("1"));
        // What a click needs to find them again, without the pictures.
        assert_eq!(known[3].remembered.as_ref().map(|r| (r.key.as_str(), r.icon.is_none())), Some(("2", true)));
    }

    #[test]
    fn an_unreadable_taskbar_guesses_its_icons_too() {
        let mut memory = memory();
        memory[1].description = "WhatsApp.Root".into();
        let known = merge(&[], &[], &memory, r"C:\Users\me\AppData\Local\NOVA\nova.exe");
        let list: Vec<_> = known.iter().map(|k| (k.item.name.as_str(), k.item.hidden, k.item.live)).collect();
        assert_eq!(list, vec![("OneDrive", false, false), ("Discord", true, false), ("Steam", true, false), ("WhatsApp", true, false)]);
    }

    #[test]
    fn a_readable_overflow_is_the_truth() {
        let shown = [seen("Steam", 1760), seen("OneDrive - Persönlich", 1683)];
        let overflow = [seen("WhatsApp - 2 ungelesene Nachrichten", 10), seen("Unbekannt (3)", 50)];
        let known = merge(&shown, &overflow, &memory(), "nova.exe");
        let list: Vec<_> = known.iter().map(|k| (k.item.name.as_str(), k.item.hidden, k.item.live, k.item.badge, k.item.icon.is_some())).collect();
        assert_eq!(
            list,
            vec![
                ("OneDrive", false, true, None, true),
                ("Steam", false, true, None, true),
                ("WhatsApp", true, true, Some(2), true),
                ("Unbekannt", true, true, Some(3), false),
            ]
        );
        // Discord isn't guessed: the overflow said what is there.
        assert!(known.iter().all(|k| k.item.live));
    }

    #[test]
    fn buttons_without_memory_still_list() {
        let shown = [seen("Mail - 3 neue E-Mails", 20), seen("Steam", 0), seen("", 40), seen("NOVA", 60)];
        let known = merge(&shown, &[], &[], r"C:\x\nova.exe");
        let names: Vec<_> = known.iter().map(|k| (k.item.name.as_str(), k.item.badge)).collect();
        assert_eq!(names, vec![("Steam", None), ("Mail", Some(3))]);
        assert!(known.iter().all(|k| valid_id(&k.item.id) && k.item.id.starts_with('u')));
    }

    #[test]
    fn fits_by_tooltip_or_program() {
        let steam = remembered("4", r"C:\Steam\steam.exe", "Steam", false, true);
        assert!(fit("Steam - synchronisiert", &steam, false) >= 3);
        assert_eq!(fit("Discord", &steam, false), 0);
        let roblox = remembered("6", r"C:\Roblox\RobloxPlayerBeta.exe", "Roblox", false, false);
        assert!(fit("Roblox", &roblox, false) >= 3);
        let amd = Remembered { description: "AMD Software: Host Application".into(), ..remembered("7", r"C:\AMD\RadeonSoftware.exe", "", true, true) };
        assert!(fit("AMD Software: Adrenalin Edition", &amd, true) >= 3);
        // No description: nothing matches by it (not "App" in every name).
        let bare = remembered("9", r"C:\x\q.exe", "", false, true);
        assert_eq!(fit("WhatsApp", &bare, false), 0);
        // Running and in the right place counts more.
        let old = remembered("8", r"C:\old\steam.exe", "Steam", false, false);
        assert!(fit("Steam", &steam, false) > fit("Steam", &old, false));
    }

    #[test]
    fn clicks_find_their_button_again() {
        let known = merge(&[seen("WhatsApp - 2 ungelesene Nachrichten", 1700), seen("Steam", 1740)], &[], &memory(), "nova.exe");
        let whatsapp = known.iter().find(|k| k.item.name == "WhatsApp").unwrap();
        // The count changed meanwhile.
        let now = [seen("Steam", 1700), seen("WhatsApp - 3 ungelesene Nachrichten", 1740)];
        assert_eq!(choose(&now, whatsapp, true), Some(1));
        // A guessed icon is found in the overflow by Windows' memory of it.
        let discord = known.iter().find(|k| k.item.name == "Discord").unwrap();
        assert!(!discord.item.live);
        let overflow = [seen("Steam", 0), seen("Discord", 40)];
        assert_eq!(choose(&overflow, discord, false), Some(1));
        assert_eq!(choose(&[seen("Steam", 0)], discord, false), None);
    }

    #[test]
    fn overflow_glyphs() {
        assert!(chevron_glyph('\u{E70E}'));
        assert!(!chevron_glyph('A'));
    }

    /// Read-only look at this PC's tray: `cargo test --lib dock::tray -- --ignored --nocapture`.
    /// Reads the taskbar, Windows' memory of the icons and the running programs; clicks nothing,
    /// opens nothing, changes nothing.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_look() {
        let started = Instant::now();
        let memory = crate::shell::with_com(false, || Ok::<_, String>(win::memory_now())).unwrap();
        println!("memory in {:?}: {} icons, {} running", started.elapsed(), memory.len(), memory.iter().filter(|m| m.running).count());
        for m in memory.iter().filter(|m| m.running) {
            println!("  running: {} tip={:?} description={:?} promoted={} picture={}", m.exe, m.tip, m.description, m.promoted, m.icon.is_some());
        }
        println!("overflow window: {:?}, chevron: {:?}", win::overflow(), crate::shell::with_com(false, || Ok::<_, String>(win::chevron_found())));
        let started = Instant::now();
        let items = current();
        println!("dock_tray in {:?}:", started.elapsed());
        for item in &items {
            println!("  {} {:?} hidden={} live={} badge={:?} picture={} tooltip={:?}", item.id, item.name, item.hidden, item.live, item.badge, item.icon.as_ref().map(|i| i.len()).unwrap_or(0), item.tooltip);
        }
        *lock(&SNAPSHOT) = None;
        let started = Instant::now();
        let again = current();
        println!("again (caches warm) in {:?}: {} items, same ids: {}", started.elapsed(), again.len(), again.iter().map(|i| &i.id).eq(items.iter().map(|i| &i.id)));
        let started = Instant::now();
        let _ = current();
        println!("within FRESH in {:?}", started.elapsed());
    }
}
