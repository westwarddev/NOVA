//! What every part of the tidy-up shares: walking through folders without getting in the way,
//! leaving alone what isn't the user's to tidy, and moving a file without ever overwriting one.
//!
//! Never touched: links, files that live only in the cloud (reading one would download it),
//! hidden and system files, Windows and installed programs, and folders that belong together
//! (a program with its libraries, a code project): in those, two equal files are no mistake.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often a running search looks whether it should make way.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// A nap while it makes way.
const NAP: Duration = Duration::from_millis(200);

/// Stop and pause for one running search, shared by all its threads.
pub struct Gate {
    cancelled: AtomicBool,
    paused: AtomicBool,
    busy: Box<dyn Fn() -> bool + Send + Sync>,
    every: Duration,
    looked: Mutex<Option<Instant>>,
}

impl Gate {
    /// `busy`: whether the PC is needed for something else right now.
    pub fn new(busy: impl Fn() -> bool + Send + Sync + 'static) -> Gate {
        Gate { cancelled: AtomicBool::new(false), paused: AtomicBool::new(false), busy: Box::new(busy), every: LOOK_EVERY, looked: Mutex::new(None) }
    }

    /// For what the user started: only a game (or film) in fullscreen comes first.
    pub fn for_the_user() -> Gate {
        Gate::new(crate::assistant::fullscreen_in_front)
    }

    #[cfg(test)]
    pub fn open() -> Gate {
        Gate::new(|| false)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst) && !self.is_cancelled()
    }

    /// Waits while the PC is busy. False: stop here, the user cancelled.
    pub fn pass(&self) -> bool {
        loop {
            if self.is_cancelled() {
                return false;
            }
            self.look();
            if !self.paused.load(Ordering::SeqCst) {
                return true;
            }
            std::thread::sleep(NAP);
        }
    }

    /// One thread at a time asks Windows; the others go by its last answer.
    fn look(&self) {
        let Ok(mut looked) = self.looked.try_lock() else { return };
        if looked.is_some_and(|at| at.elapsed() < self.every) {
            return;
        }
        *looked = Some(Instant::now());
        self.paused.store((self.busy)(), Ordering::SeqCst);
    }
}

/// Lowers this thread's CPU and disk priority until it is dropped: whatever the user does
/// in the meantime comes first.
pub struct Gentle;

impl Gentle {
    pub fn new() -> Gentle {
        background(true);
        Gentle
    }
}

impl Drop for Gentle {
    fn drop(&mut self) {
        background(false);
    }
}

#[cfg(windows)]
fn background(on: bool) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END};
    // SAFETY: changes only the calling thread's own scheduling priority.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), if on { THREAD_MODE_BACKGROUND_BEGIN } else { THREAD_MODE_BACKGROUND_END });
    }
}

#[cfg(not(windows))]
fn background(_: bool) {}

// ---------------------------------------------------------------------------
// What is left alone
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub fn attributes(meta: &Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes()
}

#[cfg(not(windows))]
pub fn attributes(_: &Metadata) -> u32 {
    0
}

/// OneDrive and the like show files that aren't on this PC yet; opening one to read it
/// would download it. (Offline, recall on open, recall on data access.)
pub fn in_the_cloud(attributes: u32) -> bool {
    attributes & (0x1000 | 0x0004_0000 | 0x0040_0000) != 0
}

/// Folders whose contents belong together, or to a program, by their name.
const SKIPPED: &[&str] = &[
    "node_modules", ".git", ".svn", ".hg", "target", "__pycache__", ".venv", "venv", ".gradle", ".idea", ".vs", ".cache", "$recycle.bin", "system volume information", "appdata", "my games", "saved games", "site-packages",
];
/// Files that mark a code or game project: its parts stay where they are.
const PROJECT_FILES: &[&str] = &["package.json", "cargo.toml", "pyproject.toml", "go.mod", "pom.xml", "build.gradle", "cmakelists.txt", "composer.json", "project.godot"];
const PROJECT_EXTENSIONS: &[&str] = &["sln", "csproj", "vcxproj", "uproject", "unity", "xcodeproj"];

pub fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn skipped_folder(name: &str, meta: &Metadata) -> bool {
    SKIPPED.contains(&name.to_lowercase().as_str()) || in_the_cloud(attributes(meta)) || crate::files::is_hidden(meta, name)
}

/// Whether a folder's files belong together: a program (an .exe with its libraries) or a project.
fn belongs_together(names: &[String]) -> bool {
    let (mut program, mut library) = (false, false);
    for name in names {
        let lower = name.to_lowercase();
        let ext = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
        if lower == ".git" || PROJECT_FILES.contains(&lower.as_str()) || PROJECT_EXTENSIONS.contains(&ext) {
            return true;
        }
        program |= ext == "exe";
        library |= ext == "dll";
    }
    program && library
}

/// Visits every file of the user's own under `root` that may be read. The root itself is
/// always looked into: the user picked it. Returns how many files lie only in the cloud;
/// None when it was cancelled.
pub fn each_file(root: &Path, gate: &Gate, visit: &mut dyn FnMut(PathBuf, Metadata)) -> Option<u64> {
    let mut cloud = 0;
    let mut folders = vec![root.to_path_buf()];
    // A whole drive contains Windows and the programs; a folder the user picked doesn't.
    let system = |path: &Path| crate::agent::tools::is_system_place(path);
    let root_is_system = system(root);
    while let Some(folder) = folders.pop() {
        if !gate.pass() {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        // The entry's own metadata comes with the listing: nothing is opened for it.
        let entries: Vec<(String, PathBuf, Metadata)> = entries.flatten().filter_map(|entry| Some((entry.file_name().to_string_lossy().into_owned(), entry.path(), entry.metadata().ok()?))).collect();
        if folder != root && belongs_together(&entries.iter().map(|(name, ..)| name.clone()).collect::<Vec<_>>()) {
            continue;
        }
        for (name, path, meta) in entries {
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !skipped_folder(&name, &meta) && (root_is_system || !system(&path)) {
                    folders.push(path);
                }
            } else if in_the_cloud(attributes(&meta)) {
                cloud += 1;
            } else if !crate::files::is_hidden(&meta, &name) {
                visit(path, meta);
            }
        }
    }
    Some(cloud)
}

// ---------------------------------------------------------------------------
// Which file it really is
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod native {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    pub struct FileInformation {
        pub attributes: u32,
        pub times: [u32; 6],
        pub volume: u32,
        pub size: [u32; 2],
        pub links: u32,
        pub index_high: u32,
        pub index_low: u32,
    }

    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn GetFileInformationByHandle(file: *mut c_void, information: *mut FileInformation) -> i32;
        pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        pub fn GetDriveTypeW(root: *const u16) -> u32;
    }
}

/// Which file this is on its drive, whatever it is called: two names of one file (hard
/// links) share it. None when Windows doesn't say.
#[cfg(windows)]
pub fn identity(file: &File) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    let mut information = native::FileInformation::default();
    // SAFETY: an open handle for the duration of the call and a struct laid out like
    // BY_HANDLE_FILE_INFORMATION.
    let ok = unsafe { native::GetFileInformationByHandle(file.as_raw_handle(), &mut information) };
    (ok != 0).then(|| (information.volume, u64::from(information.index_high) << 32 | u64::from(information.index_low)))
}

#[cfg(not(windows))]
pub fn identity(file: &File) -> Option<(u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    file.metadata().ok().map(|meta| (meta.dev() as u32, meta.ino()))
}

/// Opens a file to read while nobody can change or delete it.
pub fn open_held(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

/// A drive without a Recycle Bin or out of this PC's hands: shares and mapped drives.
#[cfg(windows)]
pub fn is_network(path: &Path) -> bool {
    let text = crate::files::plain_path(path);
    if text.starts_with(r"\\") {
        return true;
    }
    let root: Vec<u16> = text.chars().take(2).chain(['\\', '\0']).collect::<String>().encode_utf16().collect();
    const REMOTE: u32 = 4;
    // SAFETY: a NUL-terminated root path that lives through the call.
    unsafe { native::GetDriveTypeW(root.as_ptr()) == REMOTE }
}

#[cfg(not(windows))]
pub fn is_network(_: &Path) -> bool {
    false
}

// ---------------------------------------------------------------------------
// Moving
// ---------------------------------------------------------------------------

/// `name` in `folder`, or "name (2).ext" when that's taken.
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| folder.join(format!("{stem} ({n}){ext}"))).find(|path| std::fs::symlink_metadata(path).is_err()).unwrap_or(first)
}

/// Moves one file; fails when something is already there. (`std::fs::rename` would replace it.)
#[cfg(windows)]
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    /// Allowed to copy and delete when the target is on another drive, and only done when it is written.
    const COPY_ALLOWED: u32 = 2;
    const WRITE_THROUGH: u32 = 8;
    let wide = |path: &Path| -> Vec<u16> {
        // Beyond 260 characters Windows wants its long form.
        let text = path.as_os_str();
        if text.len() >= 240 && !path.to_string_lossy().starts_with(r"\\") {
            return r"\\?\".encode_utf16().chain(text.encode_wide()).chain([0]).collect();
        }
        text.encode_wide().chain([0]).collect()
    };
    let (source, target) = (wide(from), wide(to));
    let before = which(from);
    // SAFETY: two NUL-terminated paths that live through the call. Without "replace existing"
    // Windows itself refuses when the target is there, also if it appeared just now.
    if unsafe { native::MoveFileExW(source.as_ptr(), target.as_ptr(), COPY_ALLOWED | WRITE_THROUGH) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    if only_copied(before, which(from), which(to)) {
        // To another drive Windows copies first; when the original then can't go (in use), the
        // file would be there twice. The copy is ours, so it goes again.
        let _ = std::fs::remove_file(to);
        return Err(std::io::Error::from_raw_os_error(32));
    }
    Ok(())
}

/// Which file lies under this name right now, without opening what is in it.
#[cfg(windows)]
fn which(path: &Path) -> Option<(u32, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    const READ_ATTRIBUTES: u32 = 0x80;
    const NOT_THROUGH_LINKS: u32 = 0x0020_0000;
    identity(&File::options().access_mode(READ_ATTRIBUTES).custom_flags(NOT_THROUGH_LINKS).open(path).ok()?)
}

/// The very file that was to move still lies in its old place, and the new one is a copy on
/// another drive. A file somebody saved anew under the old name meanwhile is another one: then
/// what moved is the only one there is, and must stay.
#[cfg(windows)]
fn only_copied(before: Option<(u32, u64)>, old_place: Option<(u32, u64)>, new_place: Option<(u32, u64)>) -> bool {
    before.is_some() && old_place == before && before.zip(new_place).is_some_and(|(before, new)| before.0 != new.0)
}

#[cfg(not(windows))]
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}

/// Why Windows refused a file, in the user's words.
pub fn why(error: &std::io::Error) -> String {
    match error.raw_os_error() {
        // Access denied; sharing or lock violation.
        Some(5) => "Windows gibt sie nicht frei".into(),
        Some(32 | 33) => "gerade in einem Programm geöffnet".into(),
        Some(39 | 112) => "zu wenig Platz".into(),
        Some(2 | 3) => "nicht mehr da".into(),
        Some(80 | 183) => "am Ziel liegt schon eine Datei mit diesem Namen".into(),
        _ => "hat nicht geklappt".into(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A fresh folder in the temporary folder, for one test.
    pub fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nova-tidyup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Without Windows' short names, so paths compare equal.
        PathBuf::from(crate::files::plain_path(&dir.canonicalize().unwrap()))
    }

    pub fn write(path: &Path, bytes: &[u8]) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        path.to_path_buf()
    }

    fn found(root: &Path) -> Vec<String> {
        let mut names = Vec::new();
        each_file(root, &Gate::open(), &mut |path, _| names.push(file_name(&path))).unwrap();
        names.sort();
        names
    }

    #[test]
    fn looks_at_files_and_leaves_programs_projects_and_hidden_ones() {
        let dir = folder("walk");
        write(&dir.join("a.txt"), b"a");
        write(&dir.join("Urlaub").join("b.jpg"), b"b");
        write(&dir.join(".versteckt"), b"a");
        write(&dir.join("node_modules").join("c.js"), b"c");
        write(&dir.join("Spiel").join("Spiel.exe"), b"c");
        write(&dir.join("Spiel").join("Engine.dll"), b"c");
        write(&dir.join("Projekt").join("package.json"), b"{}");
        assert_eq!(found(&dir), ["a.txt", "b.jpg"]);
        assert!(belongs_together(&["Spiel.exe".into(), "Engine.DLL".into()]));
        assert!(!belongs_together(&["Setup.exe".into(), "Foto.jpg".into()]));
        assert!(belongs_together(&[".git".into()]) && belongs_together(&["Cargo.toml".into()]) && belongs_together(&["App.sln".into()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cloud_files_are_known_by_their_attributes() {
        assert!(!in_the_cloud(0x20));
        for cloud in [0x1000, 0x0004_0000, 0x0040_0000, 0x0040_0420] {
            assert!(in_the_cloud(cloud), "{cloud:#x}");
        }
    }

    #[test]
    fn stops_when_cancelled_and_waits_while_the_pc_is_busy() {
        let gate = Gate::open();
        assert!(gate.pass());
        gate.cancel();
        assert!(!gate.pass());

        let game = std::sync::Arc::new(AtomicBool::new(true));
        let playing = game.clone();
        let mut gate = Gate::new(move || playing.load(Ordering::SeqCst));
        gate.every = Duration::ZERO;
        let gate = std::sync::Arc::new(gate);
        let worker = gate.clone();
        let passed = std::thread::spawn(move || worker.pass());
        // A loaded PC may take a while to even start the thread.
        let began = Instant::now();
        while !gate.is_paused() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(gate.is_paused() && !passed.is_finished());
        game.store(false, Ordering::SeqCst);
        assert!(passed.join().unwrap());
        assert!(!gate.is_paused());
    }

    #[cfg(windows)]
    #[test]
    fn a_moved_file_is_never_taken_for_a_left_over_copy() {
        let (here, saved_anew, elsewhere) = (Some((1, 10)), Some((1, 11)), Some((2, 90)));
        assert!(only_copied(here, here, elsewhere), "the original couldn't go");
        assert!(!only_copied(here, None, elsewhere) && !only_copied(here, None, here), "moved");
        assert!(!only_copied(here, saved_anew, elsewhere), "somebody saved under the old name again");
        assert!(!only_copied(here, here, Some((1, 10))), "never on the same drive");
        assert!(!only_copied(None, None, elsewhere) && !only_copied(None, here, elsewhere), "nobody knows: both stay");

        let dir = folder("move-same");
        let from = write(&dir.join("a.txt"), b"text");
        let to = dir.join("b.txt");
        let file = which(&from);
        move_new(&from, &to).unwrap();
        assert!(file.is_some() && which(&to) == file && which(&from).is_none());
        write(&from, b"another");
        assert!(move_new(&from, &to).is_err(), "nothing is replaced");
        assert_eq!((std::fs::read(&from).unwrap(), std::fs::read(&to).unwrap()), (b"another".to_vec(), b"text".to_vec()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_names_of_one_file_are_one_file() {
        let dir = folder("links");
        let a = write(&dir.join("a.bin"), b"same");
        let b = dir.join("b.bin");
        std::fs::hard_link(&a, &b).unwrap();
        let c = write(&dir.join("c.bin"), b"same");
        let of = |path: &Path| identity(&File::open(path).unwrap()).unwrap();
        assert_eq!(of(&a), of(&b));
        assert_ne!(of(&a), of(&c));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_move_never_overwrites() {
        let dir = folder("move");
        let from = write(&dir.join("a.txt"), b"new");
        let there = write(&dir.join("ziel").join("a.txt"), b"old");
        assert!(move_new(&from, &there).is_err());
        assert_eq!(std::fs::read(&there).unwrap(), b"old");
        assert!(from.exists());
        let free = free_name(&dir.join("ziel"), "a.txt");
        assert_eq!(file_name(&free), "a (2).txt");
        move_new(&from, &free).unwrap();
        assert!(!from.exists() && free.exists());
        assert_eq!(file_name(&free_name(&dir.join("ziel"), "a.txt")), "a (3).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_held_file_cannot_be_deleted_meanwhile() {
        let dir = folder("held");
        let path = write(&dir.join("a.txt"), b"a");
        let held = open_held(&path).unwrap();
        #[cfg(windows)]
        assert!(std::fs::remove_file(&path).is_err());
        drop(held);
        std::fs::remove_file(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
