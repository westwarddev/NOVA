//! NOVA AI's reach beyond its own folders: the Task Manager's view of what
//! runs and what it costs, ending programs, and working other apps' windows
//! (front, close, keys, buttons). Everything that changes something goes
//! through the confirmations in `tools`; this file only does the work.

use std::time::{Duration, Instant};

use sysinfo::{CpuRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use super::tools::human_size;
use crate::nova_live::names;

/// CPU and disk rates are the difference between two samples this far apart.
const SAMPLE: Duration = Duration::from_millis(1000);
/// How long a program gets to close its windows before NOVA reports back.
const CLOSE_WAIT: Duration = Duration::from_secs(4);
const TOP: usize = 8;
const MAX_ELEMENTS: usize = 300;
/// So many are gone through for one that is named: Word, a game launcher or a mail program has
/// thousands, and the button that is meant can be the last of them.
const MAX_LOOKED_AT: usize = 6000;
const MAX_REPEAT: u32 = 200;
pub const MAX_TEXT: usize = 2000;

/// Windows itself, the security software and NOVA's own parts: ending these
/// crashes the session or NOVA instead of helping.
const PROTECTED: &[&str] = &[
    "system", "registry", "secure system", "memory compression", "smss", "csrss", "wininit", "winlogon", "services", "lsass", "lsaiso", "svchost", "dwm", "fontdrvhost", "sihost", "ctfmon",
    "msmpeng", "nissrv", "securityhealthservice", "mssense", "nova", "nova-phonemize", "msedgewebview2", "applicationframehost",
];
/// Terminals and command lines: what is typed there runs. Allowed since 1.13.4 (decided
/// 2026-12-03), shown with the exact text and asked as a high risk (agent/mod.rs).
const TERMINALS: &[&str] = &["cmd", "powershell", "powershell_ise", "pwsh", "windowsterminal", "wt", "conhost", "openconsole", "bash", "wsl", "wslhost", "mintty", "python", "pythonw", "py", "node", "ssh", "putty", "tabby", "warp", "wezterm-gui", "alacritty", "hyper", "termius", "mobaxterm"];
/// Typing or clicking into these changes Windows itself, which NOVA AI must not do.
const NO_INPUT: &[&str] = &["regedit", "mmc"];

/// "Opera.EXE" → "opera".
pub fn stem(process: &str) -> String {
    let lower = process.trim().to_lowercase();
    lower.strip_suffix(".exe").map(str::to_string).unwrap_or(lower)
}

/// All instances of one program in the sample.
#[derive(Debug, Clone, PartialEq)]
pub struct AppUsage {
    pub name: String,
    pub processes: u32,
    /// Share of total CPU capacity, 0–100.
    pub cpu: f32,
    pub memory: u64,
    pub disk_per_sec: u64,
}

fn sample() -> Result<(Vec<AppUsage>, f32), String> {
    let mut sys = System::new().map_err(|e| format!("Windows verrät gerade nicht, was läuft: {e}"))?;
    sys.refresh_cpu_list(CpuRefreshKind::nothing());
    let kind = ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let started = Instant::now();
    std::thread::sleep(SAMPLE);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let seconds = started.elapsed().as_secs_f64().max(0.1);
    let cores = sys.cpus().len().max(1) as f32;
    let mut apps: Vec<AppUsage> = Vec::new();
    for process in sys.processes().values().filter(|p| p.pid().as_u32() != 0) {
        let name = stem(&process.name().to_string_lossy());
        let disk = process.disk_usage();
        let rate = ((disk.read_bytes + disk.written_bytes) as f64 / seconds) as u64;
        let cpu = (process.cpu_usage() / cores).clamp(0.0, 100.0);
        match apps.iter_mut().find(|a| a.name == name) {
            Some(app) => {
                app.processes += 1;
                app.cpu += cpu;
                app.memory += process.memory();
                app.disk_per_sec += rate;
            }
            None => apps.push(AppUsage { name, processes: 1, cpu, memory: process.memory(), disk_per_sec: rate }),
        }
    }
    Ok((apps, cores))
}

fn app_line(app: &AppUsage) -> String {
    let count = if app.processes > 1 { format!(" ({} processes)", app.processes) } else { String::new() };
    format!("{}{count}: CPU {:.1} %, RAM {}, disk {}/s", app.name, app.cpu, human_size(app.memory as i64), human_size(app.disk_per_sec as i64))
}

/// The heaviest programs per resource, for the model to read.
pub fn top_lists(apps: &[AppUsage]) -> String {
    let list = |title: &str, score: &dyn Fn(&AppUsage) -> f64| {
        let mut sorted: Vec<&AppUsage> = apps.iter().filter(|a| score(a) > 0.0).collect();
        sorted.sort_by(|a, b| score(b).total_cmp(&score(a)));
        let lines: Vec<String> = sorted.iter().take(TOP).map(|a| format!("- {}", app_line(a))).collect();
        format!("{title}:\n{}", if lines.is_empty() { "- nothing measurable".to_string() } else { lines.join("\n") })
    };
    [list("Highest CPU", &|a| a.cpu as f64), list("Highest memory", &|a| a.memory as f64), list("Highest disk activity", &|a| a.disk_per_sec as f64)].join("\n\n")
}

/// What the Task Manager would show right now. Blocks for about a second.
pub fn task_manager(overview: &serde_json::Value, volumes: &[String]) -> Result<(String, String, serde_json::Value), String> {
    let (apps, cores) = sample()?;
    let now = &overview["now"];
    let gib = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) / 1_073_741_824.0;
    let total_cpu: f32 = apps.iter().map(|a| a.cpu).sum();
    let mut lines = vec![format!(
        "Whole PC: CPU {:.0} % ({cores} logical cores), RAM {:.1} of {:.1} GB, swap {:.1} of {:.1} GB",
        now["cpuUsage"].as_f64().unwrap_or(total_cpu as f64),
        gib(&now["memoryUsed"]),
        gib(&now["memoryTotal"]),
        gib(&now["swapUsed"]),
        gib(&now["swapTotal"]),
    )];
    for gpu in now["gpus"].as_array().into_iter().flatten() {
        let usage = gpu["usage"].as_f64().map_or("usage unknown".to_string(), |u| format!("{u:.0} %"));
        let memory = gpu["memoryUsed"].as_f64().map_or(String::new(), |m| format!(", {:.1} GB video memory", m / 1_073_741_824.0));
        lines.push(format!("GPU {}: {usage}{memory}", gpu["name"].as_str().unwrap_or("?")));
    }
    if !volumes.is_empty() {
        lines.push(format!("Drives: {}", volumes.join("; ")));
    }
    let hung: Vec<String> = win::windows().into_iter().filter(|w| w.hung).map(|w| format!("{} ({})", w.title, w.process)).collect();
    if !hung.is_empty() {
        lines.push(format!("Not responding: {}", hung.join("; ")));
    }
    lines.push(String::new());
    lines.push(top_lists(&apps));
    lines.push("\nPer-program GPU use isn't available. Sizes on disk: use installed_programs.".into());
    let busiest = apps.iter().max_by(|a, b| a.cpu.total_cmp(&b.cpu)).map_or_else(String::new, |a| format!(" · am meisten Prozessor: {} ({:.0} %)", a.name, a.cpu));
    Ok((lines.join("\n"), format!("{}{busiest}", super::tools::many(apps.len(), "1 Programm läuft", "Programme laufen")), system_card(overview, &apps)))
}

/// What the panel draws for a look at the PC: its load, and the programs behind it.
pub fn system_card(overview: &serde_json::Value, apps: &[AppUsage]) -> serde_json::Value {
    let now = &overview["now"];
    let mut heaviest: Vec<&AppUsage> = apps.iter().collect();
    heaviest.sort_by(|a, b| (b.cpu as f64 * 1e9 + b.memory as f64).total_cmp(&(a.cpu as f64 * 1e9 + a.memory as f64)));
    let top: Vec<serde_json::Value> = heaviest.iter().take(4).map(|app| serde_json::json!({ "name": app.name, "cpu": app.cpu, "memory": app.memory })).collect();
    serde_json::json!({ "kind": "system", "cpu": now["cpuUsage"], "memoryUsed": now["memoryUsed"], "memoryTotal": now["memoryTotal"], "gpu": now["gpus"][0]["usage"], "top": top })
}

/// The processes `wanted` means, by process id or program name.
pub fn pick_processes(all: &[(u32, String)], wanted: &str) -> Result<(String, Vec<u32>), String> {
    let wanted = wanted.trim();
    if let Ok(pid) = wanted.parse::<u32>() {
        let (_, name) = all.iter().find(|(p, _)| *p == pid).ok_or_else(|| format!("Einen Prozess mit der Nummer {pid} gibt es nicht."))?;
        return Ok((name.clone(), vec![pid]));
    }
    let wanted = stem(wanted);
    let matching = |name: &str| all.iter().filter(|(_, n)| n == name).map(|(p, _)| *p).collect::<Vec<u32>>();
    let exact = matching(&wanted);
    if !exact.is_empty() {
        return Ok((wanted, exact));
    }
    let mut similar: Vec<&str> = all.iter().map(|(_, n)| n.as_str()).filter(|n| n.contains(wanted.as_str())).collect();
    similar.sort_unstable();
    similar.dedup();
    match similar.as_slice() {
        [] => Err(format!("Kein laufendes Programm heißt „{wanted}“.")),
        [one] => Ok((one.to_string(), matching(one))),
        many => Err(format!("Mehrere Programme passen zu „{wanted}“: {}. Welches ist gemeint?", many.join(", "))),
    }
}

pub fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&stem(name).as_str())
}

/// Running processes as (id, program name), without NOVA itself.
pub fn processes() -> Result<Vec<(u32, String)>, String> {
    let mut sys = System::new().map_err(|e| format!("Windows verrät gerade nicht, was läuft: {e}"))?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let own = std::process::id();
    Ok(sys.processes().values().map(|p| (p.pid().as_u32(), stem(&p.name().to_string_lossy()))).filter(|(pid, _)| *pid != own && *pid != 0).collect())
}

/// Ends a program: its windows are asked to close (so it can save); what has
/// no window, or everything with `force`, is terminated.
pub fn end_processes(name: &str, pids: &[u32], force: bool) -> Result<String, String> {
    // Only what is still that program: a process id can be reused.
    let alive = |pids: &[u32]| -> Result<Vec<u32>, String> { Ok(processes()?.into_iter().filter(|(p, n)| n == name && pids.contains(p)).map(|(p, _)| p).collect()) };
    let targets = alive(pids)?;
    if targets.is_empty() {
        return Ok(format!("{name} läuft nicht mehr."));
    }
    let asked = if force { 0 } else { win::close_windows_of(&targets) };
    if asked > 0 {
        let started = Instant::now();
        while started.elapsed() < CLOSE_WAIT && !alive(&targets)?.is_empty() {
            std::thread::sleep(Duration::from_millis(200));
        }
        let left = alive(&targets)?;
        return Ok(if left.is_empty() {
            format!("{name} ist geschlossen.")
        } else if win::windows().iter().any(|w| left.contains(&w.pid) || left.contains(&w.app_pid)) {
            format!("{name} sollte sich schließen, ist aber noch offen; vielleicht fragt es, ob etwas gespeichert werden soll. Sofort beenden geht auch, aber nur, wenn du das willst.")
        } else {
            format!("Die Fenster von {name} sind zu; im Hintergrund {}. Sofort beenden würde auch das schließen.", super::tools::many(left.len(), "läuft noch 1 Prozess", "Prozesse laufen noch"))
        });
    }
    let mut sys = System::new().map_err(|e| e.to_string())?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut denied = 0;
    for pid in &targets {
        if !sys.process(Pid::from_u32(*pid)).is_some_and(|p| p.kill()) {
            denied += 1;
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    let left = alive(&targets)?.len();
    match (left, denied) {
        (0, _) => Ok(format!("{name} ist beendet ({}).", super::tools::many(targets.len(), "1 Prozess", "Prozesse"))),
        _ => Err(format!("{left} von {} Prozessen von {name} laufen weiter. Windows hat das Beenden nicht erlaubt; wahrscheinlich laufen sie mit Administratorrechten.", targets.len())),
    }
}

// ---------------------------------------------------------------------------
// Other apps' windows
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    /// Program name without ".exe", lower case.
    pub process: String,
    /// The window's own process; a Store app's frame belongs to Windows' frame host.
    pub pid: u32,
    /// The program behind the window: `pid`, or the Store app inside the frame.
    pub app_pid: u32,
    pub hung: bool,
    pub minimized: bool,
    pub foreground: bool,
}

/// The windows a person sees (top of the screen first), without NOVA's own.
pub fn open_windows() -> Vec<WindowInfo> {
    win::main_windows()
}

/// The program a window belongs to, like `WindowInfo::process` (a Store app's, not its frame's).
pub fn app_of_window(hwnd: isize) -> String {
    win::app_of(hwnd)
}

/// A window a tool call means, re-checked before anything is done to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub hwnd: isize,
    pub pid: u32,
    pub label: String,
}

/// A title to compare: Edge has a character of no width in its name ("Microsoft\u{200b} Edge"),
/// programs put a long dash where people and the AI write a short one.
fn plain_title(title: &str) -> String {
    let kept: String = title.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')).map(|c| if matches!(c, '‐'..='―') { '-' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// `wanted`: a window id from list_windows, a program name or part of a title, or the whole
/// line list_windows wrote. Several fit: the one nearest the top of the screen.
pub fn pick_window(windows: &[WindowInfo], wanted: &str) -> Result<Target, String> {
    let listed = plain_title(wanted.trim());
    let wanted = listed.trim_start_matches('#').trim();
    if wanted.is_empty() {
        return Err("Es fehlt, welches Fenster gemeint ist.".into());
    }
    let id = wanted.split(' ').next().and_then(|first| first.parse::<isize>().ok());
    // That window is gone, but there may be a new one by its title.
    let wanted = wanted.split_once(' ').filter(|_| listed.starts_with('#') && id.is_some()).map_or(wanted, |(_, title)| title);
    let program = stem(wanted);
    // "Unbenannt – Editor (notepad)": the title may be cut off there.
    let named = wanted.split_once(") ·").map_or(wanted, |(line, _)| line).trim_end_matches(')').rsplit_once(" (");
    let found = windows
        .iter()
        .find(|w| Some(w.hwnd) == id)
        .or_else(|| named.and_then(|(title, process)| windows.iter().find(|w| w.process == process && plain_title(&w.title).starts_with(title))))
        .or_else(|| windows.iter().find(|w| w.process == program))
        // "Paint" is mspaint, even with Paint.NET above it.
        .or_else(|| windows.iter().find(|w| w.process.strip_prefix("ms") == Some(program.as_str())))
        // "Microsoft Word" and "Word" are winword, even with WordPad or a page about Word above it.
        .or_else(|| windows.iter().find(|w| names::runs_as(wanted, &w.process)))
        .or_else(|| windows.iter().find(|w| if is_short(&program) { w.process.starts_with(&program) } else { w.process.contains(&program) }));
    let found = match found {
        Some(window) => Some(window),
        // Last by what people call it, "Taschenrechner" or "VS Code": without it, the AI waited eight
        // seconds for a window that was there.
        None => window_by_title(windows, &wanted)?.or_else(|| match names::window_called(wanted, windows.iter().map(|w| (w.title.as_str(), w.process.as_str(), BROWSERS.contains(&w.process.as_str())))) {
            Some((at, names::Called::Program)) => windows.get(at),
            _ => None,
        }),
    };
    let window = found.ok_or_else(|| {
        let mut open: Vec<&str> = Vec::new();
        for w in windows.iter().filter(|w| !w.process.is_empty()) {
            if !open.contains(&w.process.as_str()) {
                open.push(&w.process);
            }
        }
        let open = if open.is_empty() { String::new() } else { format!(" Offen sind: {}.", open.iter().take(12).copied().collect::<Vec<_>>().join(", ")) };
        format!("{NO_SUCH_WINDOW} zu „{wanted}“.{open} Läuft die App nicht, startet open_app sie.")
    })?;
    let name: String = window.title.chars().take(60).collect();
    Ok(Target { hwnd: window.hwnd, pid: window.pid, label: format!("{name} ({})", window.process) })
}

const NO_SUCH_WINDOW: &str = "Kein offenes Fenster passt";

/// Whether no open window is meant by this. Several aren't none.
pub fn no_such_window(windows: &[WindowInfo], wanted: &str) -> bool {
    pick_window(windows, wanted).is_err_and(|why| why.starts_with(NO_SUCH_WINDOW))
}

/// By title: the exact one, one starting with it, or one containing it, as long
/// as that can't be two programs (a browser tab about the app, beside the app).
fn window_by_title<'a>(windows: &'a [WindowInfo], wanted: &str) -> Result<Option<&'a WindowInfo>, String> {
    let titled = |fits: &dyn Fn(&str) -> bool| windows.iter().filter(|w| fits(&plain_title(&w.title))).collect::<Vec<_>>();
    let mut found = titled(&|title| title == wanted);
    if found.is_empty() {
        found = titled(&|title| title.starts_with(wanted) && (!is_short(wanted) || has_words(title, wanted)));
    }
    if found.is_empty() {
        found = titled(&|title| if is_short(wanted) { has_words(title, wanted) } else { title.contains(wanted) });
    }
    let Some(first) = found.first() else { return Ok(None) };
    if found.iter().any(|w| w.process != first.process) {
        let names = found.iter().take(4).map(|w| format!("#{} {} ({})", w.hwnd, w.title.chars().take(50).collect::<String>(), w.process)).collect::<Vec<_>>().join("; ");
        return Err(format!("Mehrere Fenster passen zu „{wanted}“: {names}. Welches ist gemeint (id)?"));
    }
    Ok(Some(first))
}

fn is_process(process_label: &str, names: &[&str]) -> bool {
    names.iter().any(|name| process_label.ends_with(&format!("({name})")))
}

pub fn accepts_input(process_label: &str) -> bool {
    !is_process(process_label, NO_INPUT)
}

/// A window where Enter only ever starts a new line, and never sends anything.
fn is_editor(label: &str) -> bool {
    let label = label.to_lowercase();
    ["(notepad)", "(winword)", "(wordpad)", "(notepad++)", "(soffice.bin)"].iter().any(|app| label.ends_with(app))
}

/// Programs that are for writing: wherever the keyboard is in them, letters are text.
pub fn is_for_writing(label: &str) -> bool {
    is_editor(label) || is_process(&label.to_lowercase(), &["excel", "powerpnt", "onenote", "obsidian", "notion", "sublime_text"])
}

/// A terminal or command line: Enter runs what was typed.
pub fn is_terminal(process_label: &str) -> bool {
    is_process(process_label, TERMINALS)
}

/// A terminal, or Windows' "Ausführen" box: whatever is typed there is a command.
pub fn runs_what_is_typed(window: &Target) -> bool {
    is_terminal(&window.label) || is_console(window.hwnd) || (is_explorer(&window.label) && is_dialog(window.hwnd))
}

/// File Explorer, whose address bar runs what is typed into it.
pub fn is_explorer(process_label: &str) -> bool {
    is_process(process_label, &["explorer"])
}

/// Programs with a command line somewhere inside: an editor's terminal, the Start menu's search.
pub fn may_hold_a_command_line(process_label: &str) -> bool {
    const HOLDERS: &[&str] = &[
        "explorer", "searchhost", "startmenuexperiencehost", "code", "code - insiders", "vscodium", "cursor", "windsurf", "zed", "devenv", "idea64", "pycharm64", "webstorm64", "rider64", "clion64", "rustrover64", "goland64", "phpstorm64",
        "studio64", "sublime_text", "trae", "kiro", "antigravity", "notepad++", "taskmgr", "powertoys.powerlauncher",
        // Assistants that can run commands themselves.
        "claude", "codex", "chatgpt", "copilot",
    ];
    is_terminal(process_label) || is_process(process_label, HOLDERS)
}

/// The label of the desktop, the taskbar and Explorer's menus (control::may_click).
pub const DESKTOP: &str = "Desktop (explorer)";

/// Where a single click already opens something.
pub fn opens_on_click(process_label: &str) -> bool {
    process_label == DESKTOP || is_process(process_label, &["searchhost", "startmenuexperiencehost"])
}

/// Programs with a command line for text inside, whose keys are shortcuts all the same.
pub fn has_a_console(process_label: &str) -> bool {
    is_process(process_label, &["blender", "robloxstudiobeta", "unity", "unrealeditor", "godot"])
}

/// File Explorer and the Start menu: pressing an entry opens it.
pub fn opens_files(process_label: &str) -> bool {
    is_process(process_label, &["explorer", "searchhost", "startmenuexperiencehost"])
}

/// Browsers, chats and mail programs: what is typed there can reach other people, and what
/// stands there others wrote.
pub fn talks_to_others(process_label: &str) -> bool {
    const TALKS: &[&str] = &[
        "chromium", "librewolf", "waterfox", "zen", "thorium", "floorp", "duckduckgo", "browser", "iexplore", "discord", "discordptb", "discordcanary", "vesktop", "whatsapp", "whatsapp.root", "telegram", "signal", "teams", "ms-teams", "slack", "element",
        "skype", "messenger", "viber", "threema", "zoom", "steamwebhelper", "steam", "teamspeak", "ts3client_win64", "olk", "outlook", "hxoutlook", "thunderbird", "betterbird", "proton mail", "mailspring", "em client", "mailclient",
    ];
    is_process(process_label, BROWSERS) || is_process(process_label, TALKS)
}

/// Windows that show what someone else may have written.
pub fn shows_strangers(process_label: &str) -> bool {
    talks_to_others(process_label) || is_process(process_label, &["acrobat", "acrord32", "foxitpdfreader", "sumatrapdf", "winword", "excel", "powerpnt", "soffice.bin"])
}

/// A terminal window's title is its front tab's. `title` (now) still names the tab in
/// `picked` (a label from `pick_window`)? Marks and spinners in front, like Claude Code's
/// "✳" or "⠐", don't count; the label keeps at most 60 characters of the title.
pub fn same_tab(title: &str, picked: &str) -> bool {
    let picked = picked.rsplit_once(" (").map_or(picked, |(title, _)| title);
    let core = |title: &str| title.trim_start_matches(|c: char| !c.is_alphanumeric()).trim().chars().take(40).collect::<String>();
    !core(title).is_empty() && core(title) == core(picked)
}

/// Games with anti-cheat: simulated keys can look like a cheat and get an account banned.
const NO_GAME_INPUT: &[&str] = &["fortniteclient", "valorant", "rocketleague", "cs2", "r5apex", "overwatch", "pubg", "tslgame", "rainbowsix", "destiny2", "eldenring", "cod"];

pub fn is_guarded_game(process_label: &str) -> bool {
    let Some((_, process)) = process_label.rsplit_once('(') else { return false };
    let process = process.trim_end_matches(')');
    // Short names exactly: "cod" isn't VS Code's "code".
    NO_GAME_INPUT.iter().any(|game| process == *game || (game.len() > 3 && process.starts_with(game)))
}

/// Keys that open a new window or tab each time: fine once, a disaster repeated.
pub fn opens_something(key: &str) -> bool {
    // Parsed, so "strg+t" and "shift+ctrl+t" count too.
    parse_combo(key).is_ok_and(|combo| matches!(combo.key, 0x4E | 0x54) && combo.modifiers.contains(&0x11) && !combo.modifiers.contains(&0x12))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowVerb {
    Focus,
    Minimize,
    Maximize,
    Restore,
    Close,
    /// Onto another display (its rectangle in virtual-screen pixels); a maximized window stays maximized there.
    MoveTo { x: i32, y: i32, width: i32, height: i32 },
    /// Exactly there (`half_of_screen`).
    Place { x: i32, y: i32, width: i32, height: i32 },
}

/// The title of NOVA's main window (tauri.conf.json).
pub const OWN_TITLE: &str = "NOVA";

/// Where a window goes that was meant for `x` to `x + width` but is `wide`: its right edge stays
/// where it should be, as long as its left one is still on the screen (which begins at `left`).
fn beside(x: i32, width: i32, wide: i32, left: i32) -> i32 {
    (x + width - wide).max(x.min(left)).min(x)
}

/// The middle of `area` (x, y, width, height) for a window of that size, no larger than it is.
fn centered((width, height): (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (width, height) = (width.min(area.2), height.min(area.3));
    (area.0 + (area.2 - width) / 2, area.1 + (area.3 - height) / 2, width, height)
}

/// One key press with its modifiers, as virtual-key codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Vec<u16>,
    pub key: u16,
    pub extended: bool,
}

impl Combo {
    /// Whether it writes, sends, pastes or deletes something, unlike moving around or a shortcut.
    pub fn types(&self) -> bool {
        let (ctrl, alt) = (self.modifiers.contains(&0x11), self.modifiers.contains(&0x12));
        match self.key {
            // Enter, Insert (pastes with Shift), Delete.
            0x0D | 0x2D | 0x2E => true,
            0x56 if ctrl => true,
            // Letters, digits and the number pad. Ctrl and Alt together are AltGr: "@", "|".
            0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => ctrl == alt,
            _ => false,
        }
    }
}

/// "ctrl+shift+w", "enter", "f5", as the AI and people write them: "Ctrl-C", "ctrl++", "Strg+Entf",
/// "PageDown". The Windows key is refused: with it, keys would reach Windows itself (Run, Start)
/// instead of the chosen window.
pub fn parse_combo(raw: &str) -> Result<Combo, String> {
    let mut modifiers = Vec::new();
    let mut key = None;
    let mut parts: Vec<String> = raw.split('+').map(|p| p.trim().to_lowercase()).collect();
    // "ctrl++" is the plus itself.
    if parts.len() > 1 && parts[parts.len() - 2..].iter().all(String::is_empty) {
        parts.truncate(parts.len() - 2);
        parts.push("plus".into());
    }
    // "ctrl-c", "ctrl-shift-s". ("ctrl+-" has its plus already.)
    if let [one] = parts.as_slice() {
        let split: Vec<String> = one.split('-').map(str::to_string).collect();
        if split.len() > 1 && split.iter().all(|part| !part.is_empty()) && modifier(&split[0]).is_some() {
            parts = split;
        }
    }
    for part in &parts {
        match part.as_str() {
            "win" | "windows" | "meta" | "cmd" | "super" => return Err("Die Windows-Taste geht nicht: Tasten kommen nur im gewählten Fenster an".into()),
            name => match modifier(name) {
                Some(held) => modifiers.extend(held.iter().filter(|m| !modifiers.contains(*m)).copied().collect::<Vec<u16>>()),
                None if key.is_some() => return Err(format!("„{raw}“ hat mehr als eine Haupttaste")),
                None => {
                    // Zooming in is "ctrl+=" to many: the plus, on an American keyboard.
                    let name = if name == "=" && modifiers.contains(&0x11) { "plus" } else { name };
                    let (code, held) = key_code(name).map(|code| (code, Vec::new())).or_else(|| key_of(name)).ok_or_else(|| format!("Die Taste „{name}“ kennt NOVA nicht"))?;
                    key = Some(code);
                    modifiers.extend(held.into_iter().filter(|m| !modifiers.contains(m)).collect::<Vec<u16>>());
                }
            },
        }
    }
    let (key, extended) = key.ok_or_else(|| format!("In „{raw}“ fehlt die Haupttaste"))?;
    Ok(Combo { modifiers, key, extended })
}

/// Another character ("/", "ä", "#"): where it is on the user's keyboard, and what is held for it.
fn key_of(name: &str) -> Option<((u16, bool), Vec<u16>)> {
    let mut chars = if name == "slash" { "/" } else { name }.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    win::key_of(c)
}

fn modifier(name: &str) -> Option<&'static [u16]> {
    Some(match name {
        "ctrl" | "control" | "strg" | "steuerung" => &[0x11],
        "shift" | "umschalt" | "umschalttaste" => &[0x10],
        "alt" => &[0x12],
        "altgr" | "alt gr" => &[0x11, 0x12],
        _ => return None,
    })
}

fn key_code(name: &str) -> Option<(u16, bool)> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'a'..='z' => Some((c.to_ascii_uppercase() as u16, false)),
            '0'..='9' => Some((c as u16, false)),
            // These are the same keys on every keyboard.
            ',' => Some((0xBC, false)),
            '-' => Some((0xBD, false)),
            '.' => Some((0xBE, false)),
            _ => None,
        };
    }
    // "page_down", "Page Down", "arrow-left".
    let name = &name.replace([' ', '_', '-'], "");
    if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some((0x6F + number, false));
    }
    // The number pad: Blender's views (num1 front, num3 side, num7 top) and others.
    if let Some(digit) = name.strip_prefix("numpad").or(name.strip_prefix("num")).and_then(|n| n.parse::<u16>().ok()).filter(|n| *n <= 9) {
        return Some((0x60 + digit, false));
    }
    Some(match name.as_str() {
        "numdecimal" => (0x6E, false),
        "numplus" | "numpadplus" => (0x6B, false),
        "numminus" | "numpadminus" => (0x6D, false),
        "nummultiply" => (0x6A, false),
        "numdivide" => (0x6F, true),
        "plus" => (0xBB, false),
        "comma" | "komma" => (0xBC, false),
        "minus" => (0xBD, false),
        "period" | "dot" | "punkt" => (0xBE, false),
        "enter" | "return" | "eingabe" | "eingabetaste" => (0x0D, false),
        "esc" | "escape" => (0x1B, false),
        "tab" | "tabulator" => (0x09, false),
        "space" | "spacebar" | "leertaste" | "leerzeichen" => (0x20, false),
        "backspace" | "back" | "rücktaste" | "löschtaste" => (0x08, false),
        "delete" | "del" | "entf" | "entfernen" => (0x2E, true),
        "insert" | "ins" | "einfg" => (0x2D, true),
        "home" | "pos1" => (0x24, true),
        "end" | "ende" => (0x23, true),
        "pageup" | "pgup" | "bildauf" => (0x21, true),
        "pagedown" | "pgdn" | "pgdown" | "bildab" => (0x22, true),
        "left" | "arrowleft" | "leftarrow" | "links" | "pfeillinks" => (0x25, true),
        "up" | "arrowup" | "uparrow" | "hoch" | "oben" | "pfeilhoch" | "pfeiloben" => (0x26, true),
        "right" | "arrowright" | "rightarrow" | "rechts" | "pfeilrechts" => (0x27, true),
        "down" | "arrowdown" | "downarrow" | "runter" | "unten" | "pfeilrunter" | "pfeilunten" => (0x28, true),
        _ => return None,
    })
}

pub fn clamp_repeat(repeat: u64) -> u32 {
    repeat.clamp(1, MAX_REPEAT as u64) as u32
}

/// What `read_window` found, for the model. Tabs come first, so it can count them.
pub fn element_lines(elements: &[(String, String, Option<String>)]) -> String {
    let tabs = elements.iter().filter(|(kind, ..)| kind == "tab").count();
    let mut sorted: Vec<&(String, String, Option<String>)> = elements.iter().collect();
    sorted.sort_by_key(|(kind, ..)| kind != "tab");
    let mut lines = Vec::new();
    if tabs > 0 {
        lines.push(format!("{tabs} open tab(s)."));
    }
    lines.extend(sorted.iter().map(|(kind, name, value)| match value {
        Some(value) => format!("[{kind}] {name} = {value}"),
        None => format!("[{kind}] {name}"),
    }));
    lines.join("\n")
}

/// Browsers NOVA can read pages in and click links in.
pub const BROWSERS: &[&str] = &["opera", "chrome", "msedge", "brave", "vivaldi", "firefox", "arc"];
const LONGEST_PAGE: usize = 14_000;

/// The browser window in front of the other browser windows.
pub fn browser_window(all: &[WindowInfo]) -> Result<Target, String> {
    let window = all.iter().find(|w| BROWSERS.contains(&w.process.as_str())).ok_or("Es ist kein Browser-Fenster offen. Öffne die Seite erst mit open_website.")?;
    pick_window(all, &window.hwnd.to_string())
}

/// Opens a page in the browser the user has in front, or else in the one Windows opens links with:
/// that is often another, and nobody is logged in there.
pub fn open_page(url: &str) -> Result<(), String> {
    // One address and nothing the browser could take for more.
    let plain = url.starts_with("https://") && !url.contains([' ', '"']);
    let browser = windows().into_iter().find(|w| w.foreground).filter(|w| plain && is_whole_browser(w)).map(|w| win::program_file(w.pid)).filter(|file| !file.is_empty());
    if browser.is_some_and(|file| crate::shell::run_program(&file, url).is_ok()) {
        return Ok(());
    }
    crate::shell::open_url(url)
}

/// A browser with its tabs, and not an app made of one page (WhatsApp in Edge): those don't have
/// the browser's name at the end of their title.
fn is_whole_browser(window: &WindowInfo) -> bool {
    let name = match window.process.as_str() {
        "msedge" => "edge",
        other => other,
    };
    BROWSERS.contains(&window.process.as_str()) && window.title.to_lowercase().rsplit([' ', '\u{a0}']).take(4).any(|word| word.trim_matches(|c: char| !c.is_alphanumeric()) == name)
}

/// Things NOVA leaves to the user on a web page: anything that spends money, logs
/// in, signs up or sends something away in their name.
const PAGE_HANDS_OFF: &[&str] = &[
    "kaufen", "buy", "purchase", "bestell", "order now", "place order", "submit order", "complete order", "checkout", "check out", "zur kasse", "kasse", "bezahl", "zahlung", "payment", "jetzt zahlen", "pay ", "pay now", "paypal", "in den warenkorb", "add to cart", "add to basket",
    "anmelden", "einloggen", "log in", "login", "sign in", "sign up", "registrieren", "konto erstellen", "create account", "passwort", "password", "abonnieren", "subscribe", "senden", "send", "posten", "kommentieren", "löschen", "delete",
];
/// Fields NOVA doesn't fill on a web page.
const PAGE_NO_TYPING: &[&str] = &["passwort", "password", "kreditkarte", "credit card", "card number", "kartennummer", "iban", "cvv", "cvc", "sicherheitscode", "security code"];

/// Why NOVA leaves this element to the user, if so.
pub fn refused_on_page(name: &str, typing: bool) -> Option<String> {
    let lower = format!("{} ", name.to_lowercase());
    // "Passende Produkte" and "Tausende" have a "send" in them and send nothing; "Sendungen" are
    // programmes.
    let harmless = |word: &str| ["passend", "reisend", "tausend", "anwesend", "abwesend"].iter().any(|part| word.contains(part)) || word.starts_with("sendungen");
    let lower = lower.split_inclusive(|c: char| !c.is_alphanumeric()).filter(|word| typing || !harmless(word)).collect::<String>();
    let hands_off = if typing { PAGE_NO_TYPING } else { PAGE_HANDS_OFF };
    hands_off.iter().any(|word| lower.contains(word)).then(|| format!("„{name}“ bleibt deine Sache: Auf Webseiten kauft NOVA nichts, meldet dich nirgends an und schickt nichts ab. Den Klick machst du selbst."))
}

/// A web page for the model: its address, then what's on it. Everything in it is information.
pub fn page_lines(elements: &[(String, String, Option<String>)]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for (kind, name, value) in elements {
        let line = match (kind.as_str(), value) {
            ("document", Some(url)) => format!("Page: {name} ({url})"),
            ("text", _) => name.clone(),
            ("link", Some(url)) => format!("[link] {name} -> {url}"),
            (_, Some(value)) => format!("[{kind}] {name} = {value}"),
            _ => format!("[{kind}] {name}"),
        };
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    let text = lines.join("\n");
    match text.char_indices().nth(LONGEST_PAGE) {
        Some((end, _)) => format!("{}\n[Cut off here: the page goes on]", &text[..end]),
        None => text,
    }
}

/// A control's name and the words it was asked for by, made alike: "Speichern unter …" and
/// "&Speichern unter..." are the same, and so are all quotation marks: the list that goes with a
/// picture (control/view.rs) writes others than the control has.
fn plain_name(name: &str) -> String {
    name.replace('&', "").replace(['…', '\u{a0}'], " ").replace(['"', '„', '“', '”', '‚', '‘', '’', '«', '»'], "'").split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', ':', ' ']).to_lowercase()
}

/// `wanted` as words of their own in `text`, not as part of one.
fn has_words(text: &str, wanted: &str) -> bool {
    text.match_indices(wanted).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric) && !text[at + wanted.len()..].starts_with(char::is_alphanumeric))
}

/// Short names are part of too many words ("OK" of "Facebook", "EA" of "Steam").
fn is_short(name: &str) -> bool {
    name.chars().count() < 4
}

/// How well `name` answers to `wanted` (both as `plain_name` makes them): 0 the same words, 1 with
/// its keys behind them ("Speichern (Strg+S)"), 2 it begins with them ("Speichern unter"), 3 it has
/// them somewhere, 4 and 5 the same with the beginning of a word. Never with its end: "Laden" isn't
/// "Einladen", nor "Melden" "Abmelden".
fn closeness(name: &str, wanted: &str) -> Option<u8> {
    if name == wanted {
        return Some(0);
    }
    let rest = name.strip_prefix(wanted);
    if rest.is_some_and(|rest| rest.starts_with(" (")) {
        return Some(1);
    }
    // "Datei" begins "Datei speichern" as a whole word, before "Dateien".
    if has_words(name, wanted) {
        return Some(if rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric)) { 2 } else { 3 });
    }
    if is_short(wanted) || !name.match_indices(wanted).any(|(at, _)| !name[..at].ends_with(char::is_alphanumeric)) {
        return None;
    }
    Some(if rest.is_some() { 4 } else { 5 })
}

/// The element of a list a name means, the `nth` of them: of the ones with the same words, if there
/// are any. Otherwise the closest first.
fn closest_name<'a>(names: impl Iterator<Item = (usize, &'a str)>, name: &str, nth: usize) -> Option<usize> {
    let wanted = plain_name(name);
    let mut fits: Vec<(u8, usize)> = names.filter_map(|(i, name)| Some((closeness(&plain_name(name), &wanted)?, i))).collect();
    fits.sort_by_key(|(close, _)| *close);
    if fits.first().is_some_and(|(close, _)| *close == 0) {
        fits.retain(|(close, _)| *close == 0);
    }
    fits.get(nth).map(|(_, i)| *i)
}

/// SECURITY: a button found by a part of its name can do more than that part says ("Nachricht" of
/// "Nachricht senden"), and the question to the user and the guard only had the part. Then it has
/// to be called by its whole name first. An entry of a list is only chosen, whatever it says
/// ("Max, kannst du mir das schicken?").
pub fn by_its_whole_name(asked: &str, kind: &str, found: &str) -> Result<(), String> {
    if matches!(kind, "item" | "tree" | "cell" | "tab" | "text") {
        return Ok(());
    }
    let weighs = |name: &str| crate::nova_live::command::careful(name) || super::guard::opens_or_saves(name);
    if weighs(found) && !weighs(asked) { Err(format!("Dort gibt es nur „{found}“. Wenn das gemeint ist, muss es mit ganzem Namen dastehen.")) } else { Ok(()) }
}

/// The control a name means: the same words, then one that begins with them, then one that has
/// them somewhere. What can be clicked goes first. Of two with the same name the first one, as
/// lists count them, but the button rather than the entry around it.
pub fn closest_control<'a>(controls: impl Iterator<Item = (&'static str, &'a str, (i32, i32, i32, i32))>, name: &str) -> Option<usize> {
    let wanted = plain_name(name);
    if wanted.is_empty() {
        return None;
    }
    let inside = |inner: (i32, i32, i32, i32), outer: (i32, i32, i32, i32)| inner.0 >= outer.0 && inner.1 >= outer.1 && inner.0 + inner.2 <= outer.0 + outer.2 && inner.1 + inner.3 <= outer.1 + outer.3;
    let mut best: Option<((u8, bool), usize, (i32, i32, i32, i32))> = None;
    for (i, (kind, name, rect)) in controls.enumerate().filter(|(_, (_, _, rect))| rect.2 > 0 && rect.3 > 0) {
        let Some(close) = closeness(&plain_name(name), &wanted) else { continue };
        let rank = (close, !can_be_clicked(kind));
        if best.is_none_or(|(known, _, around)| rank < known || (rank == known && rect != around && inside(rect, around))) {
            best = Some((rank, i, rect));
        }
    }
    best.map(|(_, i, _)| i)
}

/// What has the keyboard right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focused {
    /// Text can be written there.
    pub writes: bool,
    pub secret: bool,
    /// Enter presses it: a button, a link.
    pub pressed: bool,
    pub name: String,
}

/// Which way a page or a list goes, and how far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageScroll {
    /// So many percent of what is in view (negative: up).
    By(i32),
    Top,
    Bottom,
    /// Only finds out whether it can be scrolled.
    Ask,
}

pub use win::before_cursor;
pub use win::{comes_up, erase, is_console, fills_display, focused, half_of_screen, has_tabs, is_dialog, main_window, out_of_reach, own_in_front, scaling_of, act_on, control_at, controls, element_bounds, installed_programs, page_elements, press_combo, read_window, scroll_page, search_field, send_input, show_quietly, steam_folder, type_text, use_element, use_page_element, window_action, windows, Control, SearchField};

/// What starts with Windows, by the names Windows lists it under: not what the user switched off.
pub fn startup_programs() -> Vec<String> {
    crate::startup_apps::list().into_iter().filter(|app| app.enabled).map(|app| app.name).collect()
}

/// What is said of a control that can't be used at the moment.
pub const GREYED_OUT: &str = "ist gerade ausgegraut und tut nichts";

/// What is said of a program Windows lets NOVA do nothing in ("{}": its window).
pub const ABOVE_NOVA: &str = "{} läuft mit Administratorrechten. Dort lässt Windows NOVA nichts tun, das geht nur von Hand";

/// The kinds of control a click does something with.
pub fn can_be_clicked(kind: &str) -> bool {
    matches!(kind, "button" | "checkbox" | "dropdown" | "input" | "link" | "item" | "menu" | "radio" | "slider" | "tab" | "tree" | "cell")
}

/// Whether a field goes by the name of a search ("Suchen", "Wikipedia durchsuchen", "Produktsuche",
/// "Find or start a conversation"): NOVA Live types into it. A "Grund des Besuchs" is none.
pub fn names_a_search(name: &str) -> bool {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|word| {
        let other = ["besuch", "versuch", "untersuch", "gesuch", "ersuch"].iter().any(|part| word.contains(part));
        ["such", "search", "find"].iter().any(|start| word.starts_with(start)) || (!other && ["durchsuch", "suche", "search"].iter().any(|part| word.contains(part)))
    })
}

/// Whether to stop looking for a window's search field after `looked` so long. Browsers and apps made
/// of web pages only build what others can read once someone has asked. But a page whose links are
/// there and that shows no search field yet has none: an article, where the search hides behind a
/// button. Whoever says "Such nach …" there waited for nothing.
fn has_no_search(looked: Duration, is_browser: bool, page_is_there: impl FnOnce() -> bool) -> bool {
    let (soon, longest) = if is_browser { (400, 1600) } else { (700, 700) };
    looked > Duration::from_millis(longest) || (looked > Duration::from_millis(soon) && page_is_there())
}

/// How long to wait before keys go to a window. One that has just been brought to the front, or in
/// which something was clicked or typed a moment ago, may not take them yet. One that lay there all
/// along takes them at once: "Nächster Tab" has nothing to wait for.
fn before_keys(quiet_for: Duration) -> Duration {
    Duration::from_millis(120).saturating_sub(quiet_for)
}

#[cfg(windows)]
mod win {
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    use windows::core::{w, Interface, BOOL, BSTR, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, GetLastError, SetLastError, ERROR_SUCCESS, ERROR_TIMEOUT, E_ACCESSDENIED, FILETIME, HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationRangeValuePattern, IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
        IUIAutomationValuePattern, ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount, ToggleState_On, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
        ExpandCollapseState_Expanded, IUIAutomationLegacyIAccessiblePattern, IUIAutomationTextPattern, UIA_IsReadOnlyAttributeId, UIA_LegacyIAccessiblePatternId, UIA_NativeWindowHandlePropertyId, UIA_TextPatternId, UIA_E_TIMEOUT,
        IUIAutomationCacheRequest, IUIAutomationExpandCollapsePattern, IUIAutomationScrollItemPattern, UIA_ExpandCollapsePatternId, UIA_ScrollItemPatternId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_ValueValuePropertyId, UIA_RangeValuePatternId, UIA_ScrollPatternId, UIA_ScrollPatternNoScroll, UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, IsWindowEnabled, SendInput, VkKeyScanExW, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, MOUSEINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumChildWindows, EnumWindows, FindWindowExW, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetLastActivePopup, GetTopWindow, GW_ENABLEDPOPUP, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
        PostMessageW, RegisterWindowMessageW, SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync, GA_ROOT, GUITHREADINFO, SMTO_ABORTIFHUNG, SHOW_WINDOW_CMD, ES_PASSWORD, ES_READONLY, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT, GW_OWNER, SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_NULL,
        WINDOW_EX_STYLE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_THICKFRAME,
    };

    use super::{closest_control, Combo, Focused, PageScroll, Target, WindowInfo, WindowVerb, ABOVE_NOVA, MAX_ELEMENTS, MAX_LOOKED_AT};

    /// So many controls are looked at in one window.
    const MOST_CONTROLS: i32 = 1500;
    /// Web pages are long; `page_lines` cuts what goes to the model.
    const MAX_PAGE_ELEMENTS: usize = 1500;

    fn handle(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    fn process_name(pid: u32) -> String {
        super::stem(program_file(pid).rsplit('\\').next().unwrap_or_default())
    }

    /// The file a process was started from; empty when Windows doesn't say.
    pub fn program_file(pid: u32) -> String {
        // SAFETY: the handle is closed below; the buffer outlives the call.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let done = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            if done.is_ok() { String::from_utf16_lossy(&buffer[..len as usize]) } else { String::new() }
        }
    }

    /// A Store app's window belongs to Windows' frame host; the app itself owns a
    /// window inside it. The frame's own process when it isn't such a frame.
    unsafe fn app_inside_frame(window: HWND, pid: u32) -> u32 {
        unsafe extern "system" fn other_process(child: HWND, found: LPARAM) -> BOOL {
            // SAFETY: `found` is the pair below, alive for the whole EnumChildWindows call.
            let (frame, app) = unsafe { &mut *(found.0 as *mut (u32, u32)) };
            let mut pid = 0u32;
            // SAFETY: a plain query on a handle Windows just gave us.
            unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
            if pid != 0 && pid != *frame {
                *app = pid;
                return BOOL(0);
            }
            BOOL(1)
        }
        if process_name(pid) != "applicationframehost" {
            return pid;
        }
        let mut found = (pid, pid);
        // SAFETY: the callback only writes into `found`, which outlives the call.
        let _ = unsafe { EnumChildWindows(Some(window), Some(other_process), LPARAM(&mut found as *mut (u32, u32) as isize)) };
        found.1
    }

    pub fn app_of(window: isize) -> String {
        let mut pid = 0u32;
        // SAFETY: a plain query; a window that has gone away leaves `pid` at 0.
        unsafe { GetWindowThreadProcessId(handle(window), Some(&mut pid)) };
        if pid == 0 {
            return String::new();
        }
        // SAFETY: as in `windows`: the frame's children are only looked at.
        process_name(unsafe { app_inside_frame(handle(window), pid) })
    }

    /// The window that owns this one, as a program owns its dialogs and palettes.
    fn owner_of(window: HWND) -> Option<HWND> {
        // SAFETY: a plain query; a window that has gone away has no owner.
        unsafe { GetWindow(window, GW_OWNER) }.ok().filter(|owner| !owner.0.is_null())
    }

    /// `above` is `window`, a part of it, or a dialog, menu or palette of it.
    fn belongs(above: HWND, window: HWND) -> bool {
        // SAFETY: a plain query.
        let mut next = Some(unsafe { GetAncestor(above, GA_ROOT) }).filter(|root| !root.0.is_null());
        // A dialog that asks about a dialog that …
        for _ in 0..8 {
            match next {
                Some(at) if at == window => return true,
                Some(at) => next = owner_of(at),
                None => return false,
            }
        }
        false
    }

    /// The window a dialog or palette belongs to, if it is one a person sees: some programs hang all
    /// of theirs on one of no size.
    fn seen_owner(window: HWND) -> Option<HWND> {
        let mut rect = windows::Win32::Foundation::RECT::default();
        // SAFETY: plain queries.
        owner_of(window).filter(|owner| unsafe { IsWindowVisible(*owner).as_bool() && GetWindowRect(*owner, &mut rect).is_ok() } && rect.right > rect.left && rect.bottom > rect.top)
    }

    /// A dialog, palette or bubble of another window, or a program that is only a dialog. Letters
    /// may be its buttons there ("n": Nicht speichern).
    pub fn is_dialog(window: isize) -> bool {
        seen_owner(handle(window)).is_some() || class_of(handle(window)) == "#32770"
    }

    /// Windows' own console, whatever program runs in it: a Linux, a game's server.
    pub fn is_console(window: isize) -> bool {
        class_of(handle(window)) == "ConsoleWindowClass"
    }

    /// Whether a part of a program is a window of its own to a person: a question that locks the
    /// one behind it, or one with a title bar (search and replace). Not its palettes and bubbles.
    fn apart(window: HWND) -> bool {
        let Some(owner) = seen_owner(window) else { return true };
        // SAFETY: plain queries.
        let (style, extended) = unsafe { (GetWindowLongPtrW(window, GWL_STYLE) as u32, GetWindowLongPtrW(window, GWL_EXSTYLE) as u32) };
        let titled = style & WS_CAPTION.0 == WS_CAPTION.0 && extended & WS_EX_TOOLWINDOW.0 == 0 && !window_title(window).trim().is_empty();
        // SAFETY: a plain query.
        titled || !unsafe { IsWindowEnabled(owner) }.as_bool()
    }

    /// Where the keys for a window go: into the dialog it waits for, if there is one. Windows
    /// itself can't bring a locked window to the front, and it takes no keys.
    fn takes_keys(window: HWND) -> HWND {
        let mut at = window;
        for _ in 0..8 {
            // SAFETY: plain queries on handles that may have gone away.
            let next = unsafe {
                if IsWindowEnabled(at).as_bool() {
                    return at;
                }
                [GetWindow(at, GW_ENABLEDPOPUP).unwrap_or_default(), GetLastActivePopup(at)].into_iter().find(|next| !next.0.is_null() && *next != at && IsWindowVisible(*next).as_bool())
            };
            let Some(next) = next else { break };
            at = next;
        }
        // Locked, and nothing says why: busy with itself.
        // SAFETY: a plain query.
        if unsafe { IsWindowEnabled(at) }.as_bool() { at } else { window }
    }

    /// The window a dialog or palette is part of, which is the one to move or make bigger.
    fn main_of(window: HWND) -> HWND {
        let mut at = window;
        for _ in 0..8 {
            let Some(owner) = seen_owner(at) else { break };
            at = owner;
        }
        at
    }

    pub fn main_window(window: isize) -> isize {
        main_of(handle(window)).0 as isize
    }

    /// The windows a person sees (top of the screen first), without NOVA's own. A dialog in front is
    /// among them, since it is what takes keys and clicks: after the window it belongs to, which
    /// is the one a program's name means. With a palette or a bubble in front, its window is.
    pub fn windows() -> Vec<WindowInfo> {
        let front = foreground();
        let mut all = main_windows();
        if front.0.is_null() || all.iter().any(|w| w.foreground) {
            return all;
        }
        let of = all.iter().position(|w| belongs(front, handle(w.hwnd)));
        if let Some(at) = of.filter(|_| !apart(front)) {
            all[at].foreground = true;
            return all;
        }
        // SAFETY: a plain query.
        if owner_of(front).is_some() && unsafe { IsWindowVisible(front) }.as_bool() && !cloaked(front) {
            let title = Some(window_title(front)).filter(|title| !title.trim().is_empty()).or_else(|| of.map(|at| all[at].title.clone())).unwrap_or_default();
            if let Some(dialog) = info(front, title) {
                all.insert(of.map_or(0, |at| at + 1), dialog);
            }
        }
        all
    }

    /// What is known about a window; None for NOVA's own.
    fn info(window: HWND, title: String) -> Option<WindowInfo> {
        let mut pid = 0u32;
        // SAFETY: plain queries on a handle; a window that has gone away just fails them.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid));
            if pid == 0 || pid == std::process::id() {
                return None;
            }
            let app_pid = app_inside_frame(window, pid);
            Some(WindowInfo { hwnd: window.0 as isize, title, process: process_name(app_pid), pid, app_pid, hung: IsHungAppWindow(window).as_bool(), minimized: IsIconic(window).as_bool(), foreground: GetForegroundWindow() == window })
        }
    }

    /// As `windows`, without dialogs: one for every button a taskbar would have.
    pub fn main_windows() -> Vec<WindowInfo> {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the Vec below, alive for the whole EnumWindows call.
            unsafe { (*(list.0 as *mut Vec<isize>)).push(window.0 as isize) };
            BOOL(1)
        }
        let mut raw: Vec<isize> = Vec::new();
        // SAFETY: the callback only pushes into `raw`, which outlives the call.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut raw as *mut Vec<isize> as isize)) };
        raw.into_iter().map(handle).filter(|window| stands_alone(*window) && !cloaked(*window)).filter_map(|window| info(window, window_title(window))).collect()
    }

    /// A program's own window, with a title: no dialog, menu, palette or taskbar.
    fn stands_alone(window: HWND) -> bool {
        // Open menus of newer programs (Paint) are windows called "PopupHost".
        const MENUS: &[&str] = &["Microsoft.UI.Content.PopupWindowSiteBridge", "Xaml_WindowedPopupClass"];
        // SAFETY: plain queries on a handle; a window that has gone away just fails them.
        unsafe { IsWindowVisible(window).as_bool() && owner_of(window).is_none() && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0 && !window_title(window).trim().is_empty() && !MENUS.contains(&class_of(window).as_str()) }
    }

    /// Asks every window of these processes to close; how many were asked.
    pub fn close_windows_of(pids: &[u32]) -> usize {
        let targets: Vec<WindowInfo> = main_windows().into_iter().filter(|w| pids.contains(&w.pid) || pids.contains(&w.app_pid)).collect();
        for window in &targets {
            // SAFETY: posting a message to a handle is safe even if it has just gone away.
            let _ = unsafe { PostMessageW(Some(handle(window.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        targets.len()
    }

    fn window_title(window: HWND) -> String {
        let mut buffer = [0u16; 256];
        // SAFETY: a plain query; a window that has gone away gives an empty title.
        let len = unsafe { GetWindowTextW(window, &mut buffer) };
        String::from_utf16_lossy(&buffer[..len.max(0) as usize])
    }

    /// The window is still there and still belongs to the same program.
    fn check(target: &Target) -> Result<HWND, String> {
        let window = handle(target.hwnd);
        let mut pid = 0u32;
        // SAFETY: plain queries on a handle that may have gone away.
        let same = unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid));
            IsWindow(Some(window)).as_bool() && pid == target.pid
        };
        if same { Ok(window) } else { Err(format!("{} wurde inzwischen geschlossen", target.label)) }
    }

    fn foreground() -> HWND {
        // SAFETY: plain queries.
        unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) }
    }

    /// What is typed now goes to this window, or to the dialog that locks it, or to a bubble of it.
    /// Not where it is only a button in the taskbar: that can be in front and takes no key.
    fn is_foreground(window: HWND) -> bool {
        let front = foreground();
        // SAFETY: a plain query.
        if front.0.is_null() || unsafe { IsIconic(window) }.as_bool() {
            return false;
        }
        let locked = takes_keys(window) != window;
        if front == window { !locked } else { belongs(front, window) && (locked || !apart(front)) }
    }

    /// Asked twice: while one window makes way for another, for a moment none is in front.
    fn stays(there: impl Fn() -> bool) -> bool {
        there() || {
            std::thread::sleep(Duration::from_millis(60));
            there()
        }
    }

    /// Shows, restores or minimizes a window. An app that doesn't answer is only told to:
    /// ShowWindow waits for it, for as long as it hangs.
    fn show(window: HWND, how: SHOW_WINDOW_CMD) {
        // SAFETY: plain calls on a handle that was just checked.
        unsafe {
            let _ = if IsHungAppWindow(window).as_bool() { ShowWindowAsync(window, how) } else { ShowWindow(window, how) };
        }
    }

    /// Brings the window to the front; Windows only allows this while attached
    /// to the input of the window that is in front now.
    fn bring_to_front(window: HWND) -> Result<(), String> {
        // Attaching to its input would drop keys still on their way to it.
        if is_foreground(window) {
            return Ok(());
        }
        // SAFETY: a plain query.
        if unsafe { IsIconic(window) }.as_bool() {
            show(window, SW_RESTORE);
        }
        activate(window, &|| is_foreground(window))
    }

    fn activate(window: HWND, there: &dyn Fn() -> bool) -> Result<(), String> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1600) {
            ask_for_front(takes_keys(window));
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_millis(320) {
                if there() {
                    touched();
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // Locked by a dialog of another window of the same program.
        // SAFETY: a plain query.
        if !unsafe { IsWindowEnabled(window) }.as_bool() {
            return Err("Das Fenster ist gesperrt: Das Programm wartet in einem anderen Fenster auf eine Antwort.".into());
        }
        Err("Windows hat NOVA das Fenster nicht nach vorn holen lassen, darum wurde nichts getippt. Klick es einmal an.".into())
    }

    /// When NOVA last did something in another window without mouse or keys: brought it to the front,
    /// pressed a button, filled a field or gave it the keyboard. Programs, browsers above all, get to that a moment later.
    static TOUCHED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

    fn touched() {
        *crate::agent::lock(&TOUCHED) = Some(Instant::now());
    }

    /// How long ago something was done last: a key, a click or a movement of the mouse, the user's
    /// or NOVA's, or what `touched` stands for.
    fn quiet_for() -> Duration {
        let input = Duration::from_millis(crate::wake::mic::input_idle_ms().into());
        crate::agent::lock(&TOUCHED).map_or(input, |at| input.min(at.elapsed()))
    }

    /// When NOVA last pressed keys in another window.
    static PRESSED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

    fn pressed() {
        *crate::agent::lock(&PRESSED) = Some(Instant::now());
    }

    /// Whether a slow program may still have some of these keys ahead of it.
    fn just_pressed() -> bool {
        crate::agent::lock(&PRESSED).is_some_and(|at| at.elapsed() < Duration::from_secs(3))
    }

    /// Puts text where the cursor is in one piece, if that is one of Windows' own text fields (its
    /// editor, forms of older programs). They take it as one step to undo, and no character gets
    /// lost on the way as with keys. False: it isn't one, or it didn't take it.
    fn insert(window: HWND, text: &str) -> Result<bool, String> {
        const EM_REPLACESEL: u32 = 0x00C2;
        // It overtakes keys that a slow program has yet to get to: a new line would come behind the
        // text, and what was to be taken back would go from its end. Typed, it waits its turn.
        if just_pressed() {
            return Ok(false);
        }
        let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let mut class = [0u16; 64];
        // SAFETY: queries into buffers of the right size; Windows copies the text over to the other
        // program for this message, and it outlives the call, which waits at most three seconds.
        unsafe {
            if GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut info).is_err() || info.hwndFocus.is_invalid() {
                return Ok(false);
            }
            let length = GetClassNameW(info.hwndFocus, &mut class).max(0) as usize;
            if !takes_text(&String::from_utf16_lossy(&class[..length])) {
                return Ok(false);
            }
            SetLastError(ERROR_SUCCESS);
            if SendMessageTimeoutW(info.hwndFocus, EM_REPLACESEL, WPARAM(1), LPARAM(wide.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None).0 != 0 {
                return Ok(true);
            }
            // It takes the text once it wakes up. Typed as keys on top, it would be there twice.
            if GetLastError() == ERROR_TIMEOUT { Err("Das Programm antwortet gerade nicht. Vielleicht steht der Text gleich da.".into()) } else { Ok(false) }
        }
    }

    /// Window classes of Windows' own text fields.
    pub(super) fn takes_text(class: &str) -> bool {
        let class = class.to_lowercase();
        class == "edit" || class.starts_with("richedit")
    }

    fn ask_for_front(window: HWND) {
        // Windows lets the program bring something up that gave the last input, so NOVA gives one:
        // a mouse move by nothing.
        let nothing = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwExtraInfo: crate::control::input::NOVA_INPUT, ..Default::default() } } };
        let _ = send(&[nothing]);
        // SAFETY: the thread input is detached again right after; handles are only queried.
        unsafe {
            // Nothing here may wait for an app that doesn't answer: not BringWindowToTop for the
            // window itself, nor sharing the input of a window in front that hangs.
            let current = GetCurrentThreadId();
            let before = GetForegroundWindow();
            let front = GetWindowThreadProcessId(before, None);
            let attached = front != 0 && front != current && !IsHungAppWindow(before).as_bool() && AttachThreadInput(current, front, true).as_bool();
            if !IsHungAppWindow(window).as_bool() {
                let _ = BringWindowToTop(window);
            }
            let _ = SetForegroundWindow(window);
            if attached {
                let _ = AttachThreadInput(current, front, false);
            }
        }
    }

    /// Where a window is: left, top, width, height. None: it has gone.
    fn rect_of(window: HWND) -> Option<(i32, i32, i32, i32)> {
        let mut rect = RECT::default();
        // SAFETY: valid out pointer; a window that has gone away just fails.
        unsafe { GetWindowRect(window, &mut rect) }.ok()?;
        Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
    }

    /// Puts a window where `fit` wants it at its size (width, height). On a display that is scaled
    /// otherwise the program makes itself larger or smaller once it is there, and would hang over
    /// the edges: then a second time.
    fn put(window: HWND, target: &Target, fit: &dyn Fn((i32, i32)) -> (i32, i32, i32, i32)) -> Result<(), String> {
        let id = window.0 as isize;
        let size = || rect_of(window).map(|(_, _, width, height)| (width, height)).ok_or_else(|| format!("{} wurde inzwischen geschlossen", target.label));
        let place = |(x, y, width, height): (i32, i32, i32, i32)| {
            // SAFETY: a plain call on a handle that was just checked.
            // (One that hangs is only told to, as in `show`: this would wait for as long as it hangs.)
            let moved = unsafe { SetWindowPos(window, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE | if IsHungAppWindow(window).as_bool() { SWP_ASYNCWINDOWPOS } else { SET_WINDOW_POS_FLAGS(0) }) };
            moved.map_err(|e| if out_of_reach(id) { ABOVE_NOVA.replace("{}", &target.label) } else { format!("Windows hat das Fenster nicht bewegt: {e}") })
        };
        let (there, scaling) = (fit(size()?), scaling_of(id));
        place(there)?;
        if scaling_of(id) != scaling {
            let asked = Instant::now();
            while size()? == (there.2, there.3) && asked.elapsed() < Duration::from_millis(400) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        place(fit(size()?))
    }

    /// The display around that point: all of it, and without the taskbar.
    fn display_at(x: i32, y: i32) -> Option<(RECT, RECT)> {
        // SAFETY: a plain query.
        display(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
    }

    /// The display a window is on (a minimized one: was on).
    fn display_of(window: HWND) -> Option<(RECT, RECT)> {
        // SAFETY: a plain query.
        display(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
    }

    fn display(monitor: HMONITOR) -> Option<(RECT, RECT)> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: the struct has the size it says.
        unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some((info.rcMonitor, info.rcWork))
    }

    /// Minimizes, maximizes or restores a window, and looks whether it did: a program with more
    /// rights than NOVA doesn't let it, and Windows says nothing about it.
    fn change(window: HWND, target: &Target, how: SHOW_WINDOW_CMD) -> Result<(), String> {
        // SAFETY: plain queries.
        let now = || unsafe { (IsWindowVisible(window).as_bool(), IsIconic(window).as_bool(), IsZoomed(window).as_bool()) };
        let (before, place) = (now(), rect_of(window));
        let (visible, small, large) = before;
        let there = !visible || match how {
            SW_MINIMIZE => small,
            SW_MAXIMIZE => large && !small,
            _ => !small && !large,
        };
        show(window, how);
        if there {
            return Ok(());
        }
        // Anything that changed is an answer; how a program minimizes is its own business.
        let above = out_of_reach(window.0 as isize);
        let asked = Instant::now();
        while now() == before && rect_of(window) == place {
            if asked.elapsed() > Duration::from_millis(if above { 500 } else { 1500 }) {
                return Err(if above { ABOVE_NOVA.replace("{}", &target.label) } else { "Das Fenster lässt sich gerade nicht ändern. Vielleicht antwortet das Programm nicht.".into() });
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(())
    }

    pub fn window_action(target: &Target, verb: WindowVerb) -> Result<(), String> {
        let window = check(target)?;
        match verb {
            WindowVerb::Focus => return bring_to_front(window),
            // Locked behind its own question: closing it once more doesn't answer that. The
            // question comes to the front, for the user or the AI to see.
            WindowVerb::Close if takes_keys(window) != window => return bring_to_front(window),
            // SAFETY: posting a message to a handle is safe even if it has just gone away.
            WindowVerb::Close => return unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| if out_of_reach(target.hwnd) { ABOVE_NOVA.replace("{}", &target.label) } else { e.to_string() }),
            _ => {}
        }
        // "Mach das Fenster groß" with a dialog in front means the program behind it.
        let window = main_of(window);
        // SAFETY: plain queries.
        let (small, large) = unsafe { (IsIconic(window).as_bool(), IsZoomed(window).as_bool()) };
        // Moving waits for the program, for as long as it hangs.
        // SAFETY: a plain query.
        let stuck = || if unsafe { IsHungAppWindow(window) }.as_bool() { Err(format!("{} reagiert gerade nicht", target.label)) } else { Ok(()) };
        match verb {
            WindowVerb::Focus | WindowVerb::Close => {}
            WindowVerb::Minimize => change(window, target, SW_MINIMIZE)?,
            WindowVerb::Maximize => change(window, target, SW_MAXIMIZE)?,
            WindowVerb::Restore => change(window, target, SW_RESTORE)?,
            WindowVerb::Place { x, y, width, height } => {
                stuck()?;
                if small || large {
                    show(window, SW_RESTORE);
                }
                put(window, target, &|_| (x, y, width, height))?;
                // Discord, Spotify and others don't get as narrow as half a (scaled) screen: on the
                // right they would hang over its edge.
                if let Some(((_, _, wide, _), (_, work))) = rect_of(window).zip(display_at(x + width / 2, y + height / 2)) {
                    let left = super::beside(x, width, wide, work.left);
                    if left != x {
                        put(window, target, &|(wide, high)| (left, y, wide, high))?;
                    }
                }
            }
            WindowVerb::MoveTo { x, y, width, height } => {
                stuck()?;
                // A game or a video over the whole display is that on the other one as well.
                let full = !small && !large && fills_display(window.0 as isize);
                if small {
                    show(window, SW_RESTORE);
                }
                // Restored, one that was as large as the screen before it went down is it again.
                // SAFETY: a plain query.
                let large = unsafe { IsZoomed(window) }.as_bool();
                if large {
                    show(window, SW_RESTORE);
                }
                let area = display_at(x + width / 2, y + height / 2).map(|(all, work)| if full { all } else { work });
                let area = area.map_or((x, y, width, height), |r| (r.left, r.top, r.right - r.left, r.bottom - r.top));
                // Its size where it fits, centered on the other display.
                put(window, target, &|size| if full { area } else { super::centered(size, area) })?;
                if large {
                    show(window, SW_MAXIMIZE);
                }
            }
        }
        Ok(())
    }

    const NO_PASSWORDS: &str = "Das ist ein Passwortfeld. Das füllst du selbst aus.";

    /// A program with more rights than NOVA: Windows swallows every key and click for it and says
    /// nothing. Only of a message does it say so, here of one that means nothing to anybody.
    pub fn out_of_reach(window: isize) -> bool {
        // SAFETY: a valid string; posting a message to a handle is safe even if it has just gone away.
        unsafe { PostMessageW(Some(handle(window)), RegisterWindowMessageW(w!("NOVA.Nothing")), WPARAM(0), LPARAM(0)) }.is_err_and(|e| e.code() == E_ACCESSDENIED)
    }

    /// How long a program has been running.
    fn age_of(pid: u32) -> Option<Duration> {
        // SAFETY: the handle is closed; every struct is the right one.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let (mut started, mut ended, mut kernel, mut user) = Default::default();
            let read = GetProcessTimes(process, &mut started, &mut ended, &mut kernel, &mut user);
            let _ = CloseHandle(process);
            read.ok()?;
            let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
            Some(Duration::from_micros(ticks(GetSystemTimeAsFileTime()).saturating_sub(ticks(started)) / 10))
        }
    }

    /// A program that has just come up shows its window before it takes text; what is typed until
    /// then is lost. Waits for its field, a moment and no longer.
    fn wait_until_it_writes(pid: u32) {
        if age_of(pid).is_none_or(|age| age > Duration::from_secs(6)) {
            return;
        }
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until && !field_in_front().is_some_and(|field| field.writes) {
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    /// After a key: until the program has taken it in, and the dialog it opens (Strg+S: the name to
    /// save under) is there to type in.
    fn settle(window: HWND) {
        const LONGEST: Duration = Duration::from_millis(1500);
        let until = Instant::now() + LONGEST;
        // SAFETY: an empty message, answered once the program is done with the key; the wait ends
        // by itself. Then plain queries.
        unsafe {
            SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, LONGEST.as_millis() as u32, None);
            // Locked, and the reason for it isn't there or not in front yet.
            while Instant::now() < until && IsWindow(Some(window)).as_bool() && !IsWindowEnabled(window).as_bool() && !(takes_keys(window) != window && is_foreground(window)) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// Letters, Enter and the space bar are buttons in a dialog ("n": Nicht speichern), and what is
    /// meant for the window behind it (Strg+S) is lost there.
    fn not_for_a_dialog(combo: &Combo) -> bool {
        const SPACE: u16 = 0x20;
        const CTRL: u16 = 0x11;
        // All, copy, paste, cut, undo: for the text in a field.
        combo.types() || combo.key == SPACE || (combo.modifiers.contains(&CTRL) && ![0x41, 0x43, 0x56, 0x58, 0x5A].contains(&combo.key))
    }

    fn still_asks(front: HWND, target: &Target) -> String {
        let title = Some(window_title(front)).filter(|title| !title.trim().is_empty()).unwrap_or_else(|| target.label.clone());
        format!("„{title}“ ist noch offen und braucht erst eine Antwort")
    }

    /// Whether the dialog in front has the keyboard in a field; one that just came up gets a moment.
    fn has_a_field() -> bool {
        let until = Instant::now() + Duration::from_millis(1200);
        loop {
            if field_in_front().is_some_and(|field| field.writes && !field.secret) {
                return true;
            }
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Text right after Strg+S or Strg+O is a file's name. Without the dialog it belongs in, it
    /// would end up in the middle of the document.
    fn wait_for_its_dialog(window: HWND, last: &Combo) -> Result<(), String> {
        const CTRL: u16 = 0x11;
        const ALT: u16 = 0x12;
        let (saves, opens) = (last.key == 0x53, last.key == 0x4F);
        if !(saves || opens) || !last.modifiers.contains(&CTRL) || last.modifiers.contains(&ALT) {
            return Ok(());
        }
        // The first one after the PC started takes its time.
        let until = Instant::now() + Duration::from_millis(5000);
        while foreground() == window && takes_keys(window) == window {
            if Instant::now() > until {
                return if saves { Err("Es ging kein Fenster auf, in das der Name gehört. Getippt wurde nichts".into()) } else { Ok(()) };
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        settle(window);
        Ok(())
    }

    /// `focused`, from a thread that may not have asked for COM yet.
    fn field_in_front() -> Option<Focused> {
        crate::shell::with_com(false, || Ok(focused(Duration::from_millis(500)))).ok().flatten()
    }

    /// Marked as NOVA's: its own typing must not look like the user taking back control.
    fn key(code: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: crate::control::input::NOVA_INPUT } } }
    }

    fn send(events: &[INPUT]) -> Result<(), String> {
        // SAFETY: the slice is valid for the call and the size matches INPUT.
        let sent = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
        if sent as usize == events.len() { Ok(()) } else { Err("Windows hat die Tasten nicht durchgelassen. Wahrscheinlich läuft die App mit Administratorrechten.".into()) }
    }

    fn combo_events(combo: &Combo) -> Vec<INPUT> {
        let extended = if combo.extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        let mut events: Vec<INPUT> = combo.modifiers.iter().map(|m| key(*m, 0, KEYBD_EVENT_FLAGS(0))).collect();
        events.push(key(combo.key, 0, extended));
        events.push(key(combo.key, 0, extended | KEYEVENTF_KEYUP));
        events.extend(combo.modifiers.iter().rev().map(|m| key(*m, 0, KEYEVENTF_KEYUP)));
        events
    }

    /// The key a character is on, and what is held for it, with the user's keyboard.
    pub(super) fn key_of(c: char) -> Option<((u16, bool), Vec<u16>)> {
        let unit = u16::try_from(u32::from(c)).ok()?;
        // SAFETY: plain queries.
        let found = unsafe { VkKeyScanExW(unit, GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None))) } as u16;
        let (key, held) = (found & 0xFF, found >> 8);
        if key == 0xFF || key == 0 || held > 7 {
            return None;
        }
        Some(((key, false), [(1, 0x10), (2, 0x11), (4, 0x12)].into_iter().filter(|(bit, _)| held & bit != 0).map(|(_, code)| code).collect()))
    }

    /// A key combination to whatever window is in front (NOVA Stream: the person on the
    /// phone chose it, looking at the screen).
    pub fn press_combo(combo: &Combo) -> Result<(), String> {
        send(&combo_events(combo))
    }

    /// Text to whatever window is in front, as typed characters (NOVA Stream).
    pub fn type_text(text: &str) -> Result<(), String> {
        let events: Vec<INPUT> = text.encode_utf16().flat_map(|unit| [key(0, unit, KEYEVENTF_UNICODE), key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect();
        send(&events)
    }

    /// Brings the window up, then sends keys and text. Checked before each step:
    /// keys never land in another window when the user switches away. Returns
    /// how many key presses were sent.
    pub fn send_input(target: &Target, combos: &[Combo], repeat: u32, text: Option<&str>) -> Result<u32, String> {
        let window = check(target)?;
        if out_of_reach(target.hwnd) {
            return Err(ABOVE_NOVA.replace("{}", &target.label));
        }
        bring_to_front(window)?;
        std::thread::sleep(super::before_keys(quiet_for()));
        // SECURITY: a terminal window holds several tabs (Windows Terminal); what is typed
        // goes to the tab in front, so that must still be the one NOVA picked.
        let terminal = super::is_terminal(&target.label);
        let other_tab = || terminal && !super::same_tab(&window_title(window), &target.label);
        // "Stopp", Esc or the user's own hand while NOVA types ends it. One from before doesn't.
        let before = crate::control::input::stopped();
        let go_on = || if before { crate::control::input::called_off() } else { crate::control::input::check() };
        let mut sent = 0;
        for _ in 0..repeat {
            for combo in combos {
                go_on()?;
                // A window that closed itself (the last tab) is done, not an error.
                if sent > 0 && check(target).is_err() {
                    return Ok(sent);
                }
                if !stays(|| is_foreground(window)) {
                    return Err(format!("Nach {sent} Tasten angehalten: Ein anderes Fenster kam nach vorn"));
                }
                let front = foreground();
                if front != window && not_for_a_dialog(combo) && !has_a_field() {
                    if takes_keys(window) != window {
                        return Err(format!("Nach {sent} Tasten angehalten: {}", still_asks(front, target)));
                    }
                    // Only a palette that was clicked last: the keys are for its window.
                    activate(window, &|| foreground() == window)?;
                }
                if other_tab() {
                    return Err(format!("Nach {sent} Tasten angehalten: In {} kam ein anderer Tab nach vorn", target.label));
                }
                send(&combo_events(combo))?;
                pressed();
                sent += 1;
                std::thread::sleep(Duration::from_millis(70));
                settle(window);
            }
        }
        if let Some(text) = text {
            if !stays(|| is_foreground(window)) {
                return Err("Vor dem Tippen angehalten: Ein anderes Fenster kam nach vorn".into());
            }
            if other_tab() {
                return Err(format!("Vor dem Tippen angehalten: In {} ist ein anderer Tab vorn", target.label));
            }
            if !terminal {
                if let Some(last) = combos.last() {
                    std::thread::sleep(Duration::from_millis(150));
                    wait_for_its_dialog(window, last)?;
                    if !stays(|| is_foreground(window)) {
                        return Err("Vor dem Tippen angehalten: Ein anderes Fenster kam nach vorn".into());
                    }
                }
            }
            // A palette without a field takes no text; its window does.
            if foreground() != window && takes_keys(window) == window && !has_a_field() {
                activate(window, &|| foreground() == window)?;
            }
            if !terminal {
                wait_until_it_writes(target.pid);
                // Only now is it certain which field that is.
                if field_in_front().is_some_and(|field| field.secret) {
                    return Err(NO_PASSWORDS.into());
                }
            }
            go_on()?;
            // All of it goes to one place: a dialog that comes up in the middle takes no letter.
            let front = foreground();
            let there = || foreground() == front;
            let dialog = front != window || is_dialog(target.hwnd);
            if dialog && !has_a_field() {
                return Err(format!("Vor dem Tippen angehalten: {}", still_asks(front, target)));
            }
            let typed = |part: &str| -> Vec<INPUT> { part.encode_utf16().flat_map(|unit| [key(0, unit, KEYEVENTF_UNICODE), key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect() };
            if terminal {
                send(&typed(text))?;
            } else if !insert(front, text)? {
                // One after the other: some apps ask for a character only when they get to it, and
                // after a burst every one of them is the last ("rrrrr").
                let text = text.replace("\r\n", "\n");
                let writes = super::is_editor(&target.label) && !dialog;
                for (i, c) in text.chars().enumerate() {
                    go_on()?;
                    if !stays(there) {
                        return Err(format!("Nach {i} Zeichen angehalten: Ein anderes Fenster kam nach vorn"));
                    }
                    if c == '\n' && writes {
                        const VK_RETURN: u16 = 0x0D;
                        send(&[key(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)), key(VK_RETURN, 0, KEYEVENTF_KEYUP)])?;
                        std::thread::sleep(Duration::from_millis(25));
                    } else {
                        send(&typed(c.encode_utf8(&mut [0; 4])))?;
                        std::thread::sleep(Duration::from_millis(8));
                    }
                    pressed();
                }
            }
            // Whatever comes next (reading it back, more keys) comes after the app has taken this in.
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(sent)
    }

    /// Takes back so many characters before the cursor.
    pub fn erase(target: &Target, characters: u32) -> Result<(), String> {
        const VK_BACK: u16 = 0x08;
        let window = check(target)?;
        if out_of_reach(target.hwnd) {
            return Err(ABOVE_NOVA.replace("{}", &target.label));
        }
        bring_to_front(window)?;
        std::thread::sleep(Duration::from_millis(80));
        // What was written is in the window, not in the dialog that came up since.
        if takes_keys(window) != window {
            return Err(still_asks(foreground(), target));
        }
        if foreground() != window && !has_a_field() {
            activate(window, &|| foreground() == window)?;
        }
        let front = foreground();
        let before = crate::control::input::stopped();
        let mut left = characters.min(super::MAX_TEXT as u32 + 2);
        while left > 0 {
            if before { crate::control::input::called_off()? } else { crate::control::input::check()? };
            if !stays(|| foreground() == front) {
                return Err("Beim Löschen angehalten: Ein anderes Fenster kam nach vorn".into());
            }
            let now = left.min(10);
            let events: Vec<INPUT> = (0..now).flat_map(|_| [key(VK_BACK, 0, KEYBD_EVENT_FLAGS(0)), key(VK_BACK, 0, KEYEVENTF_KEYUP)]).collect();
            send(&events)?;
            pressed();
            left -= now;
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(())
    }

    fn automation() -> Result<IUIAutomation, String> {
        // SAFETY: standard COM activation; the caller initialized COM.
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("Windows lässt NOVA gerade nicht in andere Fenster sehen: {e}"))
    }

    fn kind_name(id: i32) -> Option<&'static str> {
        Some(match id {
            50000 | 50031 => "button",
            50002 => "checkbox",
            50003 => "dropdown",
            50004 => "input",
            50005 => "link",
            50007 => "item",
            50011 => "menu",
            50013 => "radio",
            50015 => "slider",
            50019 => "tab",
            50020 => "text",
            50024 => "tree",
            50029 => "cell",
            50030 => "document",
            _ => return None,
        })
    }

    /// What NOVA wants to know of each element, fetched along with it in one go: asked one by one
    /// a big page took seconds, and the user waited.
    fn along(automation: &IUIAutomation) -> windows::core::Result<IUIAutomationCacheRequest> {
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let wanted = automation.CreateCacheRequest()?;
            for property in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_IsOffscreenPropertyId, UIA_NativeWindowHandlePropertyId] {
                wanted.AddProperty(property)?;
            }
            Ok(wanted)
        }
    }

    /// Kind, name (up to `longest`), value and whether it is out of view, of an element fetched with
    /// `along`. None: nothing of interest.
    fn read_along(element: &IUIAutomationElement, longest: usize) -> Option<(String, String, Option<String>, bool)> {
        // SAFETY: COM calls on an interface owned by the caller.
        unsafe {
            let kind = element.CachedControlType().ok().and_then(|id| kind_name(id.0))?;
            let name = element.CachedName().map(|n| n.to_string()).unwrap_or_default();
            let value = element.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|v| v.to_string()).filter(|v| !v.is_empty());
            if name.trim().is_empty() && value.is_none() {
                return None;
            }
            let away = element.CachedIsOffscreen().is_ok_and(|off| off.as_bool());
            Some((kind.to_string(), name.chars().take(longest).collect(), value.map(|v| v.chars().take(300).collect()), away))
        }
    }

    /// Whether it is out of view, then its kind, name, value and the element itself.
    type Found = (bool, (String, String, Option<String>, IUIAutomationElement));

    /// What is of interest in one window, and the windows of their own among it.
    fn look_through(automation: &IUIAutomation, root: HWND) -> windows::core::Result<(Vec<Found>, HashSet<isize>)> {
        let (mut found, mut inside) = (Vec::new(), HashSet::new());
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let all = automation.ElementFromHandle(root)?.FindAllBuildCache(TreeScope_Descendants, &automation.CreateTrueCondition()?, &along(automation)?)?;
            for index in 0..all.Length()?.min(MAX_LOOKED_AT as i32) {
                let Ok(element) = all.GetElement(index) else { continue };
                inside.extend(own_window(&element));
                let Some((kind, name, value, away)) = read_along(&element, 160) else { continue };
                found.push((away, (kind, name, value, element)));
            }
        }
        Ok((found, inside))
    }

    /// The window an element is, if it is one: fetched along with it.
    fn own_window(element: &IUIAutomationElement) -> Option<isize> {
        // SAFETY: a COM call on an interface owned by the caller.
        unsafe { element.CachedNativeWindowHandle() }.ok().map(|own| own.0 as isize).filter(|own| *own != 0)
    }

    /// Every element of interest in the window and its open menus and dialogs: (kind, name, value,
    /// element). More than `most`: what is in view before what isn't. `to_use`: without what a
    /// dialog locks.
    #[allow(clippy::type_complexity)]
    fn elements(target: &Target, most: usize, to_use: bool) -> Result<Vec<(String, String, Option<String>, IUIAutomationElement)>, String> {
        let window = check(target)?;
        let automation = automation()?;
        let fail = |e: windows::core::Error| format!("{} ließ sich nicht lesen: {e}", target.label);
        // Browsers and apps made of web pages only build this once someone has asked.
        static ASKED: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());
        let first = made_of_web(window) && {
            let mut known = ASKED.lock().unwrap_or_else(|e| e.into_inner());
            let first = !known.contains(&target.hwnd);
            if first {
                known.push(target.hwnd);
            }
            first
        };
        let asked = Instant::now();
        loop {
            let locked = to_use && takes_keys(window) != window;
            let (own, inside) = if locked { Default::default() } else { look_through(&automation, window).map_err(fail)? };
            // An open menu or dialog is a window of its own, which some programs' trees hold as well.
            let above = popups(window, target.pid).into_iter().filter(|popup| !inside.contains(&(popup.0 as isize)));
            let mut found: Vec<Found> = above.filter_map(|popup| look_through(&automation, popup).ok()).flat_map(|(found, _)| found).collect();
            found.extend(own);
            let page = found.iter().position(|(_, (kind, ..))| kind == "document");
            if first && page.is_none_or(|at| found.len() - at < 4) && asked.elapsed() < Duration::from_millis(1500) {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            if found.len() > most {
                let seen = found.iter().filter(|(away, _)| !away).count();
                let mut room = most.saturating_sub(seen);
                found.retain(|(away, _)| {
                    let stays = !away || room > 0;
                    if *away && stays {
                        room -= 1;
                    }
                    stays
                });
                found.truncate(most);
            }
            // Only the frame can be read there.
            if found.len() < 8 && out_of_reach(target.hwnd) {
                return Err(ABOVE_NOVA.replace("{}", &target.label));
            }
            return Ok(found.into_iter().map(|(_, element)| element).collect());
        }
    }

    /// A browser, or an app that is a web page inside: Discord, Spotify, Teams, WhatsApp.
    fn made_of_web(window: HWND) -> bool {
        unsafe extern "system" fn look(child: HWND, found: LPARAM) -> BOOL {
            if web_class(&class_of(child)) {
                // SAFETY: `found` is the bool below, alive for the whole EnumChildWindows call.
                unsafe { *(found.0 as *mut bool) = true };
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut found = web_class(&class_of(window));
        if !found {
            // SAFETY: the callback only writes into `found`, which outlives the call.
            let _ = unsafe { EnumChildWindows(Some(window), Some(look), LPARAM(&raw mut found as isize)) };
        }
        found
    }

    fn web_class(class: &str) -> bool {
        class.starts_with("Chrome_") || class.starts_with("Mozilla")
    }

    fn class_of(window: HWND) -> String {
        let mut class = [0u16; 128];
        // SAFETY: a plain query; a window that has gone away has no class.
        let length = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
        String::from_utf16_lossy(&class[..length])
    }

    /// One control a person sees in a window: what it is, where it is, and how to work it
    /// without the mouse. (`elements` asks each one by itself; these come all at once.)
    #[derive(Clone)]
    pub struct Control {
        /// As in `kind_name`; empty for frames, pictures and the like.
        pub kind: &'static str,
        pub name: String,
        /// The program's own name for it, the same in every language.
        pub id: String,
        /// Left, top, width, height in screen pixels. All of it: a browser also counts what is
        /// scrolled out of its page.
        pub rect: (i32, i32, i32, i32),
        /// The window it was found in: the program's, or that of an open menu.
        pub window: isize,
        element: IUIAutomationElement,
    }

    /// A press that takes long has arrived all the same: many programs only answer once the dialog
    /// it opened is closed again. Taken for a failure, it would be pressed a second time.
    fn given(pressed: windows::core::Result<()>) -> windows::core::Result<()> {
        touched();
        pressed.or_else(|problem| if problem.code().0 as u32 == UIA_E_TIMEOUT { Ok(()) } else { Err(problem) })
    }

    /// Presses a button, chooses a tab or an entry, flips a switch, opens a list or closes it again:
    /// whatever the element takes. False: it takes nothing.
    fn press(element: &IUIAutomationElement) -> windows::core::Result<bool> {
        // SAFETY: COM calls on interfaces owned by the caller.
        unsafe {
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                return given(pattern.Invoke()).map(|()| true);
            }
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                return given(pattern.Select()).map(|()| true);
            }
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                return given(pattern.Toggle()).map(|()| true);
            }
            // Buttons with a menu, on web pages too, take nothing but this.
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                let open = pattern.CurrentExpandCollapseState().is_ok_and(|state| state == ExpandCollapseState_Expanded);
                if given(if open { pattern.Collapse() } else { pattern.Expand() }).is_ok() {
                    return Ok(true);
                }
            }
            // The older way in, which some programs only know. Text and frames have nothing to do there.
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) {
                if pattern.CurrentDefaultAction().is_ok_and(|action| !action.is_empty()) {
                    return given(pattern.DoDefaultAction()).map(|()| true);
                }
            }
        }
        Ok(false)
    }

    /// Greyed out: it takes neither a press nor text, and a click there does nothing.
    fn is_off(element: &IUIAutomationElement) -> bool {
        // SAFETY: a COM call on an interface owned by the caller.
        unsafe { element.CurrentIsEnabled() }.is_ok_and(|on| !on.as_bool())
    }

    /// Puts text into a field. Never a password.
    fn fill_in(element: &IUIAutomationElement, name: &str, text: &str) -> Result<(), String> {
        // SAFETY: COM calls on interfaces owned by the caller.
        unsafe {
            if element.CurrentIsPassword().is_ok_and(|secret| secret.as_bool()) {
                return Err(NO_PASSWORDS.into());
            }
            let pattern = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| format!("In „{name}“ lässt sich nichts eintragen"))?;
            given(pattern.SetValue(&BSTR::from(text))).map_err(|e| format!("„{name}“ ließ sich nicht ausfüllen: {e}"))
        }
    }

    /// For the AI: a field that takes nothing from outside takes keys all the same.
    fn or_type_it(problem: String) -> String {
        if problem.ends_with("eintragen") { format!("{problem}. Vielleicht geht es mit send_input.") } else { problem }
    }

    // SAFETY: UI Automation's elements are bound to no thread. NOVA makes and uses them on threads of
    // the multithreaded apartment only (NOVA Live's hands and what watches its numbers).
    unsafe impl Send for Control {}

    impl Control {
        /// Its name and where it is by now, and whether that is out of view. None: it is gone.
        pub fn now(&self) -> Option<(String, (i32, i32, i32, i32), bool)> {
            // SAFETY: COM calls on an interface owned here.
            unsafe {
                let rect = self.element.CurrentBoundingRectangle().ok()?;
                let name = self.element.CurrentName().map(|n| n.to_string().chars().take(160).collect()).unwrap_or_default();
                let away = self.element.CurrentIsOffscreen().is_ok_and(|off| off.as_bool());
                (rect.right > rect.left && rect.bottom > rect.top).then_some((name, (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top), away))
            }
        }

        /// Has the program scroll it into view, if it can.
        pub fn come_into_view(&self) -> bool {
            // SAFETY: COM calls on interfaces owned here.
            unsafe { self.element.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId).is_ok_and(|pattern| pattern.ScrollIntoView().is_ok()) }
        }

        /// Whether a click at that point of the screen hits it: not something on top of it, and no
        /// other button inside it.
        pub fn is_at(&self, x: i32, y: i32) -> bool {
            let Ok(automation) = patient(Duration::from_millis(400)) else { return false };
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                let Ok(up) = automation.RawViewWalker() else { return false };
                // Browsers answer from memory first and look up what really lies there meanwhile.
                let browser = self.element.CurrentFrameworkId().is_ok_and(|by| by.to_string() == "Chrome");
                if browser {
                    let _ = automation.ElementFromPoint(POINT { x, y });
                }
                for _ in 0..if browser { 4 } else { 1 } {
                    if browser {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    let mut there = automation.ElementFromPoint(POINT { x, y }).ok();
                    for _ in 0..10 {
                        let Some(element) = there else { break };
                        if automation.CompareElements(&element, &self.element).is_ok_and(|same| same.as_bool()) {
                            return true;
                        }
                        let kind = element.CurrentControlType().ok().and_then(|id| kind_name(id.0)).unwrap_or_default();
                        // The cells of a row belong to it.
                        if super::can_be_clicked(kind) && !matches!(kind, "cell" | "input") {
                            break;
                        }
                        there = up.GetParentElement(&element).ok();
                    }
                }
            }
            false
        }

        /// Presses it, whatever kind it is.
        pub fn press(&self) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht drücken: {e}", self.name);
            press(&self.element).map_err(fail)?.then_some(()).ok_or_else(|| format!("„{}“ lässt sich von außen nicht drücken", self.name))
        }

        /// A tool or an option: chosen afterwards, whatever it was before.
        pub fn switch_on(&self) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht wählen: {e}", self.name);
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                    return if pattern.CurrentToggleState().is_ok_and(|state| state == ToggleState_On) { Ok(()) } else { given(pattern.Toggle()).map_err(fail) };
                }
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                    return if pattern.CurrentIsSelected().is_ok_and(|on| on.as_bool()) { Ok(()) } else { given(pattern.Select()).map_err(fail) };
                }
            }
            self.press()
        }

        /// Where it is by now: `rect` is from when it was looked up. None: it is gone.
        pub fn place(&self) -> Option<(i32, i32, i32, i32)> {
            // SAFETY: a COM call on an interface owned here.
            let rect = unsafe { self.element.CurrentBoundingRectangle() }.ok()?;
            Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
        }

        /// Moves a slider, as far as it goes.
        pub fn set(&self, value: f64) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht verstellen: {e}", self.name);
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                let pattern = self.element.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId).map_err(fail)?;
                let (low, high) = (pattern.CurrentMinimum().map_err(fail)?, pattern.CurrentMaximum().map_err(fail)?);
                given(pattern.SetValue(value.clamp(low, high.max(low)))).map_err(fail)
            }
        }
    }

    /// UI Automation that doesn't wait forever for an app that hangs.
    fn patient(patience: Duration) -> Result<IUIAutomation, String> {
        // SAFETY: standard COM activation; the caller initialized COM.
        let automation: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("Windows lässt NOVA gerade nicht in andere Fenster sehen: {e}"))?;
        if let Ok(newer) = automation.cast::<IUIAutomation2>() {
            // SAFETY: two plain settings of this object.
            unsafe {
                let _ = newer.SetConnectionTimeout(patience.as_millis() as u32);
                let _ = newer.SetTransactionTimeout(patience.as_millis() as u32);
            }
        }
        Ok(automation)
    }

    /// What the program shows above that window: an open menu, list or dialog is a window of its own.
    fn popups(window: HWND, pid: u32) -> Vec<HWND> {
        let mut found = Vec::new();
        // SAFETY: plain queries; a window that goes away meanwhile ends the walk.
        unsafe {
            let app = app_inside_frame(window, pid);
            let mut next = GetTopWindow(None).ok();
            for _ in 0..400 {
                let Some(above) = next.filter(|above| *above != window && !above.0.is_null()) else { break };
                let (mut owner, mut rect) = (0u32, windows::Win32::Foundation::RECT::default());
                GetWindowThreadProcessId(above, Some(&mut owner));
                let seen = || IsWindowVisible(above).as_bool() && !IsIconic(above).as_bool() && !cloaked(above);
                if (owner == pid || owner == app || belongs(above, window)) && GetWindowRect(above, &mut rect).is_ok() && rect.right - rect.left > 20 && rect.bottom - rect.top > 12 && seen() && !of_another(above, window) {
                    found.push(above);
                }
                next = GetWindow(above, GW_HWNDNEXT).ok();
            }
        }
        found.truncate(6);
        found
    }

    #[cfg(test)]
    pub(super) fn popups_of(target: &Target) -> Vec<isize> {
        popups(handle(target.hwnd), target.pid).into_iter().map(|popup| popup.0 as isize).collect()
    }

    /// Not a menu or dialog of this window: the same program's next window, a dialog or menu of
    /// that one, the taskbar (Explorer's own), a tooltip.
    fn of_another(above: HWND, window: HWND) -> bool {
        const NEVER: &[&str] = &["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW", "tooltips_class32", "SysShadow"];
        if NEVER.contains(&class_of(above).as_str()) {
            return true;
        }
        !belongs(above, window) && (stands_alone(above) || stands_alone(main_of(above)))
    }

    fn cloaked(window: HWND) -> bool {
        let mut hidden = 0u32;
        // SAFETY: the buffer matches the size passed.
        unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4).is_ok() && hidden != 0 }
    }

    /// Everything on view in the window and its open menus, in one go and in the order the
    /// program has it.
    pub fn controls(target: &Target, patience: Duration) -> Result<Vec<Control>, String> {
        let window = check(target)?;
        let automation = patient(patience)?;
        let fail = |e: windows::core::Error| format!("{} ließ sich nicht lesen: {e}", target.label);
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let wanted = automation.CreateCacheRequest().map_err(fail)?;
            for property in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_NativeWindowHandlePropertyId] {
                wanted.AddProperty(property).map_err(fail)?;
            }
            let on_view = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &windows::Win32::System::Variant::VARIANT::from(false)).map_err(fail)?;
            let mut found = Vec::new();
            let mut inside = HashSet::new();
            let look = |root: HWND, inside: &mut HashSet<isize>| -> windows::core::Result<Vec<Control>> {
                let all = automation.ElementFromHandle(root)?.FindAllBuildCache(TreeScope_Descendants, &on_view, &wanted)?;
                let mut found = Vec::new();
                for index in 0..all.Length()?.min(MOST_CONTROLS) {
                    let Ok(element) = all.GetElement(index) else { continue };
                    inside.extend(own_window(&element));
                    if element.CachedIsEnabled().is_ok_and(|on| !on.as_bool()) {
                        continue;
                    }
                    let Ok(rect) = element.CachedBoundingRectangle() else { continue };
                    found.push(Control {
                        kind: element.CachedControlType().ok().and_then(|id| kind_name(id.0)).unwrap_or_default(),
                        name: element.CachedName().map(|n| n.to_string().chars().take(160).collect()).unwrap_or_default(),
                        id: element.CachedAutomationId().map(|n| n.to_string()).unwrap_or_default(),
                        rect: (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top),
                        window: root.0 as isize,
                        element,
                    });
                }
                Ok(found)
            };
            // Behind a dialog that has to be answered first nothing can be clicked.
            let locked = takes_keys(window) != window;
            let own = if locked { Vec::new() } else { look(window, &mut inside).map_err(fail)? };
            // Some programs' trees hold their open menus and dialogs as well.
            for popup in popups(window, target.pid) {
                if !inside.contains(&(popup.0 as isize)) {
                    found.extend(look(popup, &mut HashSet::new()).unwrap_or_default());
                }
            }
            found.extend(own);
            Ok(found)
        }
    }

    /// What a click at a point of the screen would hit: the button, not the picture on it.
    pub fn control_at(x: i32, y: i32, patience: Duration) -> Option<Control> {
        let automation = patient(patience).ok()?;
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let mut element = automation.ElementFromPoint(POINT { x, y }).ok()?;
            let up = automation.ControlViewWalker().ok()?;
            for _ in 0..5 {
                let kind = element.CurrentControlType().ok().and_then(|id| kind_name(id.0)).unwrap_or_default();
                if super::can_be_clicked(kind) {
                    let rect = element.CurrentBoundingRectangle().ok()?;
                    let name = element.CurrentName().map(|n| n.to_string().chars().take(160).collect()).unwrap_or_default();
                    return Some(Control { kind, name, id: String::new(), rect: (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top), window: 0, element });
                }
                element = up.GetParentElement(&element).ok()?;
            }
            None
        }
    }

    pub fn read_window(target: &Target) -> Result<Vec<(String, String, Option<String>)>, String> {
        let window = check(target)?;
        let mut found = elements(target, MAX_ELEMENTS, false);
        // SAFETY: a plain query.
        if found.as_ref().map_or(0, Vec::len) < 5 && unsafe { IsIconic(window) }.as_bool() {
            come_up(window);
            found = elements(target, MAX_ELEMENTS, false);
        }
        Ok(found?.into_iter().map(|(kind, name, value, _)| (kind, name, value)).collect())
    }

    /// The web page a browser window shows: the biggest document in it. Browsers
    /// also draw their sidebars and menus as documents.
    fn page_root(automation: &IUIAutomation, window: HWND) -> windows::core::Result<Option<IUIAutomationElement>> {
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let root = automation.ElementFromHandle(window)?;
            let documents = root.FindAll(TreeScope_Descendants, &automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(50030i32))?)?;
            let mut best: Option<(i64, IUIAutomationElement)> = None;
            for index in 0..documents.Length()? {
                let Ok(document) = documents.GetElement(index) else { continue };
                let Ok(area) = document.CurrentBoundingRectangle() else { continue };
                let size = (area.right - area.left) as i64 * (area.bottom - area.top) as i64;
                if best.as_ref().is_none_or(|(known, _)| size > *known) {
                    best = Some((size, document));
                }
            }
            Ok(best.map(|(_, document)| document))
        }
    }

    #[allow(clippy::type_complexity)]
    fn page_found(target: &Target) -> Result<Vec<(String, String, Option<String>, IUIAutomationElement)>, String> {
        let window = check(target)?;
        let automation = automation()?;
        let fail = |e: windows::core::Error| format!("{} ließ sich nicht lesen: {e}", target.label);
        // Browsers only build this for others once someone has asked.
        let asked = Instant::now();
        let document = loop {
            if let Some(document) = page_root(&automation, window).map_err(fail)? {
                break document;
            }
            if asked.elapsed() > Duration::from_secs(5) {
                return Err("Der Browser zeigt keine Seite, die NOVA lesen kann. Was dort zu sehen ist, zeigt look_at_screen.".into());
            }
            std::thread::sleep(Duration::from_millis(120));
        };
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let all = document.FindAllBuildCache(TreeScope_Descendants, &automation.CreateTrueCondition().map_err(fail)?, &along(&automation).map_err(fail)?).map_err(fail)?;
            let mut found = Vec::new();
            let title = document.CurrentName().map(|n| n.to_string()).unwrap_or_default();
            let address = document.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok().and_then(|p| p.CurrentValue().ok()).map(|v| v.to_string());
            found.push(("document".to_string(), title, address, document.clone()));
            for index in 0..all.Length().map_err(fail)? {
                let Ok(element) = all.GetElement(index) else { continue };
                let Some((kind, name, value, _)) = read_along(&element, 300) else { continue };
                found.push((kind, name, value, element));
                if found.len() >= MAX_PAGE_ELEMENTS {
                    break;
                }
            }
            Ok(found)
        }
    }

    /// What the page shows, once it has stopped changing.
    pub fn page_elements(target: &Target) -> Result<Vec<(String, String, Option<String>)>, String> {
        let read = || -> Result<Vec<(String, String, Option<String>)>, String> { Ok(page_found(target)?.into_iter().map(|(kind, name, value, _)| (kind, name, value)).collect()) };
        let started = Instant::now();
        let mut last = read()?;
        while started.elapsed() < Duration::from_secs(6) {
            std::thread::sleep(Duration::from_millis(600));
            let now = read()?;
            let settled = now.len() == last.len() && now.len() > 1;
            last = now;
            if settled {
                break;
            }
        }
        Ok(last)
    }

    /// Clicks a link or button on the page, or fills a field and optionally sends it with Enter.
    pub fn use_page_element(target: &Target, name: &str, kind: Option<&str>, nth: usize, text: Option<&str>, submit: bool) -> Result<String, String> {
        let asked = Instant::now();
        let (kind_found, name_found, element) = loop {
            let found = page_found(target)?;
            let names = found.iter().enumerate().filter(|(_, (k, ..))| k != "document" && kind.is_none_or(|kind| kind == k)).map(|(i, (_, name, ..))| (i, name.as_str()));
            if let Some(at) = super::closest_name(names, name, nth) {
                break (found[at].0.clone(), found[at].1.clone(), found[at].3.clone());
            }
            // The page may still be building it.
            if asked.elapsed() > Duration::from_millis(1200) {
                return Err(format!("Auf der Seite gibt es kein „{name}“. Was da ist, zeigt browser_read."));
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        if let Some(why) = super::refused_on_page(&name_found, text.is_some()) {
            return Err(why);
        }
        if is_off(&element) {
            return Err(format!("„{name_found}“ {}", super::GREYED_OUT));
        }
        if text.is_none() {
            super::by_its_whole_name(name, &kind_found, &name_found)?;
        }
        if let Some(text) = text {
            fill_in(&element, &name_found, text).map_err(or_type_it)?;
            if submit {
                bring_to_front(check(target)?)?;
                give_the_keyboard(&element, &name_found)?;
                send_input(target, &[super::parse_combo("enter")?], 1, None)?;
                return Ok(format!("„{name_found}“ ausgefüllt und abgeschickt"));
            }
            return Ok(format!("„{name_found}“ ausgefüllt"));
        }
        if !press(&element).map_err(|e| format!("„{name_found}“ ließ sich nicht drücken: {e}"))? {
            return Err(format!("„{name_found}“ lässt sich von außen nicht drücken. Klick es mit mouse (element und window) an."));
        }
        Ok(format!("„{name_found}“ gedrückt"))
    }

    /// The page's search field, found once and filled again and again while
    /// NOVA Live types along. Only a field named like a search: a login form's
    /// first field is never one.
    pub struct SearchField {
        element: IUIAutomationElement,
        pub name: String,
    }

    /// Only the fields are fetched, not the whole page: this runs while the user still speaks.
    pub fn search_field(target: &Target) -> Result<SearchField, String> {
        const NONE: &str = "Auf der Seite gibt es kein Suchfeld.";
        let window = check(target)?;
        let automation = patient(Duration::from_millis(2500))?;
        let fail = |e: windows::core::Error| format!("{} ließ sich nicht lesen: {e}", target.label);
        let is_browser = super::BROWSERS.iter().any(|name| target.label.ends_with(&format!("({name})")));
        let asked = Instant::now();
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let variant = |id: i32| windows::Win32::System::Variant::VARIANT::from(id);
            let field = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &variant(50004)).map_err(fail)?;
            let list = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &variant(50003)).map_err(fail)?;
            let fields = automation.CreateOrCondition(&field, &list).map_err(fail)?;
            let link = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &variant(50005)).map_err(fail)?;
            let wanted = automation.CreateCacheRequest().map_err(fail)?;
            for property in [UIA_NamePropertyId, UIA_IsPasswordPropertyId, UIA_IsOffscreenPropertyId, UIA_IsEnabledPropertyId] {
                wanted.AddProperty(property).map_err(fail)?;
            }
            loop {
                // In a browser only the page itself: its address bar is a "Suchleiste" too.
                let root = if is_browser { page_root(&automation, window).ok().flatten() } else { automation.ElementFromHandle(window).ok() };
                let mut best: Option<(bool, SearchField)> = None;
                if let Some(all) = root.as_ref().and_then(|root| root.FindAllBuildCache(TreeScope_Descendants, &fields, &wanted).ok()) {
                    for index in 0..all.Length().unwrap_or(0).min(300) {
                        let Ok(element) = all.GetElement(index) else { continue };
                        let name = element.CachedName().map(|n| n.to_string()).unwrap_or_default();
                        let secret = element.CachedIsPassword().is_ok_and(|secret| secret.as_bool());
                        let off = element.CachedIsEnabled().is_ok_and(|on| !on.as_bool());
                        if secret || off || !super::names_a_search(&name) || super::refused_on_page(&name, true).is_some() {
                            continue;
                        }
                        // One in view before one that is folded away.
                        let away = element.CachedIsOffscreen().is_ok_and(|off| off.as_bool());
                        if best.as_ref().is_none_or(|(known, _)| *known && !away) {
                            best = Some((away, SearchField { element, name }));
                        }
                    }
                }
                if let Some((_, found)) = best {
                    return Ok(found);
                }
                // One that NOVA opened a moment ago may still be putting itself together.
                let page_is_there = || is_browser && !crate::shell::opened_within(Duration::from_secs(6)) && root.as_ref().is_some_and(|root| root.FindFirst(TreeScope_Descendants, &link).is_ok());
                if super::has_no_search(asked.elapsed(), is_browser, page_is_there) {
                    return Err(NONE.into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }

    impl SearchField {
        /// Writes the words into the field; `submit` sends them with Enter.
        pub fn fill(&self, target: &Target, text: &str, submit: bool) -> Result<(), String> {
            let window = check(target)?;
            fill_in(&self.element, &self.name, text)?;
            if submit {
                // Coming to the front, a window gives the keyboard to whatever had it before.
                bring_to_front(window)?;
                give_the_keyboard(&self.element, &self.name)?;
                send_input(target, &[super::parse_combo("enter")?], 1, None)?;
            }
            Ok(())
        }
    }

    /// Puts the keyboard into a field before Enter is pressed for it. Programs take a moment for
    /// that and some don't do it at all: Enter would then send the message that is half written
    /// somewhere else.
    fn give_the_keyboard(field: &IUIAutomationElement, name: &str) -> Result<(), String> {
        // SAFETY: a COM call on an interface owned by the caller.
        let _ = unsafe { field.SetFocus() };
        touched();
        let until = Instant::now() + Duration::from_millis(400);
        while !has_the_keyboard(field) {
            if Instant::now() > until {
                return Err(format!("„{name}“ nimmt gerade keine Tasten an."));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// It, or something in it: some programs have the real field inside the one they name.
    fn has_the_keyboard(field: &IUIAutomationElement) -> bool {
        // SAFETY: COM calls on interfaces owned by the caller or here.
        unsafe {
            if field.CurrentHasKeyboardFocus().is_ok_and(|has| has.as_bool()) {
                return true;
            }
            let on = patient(Duration::from_millis(300)).ok().and_then(|automation| automation.GetFocusedElement().ok()).and_then(|on| on.CurrentBoundingRectangle().ok());
            let (Some(on), Ok(field)) = (on, field.CurrentBoundingRectangle()) else { return false };
            on.right > on.left && on.left >= field.left - 2 && on.right <= field.right + 2 && on.top >= field.top - 2 && on.bottom <= field.bottom + 2
        }
    }

    /// Scrolls the page without touching the mouse: through the page's own scroll control.
    pub fn scroll_page(target: &Target, how: PageScroll) -> Result<(), String> {
        let window = check(target)?;
        let automation = patient(Duration::from_millis(2000))?;
        // Browsers only build the page for others once someone has asked (as in page_found).
        let asked = Instant::now();
        let document = loop {
            if let Some(document) = page_root(&automation, window).ok().flatten() {
                break document;
            }
            if asked.elapsed() > Duration::from_millis(900) {
                return Err("Der Browser zeigt keine Seite, die NOVA scrollen kann.".into());
            }
            std::thread::sleep(Duration::from_millis(60));
        };
        let fail = |e: windows::core::Error| format!("Die Seite ließ sich nicht scrollen: {e}");
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let pattern = document.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId).map_err(|_| "Die Seite lässt sich von außen nicht scrollen.".to_string())?;
            if how != PageScroll::Ask && !pattern.CurrentVerticallyScrollable().map_err(fail)?.as_bool() {
                // A page that scrolls in a part of itself (mail, chats, maps).
                return Err("Diese Seite hat nichts zu scrollen.".into());
            }
            match how {
                PageScroll::Ask => Ok(()),
                PageScroll::Bottom => pattern.SetScrollPercent(UIA_ScrollPatternNoScroll, 100.0),
                PageScroll::Top => pattern.SetScrollPercent(UIA_ScrollPatternNoScroll, 0.0),
                PageScroll::By(90) => pattern.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
                PageScroll::By(-90) => pattern.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
                PageScroll::By(part) => {
                    // The view is `size` percent of the page; the rest is what can be scrolled.
                    let size = pattern.CurrentVerticalViewSize().map_err(fail)?.clamp(0.01, 100.0);
                    let step = f64::from(part) * size / (100.0 - size).max(0.01);
                    let now = pattern.CurrentVerticalScrollPercent().map_err(fail)?;
                    pattern.SetScrollPercent(UIA_ScrollPatternNoScroll, (now + step).clamp(0.0, 100.0))
                }
            }
            .map_err(fail)
        }
    }

    /// The same for Windows' own kind of text field, as in every "Speichern unter": that one can be
    /// asked at once, whatever its program is doing.
    fn plain_field() -> Option<Focused> {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        // SAFETY: queries into a struct of the right size; 0 is the thread in front.
        unsafe { GetGUIThreadInfo(0, &mut info) }.ok()?;
        if info.hwndFocus.is_invalid() || !class_of(info.hwndFocus).eq_ignore_ascii_case("edit") {
            return None;
        }
        // SAFETY: a plain query.
        let style = unsafe { GetWindowLongPtrW(info.hwndFocus, GWL_STYLE) } as u32;
        Some(Focused { writes: style & ES_READONLY as u32 == 0, secret: style & ES_PASSWORD as u32 != 0, pressed: false, name: String::new() })
    }

    /// The text in front of the cursor of such a field.
    fn plain_text(most: usize) -> Option<String> {
        const EM_GETSEL: u32 = 0x00B0;
        const WM_GETTEXT: u32 = 0x000D;
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        // SAFETY: queries into buffers of the right size, which outlive the calls; Windows itself
        // copies the text over from the other program.
        unsafe {
            GetGUIThreadInfo(0, &mut info).ok()?;
            let ask = |message, w, l| {
                let mut copied = 0;
                (SendMessageTimeoutW(info.hwndFocus, message, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 500, Some(&mut copied)).0 != 0).then_some(copied)
            };
            // Where it begins and ends, in 16 bits each; in a longer text there is no answer.
            let from = ask(EM_GETSEL, 0, 0).map(|both| both as u32).filter(|both| *both != u32::MAX)? as usize & 0xFFFF;
            let mut text = vec![0u16; from + 1];
            let copied = ask(WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)?.min(from);
            Some(String::from_utf16_lossy(&text[copied.saturating_sub(most)..copied]))
        }
    }

    /// What has the keyboard: whether text can be written there, and whether it is a password.
    pub fn focused(patience: Duration) -> Option<Focused> {
        if let Some(field) = plain_field() {
            return Some(field);
        }
        let automation = patient(patience).ok()?;
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let element = automation.GetFocusedElement().ok()?;
            let kind = element.CurrentControlType().ok().and_then(|id| kind_name(id.0)).unwrap_or_default();
            let name = element.CurrentName().map(|n| n.to_string().chars().take(80).collect::<String>()).unwrap_or_default();
            let secret = element.CurrentIsPassword().is_ok_and(|secret| secret.as_bool());
            let pattern = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok();
            let locked = pattern.as_ref().and_then(|p| p.CurrentIsReadOnly().ok()).map(|on| on.as_bool());
            // Chat fields of web apps are "groups" or "documents" with a value that can be changed;
            // a page that is only read is a document whose value (its address) can't.
            // Word's page and other editors say it with their text instead, where the cursor is.
            let locked = locked.or_else(|| {
                let text = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok().filter(|_| matches!(kind, "document" | ""))?;
                let place = text.GetSelection().and_then(|all| all.GetElement(0)).or_else(|_| text.DocumentRange()).ok()?;
                bool::try_from(&place.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok()?).ok()
            });
            let writes = match kind {
                "input" => locked != Some(true),
                "dropdown" | "document" | "" => locked == Some(false),
                _ => false,
            };
            Some(Focused { writes, secret, pressed: matches!(kind, "button" | "link" | "menu"), name })
        }
    }

    /// The text right in front of the cursor, so many characters at most; less where the text begins.
    /// None: the app doesn't tell, or it is a password.
    pub fn before_cursor(most: usize, patience: Duration) -> Option<String> {
        let mut seen = seen_before_cursor(most, patience)?;
        // In the middle of what is being taken back stands half a sentence: only what stays counts.
        for _ in 0..10 {
            if !just_pressed() {
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
            let now = seen_before_cursor(most, patience)?;
            if now == seen {
                break;
            }
            seen = now;
        }
        Some(seen)
    }

    fn seen_before_cursor(most: usize, patience: Duration) -> Option<String> {
        use windows::Win32::UI::Accessibility::{TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character};
        if let Some(field) = plain_field() {
            return if field.secret { None } else { plain_text(most) };
        }
        let automation = patient(patience).ok()?;
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let element = automation.GetFocusedElement().ok()?;
            if element.CurrentIsPassword().is_ok_and(|secret| secret.as_bool()) {
                return None;
            }
            let selected = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?.GetSelection().ok()?;
            if selected.Length().ok()? < 1 {
                return None;
            }
            // What is selected goes when something is typed, so only what stands before it counts.
            let range = selected.GetElement(0).ok()?;
            range.MoveEndpointByRange(TextPatternRangeEndpoint_End, &range.Clone().ok()?, TextPatternRangeEndpoint_Start).ok()?;
            let moved = range.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -(most as i32)).ok()?;
            let text = range.GetText(most as i32 * 2).ok()?.to_string();
            // Something is there, but not as text.
            (moved == 0 || !text.is_empty()).then_some(text)
        }
    }

    /// The left or right half of the display the window is on, without the taskbar: x, y, width,
    /// height. Windows draws an unseen border around a window; it goes over the edge.
    pub fn half_of_screen(target: &Target, right: bool) -> Option<(i32, i32, i32, i32)> {
        use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;
        let window = main_of(check(target).ok()?);
        // Before it is made smaller: some programs come back on another display than they were on.
        let (_, area) = display_of(window)?;
        // SAFETY: plain queries into structs of the right size; ShowWindow on a checked handle.
        unsafe {
            if IsZoomed(window).as_bool() || IsIconic(window).as_bool() {
                show(window, SW_RESTORE);
                std::thread::sleep(Duration::from_millis(60));
            }
            let half = (area.right - area.left) / 2;
            let (mut outer, mut seen) = (RECT::default(), RECT::default());
            let border = if GetWindowRect(window, &mut outer).is_ok() && DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32).is_ok() {
                ((seen.left - outer.left).clamp(0, 20), (outer.right - seen.right).clamp(0, 20), (outer.bottom - seen.bottom).clamp(0, 20))
            } else {
                (0, 0, 0)
            };
            let x = if right { area.left + half } else { area.left };
            Some((x - border.0, area.top, half + border.0 + border.1, area.bottom - area.top + border.2))
        }
    }

    /// How large the display that window is on shows things: 1.5 at 150 %.
    pub fn scaling_of(window: isize) -> f64 {
        #[link(name = "shcore", kind = "raw-dylib")]
        unsafe extern "system" {
            fn GetDpiForMonitor(monitor: *mut core::ffi::c_void, kind: i32, x: *mut u32, y: *mut u32) -> i32;
        }
        let (mut x, mut y) = (0u32, 0u32);
        // SAFETY: a plain query with valid out pointers; 0 asks for the scaling the user has set.
        let asked = unsafe { GetDpiForMonitor(MonitorFromWindow(handle(window), MONITOR_DEFAULTTONEAREST).0, 0, &mut x, &mut y) };
        if asked == 0 && x > 0 { (f64::from(x) / 96.0).clamp(1.0, 5.0) } else { 1.0 }
    }

    /// The window fills its display to the edges, as in a full screen. A maximized one can as well
    /// where no taskbar is shown (NOVA's dock is there instead); it keeps its frame, though.
    pub fn fills_display(window: isize) -> bool {
        let window = handle(window);
        // SAFETY: plain queries; a window that has gone away has no style.
        let maximized = unsafe { IsZoomed(window).as_bool() && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 };
        !maximized && display_of(window).zip(rect_of(window)).is_some_and(|((all, _), (left, top, width, height))| [left - all.left, top - all.top, left + width - all.right, top + height - all.bottom].iter().all(|off| off.abs() <= 2))
    }

    /// Whether Windows brings that window up like a program's: not an overlay (a graphics driver's,
    /// a recorder's), which lies above everything and takes neither clicks nor keys. And whether
    /// it always stays on top, like a small video.
    pub fn comes_up(window: isize) -> (bool, bool) {
        // SAFETY: a plain query; a window that has gone away has no styles.
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(handle(window), GWL_EXSTYLE) } as u32);
        (style.contains(WS_EX_APPWINDOW) || !(style.contains(WS_EX_NOACTIVATE) || style.contains(WS_EX_TRANSPARENT)), style.contains(WS_EX_TOPMOST))
    }

    /// Whether that window of File Explorer or the editor has tabs, as since Windows 11. Explorer's
    /// are in its title bar; the "ShellTabWindowClass" below it is there in Windows 10 as well,
    /// where Ctrl+W closes the whole window.
    pub fn has_tabs(window: isize) -> bool {
        [w!("TITLE_BAR_SCAFFOLDING_WINDOW_CLASS"), w!("NotepadTextBox")].into_iter().any(|class| {
            // SAFETY: a plain query with a constant class name.
            unsafe { FindWindowExW(Some(handle(window)), None, class, PCWSTR::null()) }.is_ok_and(|child| !child.is_invalid())
        })
    }

    /// NOVA's own main window, if the user has that in front.
    pub fn own_in_front() -> Option<Target> {
        let window = foreground();
        let mut pid = 0u32;
        // SAFETY: plain queries; without a window in front they just fail.
        let seen = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) != 0 && IsWindowVisible(window).as_bool() };
        (seen && pid == std::process::id() && window_title(window) == super::OWN_TITLE).then(|| Target { hwnd: window.0 as isize, pid, label: format!("{} (nova)", super::OWN_TITLE) })
    }

    /// Shows a minimized window without taking the focus (`visible`), or minimizes
    /// it again, also without. Apps often ignore clicks from outside while minimized.
    pub fn show_quietly(target: &Target, visible: bool) -> Result<(), String> {
        let window = check(target)?;
        // These two never activate it.
        show(window, if visible { SW_SHOWNOACTIVATE } else { SW_SHOWMINNOACTIVE });
        Ok(())
    }

    /// Presses (or with `text`, fills) the element `pick` chooses from the window's
    /// elements, without bringing the window to the front. None if it chooses none.
    #[allow(clippy::type_complexity)]
    pub fn act_on(target: &Target, pick: &dyn Fn(&[(String, String, Option<String>)]) -> Option<usize>, text: Option<&str>) -> Result<Option<String>, String> {
        let found = elements(target, MAX_LOOKED_AT, true)?;
        let listed: Vec<(String, String, Option<String>)> = found.iter().map(|(kind, name, value, _)| (kind.clone(), name.clone(), value.clone())).collect();
        let Some((_, name, _, element)) = pick(&listed).and_then(|index| found.get(index)) else { return Ok(None) };
        if let Some(text) = text {
            fill_in(element, name, text)?;
        } else if !press(element).map_err(|e| format!("„{name}“ ließ sich nicht drücken: {e}"))? {
            return Err(format!("„{name}“ lässt sich von außen nicht drücken"));
        }
        Ok(Some(name.clone()))
    }

    /// Where an element is on screen (1.13: pointing at it, clicking it with the mouse):
    /// (kind, name, left, top, width, height) in physical screen pixels.
    pub fn element_bounds(target: &Target, name: &str, kind: Option<&str>, nth: usize) -> Result<(String, String, i32, i32, i32, i32), String> {
        let window = check(target)?;
        come_up(window);
        let (kind_found, name_found, element) = match named(target, name, kind, nth)? {
            Named::OnView(control) => {
                super::by_its_whole_name(name, control.kind, &control.name)?;
                let (left, top, width, height) = control.rect;
                uncover(window, (left + width / 2, top + height / 2))?;
                return Ok((control.kind.to_string(), control.name, left, top, width, height));
            }
            Named::Somewhere(kind, name, element) => (kind, name, element),
        };
        super::by_its_whole_name(name, &kind_found, &name_found)?;
        let bounds = |element: &IUIAutomationElement| -> Result<(i32, i32, i32, i32), String> {
            // SAFETY: COM call on an interface owned here.
            let rect = unsafe { element.CurrentBoundingRectangle() }.map_err(|e| format!("Windows sagt nicht, wo „{name_found}“ ist: {e}"))?;
            Ok((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
        };
        // SAFETY: COM calls on an interface owned here.
        let away = unsafe { element.CurrentIsOffscreen() }.is_ok_and(|off| off.as_bool());
        let mut rect = bounds(&element)?;
        // Scrolled away: the app brings it into view itself.
        if away || rect.2 <= 0 || rect.3 <= 0 {
            // SAFETY: as above.
            if let Ok(pattern) = unsafe { element.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) } {
                // SAFETY: as above.
                if unsafe { pattern.ScrollIntoView() }.is_ok() {
                    std::thread::sleep(Duration::from_millis(200));
                    rect = bounds(&element)?;
                }
            }
        }
        let (left, top, width, height) = rect;
        if width <= 0 || height <= 0 {
            return Err(format!("„{name_found}“ ist gerade nicht zu sehen (weggescrollt oder zugeklappt)."));
        }
        uncover(window, (left + width / 2, top + height / 2))?;
        let kind_found = if is_off(&element) { format!("{kind_found}, ausgegraut") } else { kind_found };
        Ok((kind_found, name_found, left, top, width, height))
    }

    /// Out of the taskbar: down there a window shows nothing to point at, and Store apps sleep.
    fn come_up(window: HWND) {
        // SAFETY: a plain query.
        if unsafe { IsIconic(window) }.as_bool() {
            show(window, SW_RESTORE);
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// To the front, where another window covers that spot: a click there would be the other's.
    fn uncover(window: HWND, (x, y): (i32, i32)) -> Result<(), String> {
        let covered = crate::control::input::window_at(x, y).is_some_and(|(there, pid)| pid != std::process::id() && !belongs(handle(there), window) && of_another(handle(there), window));
        if covered { bring_to_front(window) } else { Ok(()) }
    }

    enum Named {
        OnView(Control),
        Somewhere(String, String, IUIAutomationElement),
    }

    /// The element a name means: the one on view (also in the window's open menus) that is called
    /// exactly that, then any that is, then one that only has the name in it.
    fn named(target: &Target, name: &str, kind: Option<&str>, nth: usize) -> Result<Named, String> {
        let seen = in_view(target, name, kind, nth);
        let exact = |found: &str| super::plain_name(found) == super::plain_name(name);
        // What a toolbar shows doesn't scroll away: "Speichern (Strg+S)" is what "Speichern" means.
        let fixed = |control: &Control| !matches!(control.kind, "item" | "tab" | "tree" | "link" | "cell" | "text") && super::closeness(&super::plain_name(&control.name), &super::plain_name(name)) == Some(1);
        match seen {
            Some(control) if exact(&control.name) || fixed(&control) => Ok(Named::OnView(control)),
            // "Chat" scrolled out of view is meant, not the "Chat mit Max" that isn't.
            seen => match (anywhere(target, name, kind, nth), seen) {
                (Ok((kind, found, element)), None) => Ok(Named::Somewhere(kind, found, element)),
                (Ok((kind, found, element)), Some(_)) if exact(&found) => Ok(Named::Somewhere(kind, found, element)),
                (_, Some(control)) => Ok(Named::OnView(control)),
                (Err(problem), None) => Err(problem),
            },
        }
    }

    /// The control that is meant, if it is on view.
    fn in_view(target: &Target, name: &str, kind: Option<&str>, nth: usize) -> Option<Control> {
        // The count goes by read_window's list then.
        if nth > 0 {
            return None;
        }
        let mut controls: Vec<Control> = controls(target, Duration::from_millis(2500)).ok()?.into_iter().filter(|c| kind.is_none_or(|kind| kind == c.kind)).collect();
        let at = closest_control(controls.iter().map(|c| (c.kind, c.name.as_str(), c.rect)), name)?;
        Some(controls.swap_remove(at))
    }

    /// The element by that name, in view or not.
    fn anywhere(target: &Target, name: &str, kind: Option<&str>, nth: usize) -> Result<(String, String, IUIAutomationElement), String> {
        let found = elements(target, MAX_LOOKED_AT, true)?;
        let names = found.iter().enumerate().filter(|(_, (k, ..))| kind.is_none_or(|kind| kind == k)).map(|(i, (_, name, ..))| (i, name.as_str()));
        let missing = || {
            let front = takes_keys(handle(target.hwnd));
            let asks = if front.0 as isize == target.hwnd { String::new() } else { format!(" {}.", still_asks(front, target)) };
            format!("„{name}“ gibt es in {} nicht.{asks} Was da ist, zeigt read_window; oder look_at_screen und dann x und y.", target.label)
        };
        let (kind, name, _, element) = &found[super::closest_name(names, name, nth).ok_or_else(missing)?];
        Ok((kind.clone(), name.clone(), element.clone()))
    }

    /// Presses a button, selects a tab or item, flips a checkbox, or fills a field.
    pub fn use_element(target: &Target, name: &str, kind: Option<&str>, nth: usize, text: Option<&str>) -> Result<String, String> {
        come_up(check(target)?);
        let (kind_found, name_found, element) = match named(target, name, kind, nth)? {
            Named::OnView(control) => (control.kind.to_string(), control.name, control.element),
            Named::Somewhere(kind, name, element) => (kind, name, element),
        };
        if is_off(&element) {
            return Err(format!("„{name_found}“ {}", super::GREYED_OUT));
        }
        if text.is_none() {
            super::by_its_whole_name(name, &kind_found, &name_found)?;
        }
        if let Some(text) = text {
            fill_in(&element, &name_found, text).map_err(or_type_it)?;
            return Ok(format!("„{name_found}“ ausgefüllt"));
        }
        if !press(&element).map_err(|e| format!("„{name_found}“ ließ sich nicht drücken: {e}"))? {
            return Err(format!("„{name_found}“ ({kind_found}) lässt sich von außen nicht drücken. Klick es mit mouse (element) an."));
        }
        Ok(format!("„{name_found}“ benutzt"))
    }

    fn read_string(key: HKEY, name: PCWSTR) -> Option<String> {
        let mut buffer = [0u16; 512];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer and its size in bytes are passed together.
        let result = unsafe { RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
    }

    /// Where Steam is installed, as Steam itself notes it.
    pub fn steam_folder() -> Option<std::path::PathBuf> {
        let mut key = HKEY::default();
        // SAFETY: valid strings and out pointer; the opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, w!("SOFTWARE\\Valve\\Steam"), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                return None;
            }
            let path = read_string(key, w!("SteamPath"));
            let _ = RegCloseKey(key);
            path.map(std::path::PathBuf::from)
        }
    }

    /// Programs from the Windows uninstall list with the size they report and
    /// their uninstall command, biggest first.
    pub fn installed_programs() -> Vec<(String, u64, Option<String>)> {
        let roots = [
            (HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
            (HKEY_LOCAL_MACHINE, w!("SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
            (HKEY_CURRENT_USER, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall")),
        ];
        let mut programs: Vec<(String, u64, Option<String>)> = Vec::new();
        for (hive, path) in roots {
            let mut root = HKEY::default();
            // SAFETY: valid strings and out pointers; every opened key is closed.
            unsafe {
                if RegOpenKeyExW(hive, path, None, KEY_READ, &mut root) != ERROR_SUCCESS {
                    continue;
                }
                for index in 0.. {
                    let mut name = [0u16; 256];
                    let mut len = name.len() as u32;
                    if RegEnumKeyExW(root, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, Some(PWSTR::null()), None, None) != ERROR_SUCCESS {
                        break;
                    }
                    let mut entry = HKEY::default();
                    if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut entry) != ERROR_SUCCESS {
                        continue;
                    }
                    let shown = read_string(entry, w!("DisplayName"));
                    let mut kilobytes = 0u32;
                    let mut size = size_of::<u32>() as u32;
                    let _ = RegGetValueW(entry, PCWSTR::null(), w!("EstimatedSize"), RRF_RT_REG_DWORD, None, Some((&mut kilobytes as *mut u32).cast()), Some(&mut size));
                    let command = read_string(entry, w!("UninstallString"));
                    let _ = RegCloseKey(entry);
                    if let Some(shown) = shown.filter(|s| !s.trim().is_empty()) {
                        if !programs.iter().any(|(n, ..)| *n == shown) {
                            programs.push((shown, kilobytes as u64 * 1024, command));
                        }
                    }
                }
                let _ = RegCloseKey(root);
            }
        }
        programs.sort_by_key(|program| std::cmp::Reverse(program.1));
        programs
    }
}

#[cfg(not(windows))]
mod win {
    use super::{Combo, Focused, PageScroll, Target, WindowInfo, WindowVerb};
    const NO: &str = "Das geht nur unter Windows";
    pub fn windows() -> Vec<WindowInfo> { Vec::new() }
    pub fn main_windows() -> Vec<WindowInfo> { Vec::new() }
    pub fn is_dialog(_: isize) -> bool { false }
    pub fn is_console(_: isize) -> bool { false }
    pub fn program_file(_: u32) -> String { String::new() }
    pub fn main_window(window: isize) -> isize { window }
    pub fn key_of(_: char) -> Option<((u16, bool), Vec<u16>)> { None }
    pub fn app_of(_: isize) -> String { String::new() }
    pub fn steam_folder() -> Option<std::path::PathBuf> { None }
    pub fn close_windows_of(_: &[u32]) -> usize { 0 }
    pub fn window_action(_: &Target, _: WindowVerb) -> Result<(), String> { Err(NO.into()) }
    pub fn press_combo(_: &Combo) -> Result<(), String> { Err(NO.into()) }
    pub fn type_text(_: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn send_input(_: &Target, _: &[Combo], _: u32, _: Option<&str>) -> Result<u32, String> { Err(NO.into()) }
    pub fn read_window(_: &Target) -> Result<Vec<(String, String, Option<String>)>, String> { Err(NO.into()) }
    pub fn use_element(_: &Target, _: &str, _: Option<&str>, _: usize, _: Option<&str>) -> Result<String, String> { Err(NO.into()) }
    pub fn element_bounds(_: &Target, _: &str, _: Option<&str>, _: usize) -> Result<(String, String, i32, i32, i32, i32), String> { Err(NO.into()) }
    pub fn act_on(_: &Target, _: &dyn Fn(&[(String, String, Option<String>)]) -> Option<usize>, _: Option<&str>) -> Result<Option<String>, String> { Err(NO.into()) }
    pub fn show_quietly(_: &Target, _: bool) -> Result<(), String> { Err(NO.into()) }
    pub fn installed_programs() -> Vec<(String, u64, Option<String>)> { Vec::new() }
    pub fn page_elements(_: &Target) -> Result<Vec<(String, String, Option<String>)>, String> { Err(NO.into()) }
    pub fn use_page_element(_: &Target, _: &str, _: Option<&str>, _: usize, _: Option<&str>, _: bool) -> Result<String, String> { Err(NO.into()) }
    pub struct SearchField {
        pub name: String,
    }
    impl SearchField {
        pub fn fill(&self, _: &Target, _: &str, _: bool) -> Result<(), String> { Err(NO.into()) }
    }
    pub fn search_field(_: &Target) -> Result<SearchField, String> { Err(NO.into()) }
    pub fn scroll_page(_: &Target, _: PageScroll) -> Result<(), String> { Err(NO.into()) }
    pub fn focused(_: std::time::Duration) -> Option<Focused> { None }
    pub fn erase(_: &Target, _: u32) -> Result<(), String> { Err(NO.into()) }
    pub fn before_cursor(_: usize, _: std::time::Duration) -> Option<String> { None }
    pub fn half_of_screen(_: &Target, _: bool) -> Option<(i32, i32, i32, i32)> { None }
    pub fn scaling_of(_: isize) -> f64 { 1.0 }
    pub fn fills_display(_: isize) -> bool { false }
    pub fn comes_up(_: isize) -> (bool, bool) { (true, false) }
    pub fn has_tabs(_: isize) -> bool { false }
    pub fn own_in_front() -> Option<Target> { None }
    pub fn out_of_reach(_: isize) -> bool { false }
    #[derive(Clone)]
    pub struct Control {
        pub kind: &'static str,
        pub name: String,
        pub id: String,
        pub rect: (i32, i32, i32, i32),
        pub window: isize,
    }
    impl Control {
        pub fn now(&self) -> Option<(String, (i32, i32, i32, i32), bool)> { None }
        pub fn come_into_view(&self) -> bool { false }
        pub fn is_at(&self, _: i32, _: i32) -> bool { false }
        pub fn press(&self) -> Result<(), String> { Err(NO.into()) }
        pub fn switch_on(&self) -> Result<(), String> { Err(NO.into()) }
        pub fn set(&self, _: f64) -> Result<(), String> { Err(NO.into()) }
        pub fn place(&self) -> Option<(i32, i32, i32, i32)> { None }
    }
    pub fn controls(_: &Target, _: std::time::Duration) -> Result<Vec<Control>, String> { Err(NO.into()) }
    pub fn control_at(_: i32, _: i32, _: std::time::Duration) -> Option<Control> { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(hwnd: isize, title: &str, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: title.into(), process: process.into(), pid: hwnd as u32, app_pid: hwnd as u32, hung: false, minimized: false, foreground: false }
    }

    #[test]
    fn keys_wait_only_for_a_window_that_came_up_or_was_touched_a_moment_ago() {
        assert_eq!(before_keys(Duration::from_secs(1)), Duration::ZERO, "it lay there all along");
        assert_eq!(before_keys(Duration::from_millis(50)), Duration::from_millis(70), "a click 50 ms ago");
        assert_eq!(before_keys(Duration::ZERO), Duration::from_millis(120), "brought to the front just now");
    }

    #[test]
    fn a_page_that_is_there_and_has_no_search_field_is_not_waited_for() {
        let ms = Duration::from_millis;
        assert!(has_no_search(ms(450), true, || true));
        assert!(!has_no_search(ms(450), true, || false), "the browser is still building it");
        assert!(!has_no_search(ms(150), true, || true), "and may have only begun");
        assert!(has_no_search(ms(1700), true, || false));
        assert!(!has_no_search(ms(450), false, || true) && has_no_search(ms(750), false, || false), "a program like before");
    }

    #[test]
    fn finds_processes_by_id_and_name() {
        let all = vec![(1, "opera".to_string()), (2, "opera".to_string()), (3, "operacrashreporter".to_string()), (4, "code".to_string())];
        assert_eq!(pick_processes(&all, "Opera.exe").unwrap(), ("opera".to_string(), vec![1, 2]));
        assert_eq!(pick_processes(&all, "4").unwrap(), ("code".to_string(), vec![4]));
        assert_eq!(pick_processes(&all, "cod").unwrap().0, "code");
        assert!(pick_processes(&all, "oper").unwrap_err().contains("Mehrere Programme"));
        assert!(pick_processes(&all, "nothing").is_err());
        assert!(pick_processes(&all, "99").is_err());
    }

    #[test]
    fn protects_windows_and_nova() {
        for name in ["csrss.exe", "LSASS", "svchost", "nova.exe", "msedgewebview2.exe"] {
            assert!(is_protected(name), "{name}");
        }
        assert!(!is_protected("opera.exe"));
    }

    #[test]
    fn picks_windows_by_id_program_and_title() {
        let windows = [window(10, "Rechnung - Word", "winword"), window(20, "YouTube – Opera", "opera"), window(30, "Mail – Opera", "opera")];
        assert_eq!(pick_window(&windows, "opera").unwrap().hwnd, 20, "the topmost of a program");
        assert_eq!(pick_window(&windows, "#30").unwrap().hwnd, 30);
        assert_eq!(pick_window(&windows, "rechnung").unwrap().hwnd, 10);
        assert_eq!(pick_window(&windows, "WINWORD.exe").unwrap().hwnd, 10);
        assert!(pick_window(&windows, "spotify").is_err());
        assert!(no_such_window(&windows, "spotify") && !no_such_window(&windows, "opera"));
        let windows = [window(10, "Bibliothek", "steam"), window(20, "Bild.png - paint.net 5.0", "paintdotnet"), window(30, "Unbenannt - Paint", "mspaint"), window(40, "Startseite / X – Opera", "opera"), window(50, "Aufnahme", "obs64")];
        assert!(pick_window(&windows, "EA").is_err(), "it isn't open; it is only a part of Steam's name");
        assert_eq!((pick_window(&windows, "Paint").unwrap().hwnd, pick_window(&windows, "paint.net").unwrap().hwnd), (30, 20));
        assert_eq!((pick_window(&windows, "X").unwrap().hwnd, pick_window(&windows, "OBS").unwrap().hwnd), (40, 50));
        assert_eq!(pick_window(&windows, "Spotify").unwrap_err(), "Kein offenes Fenster passt zu „spotify“. Offen sind: steam, paintdotnet, mspaint, opera, obs64. Läuft die App nicht, startet open_app sie.");
    }

    #[test]
    fn a_window_is_found_by_its_programs_full_name() {
        let windows = [window(5, "Brief - WordPad", "wordpad"), window(6, "Microsoft Word lernen – Opera", "opera"), window(10, "Rechnung - Word", "winword"), window(20, "main.rs - nova - Visual Studio Code", "code"), window(30, "Downloads - Datei-Explorer", "explorer"), window(40, "✳ Claude Code", "windowsterminal"), window(50, "Posteingang - Outlook", "olk"), window(60, "Unbenannt - Paint", "mspaint")];
        for (wanted, hwnd) in [("Microsoft Word", 10), ("Word", 10), ("WordPad", 5), ("VS Code", 20), ("Visual Studio Code", 20), ("Datei-Explorer", 30), ("Windows Explorer", 30), ("Windows Terminal", 40), ("Microsoft Outlook", 50), ("Microsoft Paint", 60), ("Opera GX", 6), ("Word lernen", 6)] {
            assert_eq!(pick_window(&windows, wanted).map(|w| w.hwnd), Ok(hwnd), "{wanted}");
        }
        assert!(no_such_window(&windows, "Microsoft Excel"), "it has to be started, no other one is meant");
    }

    #[test]
    fn a_window_is_found_by_the_line_the_list_wrote_for_it() {
        let windows = [window(10, "Fragen an Paint - Editor", "notepad"), window(20, "Unbenannt – Paint", "mspaint"), window(30, "Neuer Tab und 2 weitere Seiten - Persönlich – Microsoft\u{200b} Edge", "msedge")];
        for wanted in ["#20 Unbenannt – Paint (mspaint) · in front", "20", "#20", "Unbenannt – Paint (mspaint)", "Unbenannt - Paint", "unbenannt – paint", "Unbenannt – Pa (mspaint) · not responding"] {
            assert_eq!(pick_window(&windows, wanted).map(|w| w.hwnd), Ok(20), "{wanted}");
        }
        assert_eq!(pick_window(&windows, "Microsoft Edge").unwrap().hwnd, 30, "it writes a character of no width into its name");
        assert_eq!(pick_window(&windows, "2 weitere Seiten").unwrap().hwnd, 30, "a title, not the window with the number 2");
        assert_eq!(pick_window(&windows, "#77 Unbenannt – Paint (mspaint)").unwrap().hwnd, 20, "opened again since");
        assert!(pick_window(&windows, " ").is_err(), "nothing isn't the topmost window");
        assert!(pick_window(&windows, "#").is_err());
    }

    #[test]
    fn a_window_is_found_by_what_people_call_it() {
        let windows = [window(1, "Rechner", "calculatorapp"), window(2, "main.rs - Visual Studio Code", "code"), window(3, "Task-Manager", "taskmgr"), window(4, "Lofi - YouTube - Google Chrome", "chrome")];
        for (wanted, hwnd) in [("Taschenrechner", 1), ("VS Code", 2), ("Task Manager", 3), ("Lofi", 4)] {
            assert_eq!(pick_window(&windows, wanted).map(|target| target.hwnd), Ok(hwnd), "{wanted}");
            assert!(!no_such_window(&windows, wanted), "{wanted}");
        }
        for gone in ["Discord", "#77 Unbenannt – Editor (notepad)", "77"] {
            assert!(no_such_window(&windows, gone), "{gone}");
        }
    }

    #[test]
    fn no_window_and_several_are_not_the_same() {
        let two = [window(1, "Paint lernen", "opera"), window(2, "Paint lernen", "chrome")];
        assert!(!no_such_window(&two, "Paint lernen"), "several isn't none");
    }

    #[test]
    fn a_window_too_wide_for_half_the_screen_stays_on_it() {
        // A 1920 px screen at 125 %: Discord doesn't get narrower than 1175 px, half are 960.
        assert_eq!(beside(953, 974, 974, 0), 953, "it fits");
        assert_eq!(beside(953, 974, 1189, 0), 738, "its right edge stays at the screen's");
        assert_eq!(beside(-7, 974, 1189, 0), -7, "on the left it only reaches further");
        assert_eq!(beside(1913, 974, 1189, 1920), 1913, "the screen on the right");
        assert_eq!(beside(953, 974, 2400, 0), 0, "wider than the screen: its left edge is there");
    }

    #[test]
    fn a_window_goes_to_the_middle_of_a_display_and_is_no_larger() {
        assert_eq!(centered((800, 600), (1920, 0, 1920, 1040)), (2480, 220, 800, 600));
        // 1400 × 900 grown by 1.5 on the way to a display that is smaller.
        assert_eq!(centered((2100, 1350), (-1920, 0, 1920, 1040)), (-1920, 0, 1920, 1040));
    }

    #[test]
    fn terminals_take_input_and_windows_own_consoles_dont() {
        assert!(accepts_input("Administrator: cmd (cmd)"));
        assert!(accepts_input("✳ Claude Code (windowsterminal)"));
        assert!(accepts_input("YouTube – Opera (opera)"));
        assert!(!accepts_input("Registrierungs-Editor (regedit)"));
        assert!(!accepts_input("Computerverwaltung (mmc)"));
        assert!(is_terminal("Windows PowerShell (powershell)"));
        assert!(is_terminal("✳ Claude Code (windowsterminal)"));
        assert!(is_terminal("server (putty)") && may_hold_a_command_line("server (putty)"), "\"Drück Enter\" runs a command there as well");
        assert!(!is_terminal("YouTube – Opera (opera)"));
        assert!(is_explorer("Downloads (explorer)"));
        assert!(!is_explorer("Explorer-Tipps – Opera (opera)"));
    }

    #[test]
    fn a_terminal_tab_is_recognized_through_its_spinner() {
        let picked = "✳ BOOT - Dino Assets (windowsterminal)";
        assert!(same_tab("✳ BOOT - Dino Assets", picked));
        assert!(same_tab("⠐ BOOT - Dino Assets", picked));
        assert!(!same_tab("Windows PowerShell", picked));
        assert!(!same_tab("", picked));
        let long = "a".repeat(80);
        assert!(same_tab(&long, &format!("{} (windowsterminal)", &long[..60])));
    }

    #[test]
    fn buying_and_logging_in_stay_with_the_user() {
        for name in ["Jetzt kaufen", "In den Warenkorb", "Zur Kasse", "Anmelden", "Sign in", "Pay now", "Abonnieren", "Kostenpflichtig bestellen", "Complete purchase", "Proceed to payment", "Jetzt zahlen", "Submit order"] {
            assert!(refused_on_page(name, false).is_some(), "{name}");
        }
        for name in ["Angebote vergleichen", "Weiter", "Preis aufsteigend", "Google Suche", "Rick Astley - Never Gonna Give You Up", "Transkript anzeigen"] {
            assert!(refused_on_page(name, false).is_none(), "{name}");
        }
        assert!(refused_on_page("Passwort", true).is_some());
        assert!(refused_on_page("IBAN eingeben", true).is_some());
        assert!(refused_on_page("Suchen", true).is_none());
        for name in ["Passende Produkte", "Tausende Bewertungen", "Sendungen A-Z"] {
            assert!(refused_on_page(name, false).is_none(), "{name} sends nothing");
        }
        for name in ["Senden", "Nachricht senden", "Absenden", "Kommentar senden", "Send", "Passende Antwort senden"] {
            assert!(refused_on_page(name, false).is_some(), "{name}");
        }
    }

    #[test]
    fn a_search_field_is_known_by_its_name() {
        for name in ["Suchen", "Suche", "Search", "Wikipedia durchsuchen", "Produktsuche", "Find or start a conversation", "Suchbegriff eingeben", "Was suchst du?"] {
            assert!(names_a_search(name), "{name}");
        }
        for name in ["Grund des Besuchs", "Versuch", "Kommentar", "E-Mail", "Untersuchung"] {
            assert!(!names_a_search(name), "{name}");
        }
    }

    #[test]
    fn a_name_means_the_same_words_before_ones_that_only_begin_so() {
        let place = |x: i32| (x, 0, 100, 20);
        let controls = [("item", "Chat mit Max", place(0)), ("item", "Chatverlauf", place(100)), ("item", "Mein Chat", place(200)), ("item", "Chat", place(300)), ("item", "Chat", place(400))];
        let find = |name: &str, controls: &[(&'static str, &str, (i32, i32, i32, i32))]| closest_control(controls.iter().copied(), name);
        assert_eq!(find("Chat", &controls), Some(3), "of two with the same name the first");
        assert_eq!(find("chat", &controls[..3]), Some(0), "a whole word before part of one");
        assert_eq!(find("Max", &controls), Some(0));
        let nested = [("item", "Löschen", (0, 0, 300, 40)), ("button", "Löschen", (250, 5, 40, 30)), ("button", "Löschen", (250, 50, 40, 30))];
        assert_eq!(find("Löschen", &nested), Some(1), "the button, not the entry around it");
        assert_eq!(find("", &nested), None);
        let words = [("link", "Facebook", place(0)), ("button", "Januar", place(100)), ("button", "Maximieren", place(200)), ("item", "Chat mit Max", place(300))];
        assert_eq!((find("OK", &words), find("Ja", &words), find("Max", &words), find("book", &words)), (None, None, Some(3), None), "a short name is no part of a word");
        let words = [("button", "Einladen", place(0)), ("button", "Abmelden", place(100)), ("button", "Mein Chatverlauf", place(200)), ("link", "Video \"Vulkane\" ansehen", place(300))];
        assert_eq!((find("Laden", &words), find("Melden", &words), find("Chat", &words)), (None, None, Some(2)), "nor is any the end of one: that is another word");
        assert_eq!((find("Video 'Vulkane' ansehen", &words), find("Video „Vulkane“ ansehen", &words)), (Some(3), Some(3)), "as the list with a picture writes it");
        let toolbar = [("button", "Speichern unter", place(0)), ("button", "Speichern (Strg+S)", place(100))];
        assert_eq!(find("Speichern", &toolbar), Some(1), "its keys behind the name don't make it another one");
        let page = ["Weitere Artikel", "Weiter lesen", "Weiter lesen", "Weiter"];
        let on_page = |many: usize, name: &str, nth: usize| closest_name(page.into_iter().enumerate().take(many), name, nth);
        assert_eq!(on_page(4, "weiter", 0), Some(3));
        assert_eq!(on_page(4, "Weiter", 1), None, "there is only one of that name");
        assert_eq!((on_page(3, "Weiter", 0), on_page(3, "Weiter", 1)), (Some(1), Some(2)));
        assert_eq!((on_page(4, "Weiter lesen", 1), on_page(4, "Zurück", 0)), (Some(2), None));
    }

    #[test]
    fn a_part_of_a_name_presses_nothing_that_does_more_than_it_says() {
        for (asked, found) in [("Nachricht", "Nachricht senden"), ("Konto", "Konto löschen"), ("unter", "Speichern unter")] {
            assert!(by_its_whole_name(asked, "button", found).unwrap_err().contains(found), "{asked}");
            assert!(by_its_whole_name(found, "button", found).is_ok());
        }
        assert!(by_its_whole_name("Senden", "button", "Nachricht senden").is_ok(), "that was said");
        assert!(by_its_whole_name("Pinsel", "button", "Pinsel (B)").is_ok());
        assert!(by_its_whole_name("Max", "item", "Max, kannst du mir das schicken? 12:30").is_ok(), "a chat in the list, no button");
    }

    #[cfg(windows)]
    #[test]
    fn a_window_lands_in_the_middle_of_the_other_screen() {
        let screen = (1920, 0, 2560, 1440);
        assert_eq!(centered((800, 600), screen), (2800, 420, 800, 600));
        assert_eq!(centered((3000, 2000), screen), (1920, 0, 2560, 1440), "no larger than it");
    }

    #[test]
    fn writes_a_page_for_the_model() {
        let element = |kind: &str, name: &str, value: Option<&str>| (kind.to_string(), name.to_string(), value.map(str::to_string));
        let text = page_lines(&[element("document", "Shop", Some("https://shop.example/")), element("text", "Preis", None), element("text", "Preis", None), element("link", "Weiter", Some("https://shop.example/2")), element("button", "Filter", None)]);
        assert_eq!(text, "Page: Shop (https://shop.example/)\nPreis\n[link] Weiter -> https://shop.example/2\n[button] Filter");
        assert!(page_lines(&[element("text", &"x".repeat(LONGEST_PAGE + 5), None)]).ends_with("the page goes on]"));
    }

    #[test]
    fn an_app_made_of_a_page_is_no_browser_to_open_others_in() {
        let window = |title: &str, process: &str| WindowInfo { hwnd: 1, title: title.into(), process: process.into(), pid: 1, app_pid: 1, hung: false, minimized: false, foreground: true };
        for (title, process) in [
            ("Lofi - YouTube - Google Chrome", "chrome"),
            ("Neuer Tab - Google Chrome (Inkognito)", "chrome"),
            ("heise online und 3 weitere Seiten - Persönlich – Microsoft\u{200b} Edge", "msedge"),
            ("heise online — Mozilla Firefox", "firefox"),
            ("heise online — Mozilla Firefox Privater Modus", "firefox"),
            ("Kurznachrichten - Opera", "opera"),
        ] {
            assert!(is_whole_browser(&window(title, process)), "{title}");
        }
        assert!(!is_whole_browser(&window("WhatsApp", "msedge")));
        assert!(!is_whole_browser(&window("YouTube Music - Lofi", "chrome")));
        assert!(!is_whole_browser(&window("Google Chrome.docx - Word", "winword")));
    }

    #[test]
    fn parses_key_combinations() {
        assert_eq!(parse_combo("ctrl+w").unwrap(), Combo { modifiers: vec![0x11], key: 0x57, extended: false });
        assert_eq!(parse_combo("Ctrl + Shift + T").unwrap().modifiers, vec![0x11, 0x10]);
        assert_eq!(parse_combo("f5").unwrap().key, 0x74);
        assert_eq!(parse_combo("f24").unwrap().key, 0x87);
        assert!(parse_combo("delete").unwrap().extended);
        assert!(parse_combo("win+r").unwrap_err().contains("Windows-Taste"));
        assert!(parse_combo("ctrl").is_err());
        assert!(parse_combo("a+b").is_err());
        assert!(parse_combo("explode").is_err());
        // The number pad, for Blender's views.
        assert_eq!(parse_combo("num1").unwrap().key, 0x61);
        assert_eq!(parse_combo("num7").unwrap().key, 0x67);
        assert_eq!(parse_combo("numdecimal").unwrap().key, 0x6E);
        assert!(parse_combo("num10").is_err());
        // As the AI and people write them.
        for (written, meant) in [("Ctrl-C", "ctrl+c"), ("ctrl-shift-s", "ctrl+shift+s"), ("Strg+Entf", "ctrl+delete"), ("Page_Down", "pagedown"), ("PgDn", "pagedown"), ("ArrowLeft", "left"), ("Pfeil links", "left"), ("Umschalt+Tab", "shift+tab"), ("Eingabe", "enter"), ("Leertaste", "space"), ("ctrl+=", "ctrl++"), ("AltGr+q", "ctrl+alt+q"), ("numpad3", "num3"), ("spacebar", "space")] {
            assert_eq!(parse_combo(written), parse_combo(meant), "{written}");
            assert!(parse_combo(written).is_ok(), "{written}");
        }
        assert_eq!(parse_combo("ctrl++").unwrap(), Combo { modifiers: vec![0x11], key: 0xBB, extended: false });
        assert_eq!(parse_combo("ctrl+plus").unwrap().key, 0xBB);
        assert_eq!(parse_combo("ctrl+-").unwrap().key, 0xBD);
        assert_eq!(parse_combo("ctrl+minus").unwrap().key, 0xBD);
        assert_eq!(parse_combo("+").unwrap().key, 0xBB);
        assert_eq!(parse_combo("-").unwrap().key, 0xBD);
        assert_eq!(parse_combo("ctrl+,").unwrap().key, 0xBC);
        assert!(parse_combo("ctrl+").is_err());
        assert!(parse_combo("").is_err());
        assert!(parse_combo("cmd-c").is_err() && parse_combo("win-r").is_err());
        assert!(parse_combo("-").unwrap().types() && parse_combo("ctrl+alt+-").unwrap().types(), "signs are text too");
        assert!(!parse_combo("ctrl+-").unwrap().types(), "zooming isn't");
        #[cfg(windows)]
        assert!(parse_combo("/").unwrap().types() && parse_combo("#").unwrap().types(), "wherever the keyboard has them");
        assert_eq!(clamp_repeat(0), 1);
        assert_eq!(clamp_repeat(10_000), MAX_REPEAT);
    }

    #[test]
    fn lists_put_the_heaviest_first_and_tabs_on_top() {
        let app = |name: &str, cpu, memory, disk| AppUsage { name: name.into(), processes: 2, cpu, memory, disk_per_sec: disk };
        let text = top_lists(&[app("small", 1.0, 10, 0), app("game", 60.0, 5_000_000_000, 1000), app("opera", 5.0, 9_000_000_000, 0)]);
        let memory = text.split("Highest memory").nth(1).unwrap();
        assert!(text.find("game").unwrap() < text.find("opera").unwrap());
        assert!(memory.find("opera").unwrap() < memory.find("game").unwrap());
        let lines = element_lines(&[("button".into(), "OK".into(), None), ("tab".into(), "YouTube".into(), None), ("input".into(), "Adresse".into(), Some("nova.dev".into()))]);
        assert!(lines.starts_with("1 open tab(s).\n[tab] YouTube"));
        assert!(lines.contains("[input] Adresse = nova.dev"));
    }

    #[test]
    fn measures_the_programs_running_now() {
        let (apps, cores) = sample().unwrap();
        assert!(cores >= 1.0 && apps.len() > 3);
        assert!(apps.iter().any(|a| a.memory > 0));
        assert!(top_lists(&apps).contains("Highest memory"));
    }

    /// Reads the page the real browser shows: `cargo test --lib -- --ignored page_live --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn page_live() {
        crate::shell::with_com(false, || {
            let target = browser_window(&windows())?;
            eprintln!("window: {}", target.label);
            for round in 0..3 {
                let all = read_window(&target)?;
                eprintln!("read_window {round}: {} elements, documents: {:?}", all.len(), all.iter().filter(|(kind, ..)| kind == "document").collect::<Vec<_>>());
                match page_elements(&target) {
                    Ok(found) => {
                        eprintln!("{} elements\n{}", found.len(), page_lines(&found).chars().take(1500).collect::<String>());
                        break;
                    }
                    Err(why) => eprintln!("page: {why}"),
                }
            }
            Ok(())
        })
        .unwrap();
    }

    /// A window of the test's own that gets no narrower than 1175 px, like Discord's, is put
    /// beside others, minimized and moved: `cargo test --lib -- --ignored a_real_window_stays`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_real_window_stays_on_the_screen_and_comes_back() {
        use windows::core::w;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, IsIconic, IsZoomed, RegisterClassW, MINMAXINFO, MSG, SM_CXSCREEN, SM_CYSCREEN, WM_GETMINMAXINFO, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE};
        const NARROWEST: i32 = 1175;
        unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // SAFETY: Windows hands a MINMAXINFO along with this message.
            unsafe {
                if message == WM_GETMINMAXINFO {
                    (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize.x = NARROWEST;
                    return LRESULT(0);
                }
                DefWindowProcW(window, message, w, l)
            }
        }
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: a plain window whose messages this thread sees to until the test is over.
            unsafe {
                let class = w!("NovaTestWide");
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), lpszClassName: class, ..Default::default() });
                let window = CreateWindowExW(Default::default(), class, w!("Breit"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 1300, 700, None, None, None, None).unwrap();
                tell.send(window.0 as isize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        });
        let hwnd = told.recv().unwrap();
        let window = HWND(hwnd as *mut core::ffi::c_void);
        let target = Target { hwnd, pid: std::process::id(), label: "Breit (test)".into() };
        let place = || crate::control::overlay::rect_of(hwnd);
        // SAFETY: plain queries.
        let (screen, state) = (unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }, || unsafe { (IsIconic(window).as_bool(), IsZoomed(window).as_bool()) });
        std::thread::sleep(Duration::from_millis(300));
        // One step after the other, as a user says them.
        let act = |verb| {
            window_action(&target, verb).unwrap();
            std::thread::sleep(Duration::from_millis(200));
        };

        let (x, y, width, height) = half_of_screen(&target, true).unwrap();
        act(WindowVerb::Place { x, y, width, height });
        let (left, _, wide, _) = place().unwrap();
        assert!(wide >= NARROWEST && left < x && (left + wide - x - width).abs() <= 1, "its right edge is where it should be: {:?} for {:?}", place(), (x, width));

        act(WindowVerb::Maximize);
        assert_eq!(state(), (false, true));
        assert!(!fills_display(hwnd), "large isn't full screen: {:?}", place());
        act(WindowVerb::Minimize);
        assert_eq!((state().0, place()), (true, None));
        act(WindowVerb::Focus);
        // Not how large: Wine without a window manager forgets that as soon as a window is raised,
        // with nothing but BringWindowToTop as well.
        assert!(!state().0, "it is back");

        act(WindowVerb::Maximize);
        window_action(&target, WindowVerb::MoveTo { x: 0, y: 0, width: screen.0, height: screen.1 }).unwrap();
        // Looked at before Wine's display catches up with the steps in between and takes it back.
        assert_eq!(state(), (false, true), "large stays large on the other display");
        std::thread::sleep(Duration::from_millis(200));
        act(WindowVerb::Restore);
        act(WindowVerb::Place { x: 0, y: 0, width: screen.0, height: screen.1 });
        assert!(fills_display(hwnd), "{:?}", place());
        act(WindowVerb::MoveTo { x: 0, y: 0, width: screen.0, height: screen.1 });
        assert!(fills_display(hwnd), "a full screen stays one: {:?}", place());
    }

    /// Against the real desktop: a small test window of its own is typed into, read
    /// back, clicked and closed; then a background process is ended. Takes over the
    /// keyboard for a moment, so only by hand: `cargo test -- --ignored drives_a_real_window`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn drives_a_real_window() {
        const FORM: &str = "Add-Type -AssemblyName System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.Text='NOVA Test'; $t=New-Object Windows.Forms.TextBox; $t.Name='Feld'; $t.AccessibleName='Feld'; $t.Width=200; $b=New-Object Windows.Forms.Button; $b.Text='Klick'; $b.Top=40; $b.Add_Click({$f.Text='NOVA geklickt'}); $f.Controls.Add($t); $f.Controls.Add($b); [void]$f.ShowDialog()";
        let mut child = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", FORM]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_secs(5));
        let target = pick_window(&windows(), "NOVA Test").unwrap();
        crate::shell::with_com(false, || {
            send_input(&target, &[], 1, Some("Hallo von NOVA"))?;
            send_input(&target, &[parse_combo("backspace")?], 4, None)?;
            std::thread::sleep(Duration::from_millis(400));
            let found = read_window(&target)?;
            assert!(found.iter().any(|(_, _, value)| value.as_deref() == Some("Hallo von ")), "{found:?}");
            use_element(&target, "Feld", Some("input"), 0, Some("gefüllt"))?;
            assert!(read_window(&target)?.iter().any(|(_, _, value)| value.as_deref() == Some("gefüllt")));
            use_element(&target, "Klick", None, 0, None)?;
            let clicked = Instant::now();
            while !windows().iter().any(|w| w.title == "NOVA geklickt") {
                assert!(clicked.elapsed() < Duration::from_secs(5), "the button was pressed");
                std::thread::sleep(Duration::from_millis(100));
            }
            window_action(&target, WindowVerb::Close)
        })
        .inspect_err(|_| drop(child.kill()))
        .unwrap();
        for _ in 0..150 {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let closed = child.try_wait().unwrap().is_some();
        let _ = child.kill();
        assert!(closed, "the window closed and its program ended");

        let mut background = std::process::Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(end_processes("ping", &[background.id()], false).unwrap().contains("beendet"));
        assert!(background.wait().is_ok());
    }

    /// Two windows and a dialog to try things on, in a process of their own: NOVA leaves out its
    /// own windows. Strg+S takes a while, as on a slow PC, and then asks for a name; Strg+D asks
    /// a question that only has buttons ("n" is one); Strg+P opens a palette that takes the keyboard
    /// and does nothing with it. The first window's title tells what happened.
    #[cfg(windows)]
    #[test]
    #[ignore = "only shows windows for deals_with_a_dialog_in_front"]
    fn windows_to_try_things_on() {
        use windows::core::w;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, SetFocus};
        use windows::Win32::UI::WindowsAndMessaging::*;
        if std::env::var_os("NOVA_TEST_WINDOWS").is_none() {
            return;
        }
        unsafe extern "system" fn proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            // SAFETY: the usual window procedure.
            unsafe {
                if message == WM_DESTROY && GetWindow(window, GW_OWNER).unwrap_or_default().0.is_null() {
                    PostQuitMessage(0);
                }
                // As in every program: back at the front, the keyboard is in the field again.
                if let Some(field) = Some(message).filter(|m| *m == WM_SETFOCUS).and_then(|_| GetWindow(window, GW_CHILD).ok()) {
                    let _ = SetFocus(Some(field));
                    return LRESULT(0);
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
        }
        // SAFETY: plain window calls on this thread, with strings that live as long as the program.
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("NovaTryOut"), ..Default::default() };
            RegisterClassW(&class);
            let create = |class, title, style, (x, y, width, height): (i32, i32, i32, i32), parent: Option<HWND>| CreateWindowExW(WINDOW_EX_STYLE(0), class, title, style, x, y, width, height, parent, None, None, None).unwrap();
            let _second = create(w!("NovaTryOut"), w!("NOVA-Probe zwei"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, (60, 60, 400, 300), None);
            let main = create(w!("NovaTryOut"), w!("NOVA-Probe eins"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, (100, 100, 400, 300), None);
            let page = create(w!("EDIT"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32), (0, 0, 380, 200), Some(main));
            let _ = SetFocus(Some(page));
            let text = |window: HWND| {
                let mut buffer = [0u16; 200];
                let length = GetWindowTextW(window, &mut buffer) as usize;
                String::from_utf16_lossy(&buffer[..length])
            };
            let mut asks: Option<(HWND, Option<HWND>)> = None;
            let mut palette = HWND::default();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let (down, key) = (message.message == WM_KEYDOWN, message.wParam.0);
                let ctrl = GetKeyState(0x11) < 0;
                if let Some((dialog, name)) = asks {
                    let gone = if !down { None } else if key == 0x0D { Some(format!("gespeichert: {}", name.map(text).unwrap_or_default())) } else if name.is_none() && key == 0x4E { Some("nicht gespeichert".to_string()) } else { None };
                    if let Some(what) = gone {
                        let _ = EnableWindow(main, true);
                        let _ = DestroyWindow(dialog);
                        asks = None;
                        let _ = SetWindowTextW(main, &windows::core::HSTRING::from(format!("NOVA-Probe eins {what} / {}", text(page))));
                        let _ = SetFocus(Some(page));
                        continue;
                    }
                } else if down && ctrl && key == 0x50 {
                    palette = CreateWindowExW(WS_EX_TOOLWINDOW, w!("NovaTryOut"), w!("Werkzeuge"), WS_POPUP | WS_CAPTION | WS_VISIBLE, 520, 100, 100, 200, Some(main), None, None, None).unwrap();
                    let _ = SetFocus(Some(palette));
                    continue;
                } else if down && ctrl && matches!(key, 0x53 | 0x44) && message.hwnd != palette {
                    let _ = EnableWindow(main, false);
                    std::thread::sleep(Duration::from_millis(900));
                    let dialog = create(w!("NovaTryOut"), if key == 0x53 { w!("Speichern unter") } else { w!("Speichern?") }, WS_POPUP | WS_CAPTION | WS_VISIBLE, (140, 140, 300, 160), Some(main));
                    let field = create(if key == 0x53 { w!("EDIT") } else { w!("BUTTON") }, w!("Nicht speichern"), WS_CHILD | WS_VISIBLE, (10, 10, 200, 30), Some(dialog));
                    if key == 0x53 {
                        let _ = SetWindowTextW(field, w!(""));
                    }
                    let _ = SetFocus(Some(field));
                    asks = Some((dialog, (key == 0x53).then_some(field)));
                    continue;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// With windows of its own, whose keyboard it takes for a moment: a dialog in front is found and
    /// typed into, its buttons aren't pressed by letters meant for the window behind it, and the
    /// other window of the same program stays out of it.
    #[cfg(windows)]
    #[test]
    #[ignore = "opens windows and types into them"]
    fn deals_with_a_dialog_in_front() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "agent::pc::tests::windows_to_try_things_on"]).env("NOVA_TEST_WINDOWS", "1").stdout(std::process::Stdio::null()).spawn().unwrap();
        let tried = std::panic::catch_unwind(|| {
            let started = Instant::now();
            let main = loop {
                match pick_window(&windows(), "NOVA-Probe eins") {
                    Ok(target) => break target,
                    Err(why) => assert!(started.elapsed() < Duration::from_secs(15), "{why}"),
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            let becomes = |title: &str| {
                let since = Instant::now();
                let now = || windows().iter().find(|w| w.hwnd == main.hwnd).map(|w| (w.title.clone(), w.foreground)).unwrap_or_default();
                while now() != (title.to_string(), true) {
                    assert!(since.elapsed() < Duration::from_secs(4), "{title}, not {:?}", now());
                    std::thread::sleep(Duration::from_millis(50));
                }
            };
            let combo = |keys: &str| [parse_combo(keys).unwrap()];
            send_input(&main, &[], 1, Some("Milch")).unwrap();
            // The name goes into the dialog, not into the text, though it takes its time.
            send_input(&main, &combo("ctrl+s"), 1, Some("Einkauf")).unwrap();
            let all = windows();
            let front = all.iter().find(|w| w.foreground).expect("the dialog is in front");
            assert_eq!(front.title, "Speichern unter");
            assert!(is_dialog(front.hwnd) && !is_dialog(main.hwnd));
            assert_eq!(main_window(front.hwnd), main.hwnd);
            assert_eq!(pick_window(&all, &front.process).unwrap().hwnd, main.hwnd, "by its name a program is its window");
            assert!(open_windows().iter().all(|w| w.hwnd != front.hwnd), "no icon of its own in the dock");
            send_input(&main, &combo("enter"), 1, None).unwrap();
            becomes("NOVA-Probe eins gespeichert: Einkauf / Milch");
            // A question with buttons only: no letter reaches them, by whichever way.
            send_input(&main, &combo("ctrl+d"), 1, None).unwrap();
            let asks = windows().into_iter().find(|w| w.foreground).map(|w| Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) }).unwrap();
            assert!(asks.label.starts_with("Speichern?"), "{}", asks.label);
            for problem in [send_input(&main, &[], 1, Some("nein")).unwrap_err(), send_input(&asks, &[], 1, Some("nein")).unwrap_err(), send_input(&main, &combo("n"), 1, None).unwrap_err(), send_input(&main, &combo("ctrl+s"), 1, None).unwrap_err(), erase(&main, 3).map(|()| 0).unwrap_err()] {
                assert!(problem.contains("„Speichern?“ ist noch offen"), "{problem}");
            }
            assert!(windows().iter().any(|w| w.hwnd == asks.hwnd), "the question is still there");
            // Closing the window behind it doesn't answer it either; its own keys do.
            window_action(&main, WindowVerb::Close).unwrap();
            assert!(windows().iter().any(|w| w.hwnd == asks.hwnd && w.foreground));
            window_action(&asks, WindowVerb::Maximize).unwrap();
            send_input(&asks, &combo("n"), 1, None).unwrap();
            becomes("NOVA-Probe eins nicht gespeichert / Milch");
            // Down in the taskbar it can still be in front, and takes no key there.
            window_action(&main, WindowVerb::Minimize).unwrap();
            send_input(&main, &[], 1, Some("!")).unwrap();
            assert!(windows().iter().any(|w| w.hwnd == main.hwnd && w.foreground && !w.minimized));
            // The other window of the same program is no menu of this one.
            let other = pick_window(&windows(), "NOVA-Probe zwei").unwrap();
            window_action(&other, WindowVerb::Focus).unwrap();
            assert!(win::popups_of(&main).is_empty());
            // A palette that was clicked last doesn't ask anything: the keys are for its window.
            send_input(&main, &combo("ctrl+p"), 1, None).unwrap();
            assert!(windows().iter().all(|w| w.title != "Werkzeuge") && windows().iter().any(|w| w.hwnd == main.hwnd && w.foreground));
            send_input(&main, &combo("ctrl+s"), 1, Some("Liste")).unwrap();
            send_input(&main, &combo("enter"), 1, None).unwrap();
            becomes("NOVA-Probe eins gespeichert: Liste / Milch!");
        });
        let _ = child.kill();
        let _ = child.wait();
        if let Err(problem) = tried {
            std::panic::resume_unwind(problem);
        }
    }

    /// Against the real desktop (1.13.4): a console window of its own gets a command typed
    /// and sent with Enter, as for "schreib im Terminal …"; the command leaves a file behind
    /// and closes its window. conhost.exe keeps it out of Windows Terminal, whose window may
    /// hold the user's own tabs. Takes over the keyboard for a moment, so only by hand:
    /// `cargo test -- --ignored types_into_a_real_terminal`.
    #[cfg(windows)]
    /// Opens a file of its own in Windows' editor, types into it, saves it, closes its tab. Keys go
    /// out only while that tab is the one in front.
    #[test]
    #[ignore = "types into a real editor window"]
    fn types_into_a_real_editor() {
        let name = format!("nova-test-{}", std::process::id());
        let file = std::env::temp_dir().join(format!("{name}.txt"));
        std::fs::write(&file, "").unwrap();
        std::process::Command::new("notepad.exe").arg(&file).spawn().unwrap();
        let ours = || windows().into_iter().find(|w| w.process.eq_ignore_ascii_case("notepad") && w.title.contains(&name));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while ours().is_none() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        let target = || ours().map(|w| Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) }).expect("the test's own tab is in front");
        let text = "Einkaufsliste\n- Milch\n- Brot\n- Eier\nGrüße: äöüß € 47 × 13 = 611\nHallo Kaffee, Butter und Schlagsahne";
        let since = std::time::Instant::now();
        crate::shell::with_com(false, || send_input(&target(), &[], 1, Some(text))).unwrap();
        println!("typed {} characters in {:?}", text.chars().count(), since.elapsed());
        send_input(&target(), &[parse_combo("ctrl+s").unwrap()], 1, None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(900));
        let saved = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n").replace('\r', "\n");
        send_input(&target(), &[parse_combo("ctrl+w").unwrap()], 1, None).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(saved, text);
    }

    #[test]
    #[ignore]
    fn types_into_a_real_terminal() {
        let title = format!("NOVA-Terminal-Test-{}", std::process::id());
        let proof = std::env::temp_dir().join(format!("{title}.txt"));
        let _ = std::fs::remove_file(&proof);
        // `start` gives it a console of its own instead of this test's redirected one; its
        // first quoted argument is the window title.
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd.exe").raw_arg(format!("/c start \"{title}\" conhost.exe cmd.exe /k title {title}")).status().unwrap();
        let started = Instant::now();
        let target = loop {
            match pick_window(&windows(), &title) {
                Ok(target) => break target,
                Err(why) if started.elapsed() > Duration::from_secs(10) => panic!("the console didn't open: {why}"),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        };
        eprintln!("console window: {}", target.label);
        let own = target.label.ends_with("(conhost)") || target.label.ends_with("(cmd)") || target.label.ends_with("(openconsole)");
        assert!(own, "{} isn't a console of its own; not typing there", target.label);
        assert!(is_terminal(&target.label), "{} counts as a terminal", target.label);
        std::thread::sleep(Duration::from_millis(500));
        let typed = send_input(&target, &[], 1, Some(&format!("echo NOVA war hier> \"{}\" & exit", proof.display())))
            .and_then(|_| send_input(&target, &[parse_combo("enter").unwrap()], 1, None));
        let written = Instant::now();
        while typed.is_ok() && !proof.exists() && written.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let content = std::fs::read_to_string(&proof).unwrap_or_default();
        let _ = std::fs::remove_file(&proof);
        if typed.is_err() || content.is_empty() {
            // Only this test's own console window.
            let _ = std::process::Command::new("taskkill").args(["/PID", &target.pid.to_string(), "/T", "/F"]).status();
        }
        if let Err(why) = &typed {
            panic!("typing failed: {why}");
        }
        assert_eq!(content.trim(), "NOVA war hier", "the command ran");
    }
}
