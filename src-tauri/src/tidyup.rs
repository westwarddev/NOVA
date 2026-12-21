//! The page "Aufräumen" (NOVA 2.0): what could go to free space and what starts with Windows,
//! as plain numbers for the main window. It reads and clears through `agent::cleanup`, the
//! same code NOVA AI uses, so only the groups listed there can ever be cleared this way.
//! The page asks before it clears anything; this side only accepts a known group.
//!
//! Windows keeps its own temporary folder closed to programs without administrator rights.
//! For that one folder NOVA can start itself once more with Windows' administrator question
//! (`ELEVATED_FLAG`); that process clears the folder like any other group, says through its
//! exit code how much it freed, and ends. Nothing else ever runs with those rights.
//!
//! The bigger parts have their own files: `duplicates`, `desktop`, `space`, and `regular` for
//! the weekly round. They hand the page ids instead of paths and accept only those back.

pub mod desktop;
pub mod duplicates;
pub mod places;
mod preview;
mod recycle;
pub mod regular;
pub mod space;
pub mod walk;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State, WebviewWindow};

use crate::agent::cleanup::{self, DownloadFile, Group};
use crate::startup_apps::{self, StartupApp};
use crate::storage::Database;

/// How many files of a kind the page gets; the biggest come first.
const SHOWN_FILES: usize = 8;

/// `nova.exe --tidy-windows-temp`: clears Windows' temporary folder and ends (see `elevated_main`).
pub const ELEVATED_FLAG: &str = "--tidy-windows-temp";
/// What the page gets when the user said no to Windows' question.
pub(crate) const CANCELLED: &str = "cancelled";

/// An exit code that carries a result starts with this mark, so a crash or any other way to
/// end is never read as "freed so much". The rest are the megabytes freed.
const RESULT_MARK: u32 = 0x4E00_0000;
const RESULT_MASK: u32 = 0xFF00_0000;
const RESULT_MOST: u64 = 0x00FF_FFFF;
const MEGABYTE: u64 = 1024 * 1024;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TidyGroup {
    id: &'static str,
    bytes: u64,
    items: u64,
    /// False when Windows doesn't let NOVA look inside: then "nothing found" doesn't mean clean.
    readable: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TidyFile {
    name: String,
    bytes: u64,
    days_old: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyScan {
    /// Free space on the Windows drive.
    free_bytes: u64,
    /// What a click can clear: temporary files, crash reports, the Recycle Bin.
    groups: Vec<TidyGroup>,
    /// Installers lying in Downloads, and how much all of them take.
    installers: Vec<TidyFile>,
    installer_bytes: u64,
    /// Big files in Downloads nobody touched for 90 days: shown for the user to decide.
    large_old: Vec<TidyFile>,
    /// What starts with Windows, and whether Windows' switch for it is on.
    startup: Vec<StartupApp>,
}

fn shown(files: Vec<DownloadFile>) -> Vec<TidyFile> {
    files.into_iter().take(SHOWN_FILES).map(|file| TidyFile { name: file.name, bytes: file.size, days_old: file.days_old }).collect()
}

/// Looks, changes nothing.
fn scan() -> TidyScan {
    let groups = Group::ALL
        .into_iter()
        .map(|group| {
            let (bytes, items) = cleanup::group_size(group);
            TidyGroup { id: group.id(), bytes, items, readable: cleanup::group_readable(group) }
        })
        .collect();
    let (installers, large_old) = cleanup::downloads();
    let installer_bytes = installers.iter().map(|file| file.size).sum();
    TidyScan { free_bytes: cleanup::free_space(), groups, installers: shown(installers), installer_bytes, large_old: shown(large_old), startup: startup_apps::list() }
}

#[tauri::command]
pub async fn tidy_scan() -> Result<TidyScan, String> {
    tauri::async_runtime::spawn_blocking(scan).await.map_err(|e| e.to_string())
}

/// Clears one group and returns the bytes it freed. Anything but a known group is refused.
#[tauri::command]
pub async fn tidy_clear(group: String) -> Result<u64, String> {
    let group = Group::from_id(&group).ok_or_else(|| format!("Diese Gruppe gibt es nicht: {group}"))?;
    tauri::async_runtime::spawn_blocking(move || cleanup::clear_group(group)).await.map_err(|e| e.to_string())?
}

/// Switches one of this account's startup entries on or off, the way Windows' own settings
/// do; the entry stays. Returns what it is now.
#[tauri::command]
pub async fn tidy_set_autostart(name: String, enabled: bool) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || startup_apps::set_enabled(&name, enabled).map(|()| enabled)).await.map_err(|e| e.to_string())?
}

fn result_code(freed: u64) -> u32 {
    RESULT_MARK | freed.div_ceil(MEGABYTE).min(RESULT_MOST) as u32
}

/// The bytes an exit code stands for; None when the process ended any other way.
fn freed_from(code: u32) -> Option<u64> {
    (code & RESULT_MASK == RESULT_MARK).then(|| u64::from(code & !RESULT_MASK) * MEGABYTE)
}

/// The process Windows started with administrator rights: clears Windows' temporary folder
/// by the same rules as every group (older than a day, not in use, no links followed).
pub fn elevated_main() -> i32 {
    match cleanup::clear_group(Group::WindowsTemp) {
        Ok(freed) => result_code(freed) as i32,
        Err(_) => 1,
    }
}

/// Starts NOVA once more with Windows' administrator question in front of `owner`, waits for
/// it and returns its exit code. `parameters`: a flag main.rs knows, and its words (the icons
/// and arrows of `windows_look` use the same way).
#[cfg(windows)]
pub(crate) fn run_self_elevated(owner: Option<isize>, parameters: &str) -> Result<u32, String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let exe = HSTRING::from(std::env::current_exe().map_err(|e| e.to_string())?.as_os_str());
    let parameters = HSTRING::from(parameters);
    crate::shell::with_com(true, || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            hwnd: HWND(owner.unwrap_or(0) as *mut core::ffi::c_void),
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe.as_ptr()),
            lpParameters: PCWSTR(parameters.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        // SAFETY: `info` and the strings it points to live for the whole call.
        if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
            // ERROR_CANCELLED: the user said no to Windows' question.
            return Err(if error.code().0 as u32 == 0x8007_04C7 { CANCELLED.to_string() } else { format!("Windows konnte NOVA nicht mit Administrator-Rechten starten: {}", error.message()) });
        }
        if info.hProcess.is_invalid() {
            return Err("Windows hat nicht verraten, ob es geklappt hat.".into());
        }
        // SAFETY: the handle is ours (SEE_MASK_NOCLOSEPROCESS) and closed once below.
        unsafe {
            let finished = WaitForSingleObject(info.hProcess, 10 * 60 * 1000) == WAIT_OBJECT_0;
            let mut code = 0u32;
            let read = GetExitCodeProcess(info.hProcess, &mut code).is_ok();
            let _ = CloseHandle(info.hProcess);
            if finished && read {
                Ok(code)
            } else {
                Err("Das hat zu lange gedauert. Schau später noch einmal nach.".into())
            }
        }
    })
}

#[cfg(not(windows))]
pub(crate) fn run_self_elevated(_: Option<isize>, _: &str) -> Result<u32, String> {
    Err("Das geht nur unter Windows.".into())
}

/// Clears Windows' temporary folder with administrator rights: Windows asks the user, a
/// second NOVA does the clearing and ends. Returns the bytes freed (rounded up to megabytes);
/// "cancelled" when the user said no.
#[tauri::command]
pub async fn tidy_clear_windows_temp_elevated(window: tauri::WebviewWindow) -> Result<u64, String> {
    let owner = window.hwnd().ok().map(|hwnd| hwnd.0 as isize);
    let code = tauri::async_runtime::spawn_blocking(move || run_self_elevated(owner, ELEVATED_FLAG)).await.map_err(|e| e.to_string())??;
    freed_from(code).ok_or_else(|| "Das Löschen mit Administrator-Rechten ist fehlgeschlagen.".to_string())
}

// ---------------------------------------------------------------------------
// Duplicates, desktop, storage and the weekly round
// ---------------------------------------------------------------------------

/// These look through the user's files: only the main window may ask for them.
fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
    if window.label() == crate::desktop::MAIN_LABEL { Ok(()) } else { Err("Nur im Hauptfenster.".into()) }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// Where the tidy-up may look: the user's libraries, their own picks, and the drives.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyPlaces {
    folders: Vec<places::PlaceView>,
    drives: Vec<space::Drive>,
}

#[tauri::command]
pub async fn tidy_places<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>) -> Result<TidyPlaces, String> {
    only_main(&window)?;
    Ok(TidyPlaces { folders: places::views(&db), drives: space::drives() })
}

/// The user picks a folder in Windows' own dialog; its path never comes from the page.
/// None when they closed the dialog.
#[tauri::command]
pub async fn tidy_place_add<R: Runtime>(window: WebviewWindow<R>, app: AppHandle<R>, db: State<'_, Database>) -> Result<Option<places::PlaceView>, String> {
    use tauri_plugin_dialog::DialogExt;
    only_main(&window)?;
    let Some(picked) = app.dialog().file().set_title("Welchen Ordner soll NOVA mit anschauen?").set_parent(&window).blocking_pick_folder() else { return Ok(None) };
    let path = picked.into_path().map_err(|_| "Diesen Ordner kann NOVA nicht öffnen.")?;
    places::add(&db, &path).map(|place| Some(places::PlaceView::from(&place)))
}

#[tauri::command]
pub async fn tidy_place_remove<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, id: String) -> Result<(), String> {
    only_main(&window)?;
    places::remove(&db, &id)
}

/// Looks for identical files in these places. `least_mb`: smaller files are left out.
#[tauri::command]
pub async fn tidy_duplicates_start<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, places: Vec<String>, least_mb: u64) -> Result<(), String> {
    only_main(&window)?;
    if ![0, 1, 100].contains(&least_mb) {
        return Err("Diese Größe kennt NOVA nicht.".into());
    }
    duplicates::start(places::by_ids(&db, &places)?, least_mb * MEGABYTE);
    Ok(())
}

#[tauri::command]
pub async fn tidy_duplicates_status<R: Runtime>(window: WebviewWindow<R>) -> Result<duplicates::Status, String> {
    only_main(&window)?;
    Ok(duplicates::status())
}

#[tauri::command]
pub async fn tidy_duplicates_cancel<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    only_main(&window)?;
    duplicates::cancel();
    Ok(())
}

/// Puts the chosen copies into the Recycle Bin. At least one of each group always stays.
#[tauri::command]
pub async fn tidy_duplicates_remove<R: Runtime>(window: WebviewWindow<R>, ids: Vec<String>) -> Result<duplicates::Removed, String> {
    only_main(&window)?;
    blocking(move || duplicates::remove(&ids)).await
}

/// A file or folder one of the parts handed out, by that part's id.
fn path_of(part: &str, id: &str) -> Result<std::path::PathBuf, String> {
    match part {
        "duplicates" => duplicates::path_of(id),
        "desktop" => desktop::path_of(id),
        "space" => space::path_of(id),
        _ => Err("Das kennt NOVA nicht.".into()),
    }
}

/// A small picture of a file; none when Windows has nothing to show.
#[tauri::command]
pub async fn tidy_preview<R: Runtime>(window: WebviewWindow<R>, part: String, id: String) -> Result<Option<preview::Preview>, String> {
    only_main(&window)?;
    blocking(move || Ok(preview::of(&path_of(&part, &id)?))).await
}

/// "Im Explorer zeigen"
#[tauri::command]
pub async fn tidy_show<R: Runtime>(window: WebviewWindow<R>, part: String, id: String) -> Result<(), String> {
    only_main(&window)?;
    blocking(move || {
        let path = path_of(&part, &id)?;
        if !path.exists() {
            return Err("Das ist nicht mehr da.".into());
        }
        crate::shell::reveal_path(&path)
    })
    .await
}

/// The Recycle Bin in Explorer.
#[tauri::command]
pub async fn tidy_open_bin<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    only_main(&window)?;
    blocking(|| crate::shell::run_program("shell:RecycleBinFolder", "")).await
}

/// Where the files on the desktop would go. Moves nothing.
#[tauri::command]
pub async fn tidy_desktop_plan<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, days: u32) -> Result<desktop::PlanView, String> {
    only_main(&window)?;
    desktop::plan(&db, days)
}

#[tauri::command]
pub async fn tidy_desktop_apply<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, ids: Vec<String>) -> Result<desktop::Moved, String> {
    only_main(&window)?;
    desktop::apply(&db, &ids)
}

#[tauri::command]
pub async fn tidy_desktop_undo<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, round: String) -> Result<desktop::Moved, String> {
    only_main(&window)?;
    desktop::undo(&db, &round)
}

/// Looks through a drive or a place: how much each folder takes. Read only.
#[tauri::command]
pub async fn tidy_space_start<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, id: String) -> Result<(), String> {
    only_main(&window)?;
    space::start(&db, &id)
}

#[tauri::command]
pub async fn tidy_space_status<R: Runtime>(window: WebviewWindow<R>) -> Result<space::Status, String> {
    only_main(&window)?;
    Ok(space::status())
}

#[tauri::command]
pub async fn tidy_space_cancel<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    only_main(&window)?;
    space::cancel();
    Ok(())
}

#[tauri::command]
pub async fn tidy_space_folder<R: Runtime>(window: WebviewWindow<R>, id: Option<String>) -> Result<space::Folder, String> {
    only_main(&window)?;
    blocking(move || space::folder(id.as_deref())).await
}

#[tauri::command]
pub async fn tidy_regular_get<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>) -> Result<regular::View, String> {
    only_main(&window)?;
    Ok(regular::view(&db))
}

#[tauri::command]
pub async fn tidy_regular_set<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>, plan: regular::Plan) -> Result<regular::View, String> {
    only_main(&window)?;
    regular::set(&db, plan)
}

/// The user has seen what the last round found.
#[tauri::command]
pub async fn tidy_regular_dismiss<R: Runtime>(window: WebviewWindow<R>, db: State<'_, Database>) -> Result<(), String> {
    only_main(&window)?;
    regular::dismiss(&db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_names_every_group_once_and_only_looks() {
        let first = scan();
        assert_eq!(first.groups.iter().map(|group| group.id).collect::<Vec<_>>(), ["temp", "windows_temp", "crash_dumps", "recycle_bin"]);
        assert!(first.installers.len() <= SHOWN_FILES && first.large_old.len() <= SHOWN_FILES);
        assert!(first.installer_bytes >= first.installers.iter().map(|file| file.bytes).sum::<u64>());
        // The Recycle Bin and the user's own temporary folder can always be looked into.
        assert!(first.groups[0].readable && first.groups[3].readable);
        // Looking twice finds the Recycle Bin and the startup entries as they were: nothing was changed in between.
        let second = scan();
        assert_eq!(first.groups.last(), second.groups.last());
        assert_eq!(first.startup, second.startup);
    }

    #[test]
    fn the_page_gets_camel_case_and_no_paths() {
        let scan = TidyScan {
            free_bytes: 1,
            groups: vec![TidyGroup { id: "temp", bytes: 2, items: 3, readable: false }],
            installers: shown(vec![DownloadFile { path: "C:/Users/someone/Downloads/setup.exe".into(), name: "setup.exe".into(), size: 4, days_old: 5 }]),
            installer_bytes: 4,
            large_old: Vec::new(),
            startup: vec![StartupApp { name: "Discord".into(), scope: "user", enabled: false, own: false }],
        };
        let json = serde_json::to_value(&scan).unwrap();
        assert_eq!(json["freeBytes"], 1);
        assert_eq!(json["installers"][0], serde_json::json!({ "name": "setup.exe", "bytes": 4, "daysOld": 5 }));
        assert_eq!(json["installerBytes"], 4);
        assert_eq!(json["groups"][0], serde_json::json!({ "id": "temp", "bytes": 2, "items": 3, "readable": false }));
        assert_eq!(json["startup"][0], serde_json::json!({ "name": "Discord", "scope": "user", "enabled": false, "own": false }));
        assert!(!json.to_string().contains("someone"), "a file's folder stays on this side");
    }

    #[test]
    fn only_a_known_group_can_be_cleared() {
        let refused = tauri::async_runtime::block_on(tidy_clear("everything".into()));
        assert_eq!(refused, Err("Diese Gruppe gibt es nicht: everything".to_string()));
        let refused = tauri::async_runtime::block_on(tidy_clear("../temp".into()));
        assert!(refused.is_err());
    }

    #[test]
    fn only_known_parts_hand_out_files() {
        assert!(path_of("duplicates", "C:\\Windows").is_err());
        assert!(path_of("irgendwas", "1-0-0").is_err());
        assert!(path_of("desktop", "../x").is_err());
    }

    #[test]
    fn an_unknown_startup_entry_is_refused() {
        let refused = tauri::async_runtime::block_on(tidy_set_autostart("nova-test-there-is-no-such-entry".into(), false));
        assert!(refused.is_err());
    }

    #[test]
    fn the_exit_code_carries_what_was_freed_and_nothing_else_does() {
        assert_eq!(freed_from(result_code(0)), Some(0));
        // Rounded up: a little is never reported as nothing.
        assert_eq!(freed_from(result_code(1)), Some(MEGABYTE));
        assert_eq!(freed_from(result_code(512 * MEGABYTE)), Some(512 * MEGABYTE));
        assert_eq!(freed_from(result_code(u64::MAX)), Some(RESULT_MOST * MEGABYTE));
        // Ordinary ways to end, a crash and Windows' "still running" are not results.
        for code in [0, 1, 259, 0xC000_0005, 0xFFFF_FFFF] {
            assert_eq!(freed_from(code), None, "{code:#x}");
        }
        assert!(result_code(u64::MAX) as i32 > 0, "fits a process's exit code");
    }
}
