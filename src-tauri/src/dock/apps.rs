//! The apps on the dock: what is pinned, then what is open without being pinned.
//!
//! Pinned at first means pinned to Windows' taskbar. Once the user arranges the dock
//! (drags an icon, pins or unpins one), NOVA keeps its own list ("nova.dock.pins") and the
//! taskbar's pins stay as they were. Open apps come after a divider, in the order they
//! were first seen, like the taskbar keeps them. Icons are Windows' own, made once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::agent::pc::WindowInfo;
use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

const PINS_KEY: &str = "nova.dock.pins";
/// At most this many pinned apps, and this many open ones beside them.
pub const MOST_PINS: usize = 24;
const MOST_OPEN: usize = 16;
/// How a packaged (Store) app is started: Windows' apps folder and its id.
const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// An app on the dock, as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockAppView {
    pub id: String,
    pub name: String,
    /// A PNG data URL of its icon, or None (the page draws a monogram).
    pub icon: Option<String>,
    pub running: bool,
    pub active: bool,
    /// On the dock for good; else only while it is open (after the divider).
    pub pinned: bool,
    /// One of its windows flashed for attention (a new message) and it wasn't in front since.
    pub attention: bool,
    /// The program its windows run as (`WindowInfo::process`): where they glide out of and into.
    #[serde(skip)]
    pub program: Option<String>,
}

/// NOVA itself on the dock: its own windows are never in Windows' list of open ones.
pub const SELF_ID: &str = "open-nova-self";
/// The program NOVA runs as.
const SELF_PROGRAM: &str = "nova";

/// NOVA's own main window, as the dock shows it.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnWindow {
    /// Shown (or minimized), not only in the tray.
    pub open: bool,
    /// In front.
    pub active: bool,
}

/// NOVA's own program file, as a pin keeps it.
fn self_path() -> Option<String> {
    std::env::current_exe().ok().map(|path| path.to_string_lossy().into_owned())
}

/// The pin that is NOVA itself.
fn is_self_path(path: &str) -> bool {
    self_path().is_some_and(|me| me.eq_ignore_ascii_case(path))
}

/// Whether this id on the dock is NOVA itself (open, or pinned): NOVA handles a click on it.
pub fn is_self(own: Option<&[String]>, id: &str) -> bool {
    id == SELF_ID || pin_paths(own).iter().any(|path| pin_id(path) == id && is_self_path(path))
}

// ---------------------------------------------------------------------------
// NOVA's own list
// ---------------------------------------------------------------------------

/// NOVA's own list of pinned apps (shortcuts, programs or `shell:AppsFolder\…`), once the
/// user arranged the dock; None while the dock follows the taskbar's pins.
pub fn load_pins(db: &Database) -> Option<Vec<String>> {
    db.with(|conn| crate::storage::kv_get(conn, PINS_KEY)).ok().flatten().and_then(|raw| serde_json::from_str::<Option<Vec<String>>>(&raw).ok()).flatten()
}

pub fn save_pins(db: &Database, pins: Option<&[String]>) -> CommandResult<()> {
    let json = serde_json::to_string(&pins).map_err(|e| e.to_string())?;
    db.with(|conn| crate::storage::kv_set(conn, PINS_KEY, &json))
}

/// A path NOVA can still start: a file that is there, or a packaged app.
fn startable(path: &str) -> bool {
    path.starts_with(APPS_FOLDER) || Path::new(path).exists()
}

/// The pinned apps now: NOVA's own list, else the taskbar's.
pub fn pin_paths(own: Option<&[String]>) -> Vec<String> {
    match own {
        Some(list) => list.iter().filter(|p| startable(p)).take(MOST_PINS).cloned().collect(),
        None => taskbar_pins().into_iter().map(|p| p.to_string_lossy().into_owned()).collect(),
    }
}

fn pin_id(path: &str) -> String {
    crate::apps::stable_id("pin", path)
}

fn open_id(program: &str) -> String {
    crate::apps::stable_id("open", program)
}

/// The list after the user dragged pinned apps into a new order (`ids` as the page has them;
/// any it didn't mention keep their place at the end).
pub fn reordered(pins: &[String], ids: &[String]) -> Vec<String> {
    let mut next: Vec<String> = ids.iter().filter_map(|id| pins.iter().find(|p| &pin_id(p) == id).cloned()).collect();
    next.dedup();
    for pin in pins {
        if !next.contains(pin) {
            next.push(pin.clone());
        }
    }
    next
}

/// The list without the app of this id.
pub fn without(pins: &[String], id: &str) -> Vec<String> {
    pins.iter().filter(|p| pin_id(p) != id).cloned().collect()
}

/// The list with an app added at the end (once).
pub fn with(pins: &[String], path: String) -> Vec<String> {
    let mut next = pins.to_vec();
    if !next.iter().any(|p| p.eq_ignore_ascii_case(&path)) && next.len() < MOST_PINS {
        next.push(path);
    }
    next
}

// ---------------------------------------------------------------------------
// What each app is
// ---------------------------------------------------------------------------

/// What NOVA knows about something that can be pinned, made once per path.
#[derive(Debug, Clone, Default)]
struct Known {
    name: String,
    /// The program it runs as, as `WindowInfo::process` names it.
    program: Option<String>,
    icon: Option<String>,
    /// A packaged (Store) app's family, lower case: its windows are found by it.
    family: Option<String>,
    /// The shortcut starts its program with arguments (a profile, a folder, a document).
    arguments: bool,
}

fn known_cache() -> &'static Mutex<HashMap<String, Known>> {
    static KNOWN: std::sync::OnceLock<Mutex<HashMap<String, Known>>> = std::sync::OnceLock::new();
    KNOWN.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The name of a program file as `WindowInfo::process` has it: without ".exe", lower case.
pub fn program_of(path: &Path) -> Option<String> {
    path.file_name().map(|name| crate::agent::pc::stem(&name.to_string_lossy())).filter(|name| !name.is_empty())
}

/// "C:\…\Discord.exe" → "Discord", "blender.exe" → "Blender".
fn file_name_of(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut chars = stem.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(windows)]
fn describe(path: &str) -> Known {
    if let Some(known) = known_cache().lock().ok().and_then(|cache| cache.get(path).cloned()) {
        return known;
    }
    let made = if let Some(aumid) = path.strip_prefix(APPS_FOLDER) {
        let name = start_index().ok().and_then(|index| index.by_aumid.get(&aumid.to_lowercase()).map(|(name, _)| name.clone())).unwrap_or_else(|| aumid.split(['_', '!']).next().unwrap_or(aumid).rsplit('.').next().unwrap_or(aumid).to_string());
        Known { name, program: None, icon: crate::app_icons::source_icon(aumid), family: family_of_aumid(aumid), arguments: false }
    } else {
        let file = Path::new(path);
        let is_link = file.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"));
        let link = if is_link { crate::shell::with_com(true, || Ok(link_parts(file))).unwrap_or_default() } else { Link { target: Some(file.to_path_buf()), ..Link::default() } };
        let (target, icon_file) = (link.target, link.icon);
        // A shortcut into a shell folder starts no file: its icon's program counts, and File
        // Explorer's own pin is known by its id.
        let squirrel = target.as_deref().and_then(|target| squirrel_program(target, &link.args));
        let program = squirrel
            .clone()
            .or_else(|| target.as_deref().or(icon_file.as_deref()).and_then(program_of))
            .or_else(|| (link.aumid.as_deref() == Some("Microsoft.Windows.Explorer")).then(|| "explorer".to_string()));
        let family = link.aumid.as_deref().and_then(family_of_aumid);
        let arguments = !link.args.is_empty() && squirrel.is_none();
        let name = if is_link { file_name_of(file) } else { program.as_deref().and_then(|p| start_index().ok().and_then(|index| index.by_program.get(p).map(|(name, _)| name.clone()))).unwrap_or_else(|| file_name_of(file)) };
        let source = icon_file.or(target).unwrap_or_else(|| file.to_path_buf());
        let icon = crate::shell::with_com(true, || crate::shell::icon_data_url(&source, 64).or_else(|_| crate::shell::icon_data_url(file, 64))).ok();
        Known { name, program, icon, family, arguments }
    };
    if let Ok(mut cache) = known_cache().lock() {
        cache.insert(path.to_string(), made.clone());
    }
    made
}

#[cfg(not(windows))]
fn describe(path: &str) -> Known {
    Known { name: file_name_of(Path::new(path)), program: program_of(Path::new(path)), icon: None, family: None, arguments: false }
}

/// The shortcuts pinned to the taskbar, in Windows' folder for them.
#[cfg(windows)]
pub fn taskbar_pins() -> Vec<PathBuf> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let folder = PathBuf::from(appdata).join("Microsoft").join("Internet Explorer").join("Quick Launch").join("User Pinned").join("TaskBar");
    let mut links: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))).collect())
        .unwrap_or_default();
    links.sort();
    links.truncate(MOST_PINS);
    links
}

#[cfg(not(windows))]
pub fn taskbar_pins() -> Vec<PathBuf> {
    Vec::new()
}

/// The property a window or a shortcut names its app by (System.AppUserModel.ID).
#[cfg(windows)]
const APP_USER_MODEL_ID: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

/// What a shortcut holds.
#[derive(Debug, Default)]
struct Link {
    /// The file it starts (None for a shell folder).
    target: Option<PathBuf>,
    /// Its own icon file (asking for the shortcut itself would paint Windows' arrow onto it).
    icon: Option<PathBuf>,
    /// What it passes its target (a profile, a folder, a document; Squirrel's start command).
    args: String,
    /// The id Windows groups its windows by, if the shortcut names one.
    aumid: Option<String>,
}

#[cfg(windows)]
fn link_parts(link: &Path) -> Link {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    let existing = |buffer: &[u16]| {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        (len > 0 && path.is_file()).then_some(path)
    };
    // SAFETY: COM is initialized by the caller; every buffer is passed with its size.
    unsafe {
        let Ok(shell_link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return Link::default() };
        let Ok(file) = shell_link.cast::<IPersistFile>() else { return Link::default() };
        if file.Load(&HSTRING::from(link.as_os_str()), STGM_READ).is_err() {
            return Link::default();
        }
        let mut target = [0u16; 1024];
        let target = shell_link.GetPath(&mut target, std::ptr::null_mut(), 0).ok().and_then(|_| existing(&target));
        let mut icon = [0u16; 1024];
        let mut index = 0i32;
        let icon = (shell_link.GetIconLocation(&mut icon, &mut index).is_ok() && index == 0).then(|| existing(&icon)).flatten();
        let mut arguments = [0u16; 1024];
        let args = if shell_link.GetArguments(&mut arguments).is_ok() {
            let len = arguments.iter().position(|&c| c == 0).unwrap_or(arguments.len());
            String::from_utf16_lossy(&arguments[..len]).trim().to_string()
        } else {
            String::new()
        };
        let aumid = shell_link.cast::<IPropertyStore>().ok().and_then(|store| store.GetValue(&APP_USER_MODEL_ID).ok()).map(|value| value.to_string()).filter(|id| !id.is_empty());
        Link { target, icon, args, aumid }
    }
}

/// The Start menu, read once: a program's proper name and the shortcut that starts it, and
/// the names of packaged apps by their id. Open apps get their names and icons from it.
#[derive(Default)]
struct StartIndex {
    by_program: HashMap<String, (String, PathBuf)>,
    /// Lower-case id → name and the id as Windows writes it.
    by_aumid: HashMap<String, (String, String)>,
}

#[cfg(windows)]
fn start_index() -> Result<std::sync::MutexGuard<'static, StartIndex>, String> {
    static INDEX: std::sync::OnceLock<Mutex<StartIndex>> = std::sync::OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let ((entries, paths), _) = crate::apps::scan_start_menu();
        let mut index = StartIndex::default();
        let _ = crate::shell::with_com(true, || {
            for entry in &entries {
                let Some(path) = paths.get(&entry.id) else { continue };
                let text = path.to_string_lossy();
                if let Some(aumid) = text.strip_prefix(APPS_FOLDER) {
                    index.by_aumid.insert(aumid.to_lowercase(), (entry.name.clone(), aumid.to_string()));
                } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                    let link = link_parts(path);
                    let squirrel = link.target.as_deref().and_then(|target| squirrel_program(target, &link.args));
                    if !link.args.is_empty() && squirrel.is_none() {
                        continue;
                    }
                    if let Some(program) = squirrel.or_else(|| link.target.as_deref().and_then(program_of)) {
                        index.by_program.entry(program).or_insert_with(|| (entry.name.clone(), path.clone()));
                    }
                }
            }
            Ok(())
        });
        Mutex::new(index)
    });
    index.lock().map_err(|_| "start index lock poisoned".to_string())
}

// ---------------------------------------------------------------------------
// Open apps
// ---------------------------------------------------------------------------

/// A program with windows open: its windows (topmost first) and how to start it again.
#[derive(Debug, Clone)]
struct Open {
    program: String,
    windows: Vec<WindowInfo>,
}

/// Each program once, in the order the dock first saw it (the taskbar's way: a new app
/// joins at the end and nothing jumps around).
fn open_programs(windows: &[WindowInfo]) -> Vec<Open> {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut open: Vec<Open> = Vec::new();
    for window in windows {
        if window.process.is_empty() {
            continue;
        }
        match open.iter_mut().find(|o| o.program == window.process) {
            Some(entry) => entry.windows.push(window.clone()),
            None => open.push(Open { program: window.process.clone(), windows: vec![window.clone()] }),
        }
    }
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    seen.retain(|program| open.iter().any(|o| &o.program == program));
    for entry in &open {
        if !seen.contains(&entry.program) {
            seen.push(entry.program.clone());
        }
    }
    open.sort_by_key(|o| seen.iter().position(|p| p == &o.program));
    open
}

/// The program file behind a process.
#[cfg(windows)]
fn process_path(pid: u32) -> Option<PathBuf> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a query on a process handle that is closed right away; the buffer outlives it.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        named.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize])))
    }
}

/// The id Windows groups a window's taskbar button by (a packaged app's, or one the app set).
#[cfg(windows)]
fn window_aumid(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    // SAFETY: reads one property of a window Windows just listed.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd as *mut _)).ok()?;
        let value = store.GetValue(&APP_USER_MODEL_ID).ok()?;
        let text = value.to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// How an open app looks on the dock and how it starts a new window: from the Start menu
/// where it is there, else its packaged id, else its program file.
#[cfg(windows)]
fn describe_open(open: &Open) -> (Known, Option<String>) {
    let first = &open.windows[0];
    let shortcut = start_index().ok().and_then(|index| index.by_program.get(&open.program).or_else(|| host_program(&open.program).and_then(|host| index.by_program.get(host))).cloned());
    if let Some((name, link)) = shortcut {
        let path = link.to_string_lossy().into_owned();
        let mut known = describe(&path);
        known.name = name;
        return (known, Some(path));
    }
    let file = process_path(first.app_pid);
    let packaged = file.as_ref().is_some_and(|f| f.to_string_lossy().to_lowercase().contains("\\windowsapps\\"));
    if packaged {
        let by_folder = file.as_deref().and_then(package_family).and_then(|family| start_index().ok().and_then(|index| index.by_aumid.iter().find(|(id, _)| id.starts_with(&format!("{family}!"))).map(|(_, (_, aumid))| aumid.clone())));
        if let Some(aumid) = by_folder.or_else(|| crate::shell::with_com(true, || Ok(window_aumid(first.hwnd))).ok().flatten()) {
            let path = format!("{APPS_FOLDER}{aumid}");
            let mut known = describe(&path);
            if known.icon.is_none() {
                known.icon = file.as_deref().and_then(|f| crate::shell::with_com(true, || crate::shell::icon_data_url(f, 64)).ok());
            }
            return (known, Some(path));
        }
    }
    match file {
        Some(file) => {
            let path = file.to_string_lossy().into_owned();
            (describe(&path), Some(path))
        }
        None => (Known { name: open.program.clone(), program: Some(open.program.clone()), icon: None, family: None, arguments: false }, None),
    }
}

/// Apps installed with Squirrel (Discord, Teams classic, …) are started through their updater:
/// "Update.exe --processStart Discord.exe" runs as "discord".
fn squirrel_program(target: &Path, args: &str) -> Option<String> {
    if !target.file_name().is_some_and(|name| name.eq_ignore_ascii_case("update.exe")) {
        return None;
    }
    let after = args.split_once("--processStart")?.1.trim_start();
    let exe = match after.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => after.split_whitespace().next()?,
    };
    program_of(Path::new(exe))
}

/// "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App" → "5319275a.whatsappdesktop_cv1g1gvanyjgm"
/// (only a packaged app's id has the "!").
fn family_of_aumid(aumid: &str) -> Option<String> {
    let (family, _) = aumid.split_once('!')?;
    (family.contains('_') && !family.is_empty()).then(|| family.to_lowercase())
}

/// The package family of each open program that is a packaged app.
fn open_families(windows: &[WindowInfo]) -> Vec<(String, String)> {
    let mut families: Vec<(String, String)> = Vec::new();
    for window in windows {
        if window.process.is_empty() || families.iter().any(|(program, _)| program == &window.process) {
            continue;
        }
        #[cfg(windows)]
        if let Some(family) = process_path(window.app_pid).as_deref().and_then(package_family) {
            families.push((window.process.clone(), family));
        }
    }
    families
}

/// The program each pin's windows run as. A packaged app's pin finds its program by its family;
/// a pin that passes arguments (a profile, a folder) claims no program when a pin without them
/// runs the same one: then a click on it starts it, and it doesn't light up with the others.
fn pin_programs(known: &[Known], families: &[(String, String)]) -> Vec<Option<String>> {
    let plain: Vec<&String> = known.iter().filter(|k| !k.arguments).filter_map(|k| k.program.as_ref()).collect();
    known
        .iter()
        .map(|k| {
            if let Some(family) = &k.family {
                if let Some((program, _)) = families.iter().find(|(_, f)| f == family) {
                    return Some(program.clone());
                }
            }
            match &k.program {
                Some(program) if k.arguments && plain.contains(&program) => None,
                program => program.clone(),
            }
        })
        .collect()
}

/// A helper process whose windows are its app's: Steam's pages are "steamwebhelper".
fn host_program(program: &str) -> Option<&str> {
    ["webhelper", "helper"].iter().find_map(|end| program.strip_suffix(end)).filter(|host| !host.is_empty())
}

/// The package family a packaged app's folder names, lower case:
/// "…\WindowsApps\Claude_18.5.2.0_x64__pzs8sxrjxfjjc\app\claude.exe" → "claude_pzs8sxrjxfjjc".
fn package_family(file: &Path) -> Option<String> {
    let text = file.to_string_lossy().to_lowercase();
    let folder = text.split("\\windowsapps\\").nth(1)?.split('\\').next()?;
    let parts: Vec<&str> = folder.split('_').collect();
    let (name, publisher) = (parts.first()?, parts.last()?);
    (parts.len() >= 3 && !name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

#[cfg(not(windows))]
fn describe_open(open: &Open) -> (Known, Option<String>) {
    (Known { name: open.program.clone(), program: Some(open.program.clone()), icon: None, family: None, arguments: false }, None)
}

// ---------------------------------------------------------------------------
// The list, and what a click does
// ---------------------------------------------------------------------------

/// Everything on the dock now: the pinned apps, then the open ones that aren't pinned (NOVA
/// first among them while its window is open).
pub fn list(own: Option<&[String]>, me: OwnWindow) -> Vec<DockAppView> {
    let windows = crate::agent::pc::open_windows();
    #[cfg(windows)]
    super::shellhook::keep_flashing(&windows.iter().map(|w| w.process.as_str()).collect::<Vec<_>>());
    let front = windows.iter().find(|w| w.foreground).map(|w| w.process.clone());
    let mut views = Vec::new();
    let mut covered: Vec<String> = Vec::new();
    let mut self_pinned = false;
    let paths = pin_paths(own);
    let known: Vec<Known> = paths.iter().map(|path| describe(path)).collect();
    let programs = pin_programs(&known, &open_families(&windows));
    for ((path, known), program) in paths.iter().zip(known).zip(programs) {
        if is_self_path(path) {
            self_pinned = true;
            views.push(DockAppView { id: pin_id(path), name: "NOVA".into(), icon: known.icon, running: me.open, active: me.active, pinned: true, attention: false, program: Some(SELF_PROGRAM.into()) });
            continue;
        }
        let running = program.as_ref().is_some_and(|p| windows.iter().any(|w| &w.process == p));
        if let Some(program) = &program {
            covered.push(program.clone());
        }
        let active = running && program.is_some() && front == program;
        let attention = running && !active && wants_attention(program.as_deref());
        views.push(DockAppView { id: pin_id(path), name: known.name, icon: known.icon, running, active, pinned: true, attention, program });
    }
    if me.open && !self_pinned {
        let icon = self_path().map(|path| describe(&path).icon).unwrap_or_default();
        views.push(DockAppView { id: SELF_ID.into(), name: "NOVA".into(), icon, running: true, active: me.active, pinned: false, attention: false, program: Some(SELF_PROGRAM.into()) });
    }
    for open in open_programs(&windows).into_iter().filter(|o| !covered.contains(&o.program)).take(MOST_OPEN) {
        let (known, _) = describe_open(&open);
        let active = front.as_deref() == Some(open.program.as_str());
        let attention = !active && wants_attention(Some(&open.program));
        views.push(DockAppView { id: open_id(&open.program), name: known.name, icon: known.icon, running: true, active, pinned: false, attention, program: Some(open.program) });
    }
    views
}

/// Whether the app running as `program` flashed for attention (shellhook.rs).
fn wants_attention(program: Option<&str>) -> bool {
    #[cfg(windows)]
    return program.is_some_and(super::shellhook::flashing);
    #[cfg(not(windows))]
    {
        let _ = program;
        false
    }
}

/// What an id on the dock stands for: a pinned path and the program it runs as, or an open program.
enum Entry {
    Pinned { path: String, program: Option<String> },
    Open(Open),
}

fn find(own: Option<&[String]>, id: &str) -> CommandResult<Entry> {
    let windows = crate::agent::pc::open_windows();
    let paths = pin_paths(own);
    if let Some(index) = paths.iter().position(|p| pin_id(p) == id) {
        let known: Vec<Known> = paths.iter().map(|path| describe(path)).collect();
        let program = pin_programs(&known, &open_families(&windows)).swap_remove(index);
        return Ok(Entry::Pinned { path: paths[index].clone(), program });
    }
    open_programs(&windows).into_iter().find(|o| open_id(&o.program) == id).map(Entry::Open).ok_or_else(|| "Diese App ist nicht mehr da.".to_string())
}

/// Minimizes a window into its app's icon on the dock (false: no icon, nothing happened).
#[cfg(windows)]
fn glide_into(window: &WindowInfo) -> bool {
    super::glide::enabled()
        && super::shellhook::icon_of(&window.process).is_some_and(|icon| super::glide::minimize_into(windows::Win32::Foundation::HWND(window.hwnd as *mut _), icon))
}

/// Restores a minimized window out of its app's icon on the dock and brings it to the front
/// (false: no icon, nothing happened).
#[cfg(windows)]
fn glide_out(window: &WindowInfo) -> bool {
    use crate::agent::pc::{window_action, WindowVerb};
    super::glide::enabled()
        && super::shellhook::icon_of(&window.process).is_some_and(|icon| {
        super::glide::restore_from(windows::Win32::Foundation::HWND(window.hwnd as *mut _), icon, || {
            let _ = window_action(&target(window), WindowVerb::Focus);
        })
    })
}

#[cfg(not(windows))]
fn glide_into(_window: &WindowInfo) -> bool {
    false
}

#[cfg(not(windows))]
fn glide_out(_window: &WindowInfo) -> bool {
    false
}

fn windows_of(program: &str) -> Vec<WindowInfo> {
    crate::agent::pc::open_windows().into_iter().filter(|w| w.process == program).collect()
}

fn target(window: &WindowInfo) -> crate::agent::pc::Target {
    crate::agent::pc::Target { hwnd: window.hwnd, pid: window.pid, label: window.title.clone() }
}

/// A click on an app: one that isn't open starts. An open one comes to the front; when it is
/// in front already, its next window does, or it goes down when it has only one.
pub fn launch(own: Option<&[String]>, id: &str) -> CommandResult<()> {
    use crate::agent::pc::{window_action, WindowVerb};
    let (windows, path) = match find(own, id)? {
        Entry::Pinned { path, program } => (program.as_deref().map(windows_of).unwrap_or_default(), Some(path)),
        Entry::Open(open) => (open.windows, None),
    };
    let Some(top) = windows.first() else {
        return start(path.as_deref().ok_or("Diese App ist nicht mehr da.")?);
    };
    if top.foreground && !top.minimized {
        return match windows.last().filter(|_| windows.len() > 1) {
            // Windows are listed topmost first: the one furthest down comes up next.
            Some(next) => window_action(&target(next), WindowVerb::Focus),
            // Down into its icon, as with the taskbar.
            None if glide_into(top) => Ok(()),
            None => window_action(&target(top), WindowVerb::Minimize),
        };
    }
    // Down, it comes back out of its icon.
    if top.minimized && glide_out(top) {
        return Ok(());
    }
    window_action(&target(top), WindowVerb::Focus)
}

/// "Neues Fenster": starts the app once more, as its pin or the Start menu would.
pub fn start_again(own: Option<&[String]>, id: &str) -> CommandResult<()> {
    match find(own, id)? {
        Entry::Pinned { path, .. } => start(&path),
        Entry::Open(open) => start(&describe_open(&open).1.ok_or("NOVA weiß nicht, wie diese App startet.")?),
    }
}

/// "Schließen": asks every window of the app to close (it may still ask to save).
pub fn close(own: Option<&[String]>, id: &str) -> CommandResult<()> {
    use crate::agent::pc::{window_action, WindowVerb};
    let windows = match find(own, id)? {
        Entry::Pinned { program, .. } => program.as_deref().map(windows_of).unwrap_or_default(),
        Entry::Open(open) => open.windows,
    };
    for window in &windows {
        let _ = window_action(&target(window), WindowVerb::Close);
    }
    Ok(())
}

/// The path to keep for an app that gets pinned: what starts it.
pub fn path_to_pin(own: Option<&[String]>, id: &str) -> CommandResult<String> {
    if id == SELF_ID {
        return self_path().ok_or_else(|| "NOVA findet sich selbst nicht.".to_string());
    }
    match find(own, id)? {
        Entry::Pinned { path, .. } => Ok(path),
        Entry::Open(open) => describe_open(&open).1.ok_or_else(|| "NOVA weiß nicht, wie diese App startet.".to_string()),
    }
}

fn start(path: &str) -> CommandResult<()> {
    if path.starts_with(APPS_FOLDER) {
        crate::shell::run_program(path, "")
    } else {
        crate::shell::open_path(Path::new(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_program_by_the_name_windows_lists_it_under() {
        assert_eq!(program_of(Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.EXE")).as_deref(), Some("chrome"));
        assert_eq!(program_of(Path::new("")), None);
    }

    #[test]
    fn arranges_its_own_list_by_ids() {
        let pins = vec![r"C:\a.lnk".to_string(), r"C:\b.lnk".to_string(), r"C:\c.lnk".to_string()];
        let (a, b, c) = (pin_id(&pins[0]), pin_id(&pins[1]), pin_id(&pins[2]));
        assert_eq!(reordered(&pins, &[c.clone(), a.clone()]), vec![pins[2].clone(), pins[0].clone(), pins[1].clone()], "unmentioned at the end");
        assert_eq!(reordered(&pins, &[b.clone(), b.clone(), "unknown".into()]), vec![pins[1].clone(), pins[0].clone(), pins[2].clone()]);
        assert_eq!(without(&pins, &b), vec![pins[0].clone(), pins[2].clone()]);
        assert_eq!(with(&pins, r"c:\A.lnk".into()), pins, "once");
        assert_eq!(with(&pins, r"C:\d.exe".into()).len(), 4);
        // A packaged app is always startable; a file only while it is there.
        assert!(startable(r"shell:AppsFolder\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"));
        assert!(!startable(r"C:\nowhere\gone.lnk"));
    }

    #[test]
    fn finds_the_app_behind_a_helper_or_a_package_folder() {
        assert_eq!(host_program("steamwebhelper"), Some("steam"));
        assert_eq!(host_program("helper"), None);
        assert_eq!(host_program("discord"), None);
        assert_eq!(package_family(Path::new(r"C:\Program Files\WindowsApps\Claude_18.57950.2.0_x64__pzs8sxrjxfjjc\app\claude.exe")).as_deref(), Some("claude_pzs8sxrjxfjjc"));
        assert_eq!(package_family(Path::new(r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.2641.101.0_x64__cv1g1gvanyjgm\WhatsApp.Root.exe")).as_deref(), Some("5319275a.whatsappdesktop_cv1g1gvanyjgm"));
        assert_eq!(package_family(Path::new(r"C:\Program Files\Blender\blender.exe")), None);
        assert_eq!(file_name_of(Path::new(r"C:\x\blender.exe")), "Blender");
    }

    #[test]
    fn knows_squirrel_apps_store_apps_and_pins_with_arguments() {
        let update = Path::new(r"C:\Users\me\AppData\Local\Discord\Update.exe");
        assert_eq!(squirrel_program(update, "--processStart Discord.exe").as_deref(), Some("discord"));
        assert_eq!(squirrel_program(update, "--processStart \"Teams.exe\" --process-start-args \"--a\"").as_deref(), Some("teams"));
        assert_eq!(squirrel_program(Path::new(r"C:\x\chrome.exe"), "--processStart a.exe"), None);
        assert_eq!(family_of_aumid("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App").as_deref(), Some("5319275a.whatsappdesktop_cv1g1gvanyjgm"));
        assert_eq!(family_of_aumid("Valve.Steam.Client"), None);

        let pin = |program: Option<&str>, family: Option<&str>, arguments: bool| Known { name: String::new(), program: program.map(Into::into), icon: None, family: family.map(Into::into), arguments };
        let known = [pin(Some("chrome"), None, false), pin(Some("chrome"), None, true), pin(Some("explorer"), None, true), pin(None, Some("5319275a.whatsappdesktop_cv1g1gvanyjgm"), false)];
        let families = [("whatsapp.root".to_string(), "5319275a.whatsappdesktop_cv1g1gvanyjgm".to_string())];
        assert_eq!(
            pin_programs(&known, &families),
            vec![Some("chrome".into()), None, Some("explorer".into()), Some("whatsapp.root".into())],
            "a profile pin beside plain Chrome claims nothing; a folder pin alone keeps Explorer; WhatsApp by its family"
        );
    }

    fn window(hwnd: isize, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: process.into(), process: process.into(), pid: hwnd as u32, app_pid: hwnd as u32, hung: false, minimized: false, foreground: false }
    }

    #[test]
    fn keeps_open_apps_in_the_order_it_first_saw_them() {
        let first = open_programs(&[window(1, "zeta-test"), window(2, "alpha-test"), window(3, "zeta-test")]);
        assert_eq!(first.iter().map(|o| (o.program.as_str(), o.windows.len())).collect::<Vec<_>>(), vec![("zeta-test", 2), ("alpha-test", 1)]);
        // A window of alpha moves to the top of the screen: the dock's order stays.
        let again = open_programs(&[window(2, "alpha-test"), window(1, "zeta-test"), window(4, "new-test")]);
        assert_eq!(again.iter().map(|o| o.program.as_str()).collect::<Vec<_>>(), vec!["zeta-test", "alpha-test", "new-test"]);
    }

    /// The apps on this PC's dock, by hand: `cargo test --lib -- --ignored prints_the_dock_apps --nocapture`.
    #[test]
    #[ignore]
    fn prints_the_dock_apps() {
        for app in list(None, OwnWindow { open: true, active: false }) {
            println!("{} pinned={} running={} active={} icon={}", app.name, app.pinned, app.running, app.active, app.icon.as_ref().map_or(0, String::len));
        }
    }
}
