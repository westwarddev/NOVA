//! Clicking by voice: a button by its name ("Klick auf Speichern"), or by a number NOVA puts on
//! everything that can be clicked ("Zeig Nummern", then "zwölf"). The names come from the
//! program itself, so nothing is guessed from a picture.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::command::{self, Hand};
use super::deeds::hands_off;
use super::{front_window, is_browser, names, Done};
use crate::agent::pc;
use crate::control::{self, input, overlay, MouseAction};

type Rect = (i32, i32, i32, i32);

/// More numbers than this and nobody finds theirs.
const MOST: usize = 150;
/// The numbers go by themselves after so long.
const STAY: Duration = Duration::from_secs(45);

/// Something with a number on it: where to click, and what it is called.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    x: i32,
    y: i32,
    name: String,
    /// Where its number goes.
    badge: (i32, i32),
}

struct Shown {
    id: u64,
    window: pc::Target,
    /// Where the window was: moved since then, the spots moved along.
    rect: Rect,
    spots: Vec<Spot>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn action(hand: Hand) -> MouseAction {
    match hand {
        Hand::Left => MouseAction::Click,
        Hand::Double => MouseAction::DoubleClick,
        Hand::Right => MouseAction::RightClick,
    }
}

fn did(what: &str, hand: Hand) -> Done {
    Done::Did(format!("{what} {}", match hand { Hand::Left => "geklickt", Hand::Double => "doppelt geklickt", Hand::Right => "rechts geklickt" }))
}

/// "Klick": wherever the pointer is.
pub fn here(hand: Hand) -> Result<Done, String> {
    let (x, y) = input::cursor().ok_or("Der Mauszeiger ist nicht zu finden.")?;
    match control::click_now(x, y, action(hand)) {
        Ok(_) => Ok(Done::Did(match hand { Hand::Left => "Geklickt", Hand::Double => "Doppelt geklickt", Hand::Right => "Rechts geklickt" }.into())),
        Err(why) => Ok(Done::No(why)),
    }
}

/// Buying, sending, deleting, logging in: by its name on the button, however it was picked.
fn for_the_ai(window: &pc::Target, name: &str) -> bool {
    command::careful(name) || (is_browser(window) && pc::refused_on_page(name, false).is_some())
}

/// "Klick auf Speichern". Not there by that name: the AI looks at the screen.
pub fn named(name: &str, hand: Hand) -> Result<Done, String> {
    let Some(front) = front_window() else { return Ok(Done::Ai) };
    if let Some(no) = hands_off(&front) {
        return Ok(no);
    }
    let controls = read(&front)?;
    let known = || controls.iter().map(|c| (c.kind, c.name.as_str(), c.rect));
    let found = pc::closest_control(known(), name).or_else(|| {
        // Written as it sounded: "Klick auf Setings".
        let clickable = controls.iter().filter(|c| pc::can_be_clicked(c.kind) && !c.name.is_empty()).map(|c| c.name.as_str());
        let meant = names::closest(name, clickable)?;
        pc::closest_control(known(), meant)
    });
    let Some(control) = found.map(|at| &controls[at]) else { return Ok(Done::Ai) };
    if for_the_ai(&front, &control.name) {
        return Ok(Done::Ai);
    }
    let (left, top, width, height) = control.rect;
    control::click_now(left + width / 2, top + height / 2, action(hand))?;
    Ok(did(&format!("„{}“", short(&control.name)), hand))
}

fn short(name: &str) -> String {
    let short: String = name.chars().take(32).collect();
    if short.len() < name.len() { format!("{} …", short.trim_end()) } else { short }
}

/// What can be seen in the window. Browsers and apps made of web pages only say once someone has
/// asked, so an almost empty answer is asked for again.
fn read(window: &pc::Target) -> Result<Vec<pc::Control>, String> {
    let asked = Instant::now();
    loop {
        let controls = pc::controls(window, Duration::from_millis(1800));
        let few = controls.as_ref().is_ok_and(|all| all.iter().filter(|c| pc::can_be_clicked(c.kind)).count() < 6);
        if !few || asked.elapsed() > Duration::from_millis(900) {
            return controls;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Where the numbers go: everything that can be clicked on this screen, each thing once, from
/// the top left to the bottom right as one reads.
fn spots<'a>(controls: impl Iterator<Item = (&'static str, &'a str, Rect)>, screen: Rect) -> Vec<Spot> {
    let inside = |(x, y): (i32, i32)| x >= screen.0 && y >= screen.1 && x < screen.0 + screen.2 && y < screen.1 + screen.3;
    let area = |rect: &Rect| i64::from(rect.2) * i64::from(rect.3);
    let whole = area(&screen);
    let mut found: Vec<(&str, Rect)> = Vec::new();
    for (kind, name, rect) in controls {
        let middle = (rect.0 + rect.2 / 2, rect.1 + rect.3 / 2);
        // A list as large as the window is nothing to click; its entries are.
        if !pc::can_be_clicked(kind) || rect.2 < 8 || rect.3 < 8 || !inside(middle) || area(&rect) > whole / 3 {
            continue;
        }
        // A link and the button in it, an entry and its text: one thing, by the name it has.
        let near = |known: &Rect| (known.0 + known.2 / 2 - middle.0).abs() < 14 && (known.1 + known.3 / 2 - middle.1).abs() < 10;
        match found.iter_mut().find(|(_, known)| near(known)) {
            Some(known) => {
                if known.0.trim().is_empty() {
                    known.0 = name;
                }
            }
            None => found.push((name, rect)),
        }
    }
    if found.len() > MOST {
        found.sort_by_key(|(name, _)| name.trim().is_empty());
        found.truncate(MOST);
    }
    // Things on one line rarely share their exact middle.
    found.sort_by_key(|(_, rect)| ((rect.1 + rect.3 / 2) / 22, rect.0));
    found
        .into_iter()
        .map(|(name, rect)| Spot { x: rect.0 + rect.2 / 2, y: rect.1 + rect.3 / 2, name: name.split_whitespace().collect::<Vec<_>>().join(" "), badge: (rect.0, rect.1) })
        .collect()
}

pub fn show_numbers<R: Runtime>(app: &AppHandle<R>) -> Result<Done, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    hide_numbers(app);
    let Some(front) = front_window() else { return Ok(Done::No("Vorne ist kein Fenster.".into())) };
    if let Some(no) = hands_off(&front) {
        return Ok(no);
    }
    let rect = overlay::rect_of(front.hwnd).ok_or("Das Fenster ist nicht zu sehen.")?;
    let middle = (rect.0 + rect.2 / 2, rect.1 + rect.3 / 2);
    let screens = crate::capture::display_rects_main_first(app);
    let screen = screens.iter().copied().find(|s| middle.0 >= s.0 && middle.1 >= s.1 && middle.0 < s.0 + s.2 && middle.1 < s.1 + s.3).or(screens.first().copied()).unwrap_or(rect);
    let controls = read(&front)?;
    let spots = spots(controls.iter().map(|c| (c.kind, c.name.as_str(), c.rect)), screen);
    if spots.is_empty() {
        return Ok(Done::No("Dieses Programm verrät mir nicht, wo seine Knöpfe sind. Sag mir, was ich anklicken soll.".into()));
    }
    let count = spots.len();
    overlay::show_numbers(app, &spots.iter().map(|spot| spot.badge).collect::<Vec<_>>(), (front.hwnd, rect));
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    // A palette or a bubble of that window may be what is in front.
    let window = input::foreground().unwrap_or(front.hwnd);
    *super::lock(&SHOWN) = Some(Shown { id, window: front, rect, spots });
    watch(app, id, window);
    Ok(Done::Did(if count == 1 { "1 Nummer".into() } else { format!("{count} Nummern") }))
}

/// Takes the numbers away once they are old, or another window is in front.
fn watch<R: Runtime>(app: &AppHandle<R>, id: u64, window: isize) {
    let app = app.clone();
    std::thread::spawn(move || {
        let since = Instant::now();
        let mut elsewhere = 0;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            if super::lock(&SHOWN).as_ref().is_none_or(|shown| shown.id != id) {
                return;
            }
            // Twice in a row: windows come and go for a moment.
            elsewhere = if input::foreground().is_some_and(|front| front != window) { elsewhere + 1 } else { 0 };
            if since.elapsed() > STAY || elsewhere >= 2 || !overlay::numbers_shown() {
                return hide_numbers(&app);
            }
        }
    });
}

pub fn hide_numbers<R: Runtime>(app: &AppHandle<R>) {
    if super::lock(&SHOWN).take().is_some() {
        overlay::hide_numbers(app);
    }
}

pub fn numbers_shown() -> bool {
    super::lock(&SHOWN).is_some()
}

/// What a number leads to.
pub enum Picked {
    Done(Done),
    /// The AI does it, by this name.
    Ask(String),
}

/// "Zwölf": clicks what has that number, and takes the numbers away.
pub fn number<R: Runtime>(app: &AppHandle<R>, number: u32, hand: Hand) -> Result<Picked, String> {
    let (window, before, spot) = {
        let shown = super::lock(&SHOWN);
        let Some(shown) = shown.as_ref() else { return Ok(Picked::Done(Done::Ai)) };
        let Some(spot) = shown.spots.get(number as usize - 1) else {
            return Ok(Picked::Done(Done::No(format!("Die Nummer {number} gibt es nicht, nur 1 bis {}.", shown.spots.len()))));
        };
        (shown.window.clone(), shown.rect, spot.clone())
    };
    let now = overlay::rect_of(window.hwnd).ok_or("Das Fenster ist nicht mehr da.")?;
    if (now.2, now.3) != (before.2, before.3) {
        show_numbers(app)?;
        return Ok(Picked::Done(Done::No("Das Fenster ist jetzt anders groß. Hier sind neue Nummern.".into())));
    }
    hide_numbers(app);
    if for_the_ai(&window, &spot.name) {
        return Ok(Picked::Ask(format!("Klick auf „{}“", spot.name)));
    }
    if let Err(why) = control::click_now(spot.x + now.0 - before.0, spot.y + now.1 - before.1, action(hand)) {
        return Ok(Picked::Done(Done::No(why)));
    }
    let what = if spot.name.is_empty() { format!("Nummer {number}") } else { format!("„{}“", short(&spot.name)) };
    Ok(Picked::Done(did(&what, hand)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = (0, 0, 1920, 1080);

    #[test]
    fn numbers_go_from_the_top_left_to_the_bottom_right() {
        let controls = [
            ("button", "Unten", (100, 900, 80, 30)),
            ("button", "Rechts oben", (900, 12, 80, 30)),
            // Two pixels lower than its neighbour, and still on the same line.
            ("button", "Links oben", (10, 14, 80, 30)),
            ("text", "Nur Text", (300, 10, 80, 30)),
            ("list", "Liste", (0, 0, 1920, 1000)),
        ];
        let names: Vec<String> = spots(controls.into_iter(), SCREEN).into_iter().map(|spot| spot.name).collect();
        assert_eq!(names, ["Links oben", "Rechts oben", "Unten"]);
    }

    #[test]
    fn one_thing_gets_one_number_and_only_what_is_on_view() {
        let controls = [
            // A link without a name around a button with one.
            ("link", "", (100, 100, 60, 30)),
            ("button", "Teilen", (104, 102, 52, 26)),
            ("item", "Der ganze Bereich", (0, 0, 1900, 1000)),
            ("button", "Auf dem anderen Bildschirm", (2500, 100, 60, 30)),
            ("button", "Kaum zu sehen", (400, 100, 4, 4)),
        ];
        let found = spots(controls.into_iter(), SCREEN);
        assert_eq!(found.iter().map(|spot| spot.name.as_str()).collect::<Vec<_>>(), ["Teilen"]);
        assert_eq!((found[0].x, found[0].y), (130, 115));
    }

    #[test]
    fn too_many_lose_the_nameless_first() {
        let named: Vec<String> = (0..MOST).map(|i| format!("Eintrag {i}")).collect();
        let rect = |i: usize| ((i % 40) as i32 * 45, (i / 40) as i32 * 40, 30, 20);
        let controls = (0..60).map(|i| ("button", "", rect(i))).chain(named.iter().enumerate().map(|(i, name)| ("button", name.as_str(), rect(i + 60))));
        let found = spots(controls, SCREEN);
        assert_eq!(found.len(), MOST);
        assert!(found.iter().all(|spot| !spot.name.is_empty()));
    }
}
