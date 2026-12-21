//! Folders get an icon and come back exactly, in a temp folder.

use super::super::icons::keep::tests::Temp;
use super::*;

fn look(color: &str) -> FolderLook {
    FolderLook { style: Style::Color, color: color.into(), sign: Some("games".into()) }
}

/// A folder's marks, dates and desktop.ini, to compare before and after.
#[derive(Debug, PartialEq)]
struct Seen(u32, u64, Option<(Vec<u8>, u32, u64)>);

fn seen(folder: &Path) -> Seen {
    let file = folder.join(INI);
    Seen(marks(folder).unwrap(), modified(folder).unwrap(), read(&file).unwrap().map(|bytes| (bytes, marks(&file).unwrap(), modified(&file).unwrap())))
}

fn folder(temp: &Temp, name: &str) -> PathBuf {
    let path = temp.desktop().join(name);
    fs::create_dir(&path).unwrap();
    set_modified(&path, 1_600_000_000_000).unwrap();
    path
}

#[test]
fn a_plain_folder_gets_an_icon_and_is_exactly_as_before_afterwards() {
    let temp = Temp::new("folder");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let games = folder(&temp, "Spiele");
    let before = seen(&games);
    place.dress(&games, &look("#ff7a3d")).unwrap();
    let file = games.join(INI);
    assert_eq!(marks(&file).unwrap() & (HIDDEN | OF_WINDOWS), HIDDEN | OF_WINDOWS);
    assert_eq!(marks(&games).unwrap() & READ_ONLY, READ_ONLY);
    assert_eq!(modified(&games).unwrap(), 1_600_000_000_000);
    // The mark doesn't close the folder: files can still come and go.
    fs::write(games.join("x"), "x").unwrap();
    fs::remove_file(games.join("x")).unwrap();
    // Another look replaces the first.
    place.dress(&games, &look("#3d7aff")).unwrap();
    assert_eq!(fs::read_dir(place.tiles()).unwrap().count(), 1);
    assert_eq!(worn(&db, &place.root).unwrap(), BTreeMap::from([(id_of(&games), look("#3d7aff"))]));

    let (done, skipped) = place.back(None, Some(&temp.desktop())).unwrap();
    assert_eq!((done.len(), skipped.len()), (1, 0));
    assert_eq!(seen(&games), before);
    assert!(place.all().unwrap().is_empty() && super::super::originals(&db, NOTES).unwrap().is_empty());
    assert_eq!(fs::read_dir(place.tiles()).unwrap().count(), 0);
}

/// What the user told OneDrive about a folder is his, with the icon on and after it.
#[test]
fn the_cloud_marks_stay() {
    let temp = Temp::new("folder-cloud");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    for (name, mark) in [("Immer hier", KEPT_HERE), ("Nur online", ONLY_ONLINE)] {
        let games = folder(&temp, name);
        set_marks(&games, 0x10 | mark).unwrap();
        assert_eq!(marks(&games).unwrap() & (KEPT_HERE | ONLY_ONLINE), mark, "Windows takes it");
        let before = seen(&games);
        place.dress(&games, &look("#ff7a3d")).unwrap();
        assert_eq!(marks(&games).unwrap() & (KEPT_HERE | ONLY_ONLINE | READ_ONLY), mark | READ_ONLY);
        place.back(None, Some(&temp.desktop())).unwrap();
        assert_eq!(seen(&games), before);
    }
}

#[test]
fn an_existing_desktop_ini_is_added_to_and_comes_back_byte_for_byte() {
    let temp = Temp::new("folder-ini");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let text = "\r\n[.ShellClassInfo]\r\nLocalizedResourceName=Schöne Bücher\r\nIconResource=C:\\Bilder\\buch.ico,0\r\n[ViewState]\r\nMode=\r\n";
    let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    for (name, bytes) in [("Breit", wide), ("Schmal", text.replace('ö', "oe").replace('ü', "ue").into_bytes())] {
        let books = folder(&temp, name);
        let file = books.join(INI);
        fs::write(&file, &bytes).unwrap();
        set_modified(&file, 1_500_000_000_000).unwrap();
        set_marks(&file, HIDDEN | 0x20).unwrap();
        set_marks(&books, READ_ONLY | 0x10).unwrap();
        let before = seen(&books);
        place.dress(&books, &look("#ff7a3d")).unwrap();
        let now = fs::read(&file).unwrap();
        assert!(ini::get(&now, SECTION, "LocalizedResourceName").unwrap().starts_with("Sch"));
        assert_eq!(ini::get(&now, "ViewState", "Mode").as_deref(), Some(""));
        assert_eq!(place.wears(&books).unwrap(), Some(id_of(&books)));
        place.back(Some(&BTreeSet::from([books.clone()])), Some(&temp.desktop())).unwrap();
        assert_eq!(seen(&books), before);
        set_marks(&books, 0x10).unwrap();
    }
}

#[test]
fn changes_somebody_else_made_stay() {
    let temp = Temp::new("folder-changed");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let [added, replaced, removed, moved] = ["Ergänzt", "Ersetzt", "Entfernt", "Verschoben"].map(|name| folder(&temp, name));
    for path in [&added, &replaced, &removed, &moved] {
        place.dress(path, &look("#ff7a3d")).unwrap();
    }
    let change = |path: &Path, change: &dyn Fn(Vec<u8>) -> Vec<u8>| rewrite(&path.join(INI), &change(fs::read(path.join(INI)).unwrap())).unwrap();
    change(&added, &|bytes| ini::set(&bytes, SECTION, "InfoTip", Some("Meine Sachen")).unwrap());
    change(&replaced, &|bytes| ini::set(&bytes, SECTION, ICON, Some(r"C:\Bilder\eigenes.ico,0")).unwrap());
    fs::remove_file(removed.join(INI)).unwrap();
    let elsewhere = temp.0.join("Woanders");
    fs::rename(&moved, &elsewhere).unwrap();

    let (done, skipped) = place.back(None, Some(&temp.desktop())).unwrap();
    assert_eq!((done.len(), skipped.len()), (2, 0));
    let file = |path: &Path| fs::read(path.join(INI)).unwrap();
    assert_eq!((ini::get(&file(&added), SECTION, ICON), ini::get(&file(&added), SECTION, "InfoTip").as_deref()), (None, Some("Meine Sachen")));
    assert_eq!(ini::get(&file(&replaced), SECTION, ICON).as_deref(), Some(r"C:\Bilder\eigenes.ico,0"));
    assert!(!removed.join(INI).exists() && !elsewhere.join(INI).exists());
    assert_eq!(marks(&elsewhere).unwrap() & READ_ONLY, 0);
    assert!(place.all().unwrap().is_empty());
}

#[test]
fn a_cut_off_desktop_ini_is_finished() {
    let temp = Temp::new("folder-crash");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let games = folder(&temp, "Spiele");
    let before = seen(&games);
    place.dress(&games, &look("#ff7a3d")).unwrap();
    let whole = fs::read(games.join(INI)).unwrap();
    for len in [0, 2, whole.len() / 2] {
        rewrite(&games.join(INI), &whole[..len]).unwrap();
        place.recover().unwrap();
        assert_eq!(fs::read(games.join(INI)).unwrap(), whole);
    }
    place.back(None, None).unwrap();
    assert_eq!(seen(&games), before);
}

/// Explorer's own answer to "which icon does this folder have?".
#[test]
fn windows_shows_the_icon_and_the_old_one_afterwards() {
    let temp = Temp::new("folder-shell");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let games = folder(&temp, "Spiele");
    // In the middle of the front, below the sign: the color of the glass.
    let middle = |picture: Option<Picture>| picture.unwrap().scaled(64).pixels[50 * 64 + 32];
    crate::shell::with_com(true, || {
        let old = middle(source::of_file(&games));
        place.dress(&games, &look("#ff0000")).unwrap();
        explorer::folder_changed(&games);
        let new = middle(source::of_file(&games));
        assert!(new[0] > new[2] + 0.2, "{new:?}");
        assert_eq!(middle(plain(&place.root, &games)).map(|c| c.to_bits()), middle(source::of_place(PLAIN_FOLDER)).map(|c| c.to_bits()));
        place.back(None, None).unwrap();
        explorer::folder_changed(&games);
        let again = middle(source::of_file(&games));
        assert!((0..4).all(|i| (again[i] - old[i]).abs() < 0.02), "{old:?} {again:?}");
        Ok(())
    })
    .unwrap();
}

#[test]
fn refuses_looks_the_page_cannot_send() {
    assert!(look("#ff7a3d").checked().is_ok());
    assert!(look("rot").checked().is_err());
    assert!(FolderLook { sign: Some("../x".into()), ..look("#ff7a3d") }.checked().is_err());
}

/// Deleted, or moved to another drive with NOVA's icon on it: nobody can tell.
#[test]
fn a_vanished_folder_keeps_its_icon_and_original() {
    let temp = Temp::new("folder-away");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let games = folder(&temp, "Spiele");
    let before = seen(&games).2;
    place.dress(&games, &look("#ff7a3d")).unwrap();
    let stick = read(&games.join(INI)).unwrap().unwrap();
    fs::remove_dir_all(&games).unwrap();
    // A new folder under the old name is another one.
    let new = folder(&temp, "Spiele");
    assert_eq!(place.back(None, Some(&temp.desktop())), Ok((vec![], vec![])));
    assert_eq!((place.all().unwrap().len(), fs::read_dir(place.tiles()).unwrap().count()), (1, 1));
    assert_eq!((super::super::changed(&db).unwrap().len(), super::super::unseen(&db)), (0, Ok(1)));
    // It comes back from the stick.
    let again = folder(&temp, "Spiele (2)");
    fs::write(again.join(INI), stick).unwrap();
    assert_eq!(place.back(None, Some(&temp.desktop())), Ok((vec![again.clone()], vec![])));
    assert_eq!((seen(&again).2, seen(&new).2), (before.clone(), before));
    assert!(place.all().unwrap().is_empty() && super::super::unseen(&db) == Ok(0));
}

/// The desktop lies in the cloud, and NOVA on another PC dressed the folder.
#[test]
fn the_icon_of_another_nova_is_never_an_original() {
    let temp = Temp::new("folder-foreign");
    let db = Database::in_memory_for_tests();
    let place = Place { db: &db, root: temp.0.join("NOVA") };
    let theirs = r"C:\Users\anderer\AppData\Roaming\dev.nova.commandcenter\windows-look\tiles\0123456789abcdef-01020304.ico,0";
    let (bare, filled) = (folder(&temp, "Leer"), folder(&temp, "Voll"));
    fs::write(bare.join(INI), ini::set(&MARK, SECTION, ICON, Some(theirs)).unwrap()).unwrap();
    fs::write(filled.join(INI), format!("[.ShellClassInfo]\r\nInfoTip=Meine Spiele\r\nIconResource={theirs}\r\n")).unwrap();
    for folder in [&bare, &filled] {
        place.dress(folder, &look("#ff7a3d")).unwrap();
        assert!(place.wears(folder).unwrap().is_some());
    }
    let (done, skipped) = place.back(None, Some(&temp.desktop())).unwrap();
    assert_eq!((done.len(), skipped.len()), (2, 0));
    assert!(!bare.join(INI).exists(), "there was nothing else in it");
    assert_eq!(fs::read_to_string(filled.join(INI)).unwrap(), "[.ShellClassInfo]\r\nInfoTip=Meine Spiele\r\n");
}

/// The mark of a file with two bytes per letter.
const MARK: [u8; 2] = [0xFF, 0xFE];
