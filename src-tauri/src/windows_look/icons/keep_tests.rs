//! The way onto a shortcut and back, on files in a temp folder.

use super::super::lnk::tests::sample;
use super::*;

/// A folder of its own with a "desktop" in it; it goes away with the test.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nova-icons-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("Desktop")).unwrap();
        // Windows gives the plain, long name back; compare with that.
        Self(PathBuf::from(fs::canonicalize(&path).unwrap().to_string_lossy().trim_start_matches(r"\\?\")))
    }

    pub fn desktop(&self) -> PathBuf {
        self.0.join("Desktop")
    }

    pub fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(self.desktop()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
        files.sort();
        files
    }

    pub fn shelf(&self) -> Shelf<FileNotes> {
        let root = self.0.join("NOVA");
        Shelf::new(root.clone(), FileNotes::on(&root))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub const URL: &[u8] = b"[InternetShortcut]\r\nURL=steam://rungameid/730\r\nIconFile=C:\\Steam\\a.ico\r\nIconIndex=2\r\n";

pub fn picture() -> Picture {
    Picture::from_rgba(32, 32, &[200, 80, 20, 255].repeat(32 * 32))
}

fn dress(shelf: &Shelf<FileNotes>, path: &Path) {
    shelf.dress(path, &Look::default(), |_| Some(picture())).unwrap();
}

fn icon(path: &Path) -> Option<String> {
    Kind::of(path).unwrap().icon(&fs::read(path).unwrap()).unwrap()
}

fn starts_with(path: &Path, arguments: &str) -> bool {
    let wide: Vec<u8> = arguments.encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::read(path).unwrap().windows(wide.len()).any(|part| part == wide)
}

#[test]
fn puts_on_tiles_and_brings_the_same_files_back() {
    let temp = Temp::new("back");
    let (link, web) = (temp.desktop().join("App.lnk"), temp.desktop().join("Spiel.url"));
    fs::write(&link, sample("--start")).unwrap();
    fs::write(&web, URL).unwrap();
    set_modified(&link, 1_600_000_000_000).unwrap();
    set_readonly(&link, true).unwrap();
    let shelf = temp.shelf();
    dress(&shelf, &link);
    dress(&shelf, &web);
    for path in [&link, &web] {
        assert_eq!(shelf.wears(path), Ok(Some(id_of(path))));
        assert_eq!(&fs::read(icon(path).unwrap()).unwrap()[..4], [0, 0, 1, 0]);
    }
    assert!(fs::metadata(&link).unwrap().permissions().readonly());
    // Another look: drawn from the kept logo, and the old tile goes.
    let round = Look { corners: 100, ..Look::default() };
    shelf.dress(&web, &round, |_| panic!("the logo is known")).unwrap();
    shelf.clear_unworn(&temp.files());
    assert_eq!(fs::read_dir(shelf.tiles()).unwrap().count(), 2);

    let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!((done.len(), skipped.len()), (2, 0));
    assert_eq!(fs::read(&link).unwrap(), sample("--start"));
    assert_eq!(fs::read(&web).unwrap(), URL);
    assert_eq!(millis(fs::metadata(&link).unwrap().modified().unwrap()), 1_600_000_000_000);
    assert!(shelf.notes.all().unwrap().is_empty());
    assert_eq!(fs::read_dir(shelf.tiles()).unwrap().count(), 0);
    set_readonly(&link, false).unwrap();
}

#[test]
fn someone_elses_change_is_never_overwritten() {
    let temp = Temp::new("changed");
    let [updated, replaced, restyled] = ["Aktualisiert.lnk", "Ersetzt.lnk", "Umgestaltet.lnk"].map(|name| temp.desktop().join(name));
    let shelf = temp.shelf();
    for path in [&updated, &replaced, &restyled] {
        fs::write(path, sample("--alt")).unwrap();
        dress(&shelf, path);
    }
    // An installer changed what they start and left the icon alone.
    for path in [&updated, &restyled] {
        let tile = icon(path).unwrap();
        fs::write(path, Kind::Link.with_tile(&sample("--neu"), Path::new(&tile)).unwrap()).unwrap();
    }
    // Another one wrote the whole shortcut anew, with its own icon.
    fs::write(&replaced, sample("--ganz-neu")).unwrap();
    // And one of the changed ones then got another look.
    shelf.dress(&restyled, &Look { corners: 0, ..Look::default() }, |_| None).unwrap();

    shelf.back(None, &temp.files(), || ()).unwrap();
    let before = Link::read(&sample("")).unwrap().icon();
    for path in [&updated, &restyled] {
        assert_eq!(icon(path), before);
        assert!(starts_with(path, "--neu") && !starts_with(path, "--alt"));
        assert_eq!(fs::read(path).unwrap().len(), sample("--neu").len());
    }
    assert_eq!(fs::read(&replaced).unwrap(), sample("--ganz-neu"));
    assert!(shelf.notes.all().unwrap().is_empty());
}

#[test]
fn renamed_copied_moved_and_deleted_shortcuts() {
    let temp = Temp::new("moved");
    let shelf = temp.shelf();
    let [renamed, copied, moved, deleted] = ["A.lnk", "B.url", "C.lnk", "D.lnk"].map(|name| temp.desktop().join(name));
    for path in [&renamed, &copied, &moved, &deleted] {
        fs::write(path, if Kind::of(path) == Some(Kind::Web) { URL.to_vec() } else { sample("") }).unwrap();
        dress(&shelf, path);
    }
    let new_name = temp.desktop().join("Anders.lnk");
    fs::rename(&renamed, &new_name).unwrap();
    let copy = temp.desktop().join("B - Kopie.url");
    fs::copy(&copied, &copy).unwrap();
    let elsewhere = temp.0.join("Spiele");
    fs::create_dir(&elsewhere).unwrap();
    fs::rename(&moved, elsewhere.join("C.lnk")).unwrap();
    fs::remove_file(&deleted).unwrap();
    // A new shortcut under an old name is a new one.
    fs::write(&renamed, sample("--zweite")).unwrap();
    dress(&shelf, &renamed);
    shelf.sweep(&temp.files()).unwrap();
    let unseen = || shelf.notes.all().unwrap().into_values().filter(|note| note.unseen.is_some()).map(|note| note.path).collect::<Vec<_>>();
    #[cfg(windows)]
    assert_eq!((shelf.notes.all().unwrap().len(), unseen()), (5, vec![deleted.clone()]), "nobody knows whether it is deleted or on a stick");

    let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
    #[cfg(windows)]
    assert_eq!(done.len(), 5);
    assert_eq!((done.is_empty(), skipped.len()), (false, 0));
    assert_eq!(fs::read(&new_name).unwrap(), sample(""));
    assert_eq!(fs::read(&renamed).unwrap(), sample("--zweite"));
    assert_eq!(fs::read(&copied).unwrap(), URL);
    assert_eq!(fs::read(&copy).unwrap(), URL);
    #[cfg(windows)]
    assert_eq!(fs::read(elsewhere.join("C.lnk")).unwrap(), sample(""));
    assert!(!deleted.exists());
    // What the vanished one needs is still there, and it comes back from wherever it was.
    assert_eq!((unseen(), fs::read_dir(shelf.tiles()).unwrap().count()), (vec![deleted.clone()], 1));
}

#[test]
fn a_shortcut_that_was_away_comes_back_with_tile_and_original() {
    let temp = Temp::new("stick");
    let shelf = temp.shelf();
    let path = temp.desktop().join("App.lnk");
    fs::write(&path, sample("--start")).unwrap();
    dress(&shelf, &path);
    // Onto a stick: written there anew, and gone here.
    let stick = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    for _ in 0..2 {
        assert_eq!(shelf.back(None, &temp.files(), || ()).unwrap(), (vec![], vec![]), "nothing NOVA could do, and no failure");
    }
    // Another look for the rest of the desktop, and a new shortcut under the old name.
    fs::write(&path, sample("--andere")).unwrap();
    shelf.dress(&path, &Look { corners: 0, ..Look::default() }, |_| Some(picture())).unwrap();
    shelf.clear_unworn(&temp.files());
    let again = temp.desktop().join("App (2).lnk");
    fs::write(&again, &stick).unwrap();
    assert!(Path::new(&icon(&again).unwrap()).is_file(), "its tile is still there");
    shelf.sweep(&temp.files()).unwrap();
    assert!(shelf.notes.all().unwrap().values().all(|note| note.unseen.is_none()));
    let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!((done.len(), skipped.len()), (2, 0));
    assert_eq!((fs::read(&again).unwrap(), fs::read(&path).unwrap()), (sample("--start"), sample("--andere")));
    assert!(shelf.notes.all().unwrap().is_empty());
}

#[test]
fn only_so_many_vanished_ones_are_kept() {
    let temp = Temp::new("many");
    let shelf = temp.shelf();
    let most = crate::windows_look::MOST_UNSEEN as i64;
    for n in 0..most + 2 {
        let id = hex(&n.to_le_bytes(), 8);
        put(&shelf.kept(&id, ORIGINAL), b"x").unwrap();
        put(&shelf.tiles().join(format!("{id}-0.ico")), b"x").unwrap();
        shelf.notes.remember(&id, &Note { path: temp.desktop().join(format!("{n}.lnk")), number: Some(n as u64), modified: 0, unseen: Some(n + 1) }).unwrap();
    }
    shelf.sweep(&[]).unwrap();
    let left = shelf.notes.all().unwrap();
    assert_eq!((left.len() as i64, left.values().filter_map(|note| note.unseen).min()), (most, Some(3)));
    assert_eq!(fs::read_dir(shelf.tiles()).unwrap().count() as i64, most);
}

/// The desktop lies in the cloud, and NOVA on another PC dressed it.
#[test]
fn the_tile_of_another_nova_is_never_an_original() {
    let temp = Temp::new("foreign");
    let shelf = temp.shelf();
    let theirs = Path::new(r"C:\Users\anderer\AppData\Roaming\dev.nova.commandcenter\windows-look\tiles\0123456789abcdef-01020304.ico");
    let (link, web) = (temp.desktop().join("App.lnk"), temp.desktop().join("Spiel.url"));
    for (path, plain) in [(&link, sample("--start")), (&web, URL.to_vec())] {
        let kind = Kind::of(path).unwrap();
        fs::write(path, kind.with_tile(&plain, theirs).unwrap()).unwrap();
        assert!(shelf.wears_foreign(path) && shelf.wears(path) == Ok(None));
        // The picture comes from the shortcut without that tile.
        let logo = |asked: &Path| {
            assert!(asked != path && Kind::of(asked) == Some(kind) && icon(asked).is_none());
            Some(picture())
        };
        shelf.dress(path, &Look::default(), logo).unwrap();
        assert!(!shelf.wears_foreign(path));
    }
    let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!((done.len(), skipped.len()), (2, 0));
    for path in [&link, &web] {
        assert_eq!(icon(path), None, "what it starts has an icon, the tile is gone");
    }
    assert!(starts_with(&link, "--start"));
    assert_eq!(fs::read_dir(temp.0.join("NOVA").join("plain")).unwrap().count(), 0);

    // This NOVA was here first: its own original counts, for a new look and for the way back.
    let mine = temp.desktop().join("Meins.url");
    for look_again in [true, false] {
        fs::write(&mine, URL).unwrap();
        dress(&shelf, &mine);
        fs::write(&mine, Kind::Web.with_tile(URL, theirs).unwrap()).unwrap();
        shelf.sweep(&temp.files()).unwrap();
        if look_again {
            shelf.dress(&mine, &Look::default(), |_| panic!("the logo is known")).unwrap();
            assert!(shelf.wears(&mine).unwrap().is_some());
        }
        shelf.back(None, &temp.files(), || ()).unwrap();
        assert_eq!(fs::read(&mine).unwrap(), URL);
    }
    assert!(shelf.notes.all().unwrap().is_empty());
}

#[test]
fn a_crash_at_any_moment_loses_nothing() {
    let temp = Temp::new("crash");
    let path = temp.desktop().join("App.lnk");
    let original = sample("--start");
    fs::write(&path, &original).unwrap();
    let shelf = temp.shelf();
    dress(&shelf, &path);
    let tiled = fs::read(&path).unwrap();
    // While the tile was being put on: the file is empty, or ends anywhere.
    for len in [0, 1, 70, tiled.len() / 2, tiled.len() - 1] {
        fs::write(&path, &tiled[..len]).unwrap();
        temp.shelf().recover().unwrap();
        assert_eq!(fs::read(&path).unwrap(), tiled);
    }
    // While it was being taken off. Even the sweep at the next start finds the way back first.
    for len in [0, 70, original.len() / 2, original.len() - 1] {
        fs::write(&path, &original[..len]).unwrap();
        temp.shelf().recover().unwrap();
        let (done, skipped) = temp.shelf().back(None, &temp.files(), || ()).unwrap();
        assert!(done.len() <= 1 && skipped.is_empty());
        assert_eq!(fs::read(&path).unwrap(), original, "{len}");
        dress(&shelf, &path);
    }
    // Noted, but the file wasn't written yet: there is nothing to take off.
    fs::write(&path, &original).unwrap();
    let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!((done.len(), skipped.len()), (0, 0));
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn single_ones_can_go_back_alone_and_odd_files_are_left_alone() {
    let temp = Temp::new("single");
    let shelf = temp.shelf();
    let [one, two, odd, none] = ["1.lnk", "2.lnk", "3.lnk", "4.lnk"].map(|name| temp.desktop().join(name));
    for path in [&one, &two, &none] {
        fs::write(path, sample("")).unwrap();
    }
    fs::write(&odd, b"kein Shortcut").unwrap();
    dress(&shelf, &one);
    dress(&shelf, &two);
    let fog = Look::default();
    assert_eq!(shelf.dress(&odd, &fog, |_| Some(picture())), Err(Skip::Unknown));
    assert_eq!(shelf.dress(&none, &fog, |_| None), Err(Skip::NoIcon));
    assert_eq!(shelf.dress(&temp.desktop().join("5.lnk"), &fog, |_| Some(picture())), Err(Skip::Gone));
    assert_eq!(fs::read(&odd).unwrap(), b"kein Shortcut");
    assert_eq!(fs::read(&none).unwrap(), sample(""));

    let (done, _) = shelf.back(Some(&BTreeSet::from([one.clone()])), &temp.files(), || ()).unwrap();
    assert_eq!(done, std::slice::from_ref(&one));
    assert_eq!(fs::read(&one).unwrap(), sample(""));
    assert!(shelf.wears(&two).unwrap().is_some());
    assert_eq!(shelf.notes.all().unwrap().len(), 1);
}

#[test]
fn a_missing_folder_is_not_a_deleted_shortcut() {
    let temp = Temp::new("unplugged");
    let path = temp.desktop().join("App.lnk");
    fs::write(&path, sample("")).unwrap();
    let shelf = temp.shelf();
    dress(&shelf, &path);
    let away = temp.0.join("weg");
    fs::rename(temp.desktop(), &away).unwrap();
    shelf.sweep(&[]).unwrap();
    assert_eq!(shelf.notes.all().unwrap().len(), 1);
    fs::rename(&away, temp.desktop()).unwrap();
    shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), sample(""));
    // Gone for good, or only to another drive: no failure, and what it needs stays.
    dress(&shelf, &path);
    fs::remove_dir_all(temp.desktop()).unwrap();
    let (done, skipped) = shelf.back(None, &[], || ()).unwrap();
    assert_eq!((done.len(), skipped.len(), shelf.notes.all().unwrap().len()), (0, 0, 1));
    assert_eq!(fs::read_dir(shelf.tiles()).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn a_shortcut_in_use_is_skipped_and_its_original_stays_kept() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = Temp::new("busy");
    let path = temp.desktop().join("App.lnk");
    fs::write(&path, sample("")).unwrap();
    let shelf = temp.shelf();
    dress(&shelf, &path);
    // First others may still read it, then nobody may do anything with it.
    for share in [1, 0] {
        let _held = fs::OpenOptions::new().read(true).share_mode(share).open(&path).unwrap();
        let (done, skipped) = shelf.back(None, &temp.files(), || ()).unwrap();
        assert_eq!((done.len(), &skipped[..]), (0, &[(path.clone(), Skip::Busy)][..]));
        shelf.sweep(&temp.files()).unwrap();
        assert_eq!(shelf.notes.all().unwrap().len(), 1);
    }
    // Nor do old tiles go while nobody can say which one a copy wears.
    let copy = temp.desktop().join("App - Kopie.lnk");
    fs::copy(&path, &copy).unwrap();
    shelf.dress(&path, &Look { corners: 0, ..Look::default() }, |_| None).unwrap();
    {
        let _held = fs::OpenOptions::new().read(true).share_mode(0).open(&copy).unwrap();
        shelf.clear_unworn(&temp.files());
        assert_eq!(fs::read_dir(shelf.tiles()).unwrap().count(), 2);
    }
    fs::remove_file(&copy).unwrap();
    let (done, _) = shelf.back(None, &temp.files(), || ()).unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(fs::read(&path).unwrap(), sample(""));
}

/// On copies of every shortcut this PC has in its Start menu and on its desktops: Windows
/// itself reads the tiled copy, and everything but the icon is what it was.
#[cfg(windows)]
#[test]
fn windows_understands_every_tiled_shortcut() {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    fn collect(folder: PathBuf, depth: u8, found: &mut Vec<PathBuf>) {
        for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() && depth > 0 {
                collect(path, depth - 1, found);
            } else if Kind::of(&path) == Some(Kind::Link) {
                found.push(path);
            }
        }
    }
    /// Target, arguments, folder, description, icon and its number, as Windows tells them.
    fn told(path: &Path) -> windows::core::Result<([String; 5], i32)> {
        // SAFETY: COM runs on this thread; every buffer is passed with its length.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
            let text = |buffer: &[u16]| String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())]);
            let (mut a, mut b, mut c, mut d, mut e, mut index) = ([0u16; 1024], [0u16; 1024], [0u16; 1024], [0u16; 1024], [0u16; 1024], 0);
            let _ = link.GetPath(&mut a, std::ptr::null_mut(), 0);
            let _ = link.GetArguments(&mut b);
            let _ = link.GetWorkingDirectory(&mut c);
            let _ = link.GetDescription(&mut d);
            let _ = link.GetIconLocation(&mut e, &mut index);
            Ok(([text(&a), text(&b), text(&c), text(&d), text(&e)], index))
        }
    }

    let temp = Temp::new("real");
    let mut real = Vec::new();
    for (variable, rest) in [("ProgramData", r"Microsoft\Windows\Start Menu"), ("APPDATA", r"Microsoft\Windows\Start Menu"), ("PUBLIC", "Desktop"), ("USERPROFILE", "Desktop")] {
        collect(PathBuf::from(std::env::var(variable).unwrap_or_default()).join(rest), 3, &mut real);
    }
    let shelf = temp.shelf();
    let picture = picture();
    let checked = crate::shell::with_com(true, || {
        let mut checked = 0;
        for (i, path) in real.iter().enumerate() {
            let copy = temp.desktop().join(format!("{i}.lnk"));
            let Ok(bytes) = fs::read(path) else { continue };
            fs::write(&copy, &bytes).unwrap();
            let before = told(&copy).map_err(|e| e.to_string())?;
            // One this PC's NOVA already tiled comes back without that tile: a tile is never an original.
            let expected = if is_novas_picture(&before.0[4]) { Kind::of(&copy).and_then(|kind| kind.without_icon(&bytes)).expect("a tiled shortcut can lose its tile") } else { bytes.clone() };
            shelf.dress(&copy, &Look::default(), |_| Some(picture.clone())).unwrap_or_else(|skip| panic!("{skip:?}: {}", path.display()));
            let after = told(&copy).map_err(|e| e.to_string())?;
            assert_eq!(before.0[..4], after.0[..4], "{}", path.display());
            assert!(shelf.owner(&after.0[4]).is_some() && after.1 == 0, "{} {:?}", path.display(), after.0[4]);
            let (done, _) = shelf.back(None, std::slice::from_ref(&copy), || ()).unwrap();
            assert_eq!(done.len(), 1);
            assert_eq!(fs::read(&copy).unwrap(), expected, "{}", path.display());
            fs::remove_file(&copy).unwrap();
            checked += 1;
        }
        Ok(checked)
    })
    .unwrap();
    println!("{checked} of {} shortcuts", real.len());
}
