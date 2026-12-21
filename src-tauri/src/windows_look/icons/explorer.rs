//! What NOVA asks of Explorer: the folders it keeps, a fresh look at an icon, and (only when the
//! user says so) a restart.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{GUID, HSTRING};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_ProgramData, FOLDERID_PublicDesktop, FOLDERID_RoamingAppData, FOLDERID_Windows, SHChangeNotify, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY, SHCNE_ASSOCCHANGED, SHCNE_ATTRIBUTES, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNF_FLAGS, SHCNF_IDLIST, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

/// Asked from Windows itself, not from the environment: a process with administrator rights
/// must not believe variables anyone could have set.
fn known(folder: &GUID) -> Option<PathBuf> {
    // SAFETY: the returned string is copied and freed.
    unsafe {
        let name = SHGetKnownFolderPath(folder, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

pub fn desktop() -> Option<PathBuf> {
    known(&FOLDERID_Desktop)
}

/// Whether this folder lies in OneDrive: then it lies on the user's other PCs, too. OneDrive
/// names its folders in these variables, the private and the work one.
pub fn in_onedrive(folder: &Path) -> bool {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(std::env::var_os).any(|root| lies_in(folder, Path::new(&root)))
}

fn lies_in(folder: &Path, root: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    !root.as_os_str().is_empty() && lower(folder).starts_with(lower(root))
}

/// The desktop all accounts share; only administrators may change it.
pub fn shared_desktop() -> Option<PathBuf> {
    known(&FOLDERID_PublicDesktop)
}

pub fn shared_data() -> Option<PathBuf> {
    known(&FOLDERID_ProgramData)
}

/// Where programs keep the data of this account.
pub fn roaming() -> Option<PathBuf> {
    known(&FOLDERID_RoamingAppData)
}

/// Where copies of desktop shortcuts end up: pinned to the taskbar or put into the Start menu.
pub fn copies_places() -> Vec<PathBuf> {
    let pins = roaming().map(|data| data.join(r"Microsoft\Internet Explorer\Quick Launch"));
    pins.into_iter().chain(known(&FOLDERID_Programs)).collect()
}

/// Explorer looks at this one file or folder again.
pub fn changed(path: &Path) {
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: the string lives for the whole call.
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None) };
}

/// The same for a folder that got another icon: its marks changed, too.
pub fn folder_changed(path: &Path) {
    let name = HSTRING::from(path.as_os_str());
    for news in [SHCNE_ATTRIBUTES, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM] {
        // SAFETY: the string lives for the whole call.
        unsafe { SHChangeNotify(news, SHCNF_PATHW, Some(name.as_ptr().cast()), None) };
    }
}

/// Explorer draws every icon anew, also those that aren't files (the Recycle Bin).
pub fn all_changed() {
    // SAFETY: no pointers are passed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_FLAGS(SHCNF_IDLIST.0), None, None) };
}

/// The process that draws the desktop, and when it started.
fn shell() -> Option<(u32, FILETIME)> {
    // SAFETY: out pointers to locals; the process handle is closed.
    unsafe {
        let window = GetShellWindow();
        if window == HWND::default() {
            return None;
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let (mut started, mut a, mut b, mut c) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let read = GetProcessTimes(process, &mut started, &mut a, &mut b, &mut c);
        let _ = CloseHandle(process);
        read.ok().map(|()| (id, started))
    }
}

/// When Explorer started, in Unix ms.
pub fn started() -> Option<i64> {
    let (_, at) = shell()?;
    let ticks = i64::from(at.dwHighDateTime) << 32 | i64::from(at.dwLowDateTime);
    Some(ticks / 10_000 - 11_644_473_600_000)
}

/// Windows' Restart Manager, the polite way installers use: Explorer is asked to end, saves
/// where the icons lie, and comes back with the folder windows that were open.
mod restart_manager {
    use super::FILETIME;

    #[repr(C)]
    pub struct UniqueProcess {
        pub id: u32,
        pub started: FILETIME,
    }

    /// Length of a session's key, with the zero at its end.
    pub const KEY_LEN: usize = 33;

    #[link(name = "rstrtmgr", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn RmStartSession(session: *mut u32, flags: u32, key: *mut u16) -> u32;
        pub fn RmRegisterResources(session: u32, files: u32, names: *const *const u16, apps: u32, processes: *const UniqueProcess, services: u32, service_names: *const *const u16) -> u32;
        pub fn RmShutdown(session: u32, flags: u32, progress: Option<unsafe extern "system" fn(u32)>) -> u32;
        pub fn RmRestart(session: u32, flags: u32, progress: Option<unsafe extern "system" fn(u32)>) -> u32;
        pub fn RmEndSession(session: u32) -> u32;
    }
}

/// Restarts Explorer and waits until the desktop is there again. Only ever after the user said
/// yes: the taskbar and open folder windows are gone for a moment.
pub fn restart() -> Result<(), String> {
    use restart_manager::*;
    let (id, at) = shell().ok_or("NOVA findet den Explorer gerade nicht.")?;
    let process = UniqueProcess { id, started: at };
    let mut session = 0u32;
    let mut key = [0u16; KEY_LEN];
    // SAFETY: out pointers to locals of the documented sizes; the session is ended.
    let ended = unsafe {
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return Err("Windows ließ den Neustart des Explorers nicht zu.".into());
        }
        let ended = RmRegisterResources(session, 0, std::ptr::null(), 1, &process, 0, std::ptr::null()) == 0 && RmShutdown(session, 0, None) == 0;
        if ended {
            let _ = RmRestart(session, 0, None);
        }
        let _ = RmEndSession(session);
        ended
    };
    let since = Instant::now();
    let mut helped = false;
    loop {
        // Another process than before: the new desktop stands.
        if shell().is_some_and(|(now, _)| now != id) {
            return Ok(());
        }
        // Ended, but Windows didn't bring it back: nobody may be left without a desktop.
        if shell().is_none() && !helped && since.elapsed() > Duration::from_secs(5) {
            helped = true;
            if let Some(windows) = known(&FOLDERID_Windows) {
                let _ = std::process::Command::new(windows.join("explorer.exe")).spawn();
            }
        }
        if !ended && shell().is_some() {
            return Err("Der Explorer wollte gerade nicht neu starten. Beim nächsten Anmelden ist es so weit.".into());
        }
        if since.elapsed() > Duration::from_secs(25) {
            return Err("Der Explorer ist noch nicht wieder da. Melde dich einmal ab und wieder an.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_whether_a_folder_lies_in_onedrive() {
        let root = Path::new(r"C:\Users\a\OneDrive");
        assert!(lies_in(Path::new(r"c:\users\A\onedrive\Desktop"), root));
        assert!(!lies_in(Path::new(r"C:\Users\a\OneDrive - Firma\Desktop"), root));
        assert!(!lies_in(Path::new(r"C:\Users\a\Desktop"), root));
        assert!(!lies_in(Path::new(r"C:\Users\a\Desktop"), Path::new("")));
    }

    #[test]
    fn knows_the_places_and_when_explorer_started() {
        assert!(desktop().unwrap().is_dir());
        assert!(shared_desktop().unwrap().is_dir());
        assert!(shared_data().unwrap().is_dir());
        assert_eq!(copies_places().len(), 2);
        // On a PC without a desktop (a build server) there is no Explorer to ask.
        if let Some(at) = started() {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            assert!(at < now && at > now - 400 * 24 * 3_600_000, "{at}");
        }
    }

    /// Everything up to the point where Explorer would end: the session, and that Windows
    /// recognises the process NOVA names. Nothing is closed.
    #[test]
    fn the_restart_manager_takes_explorer() {
        use restart_manager::*;
        let Some((id, at)) = shell() else { return };
        let (mut session, mut key) = (0u32, [0u16; KEY_LEN]);
        unsafe {
            assert_eq!(RmStartSession(&mut session, 0, key.as_mut_ptr()), 0);
            assert_eq!(size_of::<UniqueProcess>(), 12);
            assert_eq!(RmRegisterResources(session, 0, std::ptr::null(), 1, &UniqueProcess { id, started: at }, 0, std::ptr::null()), 0);
            assert_eq!(RmEndSession(session), 0);
        }
    }
}
