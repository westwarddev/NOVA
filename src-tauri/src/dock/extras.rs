//! The fifth wave of dock widgets (src/features/dock/widgets/builtin/extra*.tsx): who uses the
//! microphone, the camera or the location right now and the microphone's mute ("Privatsphäre"),
//! the PC's quick actions ("Schnellaktionen": lock, sleep, screen off, the recycle bin, and a
//! restart or shutdown only after a second click, with half a minute to call it off), the screens'
//! brightness over DDC/CI ("Helligkeit"), the newest screenshots, favourite folders ("Ordner"),
//! the game NOVA sees ("Spielzeit") and QR codes.
//!
//! Every command is the dock's only, and every argument is checked here: actions and pages come
//! from fixed lists, a screenshot is named by the id this module gave it, a folder has to be an
//! existing directory on a drive, a screen is found again by its id. Nothing needs administrator
//! rights and nothing leaves the PC.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Runtime, WebviewWindow};

use super::only_dock;

type CommandResult<T> = Result<T, String>;

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> CommandResult<T> + Send + 'static) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn system_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

/// Windows' FILETIME (100 ns steps since 1601) as Unix milliseconds; 0 and times before 1970: None.
pub fn filetime_ms(value: u64) -> Option<u64> {
    const UNIX_START: u64 = 116_444_736_000_000_000;
    (value > UNIX_START).then(|| (value - UNIX_START) / 10_000)
}

#[cfg(windows)]
fn com_err(error: windows::core::Error) -> String {
    error.message().to_string()
}

// ===========================================================================
// Privatsphäre: who used the microphone, the camera, the location (Windows' own record)
// ===========================================================================

/// Windows' stores and the page's names for them.
const SENSORS: [(&str, &str); 3] = [("microphone", "mic"), ("webcam", "cam"), ("location", "loc")];
/// Entries sent at most (in use first, then the newest).
const MOST_USES: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorUse {
    /// "mic", "cam" or "loc".
    sensor: &'static str,
    /// As Windows keeps it: a Store app's own name ("WhatsAppDesktop"), a program's file ("Discord").
    name: String,
    packaged: bool,
    in_use: bool,
    /// When it started (in use) or last stopped (Unix ms).
    last: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Privacy {
    uses: Vec<SensorUse>,
    /// The default microphone muted; None without a microphone.
    mic_muted: Option<bool>,
    mic_name: Option<String>,
}

/// "5319275A.WhatsAppDesktop_cv1g1gvanyjgm" → "WhatsAppDesktop";
/// "C:#Users#me#AppData#Local#Discord#app-1.0.9264#Discord.exe" → "Discord".
pub fn app_name(key: &str, packaged: bool) -> String {
    if packaged {
        let family = key.split('_').next().unwrap_or(key);
        return family.rsplit('.').find(|part| !part.is_empty()).unwrap_or(family).to_string();
    }
    let file = key.rsplit(['#', '\\', '/']).next().unwrap_or(key);
    match file.len().checked_sub(4).filter(|&at| file.is_char_boundary(at) && file[at..].eq_ignore_ascii_case(".exe")) {
        Some(at) => file[..at].to_string(),
        None => file.to_string(),
    }
}

/// One entry of Windows' record; None for one never used. In use: a start without a stop.
pub fn sensor_use(sensor: &'static str, key: &str, start: u64, stop: u64, packaged: bool) -> Option<SensorUse> {
    let started = filetime_ms(start)?;
    let in_use = stop == 0;
    let last = if in_use { started } else { filetime_ms(stop).unwrap_or(started).max(started) };
    let name = app_name(key, packaged);
    (!name.trim().is_empty()).then_some(SensorUse { sensor, name, packaged, in_use, last })
}

/// In use first, then the newest; one entry per app and sensor (an app updated keeps old keys).
pub fn tidy_uses(mut uses: Vec<SensorUse>) -> Vec<SensorUse> {
    uses.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.last.cmp(&a.last)));
    let mut seen = HashSet::new();
    uses.retain(|u| seen.insert((u.sensor, u.name.to_lowercase())));
    uses.truncate(MOST_USES);
    uses
}

#[cfg(windows)]
fn sensor_uses() -> Vec<SensorUse> {
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD};

    /// SAFETY (caller): `key` is open.
    unsafe fn qword(key: HKEY, name: PCWSTR) -> u64 {
        let mut value = 0u64;
        let mut size = size_of::<u64>() as u32;
        // SAFETY: the out pointers are a u64 and its size.
        let read = unsafe { RegGetValueW(key, PCWSTR::null(), name, RRF_RT_REG_QWORD, None, Some((&mut value as *mut u64).cast()), Some(&mut size)) };
        if read == ERROR_SUCCESS { value } else { 0 }
    }
    /// The subkeys of an open key: their names and both times.
    /// SAFETY (caller): `key` is open.
    unsafe fn children(key: HKEY) -> Vec<(String, u64, u64)> {
        let mut found = Vec::new();
        for index in 0..4000u32 {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            // SAFETY: the name buffer and its length; every opened key is closed.
            unsafe {
                if RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, Some(PWSTR::null()), None, None) != ERROR_SUCCESS {
                    break;
                }
                let mut child = HKEY::default();
                if RegOpenKeyExW(key, PCWSTR(name.as_ptr()), None, KEY_READ, &mut child) != ERROR_SUCCESS {
                    continue;
                }
                let times = (qword(child, w!("LastUsedTimeStart")), qword(child, w!("LastUsedTimeStop")));
                let _ = RegCloseKey(child);
                found.push((String::from_utf16_lossy(&name[..len as usize]), times.0, times.1));
            }
        }
        found
    }

    let mut uses = Vec::new();
    for (store, sensor) in SENSORS {
        let path = HSTRING::from(format!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{store}"));
        let mut root = HKEY::default();
        // SAFETY: valid strings and out pointers; every opened key is closed.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_READ, &mut root) != ERROR_SUCCESS {
                continue;
            }
            let mut entries: Vec<(String, u64, u64, bool)> = children(root).into_iter().filter(|(name, ..)| name != "NonPackaged").map(|(n, a, b)| (n, a, b, true)).collect();
            let mut programs = HKEY::default();
            if RegOpenKeyExW(root, w!("NonPackaged"), None, KEY_READ, &mut programs) == ERROR_SUCCESS {
                entries.extend(children(programs).into_iter().map(|(n, a, b)| (n, a, b, false)));
                let _ = RegCloseKey(programs);
            }
            let _ = RegCloseKey(root);
            uses.extend(entries.into_iter().filter_map(|(key, start, stop, packaged)| sensor_use(sensor, &key, start, stop, packaged)));
        }
    }
    tidy_uses(uses)
}

#[cfg(not(windows))]
fn sensor_uses() -> Vec<SensorUse> {
    Vec::new()
}

/// The default microphone (for calls too, when that is another one): muted or not and its name;
/// with `set`, muted or unmuted first. None without a microphone.
#[cfg(windows)]
fn microphone(set: Option<bool>) -> CommandResult<Option<(bool, String)>> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
    crate::shell::with_com(false, || {
        // SAFETY: COM calls on interfaces owned here; strings Windows allocated are copied and freed.
        unsafe {
            let take = |text: windows::core::PWSTR| {
                let owned = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0 as *const _));
                owned
            };
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(com_err)?;
            let Ok(main) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) else { return Ok(None) };
            let main_id = main.GetId().map(take).unwrap_or_default();
            let mut devices: Vec<IMMDevice> = vec![main];
            if let Ok(talk) = enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications) {
                if talk.GetId().map(take).unwrap_or_default() != main_id {
                    devices.push(talk);
                }
            }
            if let Some(muted) = set {
                for device in &devices {
                    let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(com_err)?;
                    volume.SetMute(muted, std::ptr::null()).map_err(com_err)?;
                }
            }
            let volume: IAudioEndpointVolume = devices[0].Activate(CLSCTX_ALL, None).map_err(com_err)?;
            let muted = volume.GetMute().map_err(com_err)?.as_bool();
            let name = devices[0].OpenPropertyStore(STGM_READ).and_then(|store| store.GetValue(&PKEY_Device_FriendlyName)).and_then(|value| PropVariantToStringAlloc(&value)).map(take).unwrap_or_default();
            Ok(Some((muted, name)))
        }
    })
}

#[cfg(not(windows))]
fn microphone(_: Option<bool>) -> CommandResult<Option<(bool, String)>> {
    Ok(None)
}

fn privacy(set_mic: Option<bool>) -> CommandResult<Privacy> {
    let mic = microphone(set_mic);
    if set_mic.is_some() {
        mic.as_ref().map_err(|e| format!("Das Mikrofon ließ sich nicht umschalten: {e}"))?;
    }
    let mic = mic.ok().flatten();
    Ok(Privacy { uses: sensor_uses(), mic_muted: mic.as_ref().map(|m| m.0), mic_name: mic.map(|m| m.1).filter(|n| !n.is_empty()) })
}

/// Who uses the microphone, the camera or the location now (and who did lately), and the microphone.
#[tauri::command]
pub async fn dock_extras_privacy<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Privacy> {
    only_dock(&window)?;
    blocking(|| privacy(None)).await
}

/// Mutes the default microphone (or unmutes it) for every app.
#[tauri::command]
pub async fn dock_extras_mic<R: Runtime>(window: WebviewWindow<R>, muted: bool) -> CommandResult<Privacy> {
    only_dock(&window)?;
    blocking(move || privacy(Some(muted))).await
}

// ===========================================================================
// Schnellaktionen: lock, sleep, screen off, the recycle bin, restart and shut down
// ===========================================================================

/// How long a restart or shutdown waits (it can be called off meanwhile).
const GRACE_SECONDS: u64 = 30;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    at: i64,
    /// "restart" or "shutdown".
    kind: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcState {
    trash_items: Option<u64>,
    trash_bytes: Option<u64>,
    /// Why Windows wants a restart: "update" (Windows Update), "servicing" (an update of Windows' parts).
    reboot: Vec<&'static str>,
    /// When Windows started (Unix ms).
    booted_at: u64,
    /// A restart or shutdown on its way (from here or from NOVA).
    planned: Option<Planned>,
}

#[cfg(windows)]
fn trash() -> Option<(u64, u64)> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: all drives' bins; the struct is sized for the call.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    Some((u64::try_from(info.i64NumItems).ok()?, u64::try_from(info.i64Size).ok()?))
}

#[cfg(not(windows))]
fn trash() -> Option<(u64, u64)> {
    None
}

#[cfg(windows)]
fn reboot_reasons() -> Vec<&'static str> {
    use windows::core::w;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE};
    let keys = [
        ("update", w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired")),
        ("servicing", w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Component Based Servicing\\RebootPending")),
    ];
    keys.into_iter()
        .filter(|(_, path)| {
            let mut key = HKEY::default();
            // SAFETY: a fixed key name and an out pointer; the key is closed again.
            unsafe {
                let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, *path, None, KEY_QUERY_VALUE, &mut key) == ERROR_SUCCESS;
                if there {
                    let _ = RegCloseKey(key);
                }
                there
            }
        })
        .map(|(why, _)| why)
        .collect()
}

#[cfg(not(windows))]
fn reboot_reasons() -> Vec<&'static str> {
    Vec::new()
}

#[cfg(windows)]
fn up_for_ms() -> u64 {
    // SAFETY: a plain query.
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

#[cfg(not(windows))]
fn up_for_ms() -> u64 {
    0
}

/// The recycle bin as last counted. Windows looks into every drive's bin for that (slow with many
/// items, and it can wake a sleeping disk), so the tile, which never shows it, doesn't ask.
static TRASH: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn pc_state(count_trash: bool) -> PcState {
    use crate::agent::everyday::{planned, Power};
    let bin = if count_trash {
        let bin = trash();
        *TRASH.lock().unwrap_or_else(|p| p.into_inner()) = bin;
        bin
    } else {
        *TRASH.lock().unwrap_or_else(|p| p.into_inner())
    };
    let planned = planned().and_then(|(at, power)| match power {
        Power::Restart => Some(Planned { at, kind: "restart" }),
        Power::Shutdown => Some(Planned { at, kind: "shutdown" }),
        _ => None,
    });
    PcState { trash_items: bin.map(|b| b.0), trash_bytes: bin.map(|b| b.1), reboot: reboot_reasons(), booted_at: now_ms().saturating_sub(up_for_ms()), planned }
}

/// The screens go dark until the mouse or a key wakes them: the dock's own window asks Windows.
#[cfg(windows)]
fn screen_off(window: isize) -> CommandResult<()> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND};
    if window == 0 {
        return Err("Das Dock hat gerade kein Fenster.".into());
    }
    // The click itself still moves the mouse a little: a moment's rest, or it wakes them at once.
    std::thread::sleep(Duration::from_millis(700));
    // SAFETY: a system command to the dock's own window (Windows' default handling turns the screens off).
    unsafe { PostMessageW(Some(HWND(window as *mut _)), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2)) }.map_err(com_err)
}

#[cfg(not(windows))]
fn screen_off(_: isize) -> CommandResult<()> {
    Err("Das geht nur unter Windows.".into())
}

/// The recycle bin, whether Windows wants a restart, since when it runs, a planned shutdown.
/// `trash` false: the bin as last counted (the tile doesn't show it).
#[tauri::command]
pub async fn dock_extras_pc<R: Runtime>(window: WebviewWindow<R>, trash: Option<bool>) -> CommandResult<PcState> {
    only_dock(&window)?;
    blocking(move || Ok(pc_state(trash != Some(false)))).await
}

/// A quick action from a fixed list. A restart or shutdown only with `sure` (the second click),
/// after half a minute that "cancel" can still call off; emptying the bin: Windows asks first.
#[tauri::command]
pub async fn dock_extras_power<R: Runtime>(window: WebviewWindow<R>, action: String, sure: Option<bool>) -> CommandResult<PcState> {
    use crate::agent::everyday::{cancel_power, planned, power, Power};
    only_dock(&window)?;
    #[cfg(windows)]
    let own = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let own = 0isize;
    blocking(move || {
        // NOVA's own power helper speaks English (it is the assistant's): the dock says it in German.
        match action.as_str() {
            "lock" => {
                power(Power::Lock, 0).map_err(|_| "Windows hat den Bildschirm nicht gesperrt.".to_string())?;
            }
            "sleep" => {
                power(Power::Sleep, 0).map_err(|_| "Windows ist nicht in den Energiesparmodus gegangen – vielleicht ist er auf diesem PC aus.".to_string())?;
            }
            "screenOff" => screen_off(own)?,
            "restart" | "shutdown" => {
                if sure != Some(true) {
                    return Err("Bitte erst bestätigen.".into());
                }
                if planned().is_some() {
                    return Err("Es ist schon ein Neustart oder Herunterfahren geplant.".into());
                }
                power(if action == "restart" { Power::Restart } else { Power::Shutdown }, GRACE_SECONDS).map_err(|_| "Windows hat abgelehnt – vielleicht ist schon ein Neustart oder Herunterfahren geplant.".to_string())?;
            }
            "cancel" => {
                cancel_power().map_err(|_| "Windows ließ sich nicht fragen – der Neustart läuft weiter.".to_string())?;
            }
            "emptyTrash" => super::shelf::empty_trash()?,
            "openTrash" => super::shelf::open_trash()?,
            _ => return Err("Unbekannte Aktion".into()),
        }
        Ok(pc_state(true))
    })
    .await
}

/// One of Windows' own settings pages, from a fixed list.
pub fn settings_link(page: &str) -> Option<&'static str> {
    Some(match page {
        "display" => "ms-settings:display",
        "sound" => "ms-settings:sound",
        "updates" => "ms-settings:windowsupdate",
        "privacy-mic" => "ms-settings:privacy-microphone",
        "privacy-cam" => "ms-settings:privacy-webcam",
        "privacy-loc" => "ms-settings:privacy-location",
        "power" => "ms-settings:powersleep",
        _ => return None,
    })
}

#[tauri::command]
pub async fn dock_extras_page<R: Runtime>(window: WebviewWindow<R>, page: String) -> CommandResult<()> {
    only_dock(&window)?;
    let link = settings_link(&page).ok_or("Unbekannte Seite")?;
    blocking(move || crate::shell::open_system_link(link)).await
}

// ===========================================================================
// Helligkeit: external screens over DDC/CI (a laptop's own panel stays with Windows)
// ===========================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    /// Windows' display and the monitor's place on it ("\\.\DISPLAY1#0").
    id: String,
    /// What the monitor calls itself ("HP 32 Display"; often "Generic PnP Monitor").
    name: String,
    primary: bool,
    width: i32,
    height: i32,
    /// 0–100; None when it doesn't answer over DDC/CI.
    level: Option<u32>,
}

/// A level in the monitor's own range as 0–100, and back.
pub fn to_percent(min: u32, current: u32, max: u32) -> u32 {
    if max <= min {
        return 0;
    }
    ((current.clamp(min, max) - min) as u64 * 100).div_ceil((max - min) as u64).min(100) as u32
}

pub fn from_percent(percent: u32, min: u32, max: u32) -> u32 {
    if max <= min {
        return min;
    }
    min + ((percent.min(100) as u64 * (max - min) as u64 + 50) / 100) as u32
}

/// DDC/CI is slow and monitors take one question at a time.
static DDC: Mutex<()> = Mutex::new(());

#[cfg(windows)]
mod ddc {
    use std::ffi::c_void;

    #[repr(C, packed(1))]
    #[derive(Clone, Copy)]
    pub struct PhysicalMonitor {
        pub handle: *mut c_void,
        pub description: [u16; 128],
    }

    #[link(name = "dxva2", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn GetNumberOfPhysicalMonitorsFromHMONITOR(monitor: *mut c_void, count: *mut u32) -> i32;
        pub fn GetPhysicalMonitorsFromHMONITOR(monitor: *mut c_void, count: u32, monitors: *mut PhysicalMonitor) -> i32;
        pub fn DestroyPhysicalMonitors(count: u32, monitors: *const PhysicalMonitor) -> i32;
        pub fn GetMonitorBrightness(monitor: *mut c_void, min: *mut u32, current: *mut u32, max: *mut u32) -> i32;
        pub fn SetMonitorBrightness(monitor: *mut c_void, value: u32) -> i32;
    }
}

/// The monitors (`only`: just the one with this id, or "all"), each with its brightness range;
/// `visit` once each with its handle (open only during the call).
#[cfg(windows)]
fn each_screen(only: Option<&str>, mut visit: impl FnMut(&mut Screen, *mut std::ffi::c_void, Option<(u32, u32, u32)>)) -> Vec<Screen> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};
    type Found = Vec<(HMONITOR, String, bool, i32, i32)>;
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        // SAFETY: `list` is the Vec below, alive for the whole EnumDisplayMonitors call; the info is sized for the EX form.
        unsafe {
            if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
                (*(list.0 as *mut Found)).push((monitor, String::from_utf16_lossy(&info.szDevice[..end]), info.monitorInfo.dwFlags & 1 != 0, r.right - r.left, r.bottom - r.top));
            }
        }
        BOOL(1)
    }
    let mut found: Found = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut Found as isize)) };
    found.sort_by_key(|m| !m.2);
    let _turn = DDC.lock().unwrap_or_else(|p| p.into_inner());
    let mut screens = Vec::new();
    for (monitor, device, primary, width, height) in found {
        let mut count = 0u32;
        // SAFETY: the handles Windows hands out are used only here and destroyed below.
        unsafe {
            if ddc::GetNumberOfPhysicalMonitorsFromHMONITOR(monitor.0, &mut count) == 0 || count == 0 || count > 8 {
                continue;
            }
            let mut physical = vec![ddc::PhysicalMonitor { handle: std::ptr::null_mut(), description: [0; 128] }; count as usize];
            if ddc::GetPhysicalMonitorsFromHMONITOR(monitor.0, count, physical.as_mut_ptr()) == 0 {
                continue;
            }
            for (index, one) in physical.iter().enumerate() {
                let (handle, description) = (one.handle, one.description);
                let id = format!("{device}#{index}");
                if only.is_some_and(|wanted| wanted != "all" && wanted != id) {
                    continue;
                }
                let end = description.iter().position(|&c| c == 0).unwrap_or(description.len());
                let (mut min, mut current, mut max) = (0u32, 0u32, 0u32);
                // Monitors overhear a question now and then, above all the first one.
                let mut asked = 0;
                while ddc::GetMonitorBrightness(handle, &mut min, &mut current, &mut max) == 0 && asked < 2 {
                    asked += 1;
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                let range = (max > min).then_some((min, current, max));
                let mut screen = Screen { id, name: String::from_utf16_lossy(&description[..end]).trim().to_string(), primary: primary && index == 0, width, height, level: range.map(|(a, b, c)| to_percent(a, b, c)) };
                visit(&mut screen, handle, range);
                screens.push(screen);
            }
            let _ = ddc::DestroyPhysicalMonitors(count, physical.as_ptr());
        }
    }
    screens
}

#[cfg(not(windows))]
fn each_screen(_: Option<&str>, _: impl FnMut(&mut Screen, *mut std::ffi::c_void, Option<(u32, u32, u32)>)) -> Vec<Screen> {
    Vec::new()
}

/// A screen id from the page: Windows' display name and a small number.
pub fn screen_id_ok(id: &str) -> bool {
    id == "all" || (id.len() <= 64 && id.starts_with("\\\\.\\DISPLAY") && id.rsplit_once('#').is_some_and(|(_, n)| n.parse::<u8>().is_ok()))
}

/// The screens and how bright each is.
#[tauri::command]
pub async fn dock_extras_screens<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Vec<Screen>> {
    only_dock(&window)?;
    blocking(|| Ok(each_screen(None, |_, _, _| {}))).await
}

/// A laptop's own screen, through Windows' interface to its backlight.
#[cfg(windows)]
mod backlight {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    /// FILE_DEVICE_VIDEO's controls: the levels there are, the one it has, and a new one.
    const LEVELS: u32 = 0x0023_0494;
    const NOW: u32 = 0x0023_0498;
    const SET: u32 = 0x0023_049C;
    /// On mains; else on battery.
    const MAINS: u8 = 1;
    const BOTH: u8 = 3;

    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn DeviceIoControl(device: *mut c_void, code: u32, input: *const c_void, input_size: u32, output: *mut c_void, output_size: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
    }

    fn ask(device: &std::fs::File, code: u32, input: &[u8], output: &mut [u8]) -> Option<usize> {
        let mut returned = 0u32;
        // SAFETY: both buffers live through the call and have the sizes given; the device is open.
        let done = unsafe { DeviceIoControl(device.as_raw_handle(), code, input.as_ptr().cast(), input.len() as u32, output.as_mut_ptr().cast(), output.len() as u32, &mut returned, std::ptr::null_mut()) };
        (done != 0).then_some((returned as usize).min(output.len()))
    }

    fn now(device: &std::fs::File) -> Option<u8> {
        let mut state = [0u8; 3];
        (ask(device, NOW, &[], &mut state)? == 3).then(|| if state[0] == MAINS { state[1] } else { state[2] })
    }

    /// The level it has now, after `to` (percent to percent). None: there is no such screen, or it
    /// didn't take it.
    pub fn change(to: &dyn Fn(u32) -> u32) -> Option<u32> {
        let device = std::fs::OpenOptions::new().read(true).write(true).open(r"\\.\LCD").ok()?;
        let mut levels = [0u8; 256];
        let count = ask(&device, LEVELS, &[], &mut levels)?;
        let current = u32::from(now(&device)?);
        let wanted = super::nearest_level(&levels[..count], current, to(current))?;
        ask(&device, SET, &[BOTH, wanted, wanted], &mut [])?;
        (now(&device)? == wanted).then_some(u32::from(wanted))
    }
}

/// The level a backlight has that is closest to `percent`, coming from `now`. Some only have a
/// few: "heller" is at least the next one then, or nothing would change.
fn nearest_level(levels: &[u8], now: u32, percent: u32) -> Option<u8> {
    let there = |level: &u8| *level <= 100 && (percent == now || (u32::from(*level) > now) == (percent > now) && u32::from(*level) != now);
    levels.iter().copied().filter(there).min_by_key(|level| u32::from(*level).abs_diff(percent)).or_else(|| levels.iter().copied().filter(|level| *level <= 100).min_by_key(|level| u32::from(*level).abs_diff(percent)))
}

/// NOVA Live: every screen that answers, brighter or darker. `to`: the new percentage for the
/// one it has. Returns what the main one has now.
pub(crate) fn change_brightness(to: &dyn Fn(u32) -> u32) -> Result<u32, String> {
    let mut now = None;
    each_screen(Some("all"), |_, _handle, range| {
        let Some((min, current, max)) = range else { return };
        let level = to(to_percent(min, current, max));
        // SAFETY: a handle that is open for this visit.
        #[cfg(windows)]
        let taken = unsafe { ddc::SetMonitorBrightness(_handle, from_percent(level, min, max)) } != 0;
        #[cfg(not(windows))]
        let taken = false;
        if taken {
            now.get_or_insert(level);
        }
    });
    #[cfg(windows)]
    let now = {
        // With a monitor beside it both change.
        let own = backlight::change(to);
        now.or(own)
    };
    now.ok_or_else(|| "Die Helligkeit gibt dein Bildschirm nicht her: Sie lässt sich nur an ihm selbst oder mit den Tasten dafür stellen.".into())
}

/// One screen ("all": every one that answers) to `level` percent. Returns the screens it touched.
#[tauri::command]
pub async fn dock_extras_brightness<R: Runtime>(window: WebviewWindow<R>, id: String, level: u32) -> CommandResult<Vec<Screen>> {
    only_dock(&window)?;
    if !screen_id_ok(&id) || level > 100 {
        return Err("Unbekannter Bildschirm".into());
    }
    blocking(move || {
        let mut hit = false;
        let mut failed = false;
        let screens = each_screen(Some(&id), |screen, _handle, range| {
            let Some((min, _, max)) = range else { return };
            hit = true;
            #[cfg(windows)]
            {
                // SAFETY: a handle that is open for this visit.
                if unsafe { ddc::SetMonitorBrightness(_handle, from_percent(level, min, max)) } != 0 {
                    screen.level = Some(level);
                } else {
                    failed = true;
                }
            }
            #[cfg(not(windows))]
            let _ = (min, max, &mut failed);
        });
        if !hit {
            return Err("Dieser Bildschirm lässt sich nicht über DDC/CI einstellen.".into());
        }
        if failed && id != "all" {
            return Err("Der Bildschirm hat die Helligkeit nicht angenommen.".into());
        }
        Ok(screens)
    })
    .await
}

// ===========================================================================
// Screenshots: the newest in Windows' screenshots folder
// ===========================================================================

/// Sent at most (the card shows eight; each thumbnail is some 15 KB of text).
const MOST_SHOTS: usize = 8;
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
/// The thumbnails' longer edge (px; the card shows them at about half, sharp on a 4K screen).
const THUMB_EDGE: i32 = 240;
/// A picture copied at most this big (pixels).
const MOST_PIXELS: u64 = 40_000_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    id: String,
    name: String,
    /// When it was taken (Unix ms).
    at: u64,
    bytes: u64,
    width: Option<u32>,
    height: Option<u32>,
    /// A JPEG data URL, or None while Windows has none.
    thumb: Option<String>,
    /// A PNG: it can go onto the clipboard as a picture.
    copyable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shots {
    /// The folder exists (it comes with the first screenshot).
    found: bool,
    shots: Vec<Shot>,
}

#[cfg(windows)]
pub(crate) fn screenshots_folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Screenshots, KF_FLAG_DEFAULT};
    // SAFETY: Windows allocates the path; it is copied and freed right away.
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DEFAULT, None).ok().and_then(|raw| {
            let path = raw.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(raw.0 as *const _));
            path
        })
    };
    known.or_else(|| crate::files::known_folders().into_iter().find(|f| f.id == "pictures").map(|f| PathBuf::from(f.path).join("Screenshots")))
}

#[cfg(not(windows))]
pub(crate) fn screenshots_folder() -> Option<PathBuf> {
    None
}

pub fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|ext| PICTURES.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

fn is_png(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

/// The newest pictures of a folder, newest first: path, when, size.
fn newest_pictures(folder: &Path, most: usize) -> Vec<(PathBuf, u64, u64)> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<(PathBuf, u64, u64)> = entries
        .flatten()
        .filter(|entry| is_picture(&entry.path()))
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((entry.path(), meta.modified().ok().and_then(system_ms)?, meta.len()))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found.truncate(most);
    found
}

fn shot_id(path: &Path, at: u64) -> String {
    crate::apps::stable_id("shot", &format!("{}|{at}", path.display()))
}

/// A PNG's size from its header (no decoding).
pub fn png_size(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 24 || &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(head[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(head[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

fn png_size_of(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    png_size(&head)
}

/// Windows' own thumbnail of a picture as a JPEG data URL (kept per file as it is now; a picture
/// Windows has none for is remembered too, so it isn't asked again at every look).
#[cfg(windows)]
fn thumbnail(path: &Path, at: u64, bytes: u64) -> Option<String> {
    type Key = (PathBuf, u64, u64);
    static THUMBS: Mutex<Option<HashMap<Key, Option<String>>>> = Mutex::new(None);
    let key: Key = (path.to_path_buf(), at, bytes);
    if let Some(known) = THUMBS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        return known.clone();
    }
    let made = crate::shell::with_com(true, || shell_thumbnail(path)).ok();
    let mut thumbs = THUMBS.lock().unwrap_or_else(|p| p.into_inner());
    let thumbs = thumbs.get_or_insert_with(HashMap::new);
    if thumbs.len() > 60 {
        thumbs.clear();
    }
    thumbs.insert(key, made.clone());
    made
}

#[cfg(not(windows))]
fn thumbnail(_: &Path, _: u64, _: u64) -> Option<String> {
    None
}

#[cfg(windows)]
fn shell_thumbnail(path: &Path) -> CommandResult<String> {
    use base64::Engine;
    let (width, height, pixels) = shell_pixels(path, THUMB_EDGE)?;
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 82).encode(&pixels, width as u16, height as u16, jpeg_encoder::ColorType::Rgba).map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

/// A picture as Windows' thumbnailer reads it (any kind it knows), at most `edge` pixels long,
/// as straight RGBA rows. The caller has COM.
#[cfg(windows)]
fn shell_pixels(path: &Path, edge: i32) -> CommandResult<(u32, u32, Vec<u8>)> {
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};
    // SAFETY: COM is initialized by the caller; the HBITMAP is ours and deleted below; the pixel
    // buffer is sized for the rows GetDIBits copies.
    let (width, height, mut pixels) = unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).map_err(com_err)?;
        let bitmap = factory.GetImage(SIZE { cx: edge, cy: edge }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).map_err(com_err)?;
        let mut info_bitmap = BITMAP::default();
        let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info_bitmap as *mut BITMAP as *mut c_void));
        let (width, height) = (info_bitmap.bmWidth, info_bitmap.bmHeight.abs());
        if read == 0 || width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            let _ = DeleteObject(bitmap.into());
            return Err("Kein Vorschaubild".into());
        }
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        if lines == 0 {
            return Err("Kein Vorschaubild".into());
        }
        (width as u32, height as u32, pixels)
    };
    crate::shell::bgra_premultiplied_to_rgba(&mut pixels);
    Ok((width, height, pixels))
}

fn shots(most: usize) -> Shots {
    let Some(folder) = screenshots_folder().filter(|f| f.is_dir()) else { return Shots { found: false, shots: Vec::new() } };
    let shots = newest_pictures(&folder, most.clamp(1, MOST_SHOTS))
        .into_iter()
        .map(|(path, at, bytes)| {
            let size = if is_png(&path) { png_size_of(&path) } else { None };
            Shot {
                id: shot_id(&path, at),
                name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                at,
                bytes,
                width: size.map(|s| s.0),
                height: size.map(|s| s.1),
                thumb: thumbnail(&path, at, bytes),
                copyable: is_png(&path),
            }
        })
        .collect();
    Shots { found: true, shots }
}

/// A screenshot by the id `shots` gave it, while it is still one of the newest.
fn shot_path(id: &str) -> CommandResult<PathBuf> {
    let folder = screenshots_folder().ok_or("Der Screenshot-Ordner ist nicht da.")?;
    newest_pictures(&folder, MOST_SHOTS * 2).into_iter().find(|(path, at, _)| shot_id(path, *at) == id).map(|(path, ..)| path).ok_or_else(|| "Diesen Screenshot gibt es nicht mehr.".into())
}

/// A plain 32-bit DIB (bottom-up, BGRA) from straight RGBA rows (top-down).
pub fn dib_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    let mut out = Vec::with_capacity(40 + rgba.len());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((row * height as usize) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // resolution and colour counts
    for y in (0..height as usize).rev() {
        for px in rgba[y * row..(y + 1) * row].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

/// A PNG as straight RGBA rows.
fn decode_png(path: &Path) -> CommandResult<(u32, u32, Vec<u8>)> {
    let (width, height) = png_size_of(path).ok_or("Das ist kein PNG-Bild.")?;
    if width as u64 * height as u64 > MOST_PIXELS {
        return Err("Das Bild ist zu groß zum Kopieren.".into());
    }
    let unreadable = |_| "Das Bild ließ sich nicht lesen.".to_string();
    let file = std::fs::File::open(path).map_err(|_| "Den Screenshot gibt es nicht mehr.".to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(unreadable)?;
    let mut buffer = vec![0u8; reader.output_buffer_size().ok_or("Das Bild ist zu groß zum Kopieren.")?];
    let frame = reader.next_frame(&mut buffer).map_err(unreadable)?;
    buffer.truncate(frame.buffer_size());
    let pixels = (frame.width as usize) * (frame.height as usize);
    // RGBA as it is (a big screenshot isn't copied once more); the rest widened to it.
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buffer.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("Dieses PNG kann ich nicht kopieren.".into()),
    };
    if rgba.len() != pixels * 4 {
        return Err("Das Bild ist beschädigt.".into());
    }
    Ok((frame.width, frame.height, rgba))
}

/// The newest screenshot's file, and its thumbnail and time for a page that offers it (discord_shot.rs).
pub(crate) fn newest_shot() -> Option<(PathBuf, u64, Option<String>)> {
    let folder = screenshots_folder().filter(|f| f.is_dir())?;
    let (path, at, bytes) = newest_pictures(&folder, 1).into_iter().next()?;
    let thumb = thumbnail(&path, at, bytes);
    Some((path, at, thumb))
}

/// The file of a screenshot the dock shows, by the id `shots` gave it.
pub(crate) fn shot_file(id: &str) -> CommandResult<PathBuf> {
    shot_path(id)
}

/// A screenshot's pixels (RGBA): a PNG as it is, anything else as Windows reads it.
pub(crate) fn shot_pixels(path: &Path) -> CommandResult<(u32, u32, Vec<u8>)> {
    if is_png(path) {
        return decode_png(path);
    }
    #[cfg(windows)]
    {
        crate::shell::with_com(true, || shell_pixels(path, 4096)).map_err(|_| "Das Bild ließ sich nicht lesen.".into())
    }
    #[cfg(not(windows))]
    {
        Err("Das Bild ließ sich nicht lesen.".into())
    }
}

fn copy_shot(path: &Path) -> CommandResult<()> {
    let (width, height, rgba) = decode_png(path)?;
    super::clipboard::write_picture(super::clipboard::CF_DIB, &dib_from_rgba(width, height, &rgba))
}

/// The newest screenshots with thumbnails (`most`: fewer, for the tile).
#[tauri::command]
pub async fn dock_extras_shots<R: Runtime>(window: WebviewWindow<R>, most: Option<usize>) -> CommandResult<Shots> {
    only_dock(&window)?;
    blocking(move || Ok(shots(most.unwrap_or(MOST_SHOTS)))).await
}

/// A screenshot opened, shown in Explorer or copied as a picture (by its id); the folder; or
/// Windows' snipping bar for a new one.
#[tauri::command]
pub async fn dock_extras_shot<R: Runtime>(window: WebviewWindow<R>, action: String, id: Option<String>) -> CommandResult<()> {
    only_dock(&window)?;
    blocking(move || match action.as_str() {
        "take" => crate::shell::run_program("ms-screenclip:", ""),
        "folder" => {
            let folder = screenshots_folder().filter(|f| f.is_dir()).ok_or("Noch keine Screenshots – der Ordner entsteht mit dem ersten.")?;
            crate::shell::open_path(&folder)
        }
        "open" | "reveal" | "copy" => {
            let path = shot_path(id.as_deref().unwrap_or_default())?;
            match action.as_str() {
                "open" => crate::shell::open_path(&path),
                "reveal" => crate::shell::reveal_path(&path),
                _ => copy_shot(&path),
            }
        }
        _ => Err("Unbekannte Aktion".into()),
    })
    .await
}

// ===========================================================================
// Ordner: favourite folders, opened in Explorer
// ===========================================================================

const MOST_FOLDERS: usize = 16;
/// Entries counted at most (a huge folder stops there: "9999+").
const MOST_COUNTED: usize = 9_999;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    path: String,
    /// Its name ("Projekte"; a drive: "C:").
    name: String,
    exists: bool,
    /// Entries in it (up to 10 000: then "9999+").
    items: Option<u32>,
    /// When something in it last came or went (Unix ms).
    changed: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// "desktop", "documents", "downloads", "pictures", "music", "videos", "screenshots", "home", "onedrive".
    key: &'static str,
    path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folders {
    folders: Vec<FolderInfo>,
    suggestions: Vec<Suggestion>,
}

/// A folder path from the page: absolute and on a drive letter (no network shares or devices, so
/// nothing reaches out to another computer), of a sane length, without control characters; not
/// on a mapped network drive and not behind a link to a share.
pub fn checked_folder(path: &str) -> CommandResult<PathBuf> {
    use std::path::{Component, Prefix};
    let trimmed = path.trim();
    let bad = || "Das ist kein gültiger Ordner.".to_string();
    if trimmed.is_empty() || trimmed.len() > 1024 || trimmed.chars().any(char::is_control) {
        return Err(bad());
    }
    let path = PathBuf::from(trimmed);
    let on_drive = matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)));
    if !on_drive || !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(bad());
    }
    if off_this_pc(&path, 0) {
        return Err("Netzlaufwerke und Freigaben öffnet das Dock nicht – nur Ordner auf diesem PC.".into());
    }
    Ok(path)
}

#[cfg(windows)]
mod drive {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn GetDriveTypeW(root: *const u16) -> u32;
    }
    /// GetDriveTypeW's answer for a network drive.
    pub const REMOTE: u32 = 4;
}

/// Whether a drive letter is a mapped network drive.
#[cfg(windows)]
fn network_drive(letter: u8) -> bool {
    let root: Vec<u16> = format!("{}:\\", letter as char).encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated root path that lives through the call.
    unsafe { drive::GetDriveTypeW(root.as_ptr()) == drive::REMOTE }
}

#[cfg(not(windows))]
fn network_drive(_: u8) -> bool {
    false
}

/// Whether a path leads off this PC: a share, a mapped network drive, or a link on the way (a
/// symbolic link or junction) that points to one. Only the links themselves are read, never what
/// they point to, so asking reaches out to nothing.
fn off_this_pc(path: &Path, depth: u8) -> bool {
    use std::path::{Component, Prefix};
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                if network_drive(letter) {
                    return true;
                }
            }
            // A disk without a letter, mounted in a folder (a junction's target).
            Prefix::Verbatim(name) if name.to_string_lossy().starts_with("Volume{") => {}
            _ => return true,
        },
        // A link's relative target is joined to the link's folder below.
        _ => {}
    }
    if depth > 8 {
        return true;
    }
    path.ancestors().any(|step| {
        std::fs::symlink_metadata(step).is_ok_and(|meta| meta.file_type().is_symlink())
            && std::fs::read_link(step).map_or(true, |target| off_this_pc(&step.parent().map_or_else(|| target.clone(), |folder| folder.join(&target)), depth + 1))
    })
}

fn folder_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().trim_end_matches(['\\', '/']).to_string())
}

fn folder_info(raw: &str) -> FolderInfo {
    let Ok(path) = checked_folder(raw) else {
        return FolderInfo { path: raw.chars().take(1024).collect(), name: String::new(), exists: false, items: None, changed: None };
    };
    let meta = std::fs::metadata(&path).ok().filter(|m| m.is_dir());
    let items = meta.as_ref().and_then(|_| std::fs::read_dir(&path).ok()).map(|entries| entries.flatten().filter(|e| !e.file_name().eq_ignore_ascii_case("desktop.ini")).take(MOST_COUNTED + 1).count() as u32);
    FolderInfo { name: folder_name(&path), path: path.to_string_lossy().into_owned(), exists: meta.is_some(), items, changed: meta.and_then(|m| m.modified().ok()).and_then(system_ms) }
}

fn suggestions() -> Vec<Suggestion> {
    let mut found: Vec<Suggestion> = Vec::new();
    for folder in crate::files::known_folders() {
        let key = match folder.id {
            "desktop" => "desktop",
            "documents" => "documents",
            "downloads" => "downloads",
            "pictures" => "pictures",
            "music" => "music",
            "videos" => "videos",
            _ => continue,
        };
        found.push(Suggestion { key, path: folder.path });
    }
    let extra = [
        ("screenshots", screenshots_folder()),
        ("home", std::env::var_os("USERPROFILE").map(PathBuf::from)),
        ("onedrive", std::env::var_os("OneDrive").map(PathBuf::from)),
    ];
    for (key, path) in extra {
        if let Some(path) = path.filter(|p| p.is_dir() && checked_folder(&p.to_string_lossy()).is_ok()) {
            found.push(Suggestion { key, path: path.to_string_lossy().into_owned() });
        }
    }
    found
}

/// The favourites as they are now (how many entries, when last changed), and folders to suggest.
#[tauri::command]
pub async fn dock_extras_folders<R: Runtime>(window: WebviewWindow<R>, paths: Vec<String>) -> CommandResult<Folders> {
    only_dock(&window)?;
    blocking(move || Ok(Folders { folders: paths.iter().take(MOST_FOLDERS).map(|p| folder_info(p)).collect(), suggestions: suggestions() })).await
}

/// A favourite opened in Explorer: only an existing directory on a drive.
#[tauri::command]
pub async fn dock_extras_folder_open<R: Runtime>(window: WebviewWindow<R>, path: String) -> CommandResult<()> {
    only_dock(&window)?;
    let path = checked_folder(&path)?;
    blocking(move || {
        if !path.is_dir() {
            return Err("Diesen Ordner gibt es nicht mehr.".into());
        }
        crate::shell::open_path(&path)
    })
    .await
}

/// Windows' folder dialog; the folder picked (None: closed without one).
#[tauri::command]
pub async fn dock_extras_folder_pick<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Option<FolderInfo>> {
    use tauri_plugin_dialog::DialogExt;
    only_dock(&window)?;
    blocking(move || {
        let Some(picked) = app.dialog().file().set_title("Ordner fürs Dock wählen").blocking_pick_folder() else { return Ok(None) };
        let path = picked.into_path().map_err(|e| e.to_string())?;
        let path = path.to_string_lossy();
        checked_folder(&path)?;
        let info = folder_info(&path);
        if !info.exists {
            return Err("Diesen Ordner kann das Dock nicht öffnen (nur Ordner auf einem Laufwerk).".into());
        }
        Ok(Some(info))
    })
    .await
}

// ===========================================================================
// Spielzeit: the game NOVA sees (agent/play.rs: a game in fullscreen while NOVA runs)
// ===========================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameNow {
    /// Its window's title.
    title: String,
    /// When its process started (Unix ms).
    started: u64,
    /// When NOVA saw it end (Unix ms), if it did.
    ended: Option<u64>,
    /// It still runs (its process is there).
    running: bool,
}

pub fn game_now(game: &crate::agent::play::Game, alive: bool) -> GameNow {
    GameNow { title: game.title.chars().take(80).collect::<String>().trim().to_string(), started: game.started * 1000, ended: game.ended.map(|at| at * 1000), running: game.ended.is_none() && alive }
}

/// The game's process is still the one that started then (not a new one with its number).
fn game_alive(game: &crate::agent::play::Game) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    if game.ended.is_some() {
        return false;
    }
    let Ok(mut system) = System::new() else { return false };
    let pid = Pid::from_u32(game.pid);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    system.process(pid).is_some_and(|process| process.start_time() <= game.started + 2)
}

/// The game in front or the last one since NOVA started (None: none yet).
#[tauri::command]
pub async fn dock_extras_game<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Option<GameNow>> {
    only_dock(&window)?;
    let Some(game) = crate::agent::play::current_game(&app) else { return Ok(None) };
    blocking(move || Ok(Some(game_now(&game, game_alive(&game))))).await
}

// ===========================================================================
// QR-Code: a text, a link or a WLAN as a QR code for the phone
// ===========================================================================

/// Characters in a QR code at most (it stays readable on a screen).
const MOST_QR: usize = 1200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Qr {
    /// Modules per side (without the quiet zone).
    size: i32,
    /// An SVG path of the dark modules, one unit each.
    path: String,
    /// What it says.
    text: String,
}

/// The dark modules of `text`'s QR code as runs per row ("M3 0h2v1h-2z…").
pub fn qr_code(text: &str) -> CommandResult<Qr> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Gib zuerst etwas ein.".into());
    }
    if text.chars().count() > MOST_QR {
        return Err(format!("Das ist zu lang für einen QR-Code (höchstens {MOST_QR} Zeichen)."));
    }
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).map_err(|_| "Das ist zu lang für einen QR-Code.".to_string())?;
    let size = qr.size();
    let mut path = String::new();
    for y in 0..size {
        let mut x = 0;
        while x < size {
            if !qr.get_module(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < size && qr.get_module(x, y) {
                x += 1;
            }
            path.push_str(&format!("M{start} {y}h{}v1h-{}z", x - start, x - start));
        }
    }
    Ok(Qr { size, path, text: text.to_string() })
}

/// The QR code of `text`, or (with `clipboard`) of the text on the clipboard now; texts a
/// password manager marks as not for others stay out.
#[tauri::command]
pub async fn dock_extras_qr<R: Runtime>(window: WebviewWindow<R>, text: Option<String>, clipboard: Option<bool>) -> CommandResult<Qr> {
    only_dock(&window)?;
    blocking(move || {
        if clipboard == Some(true) {
            return match super::clipboard::read() {
                Some(super::clipboard::Content::Text(text)) => qr_code(&text),
                _ => Err("Auf der Zwischenablage liegt gerade kein Text.".into()),
            };
        }
        qr_code(text.as_deref().unwrap_or_default())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_times() {
        // 2026-01-01T00:00:00Z
        assert_eq!(filetime_ms(134_116_992_000_000_000), Some(1_767_225_600_000));
        assert_eq!(filetime_ms(0), None);
        assert_eq!(filetime_ms(5), None);
    }

    #[test]
    fn names_apps_from_their_keys() {
        assert_eq!(app_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm", true), "WhatsAppDesktop");
        assert_eq!(app_name("Microsoft.Windows.Photos_8wekyb3d8bbwe", true), "Photos");
        assert_eq!(app_name("Claude_pzs8sxrjxfjjc", true), "Claude");
        assert_eq!(app_name("C:#Users#me#AppData#Local#Discord#app-1.0.9264#Discord.exe", false), "Discord");
        assert_eq!(app_name("E:#SteamLibrary#steamapps#common#Motion Soccer#Motion Soccer PRO.EXE", false), "Motion Soccer PRO");
        assert_eq!(app_name("C:#Tools#weird", false), "weird");
    }

    #[test]
    fn tells_in_use_from_used() {
        let start = 134_116_992_000_000_000;
        let listening = sensor_use("mic", "C:#Discord.exe", start, 0, false).unwrap();
        assert!(listening.in_use);
        assert_eq!(listening.last, 1_767_225_600_000);
        let done = sensor_use("mic", "C:#Discord.exe", start, start + 600_000_000, false).unwrap();
        assert!(!done.in_use);
        assert_eq!(done.last, 1_767_225_660_000);
        assert_eq!(sensor_use("mic", "C:#Never.exe", 0, 0, false), None);
    }

    #[test]
    fn keeps_one_entry_per_app_in_use_first() {
        let start = 134_116_992_000_000_000u64;
        let uses = tidy_uses(vec![
            sensor_use("mic", "C:#old#Discord.exe", start, start + 10, false).unwrap(),
            sensor_use("mic", "C:#new#Discord.exe", start + 50_000_000, start + 60_000_000, false).unwrap(),
            sensor_use("cam", "C:#Zoom.exe", start, start + 20, false).unwrap(),
            sensor_use("mic", "Teams_x", start - 1_000_000_000, 0, true).unwrap(),
        ]);
        assert_eq!(uses.len(), 3);
        assert_eq!(uses[0].name, "Teams");
        assert!(uses[0].in_use);
        assert_eq!(uses[1].name, "Discord");
        assert_eq!(uses[1].last, filetime_ms(start + 60_000_000).unwrap());
    }

    #[test]
    fn a_backlight_gets_a_level_it_has() {
        assert_eq!(nearest_level(&[0, 10, 20, 30, 100], 10, 26), Some(30));
        assert_eq!(nearest_level(&[0, 25, 50, 75, 100], 50, 60), Some(75), "a bit brighter is at least one step");
        assert_eq!(nearest_level(&[0, 25, 50, 75, 100], 50, 40), Some(25));
        assert_eq!(nearest_level(&[0, 25, 50, 75, 100], 100, 100), Some(100), "it is as bright as it gets");
        assert_eq!(nearest_level(&[], 50, 50), None);
    }

    #[test]
    fn maps_brightness_both_ways() {
        assert_eq!(to_percent(0, 90, 100), 90);
        assert_eq!(to_percent(0, 0, 100), 0);
        assert_eq!(to_percent(10, 60, 110), 50);
        assert_eq!(to_percent(5, 5, 5), 0);
        assert_eq!(from_percent(50, 10, 110), 60);
        assert_eq!(from_percent(100, 0, 100), 100);
        assert_eq!(from_percent(140, 0, 100), 100);
        assert_eq!(from_percent(30, 0, 50), 15);
        for level in 0..=100 {
            assert_eq!(to_percent(0, from_percent(level, 0, 100), 100), level);
        }
    }

    #[test]
    fn knows_screens_by_their_id() {
        assert!(screen_id_ok("all"));
        assert!(screen_id_ok("\\\\.\\DISPLAY1#0"));
        assert!(screen_id_ok("\\\\.\\DISPLAY12#1"));
        assert!(!screen_id_ok("\\\\.\\DISPLAY1"));
        assert!(!screen_id_ok("C:\\Windows#0"));
        assert!(!screen_id_ok(&format!("\\\\.\\DISPLAY{}#0", "9".repeat(80))));
    }

    #[test]
    fn reads_a_png_size_from_its_header() {
        let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        head.extend_from_slice(&2560u32.to_be_bytes());
        head.extend_from_slice(&1440u32.to_be_bytes());
        assert_eq!(png_size(&head), Some((2560, 1440)));
        assert_eq!(png_size(b"GIF89a................."), None);
        assert!(is_picture(Path::new("C:\\a\\Screenshot 1.PNG")));
        assert!(!is_picture(Path::new("C:\\a\\setup.exe")));
    }

    #[test]
    fn builds_a_bottom_up_dib() {
        // Two rows: red on top, blue below.
        let dib = dib_from_rgba(1, 2, &[255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(dib.len(), 40 + 8);
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
        // The bottom row first, as BGRA.
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
        assert_eq!(&dib[44..48], &[0, 0, 255, 255]);
    }

    #[cfg(windows)]
    #[test]
    fn takes_only_folders_on_a_drive() {
        assert!(checked_folder("C:\\Users\\me\\Projekte").is_ok());
        assert!(checked_folder("  D:\\Spiele  ").is_ok());
        assert!(checked_folder("C:\\").is_ok());
        assert!(checked_folder("\\\\server\\share").is_err());
        assert!(checked_folder("\\\\?\\C:\\Windows").is_err());
        assert!(checked_folder("\\\\.\\PhysicalDrive0").is_err());
        assert!(checked_folder("Projekte").is_err());
        assert!(checked_folder("C:\\a\\..\\Windows").is_err());
        assert!(checked_folder("C:\\a\nb").is_err());
        assert!(checked_folder("").is_err());
        assert_eq!(folder_name(Path::new("C:\\Users\\me\\Projekte")), "Projekte");
        assert_eq!(folder_name(Path::new("C:\\")), "C:");
        assert!(!folder_info("\\\\server\\share").exists);
        // Shares in every spelling lead off the PC; the system drive doesn't.
        assert!(off_this_pc(Path::new("\\\\?\\UNC\\server\\share"), 0));
        assert!(off_this_pc(Path::new("//server/share/x"), 0));
        assert!(!off_this_pc(Path::new("C:\\Windows"), 0));
        assert!(!off_this_pc(Path::new("\\\\?\\C:\\Windows"), 0));
    }

    /// A link to a share (made only where Windows lets this user make links, else skipped):
    /// neither the link nor a folder behind it passes; the link itself is never followed.
    #[cfg(windows)]
    #[test]
    fn refuses_links_that_lead_to_a_share() {
        let base = std::env::temp_dir().join(format!("nova-extras-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real")).unwrap();
        let away = base.join("away");
        let near = base.join("near");
        if std::os::windows::fs::symlink_dir("\\\\nova-test-host.invalid\\share", &away).is_ok() && std::os::windows::fs::symlink_dir("real", &near).is_ok() {
            assert!(checked_folder(&away.to_string_lossy()).is_err());
            assert!(checked_folder(&away.join("Projekte").to_string_lossy()).is_err());
            assert!(checked_folder(&near.to_string_lossy()).is_ok());
        } else {
            eprintln!("this user can't make links here: skipped");
        }
        let _ = std::fs::remove_dir(&away);
        let _ = std::fs::remove_dir(&near);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn makes_qr_codes_and_refuses_too_much() {
        let qr = qr_code("  https://nova.example/  ").unwrap();
        assert_eq!(qr.text, "https://nova.example/");
        assert_eq!(qr.size, 25);
        assert!(qr.path.starts_with("M0 0h7v1h-7z"));
        assert!(qr_code("   ").is_err());
        assert!(qr_code(&"x".repeat(MOST_QR + 1)).is_err());
        assert!(qr_code(&"x".repeat(MOST_QR)).is_ok());
    }

    #[test]
    fn opens_only_known_settings() {
        assert_eq!(settings_link("updates"), Some("ms-settings:windowsupdate"));
        assert_eq!(settings_link("privacy-mic"), Some("ms-settings:privacy-microphone"));
        assert_eq!(settings_link("ms-settings:anything"), None);
        assert_eq!(settings_link("cmd.exe"), None);
    }

    #[test]
    fn tells_a_running_game_from_one_that_ended() {
        let game = crate::agent::play::Game { title: "  Counter-Strike 2 ".into(), pid: 42, started: 1_765_000_000, ended: None };
        assert_eq!(game_now(&game, true), GameNow { title: "Counter-Strike 2".into(), started: 1_765_000_000_000, ended: None, running: true });
        assert!(!game_now(&game, false).running);
        let over = crate::agent::play::Game { ended: Some(1_765_003_600), ..game };
        assert_eq!(game_now(&over, true).ended, Some(1_765_003_600_000));
        assert!(!game_now(&over, true).running);
    }

    /// Reads (never sets) this PC's screens, Windows' record and the recycle bin: they answer.
    #[cfg(windows)]
    #[test]
    #[ignore = "reads this PC's hardware and registry"]
    fn reads_this_pc() {
        let screens = each_screen(None, |_, _, _| {});
        eprintln!("screens: {screens:?}");
        eprintln!("uses: {:?}", sensor_uses());
        eprintln!("pc: {:?}", pc_state(true));
        eprintln!("mic: {:?}", microphone(None));
        eprintln!("shots: {}", shots(MOST_SHOTS).shots.iter().map(|s| format!("{} {:?}x{:?} thumb={}", s.name, s.width, s.height, s.thumb.as_ref().map_or(0, String::len))).collect::<Vec<_>>().join(", "));
    }
}
