//! NOVA AI's reach beyond its own folders: the Task Manager's view of what
//! runs and what it costs, ending programs, and working other apps' windows
//! (front, close, keys, buttons). Everything that changes something goes
//! through the confirmations in `tools`; this file only does the work.

use std::time::{Duration, Instant};

use sysinfo::{CpuRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use super::tools::human_size;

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
const TERMINALS: &[&str] = &["cmd", "powershell", "powershell_ise", "pwsh", "windowsterminal", "wt", "conhost", "openconsole", "bash", "wsl", "wslhost", "mintty", "python", "pythonw", "py", "node", "ssh"];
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
    win::windows()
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

/// `wanted`: a window id from list_windows, a program name or part of a title.
/// Several fit: the one nearest the top of the screen.
pub fn pick_window(windows: &[WindowInfo], wanted: &str) -> Result<Target, String> {
    let wanted = wanted.trim().trim_start_matches('#').to_lowercase();
    let id = wanted.parse::<isize>().ok();
    let program = stem(&wanted);
    let found = windows
        .iter()
        .find(|w| Some(w.hwnd) == id)
        .or_else(|| windows.iter().find(|w| w.process == program))
        // "Word" is winword, even with a "WordPress" tab open above it.
        .or_else(|| windows.iter().find(|w| w.process.contains(&program)));
    let found = match found {
        Some(window) => Some(window),
        None => window_by_title(windows, &wanted)?,
    };
    let window = found.ok_or_else(|| format!("Kein offenes Fenster passt zu „{wanted}“. Läuft die App nicht, startet open_app sie."))?;
    let name: String = window.title.chars().take(60).collect();
    Ok(Target { hwnd: window.hwnd, pid: window.pid, label: format!("{name} ({})", window.process) })
}

/// By title: the exact one, one starting with it, or one containing it, as long
/// as that can't be two programs (a browser tab about the app, beside the app).
fn window_by_title<'a>(windows: &'a [WindowInfo], wanted: &str) -> Result<Option<&'a WindowInfo>, String> {
    let titled = |fits: &dyn Fn(&str) -> bool| windows.iter().filter(|w| fits(&w.title.to_lowercase())).collect::<Vec<_>>();
    let mut found = titled(&|title| title == wanted);
    if found.is_empty() {
        found = titled(&|title| title.starts_with(wanted));
    }
    if found.is_empty() {
        found = titled(&|title| title.contains(wanted));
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
    is_editor(label) || is_process(&label.to_lowercase(), &["excel", "powerpnt", "onenote", "obsidian", "notion", "wordpad", "sublime_text"])
}

/// A terminal or command line: Enter runs what was typed.
pub fn is_terminal(process_label: &str) -> bool {
    is_process(process_label, TERMINALS)
}

/// File Explorer, whose address bar runs what is typed into it.
pub fn is_explorer(process_label: &str) -> bool {
    is_process(process_label, &["explorer"])
}

/// Programs with a command line somewhere inside: an editor's terminal, the Start menu's search.
pub fn may_hold_a_command_line(process_label: &str) -> bool {
    const HOLDERS: &[&str] = &[
        "explorer", "searchhost", "startmenuexperiencehost", "code", "code - insiders", "vscodium", "cursor", "windsurf", "zed", "devenv", "idea64", "pycharm64", "webstorm64", "rider64", "clion64", "rustrover64", "goland64", "phpstorm64",
        "studio64", "sublime_text", "putty", "tabby", "warp", "wezterm-gui", "alacritty", "hyper", "termius", "mobaxterm", "trae", "kiro", "antigravity", "notepad++", "taskmgr", "powertoys.powerlauncher",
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
            0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F => ctrl == alt,
            _ => false,
        }
    }
}

/// "ctrl+shift+w", "enter", "f5". The Windows key is refused: with it, keys
/// would reach Windows itself (Run, Start) instead of the chosen window.
pub fn parse_combo(raw: &str) -> Result<Combo, String> {
    let mut modifiers = Vec::new();
    let mut key = None;
    for part in raw.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" | "strg" => modifiers.push(0x11),
            "shift" => modifiers.push(0x10),
            "alt" => modifiers.push(0x12),
            "win" | "windows" | "meta" | "cmd" | "super" => return Err("Die Windows-Taste geht nicht: Tasten kommen nur im gewählten Fenster an".into()),
            _ if key.is_some() => return Err(format!("„{raw}“ hat mehr als eine Haupttaste")),
            name => key = Some(key_code(name).ok_or_else(|| format!("Die Taste „{name}“ kennt NOVA nicht"))?),
        }
    }
    let (key, extended) = key.ok_or_else(|| format!("In „{raw}“ fehlt die Haupttaste"))?;
    Ok(Combo { modifiers, key, extended })
}

fn key_code(name: &str) -> Option<(u16, bool)> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'a'..='z' => Some((c.to_ascii_uppercase() as u16, false)),
            '0'..='9' => Some((c as u16, false)),
            _ => None,
        };
    }
    if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some((0x6F + number, false));
    }
    // The number pad: Blender's views (num1 front, num3 side, num7 top) and others.
    if let Some(digit) = name.strip_prefix("num").and_then(|n| n.parse::<u16>().ok()).filter(|n| *n <= 9) {
        return Some((0x60 + digit, false));
    }
    Some(match name {
        "numdecimal" => (0x6E, false),
        "numplus" => (0x6B, false),
        "numminus" => (0x6D, false),
        "nummultiply" => (0x6A, false),
        "numdivide" => (0x6F, true),
        "enter" | "return" => (0x0D, false),
        "esc" | "escape" => (0x1B, false),
        "tab" => (0x09, false),
        "space" => (0x20, false),
        "backspace" => (0x08, false),
        "delete" | "del" => (0x2E, true),
        "insert" | "ins" => (0x2D, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "pageup" => (0x21, true),
        "pagedown" => (0x22, true),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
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
/// "&Speichern unter..." are the same.
fn plain_name(name: &str) -> String {
    name.replace('&', "").replace(['…', '\u{a0}'], " ").split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', ':', ' ']).to_lowercase()
}

/// The control a name means: the same words, then one that begins with them, then one that has
/// them somewhere. What can be clicked goes first, and the smaller of two.
pub fn closest_control<'a>(controls: impl Iterator<Item = (&'static str, &'a str, (i32, i32, i32, i32))>, name: &str) -> Option<usize> {
    let wanted = plain_name(name);
    if wanted.is_empty() {
        return None;
    }
    let fits = |name: &str| {
        let name = plain_name(name);
        if name == wanted {
            return Some(0);
        }
        // "Datei" begins "Datei speichern" as a whole word, before "Dateien".
        let whole = |rest: &str| rest.starts_with(|c: char| !c.is_alphanumeric());
        match name.strip_prefix(&wanted) {
            Some(rest) if whole(rest) => Some(1),
            Some(_) => Some(2),
            None => name.contains(&wanted).then_some(3),
        }
    };
    controls.enumerate().filter(|(_, (_, _, rect))| rect.2 > 0 && rect.3 > 0).filter_map(|(i, (kind, name, rect))| Some(((fits(name)?, !can_be_clicked(kind), i64::from(rect.2) * i64::from(rect.3)), i))).min().map(|(_, i)| i)
}

/// What has the keyboard right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focused {
    /// Text can be written there.
    pub writes: bool,
    pub secret: bool,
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

pub use win::{comes_up, dialog_in_front, erase, fills_display, focused, half_of_screen, has_tabs, own_in_front, scaling_of, act_on, control_at, controls, element_bounds, installed_programs, page_elements, press_combo, read_window, scroll_page, search_field, send_input, show_quietly, startup_programs, steam_folder, type_text, use_element, use_page_element, window_action, windows, Control, SearchField};

/// The kinds of control a click does something with.
pub fn can_be_clicked(kind: &str) -> bool {
    matches!(kind, "button" | "checkbox" | "dropdown" | "input" | "link" | "item" | "menu" | "radio" | "slider" | "tab" | "tree" | "cell")
}

/// How a web page names its search field (NOVA Live types into it).
const SEARCH_FIELD_NAMES: &[&str] = &["such", "search", "find", "durchsuch"];

#[cfg(windows)]
mod win {
    use std::time::{Duration, Instant};

    use windows::core::{w, Interface, BOOL, BSTR, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationRangeValuePattern, IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
        IUIAutomationValuePattern, ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount, ToggleState_On, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
        IUIAutomationCacheRequest, IUIAutomationExpandCollapsePattern, IUIAutomationScrollItemPattern, UIA_ExpandCollapsePatternId, UIA_ScrollItemPatternId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_ValueValuePropertyId, UIA_RangeValuePatternId, UIA_ScrollPatternId, UIA_ScrollPatternNoScroll, UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, MOUSEINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumChildWindows, EnumWindows, FindWindowExW, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
        PostMessageW, SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync, GA_ROOT, GUITHREADINFO, SMTO_ABORTIFHUNG, SHOW_WINDOW_CMD, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT, GW_OWNER, SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WM_CLOSE,
        WINDOW_EX_STYLE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_THICKFRAME,
    };

    use super::{closest_control, Combo, Focused, PageScroll, Target, WindowInfo, WindowVerb, MAX_ELEMENTS, MAX_LOOKED_AT};

    /// So many controls are looked at in one window.
    const MOST_CONTROLS: i32 = 1500;
    /// Web pages are long; `page_lines` cuts what goes to the model.
    const MAX_PAGE_ELEMENTS: usize = 1500;

    fn handle(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    fn process_name(pid: u32) -> String {
        // SAFETY: the handle is closed below; the buffer outlives the call.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let done = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            if done.is_err() {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buffer[..len as usize]);
            super::stem(path.rsplit('\\').next().unwrap_or_default())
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

    /// The windows a person sees (top of the screen first), without NOVA's own.
    pub fn windows() -> Vec<WindowInfo> {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the Vec below, alive for the whole EnumWindows call.
            unsafe { (*(list.0 as *mut Vec<isize>)).push(window.0 as isize) };
            BOOL(1)
        }
        let mut raw: Vec<isize> = Vec::new();
        // SAFETY: the callback only pushes into `raw`, which outlives the call.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut raw as *mut Vec<isize> as isize)) };
        // SAFETY: plain queries on handles; a window that has gone away just fails them.
        let foreground = unsafe { GetForegroundWindow() }.0 as isize;
        raw.into_iter()
            .filter_map(|id| unsafe {
                let window = handle(id);
                if !IsWindowVisible(window).as_bool() || GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.0.is_null()) || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                    return None;
                }
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), size_of::<u32>() as u32);
                if cloaked != 0 {
                    return None;
                }
                let mut buffer = [0u16; 256];
                let len = GetWindowTextW(window, &mut buffer);
                let title = String::from_utf16_lossy(&buffer[..len.max(0) as usize]);
                if title.trim().is_empty() {
                    return None;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(window, Some(&mut pid));
                if pid == std::process::id() {
                    return None;
                }
                let app_pid = app_inside_frame(window, pid);
                Some(WindowInfo { hwnd: id, title, process: process_name(app_pid), pid, app_pid, hung: IsHungAppWindow(window).as_bool(), minimized: IsIconic(window).as_bool(), foreground: id == foreground })
            })
            .collect()
    }

    /// Asks every window of these processes to close; how many were asked.
    pub fn close_windows_of(pids: &[u32]) -> usize {
        let targets: Vec<WindowInfo> = windows().into_iter().filter(|w| pids.contains(&w.pid) || pids.contains(&w.app_pid)).collect();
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

    fn is_foreground(window: HWND) -> bool {
        // SAFETY: plain queries.
        unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) == window }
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
        // Attaching to its input would drop keys still on their way to it. Minimized with no other
        // window to go to, it can still count as the one in front.
        // SAFETY: a plain query.
        if is_foreground(window) && !unsafe { IsIconic(window) }.as_bool() {
            return Ok(());
        }
        // SAFETY: the thread input is detached again right after; handles are only queried.
        unsafe {
            if IsIconic(window).as_bool() {
                show(window, SW_RESTORE);
            }
        }
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1600) {
            ask_for_front(window);
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_millis(320) {
                if is_foreground(window) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Err("Windows hat NOVA das Fenster nicht nach vorn holen lassen, darum wurde nichts getippt. Klick es einmal an.".into())
    }

    /// Puts text where the cursor is in one piece, if that is one of Windows' own text fields (its
    /// editor, forms of older programs). They take it as one step to undo, and no character gets
    /// lost on the way as with keys. False: it isn't one, or it didn't take it.
    fn insert(window: HWND, text: &str) -> bool {
        const EM_REPLACESEL: u32 = 0x00C2;
        let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let mut class = [0u16; 64];
        // SAFETY: queries into buffers of the right size; Windows copies the text over to the other
        // program for this message, and it outlives the call, which waits at most three seconds.
        unsafe {
            if GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut info).is_err() || info.hwndFocus.is_invalid() {
                return false;
            }
            let length = GetClassNameW(info.hwndFocus, &mut class).max(0) as usize;
            if !takes_text(&String::from_utf16_lossy(&class[..length])) {
                return false;
            }
            SendMessageTimeoutW(info.hwndFocus, EM_REPLACESEL, WPARAM(1), LPARAM(wide.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None).0 != 0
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

    /// Puts a window there. One that doesn't answer is only told to: SetWindowPos waits for it as
    /// ShowWindow does.
    fn put(window: HWND, (x, y, width, height): (i32, i32, i32, i32)) -> Result<(), String> {
        // SAFETY: plain calls on a handle that was just checked.
        unsafe {
            let wait = if IsHungAppWindow(window).as_bool() { SWP_ASYNCWINDOWPOS } else { SET_WINDOW_POS_FLAGS(0) };
            SetWindowPos(window, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE | wait).map_err(|e| format!("Windows hat das Fenster nicht bewegt: {e}"))
        }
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

    /// Minimizes, maximizes or restores a window, and looks whether it did: a program with
    /// administrator rights ignores what NOVA asks, without saying so.
    fn change(window: HWND, how: SHOW_WINDOW_CMD) -> Result<(), String> {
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
        let asked = Instant::now();
        while now() == before && rect_of(window) == place {
            if asked.elapsed() > Duration::from_millis(1500) {
                return Err("Das Fenster lässt sich von NOVA gerade nicht ändern. Vielleicht läuft das Programm mit Administratorrechten, oder es antwortet nicht.".into());
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(())
    }

    pub fn window_action(target: &Target, verb: WindowVerb) -> Result<(), String> {
        let window = check(target)?;
        // SAFETY: plain calls on a checked handle.
        let (small, large) = unsafe { (IsIconic(window).as_bool(), IsZoomed(window).as_bool()) };
        match verb {
            WindowVerb::Focus => bring_to_front(window)?,
            WindowVerb::Minimize => change(window, SW_MINIMIZE)?,
            WindowVerb::Maximize => change(window, SW_MAXIMIZE)?,
            WindowVerb::Restore => change(window, SW_RESTORE)?,
            // SAFETY: posting to a handle is safe even if it has just gone away.
            WindowVerb::Close => unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| e.to_string())?,
            WindowVerb::Place { x, y, width, height } => {
                if small || large {
                    show(window, SW_RESTORE);
                }
                put(window, (x, y, width, height))?;
                // Discord, Spotify and others don't get as narrow as half a (scaled) screen: on the
                // right they would hang over its edge.
                // SAFETY: a plain query. One that doesn't answer hasn't moved yet.
                let moved = !unsafe { IsHungAppWindow(window) }.as_bool();
                if let (true, Some((_, _, wide, high)), Some((_, work))) = (moved, rect_of(window), display_at(x + width / 2, y + height / 2)) {
                    let left = super::beside(x, width, wide, work.left);
                    if left != x {
                        put(window, (left, y, wide, high))?;
                    }
                }
            }
            WindowVerb::MoveTo { x, y, width, height } => {
                // A game or a video over the whole display is that on the other one as well.
                let full = !small && !large && fills_display(target.hwnd);
                if small || large {
                    show(window, SW_RESTORE);
                    // A minimized one that was maximized before is that again now.
                    // SAFETY: a plain query.
                    if small && unsafe { IsZoomed(window) }.as_bool() {
                        show(window, SW_RESTORE);
                    }
                }
                let area = display_at(x + width / 2, y + height / 2).map(|(all, work)| if full { all } else { work });
                let area = area.map_or((x, y, width, height), |r| (r.left, r.top, r.right - r.left, r.bottom - r.top));
                let fit = |now: (i32, i32, i32, i32)| if full { area } else { super::centered((now.2, now.3), area) };
                let gone = || format!("{} wurde inzwischen geschlossen", target.label);
                // Its size where it fits, centered on the other display.
                let now = rect_of(window).ok_or_else(gone)?;
                let there = fit(now);
                let scaling = scaling_of(target.hwnd);
                put(window, there)?;
                // It grows by itself when it gets to a display with a larger scaling, and would
                // hang over its edges.
                if scaling_of(target.hwnd) != scaling {
                    let asked = Instant::now();
                    while rect_of(window).is_some_and(|now| (now.2, now.3) == (there.2, there.3)) && asked.elapsed() < Duration::from_millis(400) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let now = rect_of(window).ok_or_else(gone)?;
                    put(window, fit(now))?;
                }
                if large {
                    show(window, SW_MAXIMIZE);
                }
            }
        }
        Ok(())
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
        bring_to_front(window)?;
        // The app needs a moment before it takes keys.
        std::thread::sleep(Duration::from_millis(120));
        // SECURITY: a terminal window holds several tabs (Windows Terminal); what is typed
        // goes to the tab in front, so that must still be the one NOVA picked.
        let terminal = super::is_terminal(&target.label);
        let other_tab = || terminal && !super::same_tab(&window_title(window), &target.label);
        let mut sent = 0;
        for _ in 0..repeat {
            for combo in combos {
                // A window that closed itself (the last tab) is done, not an error.
                if sent > 0 && check(target).is_err() {
                    return Ok(sent);
                }
                if !is_foreground(window) {
                    return Err(format!("Nach {sent} Tasten angehalten: Ein anderes Fenster kam nach vorn"));
                }
                if other_tab() {
                    return Err(format!("Nach {sent} Tasten angehalten: In {} kam ein anderer Tab nach vorn", target.label));
                }
                send(&combo_events(combo))?;
                sent += 1;
                std::thread::sleep(Duration::from_millis(70));
            }
        }
        if let Some(text) = text {
            if !is_foreground(window) {
                return Err("Vor dem Tippen angehalten: Ein anderes Fenster kam nach vorn".into());
            }
            if other_tab() {
                return Err(format!("Vor dem Tippen angehalten: In {} ist ein anderer Tab vorn", target.label));
            }
            let typed = |part: &str| -> Vec<INPUT> { part.encode_utf16().flat_map(|unit| [key(0, unit, KEYEVENTF_UNICODE), key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect() };
            if terminal {
                send(&typed(text))?;
            } else if !insert(window, text) {
                // One after the other: some apps ask for a character only when they get to it, and
                // after a burst every one of them is the last ("rrrrr").
                let text = text.replace("\r\n", "\n");
                let writes = super::is_editor(&target.label);
                for (i, c) in text.chars().enumerate() {
                    if i % 16 == 15 && !is_foreground(window) {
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
        bring_to_front(window)?;
        std::thread::sleep(Duration::from_millis(80));
        let mut left = characters.min(super::MAX_TEXT as u32 + 2);
        while left > 0 {
            if !is_foreground(window) {
                return Err("Beim Löschen angehalten: Ein anderes Fenster kam nach vorn".into());
            }
            let now = left.min(10);
            let events: Vec<INPUT> = (0..now).flat_map(|_| [key(VK_BACK, 0, KEYBD_EVENT_FLAGS(0)), key(VK_BACK, 0, KEYEVENTF_KEYUP)]).collect();
            send(&events)?;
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
            for property in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_IsOffscreenPropertyId] {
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

    /// Every element of interest in the window: (kind, name, value, element). More than `most`:
    /// what is in view before what isn't.
    #[allow(clippy::type_complexity)]
    fn elements(target: &Target, most: usize) -> Result<Vec<(String, String, Option<String>, IUIAutomationElement)>, String> {
        let window = check(target)?;
        let automation = automation()?;
        let fail = |e: windows::core::Error| format!("{} ließ sich nicht lesen: {e}", target.label);
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            let root = automation.ElementFromHandle(window).map_err(fail)?;
            let all = root.FindAllBuildCache(TreeScope_Descendants, &automation.CreateTrueCondition().map_err(fail)?, &along(&automation).map_err(fail)?).map_err(fail)?;
            let mut found = Vec::new();
            for index in 0..all.Length().map_err(fail)?.min(MAX_LOOKED_AT as i32) {
                let Ok(element) = all.GetElement(index) else { continue };
                let Some((kind, name, value, away)) = read_along(&element, 160) else { continue };
                found.push((away, (kind, name, value, element)));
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
            Ok(found.into_iter().map(|(_, element)| element).collect())
        }
    }

    /// One control a person sees in a window: what it is, where it is, and how to work it
    /// without the mouse. (`elements` asks each one by itself; these come all at once.)
    pub struct Control {
        /// As in `kind_name`; empty for frames, pictures and the like.
        pub kind: &'static str,
        pub name: String,
        /// The program's own name for it, the same in every language.
        pub id: String,
        /// Left, top, width, height in screen pixels.
        pub rect: (i32, i32, i32, i32),
        element: IUIAutomationElement,
    }

    impl Control {
        /// Presses it, whatever kind it is.
        pub fn press(&self) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht drücken: {e}", self.name);
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    return pattern.Invoke().map_err(fail);
                }
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                    return pattern.Select().map_err(fail);
                }
                let pattern = self.element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).map_err(fail)?;
                pattern.Toggle().map_err(fail)
            }
        }

        /// A tool or an option: chosen afterwards, whatever it was before.
        pub fn switch_on(&self) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht wählen: {e}", self.name);
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                    return if pattern.CurrentToggleState().is_ok_and(|state| state == ToggleState_On) { Ok(()) } else { pattern.Toggle().map_err(fail) };
                }
                if let Ok(pattern) = self.element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                    return if pattern.CurrentIsSelected().is_ok_and(|on| on.as_bool()) { Ok(()) } else { pattern.Select().map_err(fail) };
                }
            }
            self.press()
        }

        /// Moves a slider, as far as it goes.
        pub fn set(&self, value: f64) -> Result<(), String> {
            let fail = |e: windows::core::Error| format!("„{}“ ließ sich nicht verstellen: {e}", self.name);
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                let pattern = self.element.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId).map_err(fail)?;
                let (low, high) = (pattern.CurrentMinimum().map_err(fail)?, pattern.CurrentMaximum().map_err(fail)?);
                pattern.SetValue(value.clamp(low, high.max(low))).map_err(fail)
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

    /// What the program shows above that window: an open menu or list is a window of its own.
    fn popups(window: HWND, pid: u32) -> Vec<HWND> {
        let mut found = Vec::new();
        // SAFETY: plain queries; a window that goes away meanwhile ends the walk.
        unsafe {
            let mut next = GetTopWindow(None).ok();
            for _ in 0..400 {
                let Some(above) = next.filter(|above| *above != window && !above.0.is_null()) else { break };
                let (mut owner, mut rect) = (0u32, windows::Win32::Foundation::RECT::default());
                GetWindowThreadProcessId(above, Some(&mut owner));
                if owner == pid && IsWindowVisible(above).as_bool() && GetWindowRect(above, &mut rect).is_ok() && rect.right - rect.left > 20 && rect.bottom - rect.top > 12 && !cloaked(above) {
                    found.push(above);
                }
                next = GetWindow(above, GW_HWNDNEXT).ok();
            }
        }
        found.truncate(4);
        found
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
            for property in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId] {
                wanted.AddProperty(property).map_err(fail)?;
            }
            let on_view = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &windows::Win32::System::Variant::VARIANT::from(false)).map_err(fail)?;
            let mut found = Vec::new();
            for root in popups(window, target.pid).into_iter().chain([window]) {
                let all = match automation.ElementFromHandle(root).and_then(|root| root.FindAllBuildCache(TreeScope_Descendants, &on_view, &wanted)) {
                    Ok(all) => all,
                    Err(problem) if root == window => return Err(fail(problem)),
                    Err(_) => continue,
                };
                for index in 0..all.Length().map_err(fail)?.min(MOST_CONTROLS) {
                    let Ok(element) = all.GetElement(index) else { continue };
                    if element.CachedIsEnabled().is_ok_and(|on| !on.as_bool()) {
                        continue;
                    }
                    let Ok(rect) = element.CachedBoundingRectangle() else { continue };
                    found.push(Control {
                        kind: element.CachedControlType().ok().and_then(|id| kind_name(id.0)).unwrap_or_default(),
                        name: element.CachedName().map(|n| n.to_string().chars().take(160).collect()).unwrap_or_default(),
                        id: element.CachedAutomationId().map(|n| n.to_string()).unwrap_or_default(),
                        rect: (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top),
                        element,
                    });
                }
            }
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
                    return Some(Control { kind, name, id: String::new(), rect: (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top), element });
                }
                element = up.GetParentElement(&element).ok()?;
            }
            None
        }
    }

    pub fn read_window(target: &Target) -> Result<Vec<(String, String, Option<String>)>, String> {
        Ok(elements(target, MAX_ELEMENTS)?.into_iter().map(|(kind, name, value, _)| (kind, name, value)).collect())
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
                return Err("Der Browser zeigt keine Seite, die NOVA lesen kann.".into());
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
        let lower = name.to_lowercase();
        let found = page_found(target)?;
        let fits = |exact: bool| found.iter().filter(|(k, n, ..)| k != "document" && kind.is_none_or(|kind| kind == k) && if exact { n.to_lowercase() == lower } else { n.to_lowercase().contains(&lower) }).collect::<Vec<_>>();
        let exact = fits(true);
        let candidates = if exact.is_empty() { fits(false) } else { exact };
        let (_, name_found, _, element) = *candidates.get(nth).ok_or_else(|| format!("Auf der Seite gibt es kein „{name}“. Was da ist, zeigt browser_read."))?;
        if let Some(why) = super::refused_on_page(name_found, text.is_some()) {
            return Err(why);
        }
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            if let Some(text) = text {
                if element.CurrentIsPassword().is_ok_and(|secret| secret.as_bool()) {
                    return Err("Das ist ein Passwortfeld. Das füllst du selbst aus.".into());
                }
                let pattern = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| format!("In „{name_found}“ lässt sich nichts eintragen"))?;
                pattern.SetValue(&BSTR::from(text)).map_err(|e| format!("„{name_found}“ ließ sich nicht ausfüllen: {e}"))?;
                if submit {
                    send_input(target, &[], 1, None)?;
                    let _ = element.SetFocus();
                    send_input(target, &[super::parse_combo("enter")?], 1, None)?;
                    return Ok(format!("„{name_found}“ ausgefüllt und abgeschickt"));
                }
                return Ok(format!("„{name_found}“ ausgefüllt"));
            }
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                pattern.Invoke().map_err(|e| format!("„{name_found}“ ließ sich nicht drücken: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                pattern.Toggle().map_err(|e| format!("„{name_found}“ ließ sich nicht umschalten: {e}"))?;
            } else {
                return Err(format!("„{name_found}“ lässt sich von außen nicht drücken."));
            }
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
            let wanted = automation.CreateCacheRequest().map_err(fail)?;
            for property in [UIA_NamePropertyId, UIA_IsPasswordPropertyId, UIA_IsOffscreenPropertyId, UIA_IsEnabledPropertyId] {
                wanted.AddProperty(property).map_err(fail)?;
            }
            loop {
                // In a browser only the page itself: its address bar is a "Suchleiste" too.
                let root = if is_browser { page_root(&automation, window).ok().flatten() } else { automation.ElementFromHandle(window).ok() };
                let mut best: Option<(bool, SearchField)> = None;
                if let Some(all) = root.and_then(|root| root.FindAllBuildCache(TreeScope_Descendants, &fields, &wanted).ok()) {
                    for index in 0..all.Length().unwrap_or(0).min(300) {
                        let Ok(element) = all.GetElement(index) else { continue };
                        let name = element.CachedName().map(|n| n.to_string()).unwrap_or_default();
                        let lower = name.to_lowercase();
                        let secret = element.CachedIsPassword().is_ok_and(|secret| secret.as_bool());
                        let off = element.CachedIsEnabled().is_ok_and(|on| !on.as_bool());
                        if secret || off || !super::SEARCH_FIELD_NAMES.iter().any(|word| lower.contains(word)) || super::refused_on_page(&name, true).is_some() {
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
                // Browsers and apps made of web pages only build this once someone has asked.
                if asked.elapsed() > Duration::from_millis(if is_browser { 1600 } else { 700 }) {
                    return Err(NONE.into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }

    impl SearchField {
        /// Writes the words into the field; `submit` sends them with Enter.
        pub fn fill(&self, target: &Target, text: &str, submit: bool) -> Result<(), String> {
            check(target)?;
            // SAFETY: COM calls on interfaces owned here.
            unsafe {
                let pattern = self.element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| format!("In „{}“ lässt sich nichts eintragen", self.name))?;
                pattern.SetValue(&BSTR::from(text)).map_err(|e| format!("„{}“ ließ sich nicht ausfüllen: {e}", self.name))?;
                if submit {
                    let _ = self.element.SetFocus();
                    send_input(target, &[super::parse_combo("enter")?], 1, None)?;
                }
            }
            Ok(())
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

    /// What has the keyboard: whether text can be written there, and whether it is a password.
    pub fn focused(patience: Duration) -> Option<Focused> {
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
            let writes = match kind {
                "input" => locked != Some(true),
                "dropdown" | "document" | "" => locked == Some(false),
                _ => false,
            };
            Some(Focused { writes, secret, name })
        }
    }

    /// The left or right half of the display the window is on, without the taskbar: x, y, width,
    /// height. Windows draws an unseen border around a window; it goes over the edge.
    pub fn half_of_screen(target: &Target, right: bool) -> Option<(i32, i32, i32, i32)> {
        use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;
        let window = check(target).ok()?;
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

    fn in_front() -> Option<(HWND, u32)> {
        // SAFETY: plain queries.
        unsafe {
            let window = GetAncestor(GetForegroundWindow(), GA_ROOT);
            let mut pid = 0u32;
            (!window.is_invalid() && GetWindowThreadProcessId(window, Some(&mut pid)) != 0 && IsWindowVisible(window).as_bool()).then_some((window, pid))
        }
    }

    /// A program's dialog that is in front of its window ("Speichern unter", "Änderungen
    /// speichern?"): `windows` doesn't list those, and the keyboard is in it.
    pub fn dialog_in_front() -> Option<Target> {
        let (window, pid) = in_front()?;
        // SAFETY: a plain query.
        let owned = unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
        // Windows' own questions for a password or for more rights are the user's alone.
        let locked = ["credentialuibroker", "consent"].contains(&app_of(window.0 as isize).as_str());
        (owned && !locked && pid != std::process::id()).then(|| Target { hwnd: window.0 as isize, pid, label: format!("{} ({})", window_title(window), app_of(window.0 as isize)) })
    }

    /// NOVA's own main window, if the user has that in front.
    pub fn own_in_front() -> Option<Target> {
        let (window, pid) = in_front()?;
        (pid == std::process::id() && window_title(window) == super::OWN_TITLE).then(|| Target { hwnd: window.0 as isize, pid, label: format!("{} (nova)", super::OWN_TITLE) })
    }

    /// What starts with Windows, by the names Windows lists it under.
    pub fn startup_programs() -> Vec<String> {
        let mut names = Vec::new();
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            let mut key = HKEY::default();
            // SAFETY: valid strings and out pointers; the opened key is closed.
            unsafe {
                if RegOpenKeyExW(hive, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run"), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                    continue;
                }
                for index in 0.. {
                    let mut name = [0u16; 256];
                    let mut len = name.len() as u32;
                    if RegEnumValueW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                        break;
                    }
                    names.push(String::from_utf16_lossy(&name[..len as usize]));
                }
                let _ = RegCloseKey(key);
            }
        }
        names
    }

    /// Shows a minimized window without taking the focus (`visible`), or minimizes
    /// it again, also without. Apps often ignore clicks from outside while minimized.
    pub fn show_quietly(target: &Target, visible: bool) -> Result<(), String> {
        let window = check(target)?;
        // SAFETY: a window handle checked just now; these flags never activate it.
        let _ = unsafe { ShowWindow(window, if visible { SW_SHOWNOACTIVATE } else { SW_SHOWMINNOACTIVE }) };
        Ok(())
    }

    /// Presses (or with `text`, fills) the element `pick` chooses from the window's
    /// elements, without bringing the window to the front. None if it chooses none.
    #[allow(clippy::type_complexity)]
    pub fn act_on(target: &Target, pick: &dyn Fn(&[(String, String, Option<String>)]) -> Option<usize>, text: Option<&str>) -> Result<Option<String>, String> {
        let found = elements(target, MAX_LOOKED_AT)?;
        let listed: Vec<(String, String, Option<String>)> = found.iter().map(|(kind, name, value, _)| (kind.clone(), name.clone(), value.clone())).collect();
        let Some((_, name, _, element)) = pick(&listed).and_then(|index| found.get(index)) else { return Ok(None) };
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            if let Some(text) = text {
                let pattern = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| format!("In „{name}“ lässt sich nichts eintragen"))?;
                pattern.SetValue(&BSTR::from(text)).map_err(|e| format!("„{name}“ ließ sich nicht ausfüllen: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                pattern.Invoke().map_err(|e| format!("„{name}“ ließ sich nicht drücken: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                pattern.Toggle().map_err(|e| format!("„{name}“ ließ sich nicht umschalten: {e}"))?;
            } else {
                return Err(format!("„{name}“ lässt sich von außen nicht drücken"));
            }
        }
        Ok(Some(name.clone()))
    }

    /// Where an element is on screen (1.13: pointing at it, clicking it with the mouse):
    /// (kind, name, left, top, width, height) in physical screen pixels.
    pub fn element_bounds(target: &Target, name: &str, kind: Option<&str>, nth: usize) -> Result<(String, String, i32, i32, i32, i32), String> {
        if let Some(control) = in_view(target, name, kind, nth) {
            let (left, top, width, height) = control.rect;
            return Ok((control.kind.to_string(), control.name, left, top, width, height));
        }
        let (kind_found, name_found, element) = anywhere(target, name, kind, nth)?;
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
        Ok((kind_found, name_found, left, top, width, height))
    }

    /// The control that is meant, if it is on view: also in the window's open menus.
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
        let wanted = super::plain_name(name);
        let found = elements(target, MAX_LOOKED_AT)?;
        let fits = |exact: bool| found.iter().filter(|(k, n, ..)| kind.is_none_or(|kind| kind == k) && if exact { super::plain_name(n) == wanted } else { super::plain_name(n).contains(&wanted) }).collect::<Vec<_>>();
        let exact = fits(true);
        let candidates = if exact.is_empty() { fits(false) } else { exact };
        let (kind, name, _, element) = *candidates.get(nth).ok_or_else(|| format!("„{name}“ gibt es in {} nicht. Was da ist, zeigt read_window; oder look_at_screen und dann x und y.", target.label))?;
        Ok((kind.clone(), name.clone(), element.clone()))
    }

    /// Presses a button, selects a tab or item, flips a checkbox, or fills a field.
    pub fn use_element(target: &Target, name: &str, kind: Option<&str>, nth: usize, text: Option<&str>) -> Result<String, String> {
        let (kind_found, name_found, element) = match in_view(target, name, kind, nth) {
            Some(control) => (control.kind.to_string(), control.name, control.element),
            None => anywhere(target, name, kind, nth)?,
        };
        // SAFETY: COM calls on interfaces owned here.
        unsafe {
            if let Some(text) = text {
                let pattern = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| format!("In „{name_found}“ lässt sich nichts eintragen. Vielleicht geht es mit send_input."))?;
                pattern.SetValue(&BSTR::from(text)).map_err(|e| format!("„{name_found}“ ließ sich nicht ausfüllen: {e}"))?;
                return Ok(format!("„{name_found}“ ausgefüllt"));
            }
            if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                pattern.Invoke().map_err(|e| format!("„{name_found}“ ließ sich nicht drücken: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                pattern.Select().map_err(|e| format!("„{name_found}“ ließ sich nicht auswählen: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                pattern.Toggle().map_err(|e| format!("„{name_found}“ ließ sich nicht umschalten: {e}"))?;
            } else if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                pattern.Expand().map_err(|e| format!("„{name_found}“ ließ sich nicht aufklappen: {e}"))?;
            } else {
                return Err(format!("„{name_found}“ ({kind_found}) lässt sich von außen nicht drücken. Klick es mit mouse (element) an."));
            }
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
    pub fn half_of_screen(_: &Target, _: bool) -> Option<(i32, i32, i32, i32)> { None }
    pub fn scaling_of(_: isize) -> f64 { 1.0 }
    pub fn fills_display(_: isize) -> bool { false }
    pub fn comes_up(_: isize) -> (bool, bool) { (true, false) }
    pub fn has_tabs(_: isize) -> bool { false }
    pub fn dialog_in_front() -> Option<Target> { None }
    pub fn own_in_front() -> Option<Target> { None }
    pub struct Control {
        pub kind: &'static str,
        pub name: String,
        pub id: String,
        pub rect: (i32, i32, i32, i32),
    }
    impl Control {
        pub fn press(&self) -> Result<(), String> { Err(NO.into()) }
        pub fn switch_on(&self) -> Result<(), String> { Err(NO.into()) }
        pub fn set(&self, _: f64) -> Result<(), String> { Err(NO.into()) }
    }
    pub fn controls(_: &Target, _: std::time::Duration) -> Result<Vec<Control>, String> { Err(NO.into()) }
    pub fn control_at(_: i32, _: i32, _: std::time::Duration) -> Option<Control> { None }
    pub fn startup_programs() -> Vec<String> { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(hwnd: isize, title: &str, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: title.into(), process: process.into(), pid: hwnd as u32, app_pid: hwnd as u32, hung: false, minimized: false, foreground: false }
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
    }

    #[test]
    fn writes_a_page_for_the_model() {
        let element = |kind: &str, name: &str, value: Option<&str>| (kind.to_string(), name.to_string(), value.map(str::to_string));
        let text = page_lines(&[element("document", "Shop", Some("https://shop.example/")), element("text", "Preis", None), element("text", "Preis", None), element("link", "Weiter", Some("https://shop.example/2")), element("button", "Filter", None)]);
        assert_eq!(text, "Page: Shop (https://shop.example/)\nPreis\n[link] Weiter -> https://shop.example/2\n[button] Filter");
        assert!(page_lines(&[element("text", &"x".repeat(LONGEST_PAGE + 5), None)]).ends_with("the page goes on]"));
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
