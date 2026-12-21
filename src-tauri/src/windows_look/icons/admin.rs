//! The few things that need administrator rights: the arrow on shortcuts and the icons on the
//! desktop all accounts share. Windows asks the user once, starts NOVA a second time for
//! exactly these jobs, and that process ends (the pattern of `tidyup`).
//!
//! What it can be told is a short fixed list (`Job::read`): the arrow off or on, tiles on or
//! off, a look made of seven small numbers, and ids of shortcuts to leave out. It takes no
//! paths and no file contents from outside. Which files there are, what is in them and where
//! originals lie it finds out itself, and it keeps the originals in a folder that only
//! administrators can write to. So whoever calls it with the flag can make icons uniform, or
//! not, and nothing else.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::arrows;
use super::explorer;
use super::glass::Look;
use super::keep::{id_of, is_id, FileNotes, Kind, Shelf, Skip};
use super::source;

/// `nova.exe --windows-look-admin <job> …`
pub const FLAG: &str = "--windows-look-admin";

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    HideArrows,
    ShowArrows,
    /// Tiles on every shared shortcut except these.
    Tiles(Look, BTreeSet<String>),
    NoTiles,
}

impl Job {
    /// As one word of the command line.
    pub fn word(&self) -> String {
        match self {
            Self::HideArrows => "pfeile=aus".into(),
            Self::ShowArrows => "pfeile=an".into(),
            Self::Tiles(look, without) => format!("kacheln={}:{}", look.to_line(), without.iter().cloned().collect::<Vec<_>>().join("+")),
            Self::NoTiles => "kacheln=aus".into(),
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        match word {
            "pfeile=aus" => Some(Self::HideArrows),
            "pfeile=an" => Some(Self::ShowArrows),
            "kacheln=aus" => Some(Self::NoTiles),
            _ => {
                let (look, without) = word.strip_prefix("kacheln=")?.split_once(':')?;
                let without: BTreeSet<String> = without.split('+').filter(|id| !id.is_empty()).map(str::to_string).collect();
                without.iter().all(|id| is_id(id)).then_some(Self::Tiles(Look::from_line(look)?, without))
            }
        }
    }
}

/// An exit code that says "did the jobs" starts with this mark; its last digits are the jobs
/// that failed. Anything else means the process never got that far.
const MARK: u32 = 0x4E57_0000;

pub fn failed_jobs(code: u32) -> Option<u32> {
    (code & 0xFFFF_0000 == MARK).then_some(code & 0xFFFF)
}

/// How Windows' administrator question and the work after it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Done,
    /// The user said no.
    Cancelled,
    Failed,
}

/// Asks Windows to start NOVA with administrator rights for these jobs, in front of `owner`.
pub fn start(owner: Option<isize>, jobs: &[Job]) -> Answer {
    let words: Vec<String> = [FLAG.to_string()].into_iter().chain(jobs.iter().map(Job::word)).collect();
    match crate::tidyup::run_self_elevated(owner, &words.join(" ")) {
        Ok(code) if failed_jobs(code) == Some(0) => Answer::Done,
        Err(error) if error == crate::tidyup::CANCELLED => Answer::Cancelled,
        _ => Answer::Failed,
    }
}

/// NOVA's folder for all accounts. Not in the account's data: other accounts see the shared
/// desktop too, and the arrow's empty picture has to stay where it is.
pub fn shared_folder() -> Option<PathBuf> {
    Some(explorer::shared_data()?.join("NOVA Windows-Look"))
}

pub fn shared_shelf(folder: &Path) -> Shelf<FileNotes> {
    Shelf::new(folder.to_path_buf(), FileNotes::on(folder))
}

/// The shortcuts in a folder itself, not below it.
pub fn shortcuts_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| Kind::of(path).is_some() && path.is_file()).collect();
    found.sort();
    found
}

/// What the process with administrator rights does.
pub fn elevated_main(words: &[String]) -> i32 {
    let jobs: Option<Vec<Job>> = words.iter().map(|word| Job::read(word)).collect();
    let (Some(jobs), Some(folder), Some(desktop)) = (jobs, shared_folder(), explorer::shared_desktop()) else { return 1 };
    if secure(&folder).is_err() {
        return 2;
    }
    let failed = jobs.iter().enumerate().filter(|(_, job)| run(job, &folder, &desktop, &arrows::Place::windows(folder.clone())).is_err());
    (MARK | failed.map(|(at, _)| 1 << at.min(15)).sum::<u32>()) as i32
}

pub fn run(job: &Job, folder: &Path, desktop: &Path, arrows: &arrows::Place) -> Result<(), String> {
    let shelf = shared_shelf(folder);
    match job {
        Job::HideArrows => arrows.hide(),
        Job::ShowArrows => arrows.show(),
        Job::NoTiles => {
            let (_, skipped) = shelf.back(None, &shortcuts_in(desktop), || ())?;
            if skipped.is_empty() { Ok(()) } else { Err("not all".into()) }
        }
        Job::Tiles(look, without) => crate::shell::with_com(true, || {
            let files = shortcuts_in(desktop);
            shelf.sweep(&files)?;
            let (out, on): (BTreeSet<PathBuf>, BTreeSet<PathBuf>) = files.iter().cloned().partition(|path| without.contains(&id_of(path)));
            shelf.back(Some(&out), &files, || ())?;
            let failed = on.iter().filter(|path| matches!(shelf.dress(path, look, source::of_file), Err(Skip::Busy | Skip::NotAllowed | Skip::Disk))).count();
            shelf.clear_unworn(&files);
            if failed == 0 { Ok(()) } else { Err("not all".into()) }
        }),
    }
}

/// The folder for all accounts: administrators write, everybody reads. One that was already
/// there but doesn't belong to administrators is not trusted: someone could have prepared it.
fn secure(folder: &Path) -> Result<(), String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
    use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT};
    use windows::Win32::Security::{GetSecurityDescriptorDacl, IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::CreateDirectoryW;

    let name = HSTRING::from(folder.as_os_str());
    // SAFETY: every descriptor Windows hands out is freed; pointers into it are used before that.
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // Owner: administrators. Windows and administrators: everything. Everybody else: read.
        ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FRFX;;;BU)"), SDDL_REVISION_1, &mut descriptor, None).map_err(|e| e.message())?;
        let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into() };
        let made = CreateDirectoryW(&name, Some(&attributes)).is_ok();
        let checked = (|| {
            if made {
                return Ok(());
            }
            let about = std::fs::symlink_metadata(folder).map_err(|e| e.to_string())?;
            if !about.is_dir() || about.file_type().is_symlink() {
                return Err("not a folder".to_string());
            }
            let (mut owner, mut its) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
            if GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, &mut its) != ERROR_SUCCESS {
                return Err("no owner".to_string());
            }
            let trusted = IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool() || IsWellKnownSid(owner, WinLocalSystemSid).as_bool();
            let _ = LocalFree(Some(HLOCAL(its.0)));
            if !trusted {
                return Err("someone else's folder".to_string());
            }
            // The rights as they should be, should anything have changed them.
            let (mut present, mut defaulted, mut rights) = (false.into(), false.into(), std::ptr::null_mut());
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut rights, &mut defaulted).map_err(|e| e.message())?;
            let set = SetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, None, None, Some(rights), None);
            if set == ERROR_SUCCESS { Ok(()) } else { Err("rights".to_string()) }
        })();
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        checked
    }
}

#[cfg(test)]
mod tests {
    use super::super::keep::tests::Temp;
    use super::super::reg::tests::TestKey;
    use super::*;

    #[test]
    fn takes_only_the_jobs_on_the_list() {
        let jobs = [Job::HideArrows, Job::ShowArrows, Job::NoTiles, Job::Tiles(Look::default(), BTreeSet::new()), Job::Tiles(Look::default(), BTreeSet::from([id_of(Path::new("a")), id_of(Path::new("b"))]))];
        for job in jobs {
            assert_eq!(Job::read(&job.word()), Some(job));
        }
        for bad in ["", "pfeile", "pfeile=weg", "kacheln=", "kacheln=1.2.3:", r"kacheln=0.46.68.1.8fb6ff.70.0:C:\Windows", "kacheln=0.46.68.1.8fb6ff.70.0", "loeschen=alles", "--tidy-windows-temp"] {
            assert_eq!(Job::read(bad), None, "{bad}");
        }
        // Nothing to do, or something unknown among it: nothing happens, and the code says so.
        assert_eq!(elevated_main(&["pfeile=aus".into(), "unsinn".into()]), 1);
        assert_eq!(failed_jobs(1), None);
        assert_eq!(failed_jobs(0xC000_0005), None);
        assert_eq!(failed_jobs(MARK), Some(0));
        assert_eq!(failed_jobs(MARK | 2), Some(2));
        assert!((MARK | 0xFFFF) as i32 > 0, "fits a process's exit code");
    }

    #[test]
    fn the_jobs_do_their_work_and_undo_it() {
        let (key, temp) = (TestKey::new("admin"), Temp::new("admin"));
        let folder = temp.0.join("alle");
        let arrows = arrows::tests::place(&key, folder.clone());
        let [one, two] = ["Eins.url", "Zwei.url"].map(|name| temp.desktop().join(name));
        let shortcut = format!("[InternetShortcut]\r\nURL=https://example.com/\r\nIconFile={}\\System32\\shell32.dll\r\nIconIndex=3\r\n", std::env::var("WINDIR").unwrap());
        for path in [&one, &two] {
            std::fs::write(path, &shortcut).unwrap();
        }
        let run = |job: Job| run(&job, &folder, &temp.desktop(), &arrows);
        run(Job::HideArrows).unwrap();
        run(Job::Tiles(Look::default(), BTreeSet::from([id_of(&two)]))).unwrap();
        assert_eq!(arrows.state(), Ok(arrows::State::Hidden));
        assert!(shared_shelf(&folder).wears(&one).unwrap().is_some());
        assert_eq!(std::fs::read_to_string(&two).unwrap(), shortcut);
        // The other way round, then everything back.
        run(Job::Tiles(Look::default(), BTreeSet::from([id_of(&one)]))).unwrap();
        assert_eq!(std::fs::read_to_string(&one).unwrap(), shortcut);
        assert!(shared_shelf(&folder).wears(&two).unwrap().is_some());
        run(Job::NoTiles).unwrap();
        run(Job::ShowArrows).unwrap();
        assert_eq!(std::fs::read_to_string(&two).unwrap(), shortcut);
        assert_eq!(arrows.state(), Ok(arrows::State::Shown));
    }

    #[test]
    fn tiles_go_on_the_shortcuts_installers_put_there() {
        let (key, temp) = (TestKey::new("admin-lnk"), Temp::new("admin-lnk"));
        let folder = temp.0.join("alle");
        let arrows = arrows::tests::place(&key, folder.clone());
        let shell32 = format!(r"{}\System32\shell32.dll", std::env::var("WINDIR").unwrap());
        let mut files = Vec::new();
        for (at, (_, bytes)) in super::super::lnk::tests::installer_shapes().into_iter().enumerate() {
            // The icon in a program file, as EA's, Avast's and fifine's are; Windows has to find it.
            let mut link = super::super::lnk::Link::read(&bytes).unwrap();
            assert!(link.set_icon(&shell32));
            let path = temp.desktop().join(format!("Installer {at}.lnk"));
            std::fs::write(&path, link.bytes()).unwrap();
            files.push((path, link.bytes()));
        }
        run(&Job::Tiles(Look::default(), BTreeSet::new()), &folder, &temp.desktop(), &arrows).unwrap();
        for (path, original) in &files {
            assert!(shared_shelf(&folder).wears(path).unwrap().is_some(), "{}", path.display());
            assert_ne!(&std::fs::read(path).unwrap(), original);
        }
        run(&Job::NoTiles, &folder, &temp.desktop(), &arrows).unwrap();
        for (path, original) in &files {
            assert_eq!(&std::fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn a_folder_somebody_else_prepared_is_not_trusted() {
        // Without administrator rights the folder belongs to this account.
        let temp = Temp::new("secure");
        let folder = temp.0.join("alle");
        std::fs::create_dir(&folder).unwrap();
        let elevated = secure(&temp.0.join("neu")).is_ok();
        if !elevated {
            assert_eq!(secure(&folder), Err("someone else's folder".into()));
        }
    }
}
