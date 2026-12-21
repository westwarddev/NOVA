//! Windows' own taskbar (page Gestalten → Dock → "Windows-Taskleiste"), for everyone who keeps it.
//!
//! Every setting here is one Windows has itself: NOVA writes the same value Windows' settings
//! page writes and tells the taskbar the same way. Nothing is injected into Explorer. How this
//! works was looked up in the modules of build 26200.9974 (SettingsHandlers_DesktopTaskbar.dll
//! and taskbar.dll): the taskbar uses the very classes of the settings page, and those watch
//! the registry, so a written value shows at once. Some also want WM_SETTINGCHANGE
//! ("TraySettings"; colours "ImmersiveColorSet"). Only the bar's position is read once at
//! Explorer's start; a running bar moves when it is told to (see `MOVE_BAR`).
//!
//! A value that isn't there means Windows' default, and "as it was" then means: gone again.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::{forget, only_main, original, originals, remember, CommandResult};
use crate::storage::Database;

/// In front of every note of this brick (see windows_look/mod.rs).
const NOTES: &str = "taskbar.";

/// Where a setting lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Explorer\Advanced
    Advanced,
    /// Explorer\Advanced\TaskbarDeveloperSettings
    Developer,
    /// Search
    Search,
    /// Themes\Personalize
    Colours,
    /// Not in the registry: the taskbar itself knows (SHAppBarMessage).
    Bar,
}

/// What a setting can be.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// On (1) or off (0).
    Switch,
    /// One of these, by NOVA's name for it.
    OneOf(&'static [(&'static str, u32)]),
}

#[derive(Debug)]
struct Setting {
    /// NOVA's name for it, also in the window (src/features/design/windows/taskbar.ts).
    id: &'static str,
    place: Place,
    /// Windows' name for the value.
    name: &'static str,
    kind: Kind,
    /// What Windows does when the value is missing.
    default: u32,
}

const LABELS: Kind = Kind::OneOf(&[("hide", 0), ("full", 1), ("show", 2)]);
/// Windows' numbers for the edges (as ABE_LEFT …).
const BOTTOM: u32 = 3;

/// Everything that can be set, and nothing else. The numbers are the ones Windows' settings
/// page reads and writes; for some of them the web says otherwise.
const SETTINGS: &[Setting] = &[
    Setting { id: "align", place: Place::Advanced, name: "TaskbarAl", kind: Kind::OneOf(&[("left", 0), ("center", 1)]), default: 1 },
    Setting { id: "search", place: Place::Search, name: "SearchboxTaskbarMode", kind: Kind::OneOf(&[("hidden", 0), ("icon", 1), ("box", 2), ("label", 3)]), default: 2 },
    Setting { id: "taskView", place: Place::Advanced, name: "ShowTaskViewButton", kind: Kind::Switch, default: 1 },
    Setting { id: "widgets", place: Place::Advanced, name: "TaskbarDa", kind: Kind::Switch, default: 1 },
    Setting { id: "labels", place: Place::Advanced, name: "TaskbarGlomLevel", kind: LABELS, default: 0 },
    Setting { id: "labelsOther", place: Place::Advanced, name: "MMTaskbarGlomLevel", kind: LABELS, default: 0 },
    Setting { id: "smallIcons", place: Place::Advanced, name: "IconSizePreference", kind: Kind::OneOf(&[("always", 0), ("never", 1), ("full", 2)]), default: 2 },
    Setting { id: "size", place: Place::Advanced, name: "TaskbarSize", kind: Kind::OneOf(&[("normal", 0), ("small", 1)]), default: 0 },
    Setting { id: "position", place: Place::Advanced, name: "TaskbarLocation", kind: Kind::OneOf(&[("left", 0), ("top", 1), ("right", 2), ("bottom", BOTTOM)]), default: BOTTOM },
    Setting { id: "allDisplays", place: Place::Advanced, name: "MMTaskbarEnabled", kind: Kind::Switch, default: 1 },
    Setting { id: "appsOn", place: Place::Advanced, name: "MMTaskbarMode", kind: Kind::OneOf(&[("all", 0), ("mainAndHere", 1), ("here", 2)]), default: 0 },
    Setting { id: "seconds", place: Place::Advanced, name: "ShowSecondsInSystemClock", kind: Kind::Switch, default: 0 },
    Setting { id: "badges", place: Place::Advanced, name: "TaskbarBadges", kind: Kind::Switch, default: 1 },
    Setting { id: "flashing", place: Place::Advanced, name: "TaskbarFlashing", kind: Kind::Switch, default: 1 },
    Setting { id: "endTask", place: Place::Developer, name: "TaskbarEndTask", kind: Kind::Switch, default: 0 },
    Setting { id: "autoHide", place: Place::Bar, name: "AutoHide", kind: Kind::Switch, default: 0 },
    Setting { id: "light", place: Place::Colours, name: "SystemUsesLightTheme", kind: Kind::Switch, default: 1 },
    Setting { id: "accent", place: Place::Colours, name: "ColorPrevalence", kind: Kind::Switch, default: 0 },
    Setting { id: "transparency", place: Place::Colours, name: "EnableTransparency", kind: Kind::Switch, default: 1 },
];

/// A setting's value as the window sees it: true/false, or one of its names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Choice {
    Switch(bool),
    Named(String),
}

impl Setting {
    /// What Windows makes of the stored number: one it doesn't know counts as the default.
    fn effective(&self, raw: Option<u32>) -> u32 {
        let Some(raw) = raw else { return self.default };
        match self.kind {
            Kind::Switch => u32::from(raw != 0),
            Kind::OneOf(options) => if options.iter().any(|(_, number)| *number == raw) { raw } else { self.default },
        }
    }

    fn choice(&self, raw: Option<u32>) -> Choice {
        let number = self.effective(raw);
        match self.kind {
            Kind::Switch => Choice::Switch(number != 0),
            Kind::OneOf(options) => Choice::Named(options.iter().find(|(_, n)| *n == number).map_or("", |(name, _)| name).to_string()),
        }
    }

    fn number(&self, choice: &Choice) -> Option<u32> {
        match (self.kind, choice) {
            (Kind::Switch, Choice::Switch(on)) => Some(u32::from(*on)),
            (Kind::OneOf(options), Choice::Named(wanted)) => options.iter().find(|(name, _)| name == wanted).map(|(_, number)| *number),
            _ => None,
        }
    }

    fn note(&self) -> String {
        format!("{NOTES}{}", self.name)
    }
}

/// One change the window asks for.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    id: String,
    value: Choice,
}

/// Why a setting can't be changed (now).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Lock {
    /// A company or school decides it.
    Policy,
    /// Windows lets only its own settings page change it.
    Windows,
    /// This Windows doesn't have it (yet).
    NotYet,
    /// NOVA's dock has the taskbar's place, and needs this one itself.
    Dock,
    /// Windows refused it when asked; the detail says what it said.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Refused {
    id: &'static str,
    why: Lock,
    detail: Option<String>,
}

/// The taskbar as Windows has it right now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarState {
    values: BTreeMap<&'static str, Choice>,
    /// What differs from how it was before NOVA.
    changed: Vec<&'static str>,
    locked: BTreeMap<&'static str, Lock>,
    /// Written, but the bar on the screen doesn't show it: it needs a new start of Explorer.
    pending: Vec<&'static str>,
    /// NOVA's dock has the taskbar's place.
    dock: bool,
    displays: usize,
    /// Windows' accent colour, "#rrggbb".
    accent: Option<String>,
    /// What the last change could not do.
    refused: Vec<Refused>,
}

/// What this PC has, as far as it decides what can be set.
#[derive(Debug, Clone, Copy)]
struct Facts {
    dock: bool,
    /// Windows' new position and size, which Microsoft switches on PC by PC.
    movable: bool,
    resizable: bool,
    /// Windows' guard (UCPD) is there: it keeps other programs from switching its Widgets.
    widgets_guarded: bool,
    displays: usize,
}

/// What a change is told the taskbar with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum News {
    Taskbar,
    Colours,
}

/// The taskbar on the screen. Tests use one of their own: they never touch the real one.
trait Bar {
    /// An error while there is no taskbar to ask: Explorer is just starting anew. "Doesn't hide"
    /// would be a guess, and a note might go because of it.
    fn auto_hide(&self) -> CommandResult<bool>;
    fn set_auto_hide(&self, on: bool);
    fn tell(&self, news: News);
    fn move_to(&self, edge: u32);
    /// The edge it is at, if it can be told.
    fn edge(&self) -> Option<u32>;
}

/// Where the values are: Windows' own keys, or throwaway ones in tests.
#[derive(Debug, Clone)]
struct Keys {
    base: String,
    policies: String,
}

impl Keys {
    fn windows() -> Self {
        Keys { base: "Software\\Microsoft\\Windows\\CurrentVersion".into(), policies: "Software\\Policies\\Microsoft".into() }
    }

    fn path(&self, place: Place) -> String {
        let below = match place {
            Place::Advanced | Place::Bar => "Explorer\\Advanced",
            Place::Developer => "Explorer\\Advanced\\TaskbarDeveloperSettings",
            Place::Search => "Search",
            Place::Colours => "Themes\\Personalize",
        };
        format!("{}\\{below}", self.base)
    }
}

/// Rules a company can set, and the setting each one takes away: (setting, key, value, what counts
/// as set; none for any number).
const POLICIES: &[(&str, &str, &str, Option<u32>)] = &[
    ("position", "Windows\\Explorer", "DisableTaskbarPosition", Some(1)),
    ("size", "Windows\\Explorer", "DisableTaskbarSize", Some(1)),
    ("smallIcons", "Windows\\Explorer", "ConfigureTaskbarSmallButtonBehavior", None),
    ("taskView", "Windows\\Explorer", "HideTaskViewButton", Some(1)),
    ("allDisplays", "Windows\\Explorer", "TaskbarNoMultimon", Some(1)),
    ("search", "Windows\\Windows Search", "SearchOnTaskbarMode", None),
    ("widgets", "Dsh", "AllowNewsAndInterests", Some(0)),
];

fn setting(id: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.id == id)
}

fn read(keys: &Keys, bar: &dyn Bar, setting: &Setting) -> CommandResult<Option<u32>> {
    if setting.place == Place::Bar {
        return bar.auto_hide().map(|on| Some(u32::from(on)));
    }
    registry::read(&keys.path(setting.place), setting.name)
}

fn write(keys: &Keys, bar: &dyn Bar, setting: &Setting, raw: Option<u32>) -> CommandResult<()> {
    if setting.place == Place::Bar {
        bar.set_auto_hide(raw.is_some_and(|on| on != 0));
        return Ok(());
    }
    let path = keys.path(setting.place);
    match raw {
        Some(number) => registry::write(&path, setting.name, number),
        None => {
            registry::remove(&path, setting.name)?;
            if setting.place == Place::Developer {
                // A key that came with the value goes with it.
                registry::remove_empty_key(&path);
            }
            Ok(())
        }
    }
}

fn locks(keys: &Keys, facts: &Facts) -> BTreeMap<&'static str, Lock> {
    let mut locked = BTreeMap::new();
    if facts.dock {
        // The dock keeps the taskbar hidden itself, at the edge it found it.
        locked.insert("autoHide", Lock::Dock);
        locked.insert("position", Lock::Dock);
    }
    if !facts.movable {
        locked.insert("position", Lock::NotYet);
    }
    if !facts.resizable {
        locked.insert("size", Lock::NotYet);
    }
    if facts.widgets_guarded {
        locked.insert("widgets", Lock::Windows);
    }
    for (id, key, value, when) in POLICIES {
        let set = registry::policy(&format!("{}\\{key}", keys.policies), value);
        if set.is_some_and(|number| when.is_none_or(|only| number == only)) {
            locked.insert(id, Lock::Policy);
        }
    }
    locked
}

/// One writer at a time, so a note and its change always belong together.
static CHANGING: Mutex<()> = Mutex::new(());

/// The taskbar's settings as they are now. Notes of things that are back to how they were (the
/// user may have done that in Windows) go.
fn state(db: &Database, keys: &Keys, bar: &dyn Bar, facts: &Facts) -> CommandResult<TaskbarState> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let notes: BTreeMap<String, Value> = originals(db, NOTES)?.into_iter().map(|(id, note)| (id, note.value)).collect();
    let mut values = BTreeMap::new();
    let mut changed = Vec::new();
    for setting in SETTINGS {
        // One that can't be read shows as Windows' default; changing it says what is wrong.
        let raw = read(keys, bar, setting).ok().flatten();
        values.insert(setting.id, setting.choice(raw));
        let Some(before) = notes.get(&setting.note()).and_then(noted) else { continue };
        if setting.effective(before) != setting.effective(raw) {
            changed.push(setting.id);
        } else if setting.place != Place::Bar {
            forget(db, &setting.note())?;
        }
        // Hiding is different: while the dock goes away the bar still hides for its sake, and
        // only looks as before. Its note stays until NOVA puts it back.
    }
    let mut pending = Vec::new();
    if facts.movable && !facts.dock {
        let wanted = setting("position").map_or(BOTTOM, |position| position.effective(read(keys, bar, position).ok().flatten()));
        if bar.edge().is_some_and(|edge| edge != wanted) {
            pending.push("position");
        }
    }
    Ok(TaskbarState { values, changed, locked: locks(keys, facts), pending, dock: facts.dock, displays: facts.displays, accent: None, refused: Vec::new() })
}

/// A note's number: none inside when Windows had no value, nothing at all when it can't be read.
fn noted(value: &Value) -> Option<Option<u32>> {
    if value.is_null() {
        return Some(None);
    }
    value.as_u64().and_then(|number| u32::try_from(number).ok()).map(Some)
}

/// Writes one setting; says whether anything was written. The original is noted first, and
/// choosing what it was before NOVA brings back exactly that (also "no value at all").
fn change(db: &Database, keys: &Keys, bar: &dyn Bar, setting: &Setting, wanted: u32) -> CommandResult<bool> {
    let now = read(keys, bar, setting)?;
    if setting.effective(now) == wanted {
        return Ok(false);
    }
    let note = setting.note();
    let first = original(db, &note)?;
    let before = match &first {
        Some(first) => noted(&first.value).ok_or("NOVAs Notiz zum Original ist beschädigt.")?,
        None => {
            remember(db, &note, now.map_or(Value::Null, |number| json!(number)))?;
            now
        }
    };
    let back = setting.effective(before) == wanted;
    let written = write(keys, bar, setting, if back { before } else { Some(wanted) });
    // What Windows really has counts, not that the call went through. When it can't be told, the
    // note stays.
    let has = read(keys, bar, setting)?;
    if setting.effective(has) != wanted {
        if first.is_none() && has == now {
            forget(db, &note)?;
        }
        return Err(written.err().unwrap_or_else(|| "Windows hat es gleich wieder zurückgestellt.".into()));
    }
    if back {
        forget(db, &note)?;
    }
    Ok(true)
}

fn news_of(setting: &Setting) -> News {
    if setting.place == Place::Colours { News::Colours } else { News::Taskbar }
}

/// Tells the taskbar about what was written, each kind of news once.
fn announce(keys: &Keys, bar: &dyn Bar, written: &[&Setting]) {
    for news in [News::Taskbar, News::Colours] {
        if written.iter().any(|setting| setting.place != Place::Bar && news_of(setting) == news) {
            bar.tell(news);
        }
    }
    if let Some(position) = written.iter().find(|setting| setting.id == "position") {
        bar.move_to(position.effective(read(keys, bar, position).ok().flatten()));
    }
}

/// The bar hides itself only at the bottom: it stops hiding before anything else changes, and
/// starts hiding last.
fn turn(setting: &Setting, hides: bool) -> u8 {
    match (setting.place == Place::Bar, hides) {
        (true, false) => 0,
        (false, _) => 1,
        (true, true) => 2,
    }
}

/// Changes the settings asked for. Everything is checked before anything is written; after
/// that, one that Windows refuses doesn't stop the others.
fn set(db: &Database, keys: &Keys, bar: &dyn Bar, facts: &Facts, changes: &[Change]) -> CommandResult<Vec<Refused>> {
    let mut wanted: Vec<(&'static Setting, u32)> = Vec::new();
    for change in changes {
        let setting = setting(&change.id).ok_or_else(|| format!("Diese Einstellung kennt NOVA nicht: {}", change.id))?;
        let number = setting.number(&change.value).ok_or_else(|| format!("Das geht bei dieser Einstellung nicht: {}", change.id))?;
        wanted.retain(|(other, _)| other.id != setting.id);
        wanted.push((setting, number));
    }
    wanted.sort_by_key(|(setting, number)| turn(setting, *number != 0));
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let locked = locks(keys, facts);
    let mut refused = Vec::new();
    let mut written: Vec<&Setting> = Vec::new();
    for (setting, number) in wanted {
        if let Some(why) = locked.get(setting.id) {
            refused.push(Refused { id: setting.id, why: *why, detail: None });
            continue;
        }
        match change(db, keys, bar, setting, number) {
            Ok(true) => written.push(setting),
            Ok(false) => {}
            Err(detail) if detail == DENIED && setting.id == "widgets" => refused.push(Refused { id: setting.id, why: Lock::Windows, detail: None }),
            Err(detail) => refused.push(Refused { id: setting.id, why: Lock::Failed, detail: Some(detail) }),
        }
    }
    announce(keys, bar, &written);
    Ok(refused)
}

/// Everything NOVA changed here as it was. One that fails keeps its note and doesn't stop the others.
fn put_back(db: &Database, keys: &Keys, bar: &dyn Bar, facts: &Facts) -> CommandResult<()> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let mut troubles: Vec<String> = Vec::new();
    let mut todo: Vec<(&'static Setting, Option<u32>)> = Vec::new();
    for (id, note) in originals(db, NOTES)? {
        match (SETTINGS.iter().find(|setting| setting.note() == id), noted(&note.value)) {
            (Some(setting), Some(before)) => todo.push((setting, before)),
            _ => troubles.push(format!("Das Original von „{id}“ kann NOVA nicht lesen.")),
        }
    }
    todo.sort_by_key(|(setting, before)| turn(setting, before.is_some_and(|number| number != 0)));
    let mut written: Vec<&Setting> = Vec::new();
    for (setting, before) in todo {
        if facts.dock && matches!(setting.id, "autoHide" | "position") {
            troubles.push("Position und Ausblenden der Taskleiste gehen erst zurück, wenn das NOVA-Dock aus ist.".into());
            continue;
        }
        let back = || -> CommandResult<bool> {
            if read(keys, bar, setting)? == before {
                return Ok(false);
            }
            write(keys, bar, setting, before)?;
            if read(keys, bar, setting)? != before {
                return Err("Windows hat es gleich wieder zurückgestellt.".into());
            }
            Ok(true)
        };
        match back().and_then(|wrote| forget(db, &setting.note()).map(|()| wrote)) {
            Ok(true) => written.push(setting),
            Ok(false) => {}
            Err(trouble) => troubles.push(trouble),
        }
    }
    announce(keys, bar, &written);
    troubles.dedup();
    if troubles.is_empty() { Ok(()) } else { Err(troubles.join(" ")) }
}

/// What the registry says when Windows won't let NOVA write.
const DENIED: &str = "Windows erlaubt anderen Programmen nicht, das zu ändern.";

/// The few registry calls needed, all of them in this account's part (policies also for the PC).
#[cfg(windows)]
mod registry {
    use super::{CommandResult, DENIED};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, REG_DWORD, RRF_RT_REG_DWORD,
    };

    fn get(hive: HKEY, path: &str, name: &str) -> Result<Option<u32>, WIN32_ERROR> {
        let mut data = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: a u32 and its size are passed together; only a DWORD is accepted.
        let result = unsafe { RegGetValueW(hive, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&raw mut data).cast()), Some(&mut size)) };
        match result {
            ERROR_SUCCESS => Ok(Some(data)),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            other => Err(other),
        }
    }

    /// The number of a value; none when it isn't there.
    pub fn read(path: &str, name: &str) -> CommandResult<Option<u32>> {
        get(HKEY_CURRENT_USER, path, name).map_err(|e| format!("Windows hat dort etwas stehen, das NOVA nicht kennt ({}).", e.0))
    }

    /// A rule for this account, or for the whole PC (which wins).
    pub fn policy(path: &str, name: &str) -> Option<u32> {
        [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|hive| get(hive, path, name).ok().flatten())
    }

    /// One of the PC's own values, read only.
    pub fn machine(path: &str, name: &str) -> Option<u32> {
        get(HKEY_LOCAL_MACHINE, path, name).ok().flatten()
    }

    fn done(result: WIN32_ERROR) -> CommandResult<()> {
        match result {
            ERROR_SUCCESS => Ok(()),
            ERROR_ACCESS_DENIED => Err(DENIED.into()),
            other => Err(format!("Windows hat die Änderung abgelehnt ({}).", other.0)),
        }
    }

    pub fn write(path: &str, name: &str, number: u32) -> CommandResult<()> {
        // SAFETY: the number and its size in bytes are passed together.
        done(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some((&raw const number).cast()), size_of::<u32>() as u32) })
    }

    pub fn remove(path: &str, name: &str) -> CommandResult<()> {
        // SAFETY: valid strings; removes this one value only.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name)) } {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            other => done(other),
        }
    }

    /// Removes a key without values; one with something in it (or below it) stays.
    pub fn remove_empty_key(path: &str) {
        let path = HSTRING::from(path);
        let mut key = HKEY::default();
        let (mut values, mut below) = (1u32, 1u32);
        // SAFETY: valid strings and out pointers; the opened key is closed before it is removed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_QUERY_VALUE, &mut key) != ERROR_SUCCESS {
                return;
            }
            let known = RegQueryInfoKeyW(key, None, None, None, Some(&mut below), None, None, Some(&mut values), None, None, None, None);
            let _ = RegCloseKey(key);
            if known == ERROR_SUCCESS && values == 0 && below == 0 {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &path);
            }
        }
    }
}

#[cfg(not(windows))]
mod registry {
    use super::CommandResult;

    const ONLY_WINDOWS: &str = "Das geht nur unter Windows.";

    pub fn read(_: &str, _: &str) -> CommandResult<Option<u32>> {
        Ok(None)
    }
    pub fn policy(_: &str, _: &str) -> Option<u32> {
        None
    }
    pub fn write(_: &str, _: &str, _: u32) -> CommandResult<()> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn remove(_: &str, _: &str) -> CommandResult<()> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn remove_empty_key(_: &str) {}
}

/// The real taskbar.
#[cfg(windows)]
mod real {
    use super::{registry, Bar, Facts, News};
    use std::time::{Duration, Instant};
    use windows::core::{s, w, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetSystemMetrics, GetWindowThreadProcessId, SendMessageTimeoutW, SendNotifyMessageW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SM_CMONITORS, WM_SETTINGCHANGE, WM_USER};

    /// What Windows' settings page sends the bar to move it (wParam `MOVE_BAR_TO`, lParam the
    /// edge): the registry value alone is only read when Explorer starts. Not documented, so it
    /// is only sent where Windows has the movable bar (see `has_feature`), and whether the bar
    /// really went is looked up afterwards.
    const MOVE_BAR: u32 = WM_USER + 458;
    const MOVE_BAR_TO: usize = 6;

    /// Microsoft's numbers for the movable and the smaller taskbar, which it switches on PC by PC.
    const MOVABLE: u32 = 59_213_768;
    const RESIZABLE: u32 = 61_090_762;

    pub struct Taskbar {
        /// NOVA's dock has its place: then the bar's own state is the dock's doing.
        pub dock: bool,
    }

    fn tray() -> Option<HWND> {
        // SAFETY: looks up the shell's own window by its class name.
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
    }

    fn data(hwnd: HWND) -> APPBARDATA {
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
    }

    /// Waits until `is` says so, at most `ms`.
    fn until(ms: u64, is: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            if is() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    impl Bar for Taskbar {
        fn auto_hide(&self) -> Result<bool, String> {
            // The dock hides the taskbar itself: how it was before is what counts.
            if self.dock {
                return Ok(crate::dock::taskbar::was_auto_hide());
            }
            // A new Explorer brings its taskbar within moments.
            until(3000, || tray().is_some());
            let tray = tray().ok_or("Die Taskleiste ist gerade nicht da. Versuch es gleich noch einmal.")?;
            // SAFETY: the struct is sized for the call.
            Ok(unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(tray)) as u32 & ABS_AUTOHIDE != 0 })
        }

        fn set_auto_hide(&self, on: bool) {
            let Some(tray) = tray() else { return };
            let mut bar = data(tray);
            // SAFETY: as above; ABM_SETSTATE is the documented way to switch auto-hide.
            unsafe {
                let now = SHAppBarMessage(ABM_GETSTATE, &mut data(tray)) as u32;
                let next = if on { now | ABS_AUTOHIDE } else { now & !ABS_AUTOHIDE };
                bar.lParam = LPARAM(next as isize);
                SHAppBarMessage(ABM_SETSTATE, &mut bar);
            }
            until(1000, || self.auto_hide() == Ok(on));
        }

        fn tell(&self, news: News) {
            let what: PCWSTR = match news {
                News::Taskbar => w!("TraySettings"),
                News::Colours => w!("ImmersiveColorSet"),
            };
            // SAFETY: a static string; the call doesn't wait for the windows it goes to.
            unsafe {
                let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize));
            }
        }

        fn move_to(&self, edge: u32) {
            if self.dock || self.edge() == Some(edge) || !has_feature(MOVABLE) {
                return;
            }
            let Some(tray) = tray() else { return };
            // SAFETY: two numbers to the shell's own window, with a limit on the wait.
            unsafe { SendMessageTimeoutW(tray, MOVE_BAR, WPARAM(MOVE_BAR_TO), LPARAM(edge as isize), SMTO_ABORTIFHUNG, 2000, None) };
            until(1500, || self.edge() == Some(edge));
        }

        fn edge(&self) -> Option<u32> {
            let mut bar = data(tray()?);
            // SAFETY: the struct is sized for the call, which fills in the edge.
            (unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut bar) } != 0).then_some(bar.uEdge)
        }
    }

    /// `RTL_FEATURE_CONFIGURATION` of ntdll.
    #[repr(C)]
    #[derive(Default)]
    struct Feature {
        id: u32,
        /// Bits 0–3 who decided, bits 4–5 the state: 0 default, 1 off, 2 on.
        flags: u32,
        payload: u32,
    }

    /// Whether Microsoft has switched this part of Windows on here (read only). One that Windows
    /// keeps no record of counts as not there: better a setting too few than a button without effect.
    fn has_feature(id: u32) -> bool {
        type Query = unsafe extern "system" fn(u32, u32, *mut u64, *mut Feature) -> i32;
        // SAFETY: ntdll is always loaded; the signature is the one Windows' own code uses, and a
        // missing function is handled.
        unsafe {
            let Some(query) = GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|ntdll| GetProcAddress(ntdll, s!("RtlQueryFeatureConfiguration"))) else { return false };
            let query: Query = std::mem::transmute(query);
            let mut feature = Feature::default();
            let mut stamp = 0u64;
            query(id, 1, &mut stamp, &mut feature) >= 0 && (feature.flags >> 4) & 3 == 2
        }
    }

    pub fn facts(dock: bool) -> Facts {
        Facts {
            dock,
            movable: has_feature(MOVABLE),
            resizable: has_feature(RESIZABLE),
            // 4 = switched off.
            widgets_guarded: registry::machine("SYSTEM\\CurrentControlSet\\Services\\UCPD", "Start").is_some_and(|start| start != 4),
            // SAFETY: no arguments that could be wrong.
            displays: unsafe { GetSystemMetrics(SM_CMONITORS) }.max(1) as usize,
        }
    }

    /// Windows' accent colour; it keeps it as 0xAABBGGRR.
    pub fn accent() -> Option<String> {
        let abgr = registry::read("Software\\Microsoft\\Windows\\DWM", "AccentColor").ok().flatten()?;
        let [r, g, b, _] = abgr.to_le_bytes();
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }

    /// Restarts the Explorer that draws the taskbar (windows_look/icons/explorer.rs does it, the
    /// way installers do) and waits for the new one.
    pub fn restart_explorer() -> Result<(), String> {
        let old = tray().ok_or("Die Taskleiste läuft gerade nicht.")?;
        let mut pid = 0u32;
        // SAFETY: a window handle and an out pointer; the process handle is closed again.
        let is_explorer = unsafe {
            GetWindowThreadProcessId(old, Some(&mut pid));
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| e.message())?;
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(name.as_mut_ptr()), &mut len).is_ok();
            let _ = CloseHandle(process);
            known && String::from_utf16_lossy(&name[..len as usize]).to_lowercase().ends_with("\\explorer.exe")
        };
        // Only Explorer itself, never a shell someone put in its place.
        if !is_explorer {
            return Err("Deine Taskleiste kommt nicht von Windows. NOVA lässt sie in Ruhe.".into());
        }
        crate::windows_look::icons::explorer::restart()?;
        // The desktop stands before the taskbar does.
        if until(12000, || tray().is_some_and(|new| new != old)) { Ok(()) } else { Err("Die Taskleiste ist noch nicht zurück. Strg+Umschalt+Esc öffnet den Task-Manager: dort Datei, Neuen Task ausführen, „explorer“.".into()) }
    }
}

#[cfg(not(windows))]
mod real {
    use super::{Bar, Facts, News};

    pub struct Taskbar {
        pub dock: bool,
    }

    impl Bar for Taskbar {
        fn auto_hide(&self) -> Result<bool, String> {
            Ok(false)
        }
        fn set_auto_hide(&self, _: bool) {}
        fn tell(&self, _: News) {}
        fn move_to(&self, _: u32) {}
        fn edge(&self) -> Option<u32> {
            None
        }
    }

    pub fn facts(dock: bool) -> Facts {
        Facts { dock, movable: false, resizable: false, widgets_guarded: false, displays: 1 }
    }
    pub fn accent() -> Option<String> {
        None
    }
    pub fn restart_explorer() -> Result<(), String> {
        Err("Das geht nur unter Windows.".into())
    }
}

/// The dock has the taskbar's place (or is about to): some settings are its own then.
fn dock_is_on(db: &Database) -> bool {
    crate::dock::load_prefs(db).enabled
}

fn now(db: &Database) -> CommandResult<TaskbarState> {
    let facts = real::facts(dock_is_on(db));
    let mut state = state(db, &Keys::windows(), &real::Taskbar { dock: facts.dock }, &facts)?;
    state.accent = real::accent();
    Ok(state)
}

/// Puts this part of Windows back as it was.
pub fn restore<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let db = app.state::<Database>();
    let facts = real::facts(dock_is_on(&db));
    put_back(&db, &Keys::windows(), &real::Taskbar { dock: facts.dock }, &facts)
}

/// The same without a running NOVA: it is being removed, and its dock with it (see `uninstall`).
pub fn restore_with(db: &Database) -> Result<(), String> {
    put_back(db, &Keys::windows(), &real::Taskbar { dock: false }, &real::facts(false))
}

async fn run<T: Send + 'static>(work: impl FnOnce() -> CommandResult<T> + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// The taskbar's settings as Windows has them now.
#[tauri::command]
pub async fn windows_taskbar_state<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<TaskbarState> {
    only_main(&window)?;
    run(move || now(&app.state::<Database>())).await
}

/// Changes settings of Windows' taskbar and says what Windows has afterwards.
#[tauri::command]
pub async fn windows_taskbar_set<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, changes: Vec<Change>) -> CommandResult<TaskbarState> {
    only_main(&window)?;
    run(move || {
        let db = app.state::<Database>();
        let facts = real::facts(dock_is_on(&db));
        let refused = set(&db, &Keys::windows(), &real::Taskbar { dock: facts.dock }, &facts, &changes)?;
        Ok(TaskbarState { refused, ..now(&db)? })
    })
    .await
}

/// "Zurück auf Original" for the taskbar alone.
#[tauri::command]
pub async fn windows_taskbar_restore<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<TaskbarState> {
    only_main(&window)?;
    run(move || {
        restore(&app)?;
        now(&app.state::<Database>())
    })
    .await
}

/// Starts Explorer anew. The window asks the user first.
#[tauri::command]
pub async fn windows_taskbar_restart<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<TaskbarState> {
    only_main(&window)?;
    run(move || {
        let db = app.state::<Database>();
        if dock_is_on(&db) {
            return Err("Gerade ersetzt NOVAs Dock die Taskleiste. Schalte es erst aus.".into());
        }
        real::restart_explorer()?;
        now(&db)
    })
    .await
}

/// The pages this brick can open, by name: Windows' own, and the official pages of the two tools
/// that can do what Windows can't. Never an address from the window.
#[tauri::command]
pub async fn windows_taskbar_open<R: Runtime>(window: WebviewWindow<R>, page: String) -> CommandResult<()> {
    only_main(&window)?;
    run(move || match page.as_str() {
        "taskbar" => crate::shell::open_system_link("ms-settings:taskbar"),
        "colours" => crate::shell::open_system_link("ms-settings:colors"),
        "windhawk" => crate::shell::open_url("https://windhawk.net/mods/windows-11-taskbar-styler"),
        "translucenttb" => crate::shell::open_url("https://github.com/TranslucentTB/TranslucentTB"),
        _ => Err("Diese Seite kennt NOVA nicht.".into()),
    })
    .await
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A taskbar that only exists here, and writes down what it is told.
    struct Pretend {
        hides: Cell<bool>,
        /// Explorer is just starting anew.
        gone: Cell<bool>,
        edge: Cell<u32>,
        moves: bool,
        heard: RefCell<Vec<String>>,
    }

    impl Pretend {
        fn new() -> Self {
            Pretend { hides: Cell::new(false), gone: Cell::new(false), edge: Cell::new(BOTTOM), moves: true, heard: RefCell::default() }
        }
        fn heard(&self) -> Vec<String> {
            self.heard.take()
        }
    }

    impl Bar for Pretend {
        fn auto_hide(&self) -> CommandResult<bool> {
            if self.gone.get() { Err("gone".into()) } else { Ok(self.hides.get()) }
        }
        fn set_auto_hide(&self, on: bool) {
            if self.gone.get() {
                return;
            }
            self.hides.set(on);
            self.heard.borrow_mut().push(format!("hide {on}"));
        }
        fn tell(&self, news: News) {
            self.heard.borrow_mut().push(format!("{news:?}"));
        }
        fn move_to(&self, edge: u32) {
            self.heard.borrow_mut().push(format!("move {edge}"));
            if self.moves {
                self.edge.set(edge);
            }
        }
        fn edge(&self) -> Option<u32> {
            Some(self.edge.get())
        }
    }

    const ALL: Facts = Facts { dock: false, movable: true, resizable: true, widgets_guarded: false, displays: 2 };

    /// A part of the registry of its own that goes away with the test: Windows' values are never written.
    struct Scratch {
        root: String,
        keys: Keys,
        db: Database,
    }

    impl Scratch {
        fn new(label: &str) -> Self {
            let root = format!("Software\\NOVA-Test-taskbar-{}-{label}", std::process::id());
            Scratch { keys: Keys { base: root.clone(), policies: format!("{root}\\Policies") }, root, db: Database::in_memory_for_tests() }
        }
        fn raw(&self, id: &str) -> Option<u32> {
            let setting = setting(id).unwrap();
            registry::read(&self.keys.path(setting.place), setting.name).unwrap()
        }
        fn put(&self, id: &str, number: u32) {
            let setting = setting(id).unwrap();
            registry::write(&self.keys.path(setting.place), setting.name, number).unwrap();
        }
        fn set(&self, bar: &Pretend, facts: &Facts, changes: Value) -> CommandResult<Vec<Refused>> {
            set(&self.db, &self.keys, bar, facts, &serde_json::from_value::<Vec<Change>>(changes).unwrap())
        }
        fn state(&self, bar: &Pretend) -> TaskbarState {
            state(&self.db, &self.keys, bar, &ALL).unwrap()
        }
        fn value(&self, bar: &Pretend, id: &str) -> Value {
            json!(self.state(bar).values[id])
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            use windows::core::HSTRING;
            use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW, HKEY_CURRENT_USER};
            // SAFETY: valid strings; only this test's own key and what is below it.
            unsafe {
                let key = HSTRING::from(self.root.as_str());
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &key);
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &key);
            }
        }
    }

    #[test]
    fn every_setting_has_its_own_names_and_a_default_it_knows() {
        for (index, setting) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[..index].iter().all(|other| other.id != setting.id && other.name != setting.name), "{} twice", setting.id);
            assert_eq!(setting.number(&setting.choice(None)), Some(setting.default), "{}", setting.id);
        }
        assert!(POLICIES.iter().all(|(id, ..)| setting(id).is_some()));
    }

    #[test]
    fn reads_a_fresh_windows_as_its_defaults_and_odd_numbers_too() {
        let pc = Scratch::new("defaults");
        let bar = Pretend::new();
        for (id, value) in [("align", json!("center")), ("search", json!("box")), ("taskView", json!(true)), ("labels", json!("hide")), ("smallIcons", json!("full")), ("position", json!("bottom")), ("seconds", json!(false)), ("light", json!(true)), ("endTask", json!(false))] {
            assert_eq!(pc.value(&bar, id), value, "{id}");
        }
        pc.put("align", 7);
        pc.put("search", 9);
        pc.put("taskView", 5);
        assert_eq!((pc.value(&bar, "align"), pc.value(&bar, "search"), pc.value(&bar, "taskView")), (json!("center"), json!("box"), json!(true)));
    }

    #[test]
    fn writes_tells_windows_once_and_brings_back_exactly_what_was() {
        let pc = Scratch::new("round");
        let bar = Pretend::new();
        pc.put("search", 3);
        let refused = pc.set(&bar, &ALL, json!([{ "id": "align", "value": "left" }, { "id": "search", "value": "hidden" }, { "id": "seconds", "value": true }, { "id": "light", "value": false }, { "id": "endTask", "value": true }, { "id": "taskView", "value": true }])).unwrap();
        assert_eq!(refused, []);
        assert_eq!((pc.raw("align"), pc.raw("search"), pc.raw("seconds"), pc.raw("light"), pc.raw("endTask")), (Some(0), Some(0), Some(1), Some(0), Some(1)));
        assert_eq!(pc.raw("taskView"), None, "already so: nothing is written");
        assert_eq!(bar.heard(), ["Taskbar", "Colours"]);
        let state = pc.state(&bar);
        assert_eq!(state.changed, ["align", "search", "seconds", "endTask", "light"]);
        // A second change keeps the first original.
        pc.set(&bar, &ALL, json!([{ "id": "search", "value": "icon" }])).unwrap();

        put_back(&pc.db, &pc.keys, &bar, &ALL).unwrap();
        assert_eq!((pc.raw("align"), pc.raw("search"), pc.raw("seconds"), pc.raw("light"), pc.raw("endTask")), (None, Some(3), None, None, None));
        assert!(originals(&pc.db, NOTES).unwrap().is_empty());
        assert!(pc.state(&bar).changed.is_empty());
        // The key that came with "Task beenden" went with it.
        assert!(!key_is_there(&pc.keys.path(Place::Developer)));
        assert!(key_is_there(&pc.keys.path(Place::Advanced)));
    }

    fn key_is_there(path: &str) -> bool {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
        let mut key = HKEY::default();
        // SAFETY: a valid string and an out pointer; the opened key is closed.
        unsafe {
            let there = RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut key) == ERROR_SUCCESS;
            if there {
                let _ = RegCloseKey(key);
            }
            there
        }
    }

    #[test]
    fn choosing_the_original_again_leaves_nothing_of_nova_behind() {
        let pc = Scratch::new("back");
        let bar = Pretend::new();
        pc.set(&bar, &ALL, json!([{ "id": "align", "value": "left" }])).unwrap();
        pc.set(&bar, &ALL, json!([{ "id": "align", "value": "center" }])).unwrap();
        assert_eq!(pc.raw("align"), None, "there was no value, so there is none again");
        assert!(originals(&pc.db, NOTES).unwrap().is_empty());
    }

    #[test]
    fn follows_what_the_user_does_in_windows() {
        let pc = Scratch::new("windows");
        let bar = Pretend::new();
        pc.set(&bar, &ALL, json!([{ "id": "labels", "value": "show" }])).unwrap();
        pc.put("labels", 1);
        assert_eq!(pc.value(&bar, "labels"), json!("full"));
        assert_eq!(pc.state(&bar).changed, ["labels"]);
        // Back to the original in Windows itself: NOVA's note goes.
        pc.put("labels", 0);
        assert!(pc.state(&bar).changed.is_empty());
        assert!(originals(&pc.db, NOTES).unwrap().is_empty());
    }

    #[test]
    fn checks_everything_before_it_writes_anything() {
        let pc = Scratch::new("checks");
        let bar = Pretend::new();
        for bad in [json!({ "id": "TaskbarAl", "value": "left" }), json!({ "id": "align", "value": true }), json!({ "id": "align", "value": "top" }), json!({ "id": "seconds", "value": "on" })] {
            assert!(pc.set(&bar, &ALL, json!([{ "id": "labels", "value": "show" }, bad])).is_err());
        }
        assert_eq!(pc.raw("labels"), None);
        assert!(serde_json::from_value::<Change>(json!({ "id": "align", "value": "left", "path": "x" })).is_err());
        assert!(serde_json::from_value::<Change>(json!({ "id": "align", "value": 4 })).is_err());
        assert!(bar.heard().is_empty());
    }

    #[test]
    fn moves_the_bar_and_says_when_it_stayed() {
        let pc = Scratch::new("move");
        let bar = Pretend::new();
        bar.hides.set(true);
        // Hiding works at the bottom only, so it ends before the bar moves.
        pc.set(&bar, &ALL, json!([{ "id": "position", "value": "left" }, { "id": "autoHide", "value": false }])).unwrap();
        assert_eq!(bar.heard(), ["hide false", "Taskbar", "move 0"]);
        assert!(pc.state(&bar).pending.is_empty());
        // Back: first down, then hiding again.
        put_back(&pc.db, &pc.keys, &bar, &ALL).unwrap();
        assert_eq!((pc.raw("position"), bar.edge.get(), bar.hides.get()), (None, BOTTOM, true));

        let stuck = Pretend { moves: false, ..Pretend::new() };
        pc.set(&stuck, &ALL, json!([{ "id": "position", "value": "top" }])).unwrap();
        assert_eq!(pc.state(&stuck).pending, ["position"]);
    }

    #[test]
    fn leaves_alone_what_is_locked() {
        let pc = Scratch::new("locked");
        let bar = Pretend::new();
        let facts = Facts { dock: true, movable: true, resizable: false, widgets_guarded: true, displays: 1 };
        registry::write(&format!("{}\\Windows\\Explorer", pc.keys.policies), "HideTaskViewButton", 1).unwrap();
        // This rule is there but switched off: it takes nothing away.
        registry::write(&format!("{}\\Windows\\Explorer", pc.keys.policies), "DisableTaskbarPosition", 0).unwrap();
        let refused = pc.set(&bar, &facts, json!([{ "id": "position", "value": "top" }, { "id": "autoHide", "value": true }, { "id": "size", "value": "small" }, { "id": "widgets", "value": false }, { "id": "taskView", "value": false }, { "id": "align", "value": "left" }])).unwrap();
        let why: BTreeMap<&str, Lock> = refused.iter().map(|r| (r.id, r.why)).collect();
        assert_eq!(why, BTreeMap::from([("position", Lock::Dock), ("autoHide", Lock::Dock), ("size", Lock::NotYet), ("widgets", Lock::Windows), ("taskView", Lock::Policy)]));
        assert_eq!((pc.raw("position"), pc.raw("widgets"), pc.raw("align")), (None, None, Some(0)));
        assert!(!bar.hides.get());
    }

    #[test]
    fn the_dock_keeps_its_two_until_it_is_off() {
        let pc = Scratch::new("dock");
        let bar = Pretend::new();
        pc.set(&bar, &ALL, json!([{ "id": "autoHide", "value": true }, { "id": "align", "value": "left" }])).unwrap();
        let docked = Facts { dock: true, ..ALL };
        assert!(put_back(&pc.db, &pc.keys, &bar, &docked).is_err());
        assert_eq!(pc.raw("align"), None, "the rest goes back all the same");
        assert_eq!(originals(&pc.db, NOTES).unwrap().len(), 1, "the note stays until it is back");
        put_back(&pc.db, &pc.keys, &bar, &ALL).unwrap();
        assert!(!bar.hides.get());
    }

    #[test]
    fn a_bar_that_hides_for_a_moment_keeps_its_note() {
        let pc = Scratch::new("moment");
        let bar = Pretend::new();
        bar.hides.set(true);
        pc.set(&bar, &ALL, json!([{ "id": "autoHide", "value": false }])).unwrap();
        // The dock is on its way out: the bar hides for another second.
        bar.hides.set(true);
        assert!(pc.state(&bar).changed.is_empty());
        bar.hides.set(false);
        assert_eq!(pc.state(&bar).changed, ["autoHide"]);
        put_back(&pc.db, &pc.keys, &bar, &ALL).unwrap();
        assert!(bar.hides.get());
        assert!(originals(&pc.db, NOTES).unwrap().is_empty());
    }

    /// Explorer is just starting anew: what isn't there can't be put back, and isn't back.
    #[test]
    fn a_bar_that_is_gone_keeps_its_note() {
        let pc = Scratch::new("gone");
        let bar = Pretend::new();
        bar.hides.set(true);
        pc.set(&bar, &ALL, json!([{ "id": "autoHide", "value": false }])).unwrap();
        bar.gone.set(true);
        assert!(put_back(&pc.db, &pc.keys, &bar, &ALL).is_err());
        assert_eq!(originals(&pc.db, NOTES).unwrap().len(), 1);
        bar.gone.set(false);
        put_back(&pc.db, &pc.keys, &bar, &ALL).unwrap();
        assert!(bar.hides.get() && originals(&pc.db, NOTES).unwrap().is_empty());
        // And nothing is noted or changed while nobody can say how it was.
        bar.gone.set(true);
        let _ = pc.set(&bar, &ALL, json!([{ "id": "autoHide", "value": false }]));
        assert!(bar.hides.get() && originals(&pc.db, NOTES).unwrap().is_empty());
    }

    #[test]
    fn a_value_of_another_kind_is_never_overwritten() {
        use windows::core::HSTRING;
        use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
        let pc = Scratch::new("kind");
        let bar = Pretend::new();
        let text = HSTRING::from("1");
        // SAFETY: a NUL-terminated UTF-16 string whose byte length is passed exactly.
        let put = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(pc.keys.path(Place::Advanced)), &HSTRING::from("TaskbarAl"), REG_SZ.0, Some(text.as_ptr().cast()), ((text.len() + 1) * 2) as u32) };
        assert!(put.is_ok());
        let refused = pc.set(&bar, &ALL, json!([{ "id": "align", "value": "left" }])).unwrap();
        assert_eq!(refused[0].why, Lock::Failed);
        assert!(originals(&pc.db, NOTES).unwrap().is_empty());
        assert_eq!(pc.value(&bar, "align"), json!("center"));
    }

    #[test]
    fn the_real_taskbar_is_only_read() {
        // Looks at this PC's own settings twice; nothing is written and no note appears.
        let db = Database::in_memory_for_tests();
        let first = now(&db).unwrap();
        assert_eq!(first.values.len(), SETTINGS.len());
        assert_eq!(first.values, now(&db).unwrap().values);
        assert!(first.changed.is_empty());
        assert!(first.accent.is_none_or(|hex| hex.len() == 7 && hex.starts_with('#')));
    }
}
