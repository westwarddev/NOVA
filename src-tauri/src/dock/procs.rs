//! The processor and graphics widgets' extras.
//!
//! "Beenden": ending a program from the dock's list of what works hardest (the list itself is
//! `system_processes`). The page asked "Wirklich beenden?" before; here everything is checked
//! again, for each process: never Windows' own parts, NOVA or what NOVA started, a critical
//! process, another user's or an elevated one (no administrator rights are ever asked for);
//! and only the very process the list showed: the same program, started before the list was
//! read (a process id Windows gave out again is someone else).
//!
//! The graphics card's temperature and fan: what Task Manager shows, read from the display
//! driver (WDDM 2.4+, no administrator rights). `system_temperatures` (ACPI thermal zones) is
//! empty on most desktops; this one answers for most dedicated cards (2026-12-14, RX 6600).

use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

type CommandResult<T> = Result<T, String>;

/// More at once than any program has (a browser: a few dozen).
const MAX_PIDS: usize = 128;
/// A list older than this is not what the user looked at anymore.
const MAX_AGE_MS: u64 = 10 * 60_000;

/// Programs whose ending breaks the desktop itself, besides Windows' core (`agent::pc`'s list).
const SHELL: &[&str] = &[
    "explorer",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "searchhost",
    "searchapp",
    "textinputhost",
    "lockapp",
    "logonui",
    "userinit",
    "taskhostw",
    "runtimebroker",
    "audiodg",
    "spoolsv",
    "wudfhost",
    "dashost",
];

/// What happened to the processes the page asked about.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndReport {
    /// Ended now.
    ended: u32,
    /// Not there anymore (closed meanwhile, or its id belongs to another program now).
    gone: u32,
    /// Left running.
    refused: u32,
    /// Why the first one was left running: "protected" (Windows or NOVA), "critical",
    /// "foreign" (another user's), "denied" (Windows said no: it runs as administrator).
    reason: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Ended,
    Gone,
    Refused(&'static str),
}

impl EndReport {
    fn count(&mut self, verdict: Verdict) {
        match verdict {
            Verdict::Ended => self.ended += 1,
            Verdict::Gone => self.gone += 1,
            Verdict::Refused(why) => {
                self.refused += 1;
                self.reason.get_or_insert(why);
            }
        }
    }
}

/// "Chrome.EXE" → "chrome".
pub fn stem(name: &str) -> String {
    crate::agent::pc::stem(name)
}

/// NOVA's own program name ("nova" when it can't tell).
fn own_stem() -> String {
    std::env::current_exe().ok().and_then(|path| path.file_name().map(|n| stem(&n.to_string_lossy()))).unwrap_or_else(|| "nova".into())
}

/// A program the dock never ends, whoever asks: Windows' core and shell, NOVA.
pub fn is_untouchable(name: &str, own: &str) -> bool {
    let name = stem(name);
    name.is_empty() || name == own || name.starts_with("nova") || crate::agent::pc::is_protected(&name) || SHELL.contains(&name.as_str())
}

/// The page's arguments, checked: a program name (no path), a few ids, a recent time.
pub fn checked(pids: &[u32], name: &str, seen_at_ms: u64, now_ms: u64) -> CommandResult<(Vec<u32>, String)> {
    let name = stem(name);
    if name.is_empty() || name.chars().count() > 100 || name.contains(['\\', '/', ':', '\0']) {
        return Err("Das ist kein Programmname".into());
    }
    if pids.is_empty() || pids.len() > MAX_PIDS {
        return Err("Es gehen 1 bis 128 Prozesse auf einmal".into());
    }
    if seen_at_ms > now_ms.saturating_add(5_000) || now_ms.saturating_sub(seen_at_ms) > MAX_AGE_MS {
        return Err("Die Liste ist veraltet, sieh noch mal nach".into());
    }
    let mut pids = pids.to_vec();
    pids.sort_unstable();
    pids.dedup();
    Ok((pids, name))
}

/// Whether `pid` was started by NOVA (or by what NOVA started): `parent_of` gives a process's
/// parent. A chain is followed a few steps only; a parent id given out again may point
/// anywhere, which can only make this say yes (safe: the process is left running).
pub fn started_by(pid: u32, own: u32, parent_of: impl Fn(u32) -> Option<u32>) -> bool {
    let mut at = pid;
    for _ in 0..8 {
        match parent_of(at) {
            Some(parent) if parent == own => return true,
            Some(parent) if parent > 4 && parent != at => at = parent,
            _ => return false,
        }
    }
    false
}

#[cfg(windows)]
mod win {
    use super::Verdict;
    use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE};
    use windows::Win32::Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetProcessTimes, IsProcessCritical, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    /// A handle closed when it goes.
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened and nobody else closes.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// The program file's name without ".exe", lower case.
    fn image_stem(process: HANDLE) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        // SAFETY: the buffer and its length belong together; Windows writes at most `size` chars.
        unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buffer.as_mut_ptr()), &mut size) }.ok()?;
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        Some(super::stem(path.rsplit(['\\', '/']).next().unwrap_or(&path)))
    }

    /// When the process started (Unix ms).
    fn started_ms(process: HANDLE) -> Option<u64> {
        let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: four FILETIMEs owned here.
        unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
        let ticks = ((created.dwHighDateTime as i64) << 32) | created.dwLowDateTime as i64;
        crate::media::filetime_to_unix_ms(ticks)
    }

    /// The user a process runs as, its TOKEN_USER in an aligned buffer.
    fn token_user(process: HANDLE) -> Option<Vec<u64>> {
        let mut token = HANDLE::default();
        // SAFETY: `token` receives a handle that `Owned` closes.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
        let token = Owned(token);
        let mut size = 0u32;
        // SAFETY: asks for the size only (no buffer); fails with "too small" by design.
        let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &mut size) };
        if size == 0 || size > 4096 {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer holds at least `size` bytes, aligned for TOKEN_USER.
        unsafe { GetTokenInformation(token.0, TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut size) }.ok()?;
        Some(buffer)
    }

    /// Whether `process` runs as the same user as NOVA.
    fn same_user(process: HANDLE) -> bool {
        // SAFETY: the pseudo handle of this process needs no closing.
        let (Some(theirs), Some(ours)) = (token_user(process), token_user(unsafe { GetCurrentProcess() })) else { return false };
        // SAFETY: both buffers hold a TOKEN_USER filled in by Windows; its SID points into the buffer.
        unsafe {
            let theirs = &*(theirs.as_ptr() as *const TOKEN_USER);
            let ours = &*(ours.as_ptr() as *const TOKEN_USER);
            EqualSid(theirs.User.Sid, ours.User.Sid).is_ok()
        }
    }

    /// Whether `pid` runs as NOVA's user; opened for reading only.
    #[cfg(test)]
    pub fn runs_as_us(pid: u32) -> bool {
        // SAFETY: opening a process by id for queries; `Owned` closes it.
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            Ok(handle) => {
                let process = Owned(handle);
                same_user(process.0)
            }
            Err(_) => false,
        }
    }

    /// Ends `pid` if it is still the `name` the list showed, started before `seen_at_ms`.
    pub fn end(pid: u32, name: &str, seen_at_ms: u64) -> Verdict {
        // SAFETY: opening a process by id; a failure is an error value, not a handle.
        let process = match unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(handle) => Owned(handle),
            // No such process (anymore).
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Verdict::Gone,
            Err(_) => return Verdict::Refused("denied"),
        };
        if image_stem(process.0).as_deref() != Some(name) || started_ms(process.0).is_none_or(|started| started > seen_at_ms) {
            return Verdict::Gone;
        }
        let mut critical = windows::core::BOOL::default();
        // SAFETY: a process handle opened above with query rights.
        if unsafe { IsProcessCritical(process.0, &mut critical) }.is_err() || critical.as_bool() {
            return Verdict::Refused("critical");
        }
        if !same_user(process.0) {
            return Verdict::Refused("foreign");
        }
        // SAFETY: a process handle opened above with terminate and synchronize rights.
        unsafe {
            if TerminateProcess(process.0, 1).is_err() {
                return Verdict::Refused("denied");
            }
            WaitForSingleObject(process.0, 3_000);
        }
        Verdict::Ended
    }
}

/// Ends what the page asked for, each process checked on its own.
fn end_all(pids: &[u32], name: &str, seen_at_ms: u64) -> EndReport {
    let mut report = EndReport::default();
    let own = std::process::id();
    if is_untouchable(name, &own_stem()) {
        report.refused = pids.len() as u32;
        report.reason = Some("protected");
        return report;
    }
    // Who started whom (and which programs run now), read once.
    let mut sys = match sysinfo::System::new() {
        Ok(sys) => sys,
        Err(_) => {
            report.refused = pids.len() as u32;
            report.reason = Some("denied");
            return report;
        }
    };
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
    let parent_of = |pid: u32| sys.process(sysinfo::Pid::from_u32(pid)).and_then(|p| p.parent()).map(|p| p.as_u32());
    for &pid in pids {
        let verdict = if pid <= 4 || pid == own || started_by(pid, own, parent_of) {
            Verdict::Refused("protected")
        } else if sys.process(sysinfo::Pid::from_u32(pid)).is_none_or(|p| stem(&p.name().to_string_lossy()) != name) {
            Verdict::Gone
        } else {
            #[cfg(windows)]
            {
                win::end(pid, name, seen_at_ms)
            }
            #[cfg(not(windows))]
            {
                let _ = seen_at_ms;
                Verdict::Refused("denied")
            }
        };
        report.count(verdict);
    }
    report
}

/// A graphics card's sensors, as its driver reports them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSensors {
    name: String,
    /// °C; `None` when the driver doesn't tell.
    celsius: Option<f32>,
    /// Revolutions per minute; `None` when the driver doesn't tell (or the fan stands still
    /// and the driver reports that as nothing).
    fan_rpm: Option<u32>,
}

/// Plausible readings only: the driver reports tenths of a degree, 0 for "unknown".
pub fn sensors_of(name: String, deci_celsius: u32, fan_rpm: u32) -> GpuSensors {
    let celsius = (deci_celsius > 0 && deci_celsius < 1_500).then(|| deci_celsius as f32 / 10.0);
    let fan_rpm = (fan_rpm > 0 && fan_rpm < 20_000).then_some(fan_rpm);
    GpuSensors { name, celsius, fan_rpm }
}

#[cfg(windows)]
mod gpu {
    use super::GpuSensors;
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};

    /// The display driver's interface in gdi32 (d3dkmthk.h); not in the `windows` features NOVA builds with.
    #[repr(C)]
    struct OpenAdapterFromLuid {
        luid: LUID,
        adapter: u32,
    }
    #[repr(C)]
    struct CloseAdapter {
        adapter: u32,
    }
    #[repr(C)]
    struct QueryAdapterInfo {
        adapter: u32,
        kind: i32,
        data: *mut core::ffi::c_void,
        size: u32,
    }
    /// D3DKMT_ADAPTER_PERFDATA.
    #[repr(C)]
    #[derive(Default)]
    struct PerfData {
        physical_adapter_index: u32,
        memory_frequency: u64,
        max_memory_frequency: u64,
        max_memory_frequency_oc: u64,
        memory_bandwidth: u64,
        pcie_bandwidth: u64,
        fan_rpm: u32,
        power: u32,
        temperature: u32,
        power_state_override: u8,
    }
    /// KMTQAITYPE_ADAPTERPERFDATA.
    const ADAPTER_PERF_DATA: i32 = 62;

    #[link(name = "gdi32")]
    extern "system" {
        fn D3DKMTOpenAdapterFromLuid(open: *mut OpenAdapterFromLuid) -> i32;
        fn D3DKMTQueryAdapterInfo(query: *const QueryAdapterInfo) -> i32;
        fn D3DKMTCloseAdapter(close: *const CloseAdapter) -> i32;
    }

    /// Temperature and fan of one adapter; `None` when its driver doesn't answer the question.
    fn perf_data(luid: LUID) -> Option<PerfData> {
        let mut open = OpenAdapterFromLuid { luid, adapter: 0 };
        // SAFETY: plain structs of the layout gdi32 expects, owned here; the adapter handle
        // is closed again below.
        unsafe {
            if D3DKMTOpenAdapterFromLuid(&mut open) != 0 {
                return None;
            }
            let mut data = PerfData::default();
            let query = QueryAdapterInfo { adapter: open.adapter, kind: ADAPTER_PERF_DATA, data: (&mut data as *mut PerfData).cast(), size: size_of::<PerfData>() as u32 };
            let status = D3DKMTQueryAdapterInfo(&query);
            D3DKMTCloseAdapter(&CloseAdapter { adapter: open.adapter });
            (status == 0).then_some(data)
        }
    }

    /// Every real graphics card (no software renderer), with what its driver tells.
    pub fn sensors() -> Vec<GpuSensors> {
        let mut out = Vec::new();
        // SAFETY: plain COM calls; the factory and adapters are released when dropped.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
            let mut index = 0;
            while let Ok(adapter) = factory.EnumAdapters1(index) {
                index += 1;
                let Ok(desc) = adapter.GetDesc1() else { continue };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..len]).trim().to_string();
                let (deci, fan) = perf_data(desc.AdapterLuid).map(|d| (d.temperature, d.fan_rpm)).unwrap_or((0, 0));
                // The same card can be listed once per output; once is enough.
                if !out.iter().any(|known: &GpuSensors| known.name == name) {
                    out.push(super::sensors_of(name, deci, fan));
                }
            }
        }
        out
    }
}

/// The graphics cards' temperature and fan (the dock's graphics widget).
#[tauri::command]
pub async fn dock_gpu_sensors<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Vec<GpuSensors>> {
    crate::dock::only_dock(&window)?;
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(gpu::sensors).await.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Ends a program the dock's list showed: `pids` its processes there, `name` the program
/// ("chrome.exe" or "chrome"), `seen_at_ms` when the list was read (Unix ms). The page asked
/// the user first.
#[tauri::command]
pub async fn dock_process_end<R: Runtime>(window: WebviewWindow<R>, pids: Vec<u32>, name: String, seen_at_ms: u64) -> CommandResult<EndReport> {
    crate::dock::only_dock(&window)?;
    let (pids, name) = checked(&pids, &name, seen_at_ms, now_ms())?;
    tauri::async_runtime::spawn_blocking(move || end_all(&pids, &name, seen_at_ms)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_the_shell_and_nova_are_never_ended() {
        for name in ["csrss.exe", "wininit", "winlogon", "services", "lsass", "smss", "svchost", "dwm", "explorer.exe", "Explorer.EXE", "msedgewebview2", "nova", "nova-phonemize", "myself"] {
            assert!(is_untouchable(name, "myself"), "{name}");
        }
        for name in ["chrome.exe", "Spotify.exe", "notepad", "steam", "discord"] {
            assert!(!is_untouchable(name, "myself"), "{name}");
        }
    }

    #[test]
    fn arguments_are_checked() {
        let now = 1_000_000_000;
        assert_eq!(checked(&[12, 8, 12], "Chrome.exe", now - 1_000, now).unwrap(), (vec![8, 12], "chrome".to_string()));
        assert!(checked(&[], "chrome", now, now).is_err());
        assert!(checked(&[1; 129], "chrome", now, now).is_err());
        assert!(checked(&[8], "C:\\Windows\\evil", now, now).is_err());
        assert!(checked(&[8], "  ", now, now).is_err());
        assert!(checked(&[8], "chrome", now - 11 * 60_000, now).is_err(), "a list from long ago");
        assert!(checked(&[8], "chrome", now + 60_000, now).is_err(), "a list from the future");
    }

    #[test]
    fn what_nova_started_is_found_up_the_chain() {
        // 500 NOVA → 600 WebView2 → 700 its renderer; 900 → 800 someone else's.
        let parents = |pid: u32| match pid {
            600 => Some(500),
            700 => Some(600),
            900 => Some(800),
            800 => Some(4),
            _ => None,
        };
        assert!(started_by(600, 500, parents));
        assert!(started_by(700, 500, parents));
        assert!(!started_by(900, 500, parents));
        assert!(!started_by(42, 500, parents));
        // A loop (ids given out again) ends.
        assert!(!started_by(1, 500, |pid| Some(if pid == 1 { 2 } else { 1 })));
    }

    #[test]
    fn nothing_and_no_one_are_ended() {
        // Pid 4 is Windows itself; NOVA's own process (this test) too: both refused, untouched.
        let report = end_all(&[4, std::process::id()], "system", now_ms());
        assert_eq!(report, EndReport { ended: 0, gone: 0, refused: 2, reason: Some("protected") });
        // An id nobody has, under a harmless name: gone.
        let report = end_all(&[u32::MAX - 3], "notepad", now_ms());
        assert_eq!(report, EndReport { ended: 0, gone: 1, refused: 0, reason: None });
    }

    /// Starts a program of its own and ends it the way the dock does; one started after the
    /// list was read is left alone. `cargo test --offline --lib dock::procs -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn ends_only_the_program_the_list_showed() {
        let seen_before = now_ms();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).spawn().unwrap();
        // Our own child: NOVA (here: the test) started it, so it is protected …
        let report = end_all(&[child.id()], "ping", now_ms());
        assert_eq!(report.reason, Some("protected"));
        // … and the checks below the chain test: a list read before it started.
        assert_eq!(win::end(child.id(), "ping", seen_before), Verdict::Gone);
        assert_eq!(win::end(child.id(), "notepad", now_ms()), Verdict::Gone);
        assert_eq!(win::end(child.id(), "ping", now_ms()), Verdict::Ended);
        assert!(child.wait().is_ok());
    }

    #[test]
    fn only_plausible_sensor_values_are_shown() {
        assert_eq!(sensors_of("GPU".into(), 583, 1_210), GpuSensors { name: "GPU".into(), celsius: Some(58.3), fan_rpm: Some(1_210) });
        assert_eq!(sensors_of("GPU".into(), 0, 0), GpuSensors { name: "GPU".into(), celsius: None, fan_rpm: None });
        assert_eq!(sensors_of("GPU".into(), 40_000, 900_000).celsius, None);
    }

    /// This PC's cards, read the way the dock does. `cargo test --offline --lib dock::procs -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn gpu_sensors_live() {
        let sensors = gpu::sensors();
        eprintln!("{sensors:#?}");
        assert!(!sensors.is_empty());
    }

    /// Only reads (no right to end is asked for): NOVA's own user is itself, Windows' service
    /// host is someone else. `cargo test --offline --lib dock::procs -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn tells_its_own_user_from_windows_services() {
        assert!(win::runs_as_us(std::process::id()));
        let mut sys = sysinfo::System::new().unwrap();
        sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
        let services = sys.processes().values().find(|p| stem(&p.name().to_string_lossy()) == "services").expect("services.exe runs");
        assert!(!win::runs_as_us(services.pid().as_u32()));
    }
}
