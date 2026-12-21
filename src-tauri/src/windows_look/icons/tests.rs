//! The whole way: choose a look, put it on a "desktop" in a temp folder, take it back. The
//! administrator question is answered by the test; the jobs behind it are the real ones.

use std::cell::RefCell;
use std::fs;

use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use super::keep::tests::Temp;
use super::reg::tests::TestKey;
use super::*;

struct World {
    temp: Temp,
    key: TestKey,
    db: Database,
    /// The jobs Windows was asked for.
    asked: RefCell<Vec<String>>,
}

impl World {
    fn new(name: &str) -> Self {
        let temp = Temp::new(name);
        fs::create_dir(temp.0.join("Alle")).unwrap();
        Self { temp, key: TestKey::new(name), db: Database::in_memory_for_tests(), asked: RefCell::default() }
    }

    fn place(&self) -> Place<'_> {
        let folder = self.temp.0.join("NOVA-alle");
        Place {
            db: &self.db,
            shelf: Shelf::new(self.temp.0.join("NOVA"), DbNotes(&self.db)),
            desktop: self.temp.desktop(),
            shared_desktop: self.temp.0.join("Alle"),
            shared: admin::shared_shelf(&folder),
            copies: vec![self.temp.0.join("Startmenü")],
            system: system::tests::place(&self.key),
            arrows: arrows::tests::place(&self.key, folder),
        }
    }

    /// Windows' question, answered with yes.
    fn yes(&self, jobs: &[Job]) -> Answer {
        self.asked.borrow_mut().extend(jobs.iter().map(Job::word));
        let folder = self.temp.0.join("NOVA-alle");
        let fine = jobs.iter().all(|job| admin::run(job, &folder, &self.temp.0.join("Alle"), &arrows::tests::place(&self.key, folder.clone())).is_ok());
        if fine { Answer::Done } else { Answer::Failed }
    }

    fn shortcut(&self, folder: &str, name: &str) -> PathBuf {
        let path = self.temp.0.join(folder).join(name);
        fs::write(&path, text()).unwrap();
        path
    }

    fn status(&self) -> Vec<String> {
        super::super::originals(&self.db, "icons.").unwrap().into_iter().map(|(id, _)| id.split('.').nth(1).unwrap().to_string()).collect()
    }
}

/// An internet shortcut with an icon this PC really has.
fn text() -> String {
    format!("[InternetShortcut]\r\nURL=https://example.com/\r\nIconFile={}\\System32\\shell32.dll\r\nIconIndex=3\r\n", std::env::var("WINDIR").unwrap())
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

#[test]
fn the_whole_way_there_and_back() {
    let world = World::new("way");
    let place = world.place();
    let (one, two) = (world.shortcut("Desktop", "Eins.url"), world.shortcut("Desktop", "Zwei.url"));
    let odd = world.temp.desktop().join("Kaputt.lnk");
    fs::write(&odd, "x").unwrap();
    let steps = RefCell::new(Vec::new());
    let skipped = BTreeSet::from([id_of(&two)]);
    let outcome = crate::shell::with_com(true, || place.apply(&Look::default(), &skipped, false, &|_| unreachable!("nothing shared"), &mut |done, total| steps.borrow_mut().push((done, total)))).unwrap();
    // The Recycle Bin lies on every desktop: it is the third one.
    assert_eq!((outcome.dressed, outcome.back), (2, 0));
    assert_eq!(outcome.left, [Left { name: "Kaputt".into(), reason: Skip::Unknown.text().into() }]);
    assert_eq!(steps.take(), [(1, 3), (2, 3), (3, 3)]);
    assert!(place.wears_tile(&one) && !place.wears_tile(&two));
    assert_eq!(world.status(), ["file", "system"]);
    let prefs = Prefs::read(&world.db);
    assert!(prefs.applied && prefs.skipped == skipped);

    // The other way round: one goes back, the other one gets a tile.
    let outcome = crate::shell::with_com(true, || place.apply(&Look::default(), &BTreeSet::from([id_of(&one)]), false, &|_| unreachable!(), &mut |_, _| ())).unwrap();
    assert_eq!((outcome.dressed, outcome.back), (2, 1));
    assert_eq!(fs::read_to_string(&one).unwrap(), text());

    let outcome = place.restore(true, &|_| unreachable!("nothing that needs rights"), &mut |_, _| ()).unwrap();
    assert_eq!((outcome.back, outcome.left.len(), outcome.asked), (2, 0, None));
    assert_eq!(fs::read_to_string(&two).unwrap(), text());
    assert!(world.status().is_empty() && !Prefs::read(&world.db).applied);
    assert!(!reg::key_exists(HKEY_CURRENT_USER, &format!(r"{}\CLSID\{}", world.key.0, system::ALL[0].class)));
}

#[test]
fn the_shared_desktop_takes_part_unless_switched_off() {
    let world = World::new("shared-default");
    assert!(Prefs::read(&world.db).shared);
    // What NOVA wrote before: off, though nobody had chosen it. The six shortcuts installers put
    // on the desktop of all accounts (EA, Epic Games, Avast …) stayed without a tile that way.
    world.db.with(|conn| storage::kv_set(conn, PREFS, r#"{"shared":false,"applied":true,"auto":true}"#)).unwrap();
    let prefs = Prefs::read(&world.db);
    assert!(prefs.shared && prefs.applied && prefs.auto);
    Prefs { shared: false, ..prefs }.write(&world.db).unwrap();
    assert!(!Prefs::read(&world.db).shared, "switched off stays off");
}

#[test]
fn the_shared_desktop_asks_once_and_takes_no_for_an_answer() {
    let world = World::new("shared");
    let place = world.place();
    let files = [world.shortcut("Alle", "Eins.url"), world.shortcut("Alle", "Zwei.url")];
    let apply = |look: &Look, skipped: &BTreeSet<String>, shared: bool, ask: Ask| crate::shell::with_com(true, || place.apply(look, skipped, shared, ask, &mut |_, _| ())).unwrap();

    let outcome = apply(&Look::default(), &none(), true, &|_| Answer::Cancelled);
    assert_eq!((outcome.asked, outcome.dressed), (Some(Answer::Cancelled), 1));
    assert!(!Prefs::read(&world.db).shared && !world.status().contains(&"shared".to_string()));

    let outcome = apply(&Look::default(), &none(), true, &|jobs| world.yes(jobs));
    assert_eq!((outcome.asked, outcome.dressed), (Some(Answer::Done), 3));
    assert!(files.iter().all(|path| place.wears_tile(path)) && Prefs::read(&world.db).shared);
    assert!(world.status().contains(&"shared".to_string()));
    // The same once more: nothing to ask for.
    assert_eq!(apply(&Look::default(), &none(), true, &|_| unreachable!()).dressed, 3);
    // Another look, and one of them keeps its own icon.
    let round = Look { corners: 100, ..Look::default() };
    let outcome = apply(&round, &BTreeSet::from([id_of(&files[0])]), true, &|jobs| world.yes(jobs));
    assert_eq!((outcome.dressed, outcome.back), (2, 1));
    assert_eq!(fs::read_to_string(&files[0]).unwrap(), text());
    assert_eq!(world.asked.borrow().len(), 2);

    // Back with "no": the shared one stays, whole and noted. Then with "yes".
    let outcome = place.restore(true, &|_| Answer::Cancelled, &mut |_, _| ()).unwrap();
    assert_eq!(outcome.asked, Some(Answer::Cancelled));
    assert!(said(&outcome).unwrap().contains("Administrator") && world.status() == ["shared"]);
    let outcome = place.restore(true, &|jobs| world.yes(jobs), &mut |_, _| ()).unwrap();
    assert_eq!((outcome.back, said(&outcome)), (1, None));
    assert_eq!(fs::read_to_string(&files[1]).unwrap(), text());
    assert!(world.status().is_empty());
}

#[test]
fn the_arrow_goes_with_one_question_and_comes_back_with_everything_else() {
    let world = World::new("arrows");
    let place = world.place();
    assert_eq!(place.set_arrows(true, &|_| Answer::Cancelled), Ok(Answer::Cancelled));
    assert!(world.status().is_empty());
    assert_eq!(place.set_arrows(true, &|jobs| world.yes(jobs)), Ok(Answer::Done));
    assert_eq!(place.set_arrows(true, &|_| unreachable!("it is gone already")), Ok(Answer::Done));
    assert_eq!(world.status(), ["arrows"]);
    let at = Prefs::read(&world.db).arrows_at.unwrap();
    assert!(now() - at < 60_000);
    // "Zurück auf Original" for the icons leaves it alone, "Alles zurück" doesn't.
    place.restore(false, &|_| unreachable!(), &mut |_, _| ()).unwrap();
    assert_eq!(place.arrows.state(), Ok(arrows::State::Hidden));
    place.restore(true, &|jobs| world.yes(jobs), &mut |_, _| ()).unwrap();
    assert_eq!(place.arrows.state(), Ok(arrows::State::Shown));
    assert!(world.status().is_empty());
    assert_eq!(*world.asked.borrow(), ["pfeile=aus", "pfeile=an"]);
}

#[test]
fn new_icons_get_a_tile_only_when_wanted() {
    let world = World::new("new");
    let place = world.place();
    world.shortcut("Desktop", "Alt.url");
    let dress = || crate::shell::with_com(true, || place.dress_new(|_| true)).unwrap();
    assert_eq!(dress(), 0, "nothing was applied yet");
    crate::shell::with_com(true, || place.apply(&Look::default(), &none(), false, &|_| unreachable!(), &mut |_, _| ())).unwrap();
    let new = world.shortcut("Desktop", "Neu.url");
    assert_eq!(dress(), 0, "switched off");
    Prefs { auto: true, skipped: BTreeSet::from([id_of(&world.temp.desktop().join("Nicht.url"))]), ..Prefs::read(&world.db) }.write(&world.db).unwrap();
    world.shortcut("Desktop", "Nicht.url");
    assert_eq!(dress(), 1);
    assert!(place.wears_tile(&new));
    assert_eq!(dress(), 0);
}

#[test]
fn copies_of_a_tiled_shortcut_come_back_too() {
    let world = World::new("copies");
    let place = world.place();
    let one = world.shortcut("Desktop", "Eins.url");
    crate::shell::with_com(true, || place.apply(&Look::default(), &none(), false, &|_| unreachable!(), &mut |_, _| ())).unwrap();
    // Pinned somewhere below the Start menu, the way Windows copies shortcuts.
    let pinned = world.temp.0.join("Startmenü").join("Angeheftet");
    fs::create_dir_all(&pinned).unwrap();
    fs::copy(&one, pinned.join("Eins.url")).unwrap();
    place.restore(true, &|_| unreachable!(), &mut |_, _| ()).unwrap();
    assert_eq!(fs::read_to_string(pinned.join("Eins.url")).unwrap(), text());
}

#[test]
fn a_new_look_leaves_a_pinned_copy_its_picture_and_the_page_calm_about_deleted_ones() {
    let world = World::new("calm");
    let place = world.place();
    let (one, two) = (world.shortcut("Desktop", "Eins.url"), world.shortcut("Desktop", "Zwei.url"));
    let apply = |look: &Look| crate::shell::with_com(true, || place.apply(look, &none(), false, &|_| unreachable!(), &mut |_, _| ())).unwrap();
    apply(&Look::default());
    let pinned = world.temp.0.join("Startmenü");
    fs::create_dir_all(&pinned).unwrap();
    fs::copy(&one, pinned.join("Eins.url")).unwrap();
    fs::remove_file(&two).unwrap();
    apply(&Look { corners: 0, ..Look::default() });
    let icon = keep::Kind::Web.icon(&fs::read(pinned.join("Eins.url")).unwrap()).unwrap().unwrap();
    assert!(Path::new(&icon).is_file());
    let outcome = place.restore(true, &|_| unreachable!(), &mut |_, _| ()).unwrap();
    assert!(outcome.left.is_empty() && said(&outcome).is_none());
    assert_eq!(super::super::changed(&world.db).unwrap(), []);
    assert_eq!(super::super::unseen(&world.db), Ok(1));
}

/// On a desktop in the cloud, two NOVAs that dress new icons would never come to rest.
#[test]
fn the_tile_of_another_nova_is_left_alone_until_the_user_asks() {
    let world = World::new("cloud");
    let place = world.place();
    Prefs { auto: true, applied: true, ..Prefs::default() }.write(&world.db).unwrap();
    let path = world.shortcut("Desktop", "Eins.url");
    let theirs = text().replace(r"\System32\shell32.dll", r"\windows-look\tiles\0123456789abcdef-01020304.ico");
    fs::write(&path, &theirs).unwrap();
    assert_eq!(crate::shell::with_com(true, || place.dress_new(|_| true)), Ok(0));
    assert_eq!(fs::read_to_string(&path).unwrap(), theirs);
}
