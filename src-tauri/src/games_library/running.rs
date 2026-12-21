//! Which of the library's games run right now: a running program whose file lies inside one of
//! a game's folders. When one game's folder lies inside another's, the deeper one wins. Helpers
//! that run beside a game or stay behind (crash reporters, installers, updaters) don't count,
//! nor does a game that was closed but rests in the tray (Roblox does): it has no window left,
//! and starting it again is how it comes back.
//!
//! Read only while the Start screen is open (the page asks every few seconds): one look at the
//! process list, each program's path and the open windows, nothing kept.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Parts of program names (lower case) that never mean the game itself.
const HELPERS: &[&str] = &["unins", "redist", "setup", "installer", "updater", "report", "dxsetup", "dotnet", "cefprocess", "webhelper"];
/// What stands beside "crash" in the name of a crash reporter; "CrashBandicoot.exe" is a game.
const CRASH_HELPERS: &[&str] = &["handler", "helper", "pad", "dump", "send", "upload", "client", "monitor", "service", "process", "catch", "message", "msg"];
/// A game this young may still be loading, without a window yet.
pub const LOADING: std::time::Duration = std::time::Duration::from_secs(120);

/// A folder as text to compare: lower case, backslashes, one at the end. None for a drive
/// alone or nothing: far too wide to mean one game.
pub fn folder_key(path: &Path) -> Option<String> {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let text = text.trim().trim_end_matches('\\');
    let (_, rest) = text.split_once('\\')?;
    (!rest.is_empty() && !text.contains("\\..\\") && !text.ends_with("\\..")).then(|| format!("{text}\\"))
}

/// Folders a game's folder must never be or contain (Windows, the program folders, the user's
/// own): a game "installed" there would count every program in them as the game.
pub fn wide_folders() -> Vec<String> {
    let mut wide: Vec<String> = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "LOCALAPPDATA", "APPDATA", "USERPROFILE", "PUBLIC"]
        .iter()
        .filter_map(std::env::var_os)
        .filter_map(|dir| folder_key(Path::new(&dir)))
        .collect();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        for inner in ["Documents", "Desktop", "Downloads", "AppData", "OneDrive"] {
            wide.extend(folder_key(&Path::new(&home).join(inner)));
        }
    }
    wide
}

/// The game's folder is one of the wide folders, or lies above one.
pub fn too_wide(key: &str, wide: &[String]) -> bool {
    wide.iter().any(|folder| folder.starts_with(key))
}

/// The folders of each game that count, as keys (see `folder_key`).
pub fn game_folders(games: &[(String, Vec<PathBuf>)], wide: &[String]) -> Vec<(String, Vec<String>)> {
    games
        .iter()
        .map(|(id, roots)| (id.clone(), roots.iter().filter_map(|root| folder_key(root)).filter(|key| !too_wide(key, wide)).collect::<Vec<_>>()))
        .filter(|(_, keys)| !keys.is_empty())
        .collect()
}

pub fn is_helper(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_lowercase();
    HELPERS.iter().any(|part| name.contains(part)) || name == "crash.exe" || (name.contains("crash") && CRASH_HELPERS.iter().any(|part| name.contains(part)))
}

/// Each running program that is a game: game id → its process ids.
pub fn match_processes(processes: &[(u32, String)], games: &[(String, Vec<String>)]) -> HashMap<String, Vec<u32>> {
    let mut found: HashMap<String, Vec<u32>> = HashMap::new();
    for (pid, exe) in processes {
        let path = exe.replace('/', "\\").to_lowercase();
        if !path.ends_with(".exe") || is_helper(&path) {
            continue;
        }
        // The deepest folder the program lies in: a game inside another game's folder is itself.
        let owner = games.iter().flat_map(|(id, keys)| keys.iter().map(move |key| (id, key))).filter(|(_, key)| path.starts_with(key.as_str())).max_by_key(|(_, key)| key.len());
        if let Some((id, _)) = owner {
            found.entry(id.clone()).or_default().push(*pid);
        }
    }
    found
}

/// Without the games that only rest: none of their processes has a window, and none is young
/// enough to still be loading. `always`: games whose windows belong to Windows (Store apps).
pub fn awake(found: HashMap<String, Vec<u32>>, always: &HashSet<String>, windowed: &HashSet<u32>, loading: impl Fn(u32) -> bool) -> HashMap<String, Vec<u32>> {
    found.into_iter().filter(|(id, pids)| always.contains(id) || pids.iter().any(|pid| windowed.contains(pid)) || pids.iter().any(|&pid| loading(pid))).collect()
}

/// The ids of the games among `found`, sorted (an answer that only changes when the games do).
pub fn ids(found: &HashMap<String, Vec<u32>>) -> Vec<String> {
    found.keys().cloned().collect::<BTreeSet<_>>().into_iter().collect()
}

/// Every running program as (process id, full path of its file), without NOVA itself. Programs
/// Windows doesn't show the path of (protected or of other users) are left out.
#[cfg(windows)]
pub fn processes() -> Vec<(u32, String)> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::EnumProcesses;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut pids = vec![0u32; 4096];
    let mut bytes = 0u32;
    // SAFETY: the buffer and its size in bytes are passed together.
    if unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut bytes) }.is_err() {
        return Vec::new();
    }
    pids.truncate((bytes as usize / 4).min(pids.len()));
    let own = std::process::id();
    pids.into_iter()
        .filter(|&pid| pid != 0 && pid != own)
        .filter_map(|pid| {
            // SAFETY: a query on a process handle that is closed right away; the buffer outlives it.
            unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
                let mut buffer = [0u16; 1024];
                let mut len = buffer.len() as u32;
                let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).is_ok();
                let _ = CloseHandle(process);
                named.then(|| (pid, String::from_utf16_lossy(&buffer[..len as usize])))
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn processes() -> Vec<(u32, String)> {
    Vec::new()
}

/// The processes with a window on some desktop, minimized ones too (but not hidden ones, as a
/// program in the tray keeps).
#[cfg(windows)]
pub fn windowed() -> HashSet<u32> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible};
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        let mut area = RECT::default();
        // SAFETY: plain queries on a handle; `list` is the set below, alive for the whole call.
        unsafe {
            if IsWindowVisible(window).as_bool() && GetWindowRect(window, &mut area).is_ok() && area.right - area.left > 1 && area.bottom - area.top > 1 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(window, Some(&mut pid));
                (*(list.0 as *mut HashSet<u32>)).insert(pid);
            }
        }
        BOOL(1)
    }
    let mut found: HashSet<u32> = HashSet::new();
    // SAFETY: the callback only adds to `found`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut found as *mut HashSet<u32> as isize)) };
    found
}

#[cfg(not(windows))]
pub fn windowed() -> HashSet<u32> {
    HashSet::new()
}

/// Whether this process began less than `LOADING` ago (or Windows doesn't say when).
#[cfg(windows)]
pub fn loading(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let (mut began, mut ended, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: a query on a process handle that is closed right away; the times outlive it.
    let known = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let known = GetProcessTimes(process, &mut began, &mut ended, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(process);
        known
    };
    !known || young(u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime), std::time::SystemTime::now())
}

#[cfg(not(windows))]
pub fn loading(_pid: u32) -> bool {
    true
}

/// `began` in Windows' count: tenths of a microsecond since 1601.
fn young(began: u64, now: std::time::SystemTime) -> bool {
    const TO_1970: u64 = 11_644_473_600;
    let since_1970 = std::time::Duration::from_micros(began / 10).saturating_sub(std::time::Duration::from_secs(TO_1970));
    // A clock set back meanwhile: it can't be old for sure.
    now.duration_since(std::time::UNIX_EPOCH + since_1970).map_or(true, |age| age < LOADING)
}

/// Brings the top window of these processes to the front (as a click on its taskbar button
/// would). False when none of them has a window a person sees, or Windows refused.
pub fn bring_forward(pids: &[u32]) -> bool {
    use crate::agent::pc::{open_windows, window_action, Target, WindowVerb};
    let Some(window) = open_windows().into_iter().find(|w| pids.contains(&w.pid) || pids.contains(&w.app_pid)) else { return false };
    window_action(&Target { hwnd: window.hwnd, pid: window.pid, label: window.title.clone() }, WindowVerb::Focus).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_compare_as_lower_case_text() {
        assert_eq!(folder_key(Path::new("E:/Fortnite/")).as_deref(), Some("e:\\fortnite\\"));
        assert_eq!(folder_key(Path::new("C:\\XboxGames\\Forza Horizon 5\\Content")).as_deref(), Some("c:\\xboxgames\\forza horizon 5\\content\\"));
        assert_eq!(folder_key(Path::new("E:\\")), None, "a drive alone is no game's folder");
        assert_eq!(folder_key(Path::new("E:")), None);
        assert_eq!(folder_key(Path::new("")), None);
        assert_eq!(folder_key(Path::new("C:\\Games\\..")), None);
    }

    #[test]
    fn a_game_folder_may_not_be_windows_or_the_users_own() {
        let wide = vec!["c:\\program files (x86)\\".to_string(), "c:\\users\\luca\\appdata\\local\\".to_string(), "c:\\windows\\".to_string()];
        assert!(too_wide("c:\\program files (x86)\\", &wide));
        assert!(too_wide("c:\\users\\", &wide), "above a wide folder");
        assert!(!too_wide("c:\\program files (x86)\\steam\\steamapps\\common\\portal 2\\", &wide));
        assert!(!too_wide("c:\\users\\luca\\appdata\\local\\roblox\\versions\\version-1\\", &wide));
        let games = vec![("bad".to_string(), vec![PathBuf::from("C:\\Program Files (x86)")]), ("ok".to_string(), vec![PathBuf::from("C:\\Program Files (x86)"), PathBuf::from("D:\\Games\\Ok")])];
        assert_eq!(game_folders(&games, &wide), vec![("ok".to_string(), vec!["d:\\games\\ok\\".to_string()])]);
    }

    #[test]
    fn matches_running_programs_to_their_games() {
        let games = vec![
            ("steam:730".to_string(), vec!["c:\\steam\\steamapps\\common\\counter-strike global offensive\\".to_string()]),
            ("epic:Fortnite".to_string(), vec!["e:\\fortnite\\".to_string()]),
            // A game installed inside another game's folder.
            ("epic:Inner".to_string(), vec!["e:\\fortnite\\extras\\inner\\".to_string()]),
            ("minecraft:launcher".to_string(), vec!["c:\\program files (x86)\\minecraft launcher\\".to_string(), "c:\\users\\l\\appdata\\roaming\\.minecraft\\".to_string()]),
        ];
        let processes = vec![
            (10, "C:\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\bin\\win64\\cs2.exe".to_string()),
            (11, "C:\\Steam\\steam.exe".to_string()),
            (12, "E:\\Fortnite\\FortniteGame\\Binaries\\Win64\\FortniteClient-Win64-Shipping.exe".to_string()),
            (13, "E:\\Fortnite\\FortniteGame\\Binaries\\Win64\\CrashReportClient.exe".to_string()),
            (14, "E:\\Fortnite\\Extras\\Inner\\inner.exe".to_string()),
            (15, "C:\\Users\\L\\AppData\\Roaming\\.minecraft\\runtime\\java-runtime-gamma\\bin\\javaw.exe".to_string()),
            (16, "E:\\FortniteOther\\x.exe".to_string()),
            (17, "E:\\Fortnite\\readme.txt".to_string()),
        ];
        let found = match_processes(&processes, &games);
        assert_eq!(found.get("steam:730"), Some(&vec![10]));
        assert_eq!(found.get("epic:Fortnite"), Some(&vec![12]), "the crash reporter isn't the game; a folder starting alike isn't its folder");
        assert_eq!(found.get("epic:Inner"), Some(&vec![14]));
        assert_eq!(found.get("minecraft:launcher"), Some(&vec![15]));
        assert_eq!(ids(&found), vec!["epic:Fortnite", "epic:Inner", "minecraft:launcher", "steam:730"]);
        assert!(match_processes(&processes, &[]).is_empty());
    }

    #[test]
    fn knows_helpers_by_name() {
        assert!(is_helper("E:\\G\\UnityCrashHandler64.exe"));
        assert!(is_helper("E:\\G\\unins000.exe"));
        assert!(is_helper("E:\\G\\_CommonRedist\\vcredist\\VC_redist.x64.exe"));
        assert!(!is_helper("E:\\G\\Game.exe"));
        assert!(!is_helper("E:\\Reporter\\Game.exe"), "only the program's own name counts");
        for helper in ["CrashReportClient.exe", "crashpad_handler.exe", "CrashSender1403.exe", "crashdump64.exe", "Crash.exe"] {
            assert!(is_helper(&format!("E:\\G\\{helper}")), "{helper}");
        }
        for game in ["CrashBandicootNSaneTrilogy.exe", "Crashlands2.exe", "CrashTeamRumble.exe"] {
            assert!(!is_helper(&format!("E:\\G\\{game}")), "{game} is a game");
        }
    }

    #[test]
    fn a_closed_game_in_the_tray_does_not_run() {
        let found = || HashMap::from([("roblox".to_string(), vec![10, 11]), ("steam:730".to_string(), vec![20]), ("epic:New".to_string(), vec![30]), ("xbox:Forza".to_string(), vec![40])]);
        let always = HashSet::from(["xbox:Forza".to_string()]);
        // Only Counter-Strike has a window; the new one began a moment ago.
        let left = awake(found(), &always, &HashSet::from([20, 99]), |pid| pid == 30);
        assert_eq!(ids(&left), vec!["epic:New", "steam:730", "xbox:Forza"]);
        // One of its processes with a window is enough, and all of them stay (for `bring_forward`).
        let left = awake(found(), &always, &HashSet::from([11]), |_| false);
        assert_eq!(left.get("roblox"), Some(&vec![10, 11]));
        assert!(!left.contains_key("steam:730"));
    }

    #[test]
    fn knows_how_long_a_process_runs() {
        use std::time::{Duration, UNIX_EPOCH};
        let now = UNIX_EPOCH + Duration::from_secs(1_797_000_000);
        let began = |ago: u64| (11_644_473_600 + 1_797_000_000 - ago) * 10_000_000;
        assert!(young(began(5), now));
        assert!(!young(began(LOADING.as_secs() + 1), now));
        assert!(young(began(0) + 50_000_000, now), "a clock set back doesn't make it old");
        assert!(!young(0, now));
        // This test itself began a moment ago; whatever Windows says, nothing panics.
        assert!(loading(std::process::id()));
        let _ = windowed();
    }
}
