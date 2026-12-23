//! What NOVA Live does with the PC by itself, without the AI: windows, keys, tabs, scrolling,
//! sound and light, the clock. Whatever fails here (an `Err`) goes to the AI, which finds
//! another way; only `Done::No` is the last word.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::command::{self, BrowserMove, Command, Fact, Hand, Level, Scroll, WindowMove};
use super::{capitalized, front_browser, front_main_window, front_window, grave, is_browser, labelled, lock, names, window_to_use, Done};
use crate::agent::{everyday, local, pc, spotify};
use crate::control::{self, input, overlay};
use crate::media::platform as sound;

const TERMINAL_KEYS: &[&str] = &["esc", "up", "down", "left", "right", "pageup", "pagedown", "home", "end", "ctrl+numplus", "ctrl+numminus", "ctrl+0"];

/// "Runter": the page's own scroll control, or the wheel over the window, as a hand would.
/// Neither types anything, so it works in a terminal as well.
pub fn scroll(how: Scroll) -> Result<Done, String> {
    let (page, did) = match how {
        Scroll::Down => (pc::PageScroll::By(90), "Runter"),
        Scroll::Up => (pc::PageScroll::By(-90), "Hoch"),
        Scroll::BitDown => (pc::PageScroll::By(30), "Ein Stück runter"),
        Scroll::BitUp => (pc::PageScroll::By(-30), "Ein Stück hoch"),
        Scroll::FarDown => (pc::PageScroll::By(300), "Weit runter"),
        Scroll::FarUp => (pc::PageScroll::By(-300), "Weit hoch"),
        Scroll::Bottom => (pc::PageScroll::Bottom, "Ganz unten"),
        Scroll::Top => (pc::PageScroll::Top, "Ganz oben"),
    };
    let Some(window) = pc::own_in_front().or_else(front_window).or_else(window_to_use) else { return Ok(Done::No("Es ist kein Fenster da, das ich scrollen kann.".into())) };
    if is_browser(&window) && pc::scroll_page(&window, page).is_ok() {
        return Ok(Done::Did(did.into()));
    }
    let (x, y, height) = over(&window).ok_or("Das Fenster ist nicht zu sehen.")?;
    let turns = notches(page, height, pc::scaling_of(window.hwnd));
    if matches!(page, pc::PageScroll::Top | pc::PageScroll::Bottom) {
        to_the_end(&window, x, y, turns)?;
    } else {
        control::wheel_now(x, y, turns)?;
    }
    Ok(Done::Did(did.into()))
}

/// A long chat or document has more than one go of the wheel: it turns until nothing moves
/// anymore. Whoever moves the mouse meanwhile has seen enough.
fn to_the_end(window: &pc::Target, x: i32, y: i32, turns: i32) -> Result<(), String> {
    const GOES: usize = 6;
    let look = || overlay::rect_of(window.hwnd).and_then(|(left, top, width, height)| crate::capture::small(left, top, width, height, 240, 135).ok());
    let mut before = look();
    for _ in 0..GOES {
        let pointer = input::cursor();
        control::wheel_now(x, y, turns)?;
        // Many programs glide on for a moment.
        std::thread::sleep(Duration::from_millis(200));
        let taken = input::cursor().zip(pointer).is_some_and(|(now, then)| (now.0 - then.0).abs() + (now.1 - then.1).abs() > 12);
        let now = look();
        if taken || input::stopped() || now.as_ref().zip(before.as_ref()).is_none_or(|(now, before)| same_picture(now, before)) {
            break;
        }
        before = now;
    }
    Ok(())
}

/// Whether two small pictures (RGBA) show the same, but for a cursor that blinks or the like.
fn same_picture(one: &[u8], other: &[u8]) -> bool {
    let differ = one.chunks_exact(4).zip(other.chunks_exact(4)).filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > 10)).count();
    one.len() == other.len() && differ * 100 < 3 * (one.len() / 4).max(1)
}

/// Turns of the wheel for that part of a window so high: about a hundred pixels each, and larger
/// ones where the display shows everything larger (`scaling`).
fn notches(page: pc::PageScroll, height: i32, scaling: f64) -> i32 {
    match page {
        pc::PageScroll::By(part) => {
            let turns = (f64::from(height) * f64::from(part.abs()) / 100.0 / (100.0 * scaling)).round().clamp(2.0, 40.0) as i32;
            if part > 0 { -turns } else { turns }
        }
        pc::PageScroll::Bottom => -50,
        pc::PageScroll::Top => 50,
        pc::PageScroll::Ask => 0,
    }
}

/// Where the wheel belongs: wherever the pointer already is in that window (the chat, not the
/// list beside it), or else its middle. And how high the window is.
fn over(window: &pc::Target) -> Option<(i32, i32, i32)> {
    let (x, y, width, height) = overlay::rect_of(window.hwnd)?;
    if let Some((px, py)) = input::cursor() {
        if input::window_at(px, py).is_some_and(|(at, _)| at == window.hwnd) {
            return Some((px, py, height));
        }
    }
    Some((x + width / 2, y + height / 2, height))
}

pub fn browser(step: BrowserMove) -> Result<Done, String> {
    let Some(target) = with_tabs(step) else { return Ok(Done::Ai) };
    let did = match step {
        BrowserMove::NewTab => "Neuer Tab",
        BrowserMove::NextTab => "Nächster Tab",
        BrowserMove::PreviousTab => "Voriger Tab",
        BrowserMove::CloseTab => "Tab geschlossen",
        BrowserMove::ReopenTab => "Tab wieder da",
        BrowserMove::Back => "Zurück",
        BrowserMove::Forward => "Vor",
        BrowserMove::Reload => "Neu geladen",
    };
    pc::send_input(&target, &[pc::parse_combo(step_keys(&target.label, step))?], 1, None)?;
    Ok(Done::Did(did.into()))
}

fn is_app(label: &str, apps: &[&str]) -> bool {
    apps.iter().any(|app| label.ends_with(&format!("({app})")))
}

/// Editors with tabs that have the browsers' keys.
const EDITORS: &[&str] = &["code", "code - insiders", "vscodium", "cursor", "windsurf", "notepad++", "sublime_text"];

/// The keys for a step. Page Up and Page Down go along the tabs as they stand; Ctrl+Tab goes to
/// the one used before in Opera and Vivaldi (in Firefox if it is set so), and a second
/// "Nächster Tab" would only come back.
fn step_keys(label: &str, step: BrowserMove) -> &'static str {
    let by_tab_key = is_app(label, &["explorer", "notepad", "arc"]);
    match step {
        BrowserMove::NewTab => "ctrl+t",
        BrowserMove::NextTab if by_tab_key => "ctrl+tab",
        BrowserMove::NextTab => "ctrl+pagedown",
        BrowserMove::PreviousTab if by_tab_key => "ctrl+shift+tab",
        BrowserMove::PreviousTab => "ctrl+pageup",
        BrowserMove::CloseTab => "ctrl+w",
        BrowserMove::ReopenTab => "ctrl+shift+t",
        BrowserMove::Back => "alt+left",
        BrowserMove::Forward => "alt+right",
        BrowserMove::Reload => "f5",
    }
}

/// Whose step it is while a program that is no browser is in front.
#[derive(Debug, PartialEq)]
enum Whose {
    Its,
    Browsers,
    /// It has keys of its own for that, or something else is meant.
    Unclear,
}

/// "Tab zu" in File Explorer is about its tab, not about one in a browser that lies behind it.
/// `tabs`: that window has some (`pc::has_tabs`).
fn whose(label: &str, tabs: bool, step: BrowserMove) -> Whose {
    use BrowserMove::*;
    let its = match step {
        // Explorer, Spotify and Windows' settings go back and forward with the same keys.
        Back | Forward => is_app(label, &["explorer", "spotify", "systemsettings"]),
        Reload => is_app(label, &["explorer"]),
        NewTab => tabs && is_app(label, &["explorer"]),
        NextTab | PreviousTab | CloseTab => tabs && is_app(label, &["explorer", "notepad"]) || is_app(label, EDITORS),
        ReopenTab => false,
    };
    match step {
        _ if its => Whose::Its,
        CloseTab if pc::is_terminal(label) => Whose::Unclear,
        // "Vorherige Seite" with Word or a PDF in front is no page in a browser behind it: that one
        // would come to the front, and what was typed into its form could be gone.
        Back | Forward => Whose::Unclear,
        _ => Whose::Browsers,
    }
}

/// The window a step is for.
fn with_tabs(step: BrowserMove) -> Option<pc::Target> {
    match front_window().filter(|front| !is_browser(front)) {
        Some(front) => match whose(&front.label, pc::has_tabs(front.hwnd), step) {
            Whose::Its => Some(front),
            Whose::Browsers => any_browser(),
            Whose::Unclear => None,
        },
        None => any_browser(),
    }
}

/// The browser in front, or the one nearest to it: "Neuer Tab" with Discord in front means it.
fn any_browser() -> Option<pc::Target> {
    front_browser().or_else(|| pc::browser_window(&pc::windows()).ok())
}

pub fn tabs(by: i32) -> Result<Done, String> {
    let step = if by < 0 { BrowserMove::PreviousTab } else { BrowserMove::NextTab };
    let Some(target) = with_tabs(step) else { return Ok(Done::Ai) };
    pc::send_input(&target, &[pc::parse_combo(step_keys(&target.label, step))?], by.unsigned_abs().min(40), None)?;
    Ok(Done::Did(format!("{} Tabs {}", by.unsigned_abs(), if by < 0 { "zurück" } else { "weiter" })))
}

/// The browsers (and File Explorer) know Ctrl+1 to Ctrl+8; from there on it is counted.
pub fn tab(number: u32) -> Result<Done, String> {
    let explorer = front_window().filter(|front| pc::is_explorer(&front.label) && pc::has_tabs(front.hwnd));
    let Some(target) = explorer.or_else(any_browser) else { return Ok(Done::Ai) };
    pc::send_input(&target, &[pc::parse_combo(&format!("ctrl+{}", number.clamp(1, 8)))?], 1, None)?;
    if number > 8 {
        pc::send_input(&target, &[pc::parse_combo(step_keys(&target.label, BrowserMove::NextTab))?], number - 8, None)?;
    }
    Ok(Done::Did(format!("Tab {number}")))
}

/// Players Windows' media controls know nothing of. Space starts and stops them.
const QUIET_PLAYERS: &[&str] = &["vlc", "mpv", "mpc-hc64", "mpc-hc", "mpc-be64"];

pub fn media(action: &str) -> Result<Done, String> {
    let did = match action {
        "volume_up" => return volume(Level::By(10)),
        "volume_down" => return volume(Level::By(-10)),
        "mute" => {
            sound::set_volume(None, Some(true))?;
            "Ton aus"
        }
        "unmute" => {
            // At nothing there would still be nothing to hear.
            let silent = sound::volume()?.level < 0.01;
            sound::set_volume(silent.then_some(0.2), Some(false))?;
            "Ton an"
        }
        "play" if spotify::in_front() => spotify::go_on()?,
        "play" | "pause" => {
            let plays = sound::playing()?;
            if !plays {
                if let Some(player) = front_main_window().filter(|front| is_app(&front.label, QUIET_PLAYERS)) {
                    pc::send_input(&player, &[pc::parse_combo("space")?], 1, None)?;
                    return Ok(Done::Did(if action == "play" { "Weiter" } else { "Pause" }.into()));
                }
            }
            match (action, plays) {
                ("pause", false) => "Es läuft gerade nichts.",
                ("play", true) => "Läuft schon",
                _ => {
                    sound::control_heard(action)?;
                    if action == "play" { "Weiter" } else { "Pause" }
                }
            }
        }
        _ => {
            sound::control_heard(action)?;
            if action == "next" { "Nächster Titel" } else { "Voriger Titel" }
        }
    };
    Ok(Done::Did(did.into()))
}

/// `now` percent, changed as asked.
fn changed(level: Level, now: u32) -> u32 {
    match level {
        Level::To(to) => to.min(100),
        Level::By(by) => (now as i32 + by).clamp(0, 100) as u32,
    }
}

pub fn volume(level: Level) -> Result<Done, String> {
    // Without anything that plays sound the AI couldn't either.
    let now = match sound::volume() {
        Ok(now) => now,
        Err(problem) => return Ok(Done::No(problem)),
    };
    let to = changed(level, (now.level * 100.0).round() as u32);
    // "Leiser" while it is off: it stays off.
    let stays_off = now.muted && matches!(level, Level::By(by) if by < 0);
    sound::set_volume(Some(to as f32 / 100.0), (!stays_off).then_some(false))?;
    Ok(Done::Did(format!("Lautstärke {to} %{}", if stays_off { ", Ton aus" } else { "" })))
}

pub fn brightness(level: Level) -> Result<Done, String> {
    match crate::dock::extras::change_brightness(&|now| changed(level, now)) {
        Ok(to) => Ok(Done::Did(format!("Helligkeit {to} %"))),
        // The AI has no other way to it either.
        Err(problem) => Ok(Done::No(problem)),
    }
}

/// An open window by the name it goes by, also one that only sounds like it ("Diskort").
fn open_window(name: &str) -> Option<pc::Target> {
    window_meant(&pc::windows(), name)
}

fn window_meant(windows: &[pc::WindowInfo], name: &str) -> Option<pc::Target> {
    if matches!(name, "browser" | "webbrowser" | "internet" | "internetbrowser") {
        return pc::browser_window(windows).ok();
    }
    // As it is called, which its program or title need not say: "Taschenrechner", "VS Code".
    if let Some((window, _)) = super::window_called(windows, name) {
        return Some(labelled(window));
    }
    // Steam without a window, and a browser with "ELDEN RING bei Steam": that isn't Steam.
    let only_about_it = |window: &pc::Target| is_browser(window) && command::is_program(name);
    pc::pick_window(windows, name).ok().filter(|window| !only_about_it(window)).or_else(|| {
        let program = names::closest(name, windows.iter().map(|w| w.process.as_str()))?.to_string();
        windows.iter().find(|w| w.process == program).map(labelled)
    })
}

/// Whether "Wechsel zu …" finds a window by that name.
pub fn is_open(name: &str) -> bool {
    open_window(name).is_some()
}

/// Whether a program by that name has a window.
pub fn runs(name: &str) -> bool {
    let program = pc::stem(name);
    pc::windows().iter().any(|w| w.process.contains(&program))
}

/// "Wechsel zu Discord": none if it isn't open.
pub fn switch_to(name: &str) -> Result<Option<Done>, String> {
    let Some(window) = open_window(name) else { return Ok(None) };
    pc::window_action(&window, pc::WindowVerb::Focus)?;
    Ok(Some(Done::Did(format!("{} ist vorn", capitalized(name)))))
}

/// The window NOVA minimized last, for "Fenster wiederherstellen" right after.
static MINIMIZED: Mutex<Option<(pc::Target, Instant)>> = Mutex::new(None);

/// How a window stands among the others, for "letztes Fenster".
#[derive(Clone, Copy, Default)]
struct Stands {
    in_front: bool,
    minimized: bool,
    /// Lies above everything and isn't a program's window (a graphics driver's overlay).
    overlay: bool,
    /// Always on top: a small video in the corner.
    floats: bool,
}

/// The window that was in front before, the topmost first: rather a usual one than a floating
/// one, and a minimized one if there is no other.
fn one_before(windows: &[Stands]) -> Option<usize> {
    let find = |fits: &dyn Fn(&Stands) -> bool| windows.iter().position(|w| !w.in_front && !w.overlay && fits(w));
    find(&|w| !w.minimized && !w.floats).or_else(|| find(&|w| !w.minimized)).or_else(|| find(&|_| true))
}

pub fn window<R: Runtime>(app: &AppHandle<R>, name: &str, how: WindowMove) -> Result<Done, String> {
    use pc::WindowVerb;
    if how == WindowMove::Desktop {
        show_desktop()?;
        return Ok(Done::Did("Desktop".into()));
    }
    if how == WindowMove::Previous {
        let all = pc::windows();
        // A dialog and the window it belongs to are one.
        let front = all.iter().find(|w| w.foreground).map(|w| pc::main_window(w.hwnd));
        let stand: Vec<Stands> = all
            .iter()
            .map(|w| {
                let (comes_up, floats) = pc::comes_up(w.hwnd);
                Stands { in_front: Some(pc::main_window(w.hwnd)) == front, minimized: w.minimized, overlay: !comes_up, floats }
            })
            .collect();
        let Some(before) = one_before(&stand).map(|i| labelled(&all[i])) else {
            return Ok(Done::No("Es ist kein anderes Fenster offen.".into()));
        };
        pc::window_action(&before, WindowVerb::Focus)?;
        return Ok(Done::Did("Anderes Fenster".into()));
    }
    if how == WindowMove::Restore && name.is_empty() {
        let last = lock(&MINIMIZED).take().filter(|(window, at)| at.elapsed() < Duration::from_secs(120) && overlay::rect_of(window.hwnd).is_none());
        if last.is_some_and(|(window, _)| pc::window_action(&window, WindowVerb::Focus).is_ok()) {
            return Ok(Done::Did("Fenster wieder da".into()));
        }
    }
    let window = if name.is_empty() { pc::own_in_front().or_else(window_to_use) } else { open_window(name) };
    let Some(window) = window else {
        return Ok(if name.is_empty() { Done::No("Es ist kein Fenster offen.".into()) } else { Done::Ai });
    };
    let what = if name.is_empty() { "Fenster".to_string() } else { capitalized(name) };
    // "Pack Spotify nach links" while it lies behind the browser: nobody would see it move.
    if !name.is_empty() && how != WindowMove::Minimize {
        let minimized = overlay::rect_of(window.hwnd).is_none();
        let shown = pc::window_action(&window, WindowVerb::Focus);
        // A minimized one comes back as large as it was: that is what was asked for.
        if how == WindowMove::Restore && minimized {
            return shown.map(|()| Done::Did(format!("{what} wieder da")));
        }
    }
    // What a window doesn't let NOVA do, it doesn't let the AI either.
    let plain = |verb| pc::window_action(&window, verb);
    let did = match how {
        WindowMove::Minimize => {
            if let Err(problem) = plain(WindowVerb::Minimize) {
                return Ok(Done::No(problem));
            }
            *lock(&MINIMIZED) = Some((window, Instant::now()));
            "minimiert"
        }
        WindowMove::Maximize => {
            if let Err(problem) = plain(WindowVerb::Maximize) {
                return Ok(Done::No(problem));
            }
            "maximiert"
        }
        WindowMove::Restore => {
            if let Err(problem) = plain(WindowVerb::Restore) {
                return Ok(Done::No(problem));
            }
            "wieder normal groß"
        }
        WindowMove::FullScreen => {
            full_screen(&window)?;
            return Ok(Done::Did("Vollbild".into()));
        }
        WindowMove::NoFullScreen => return leave_full_screen(&window),
        WindowMove::LeftHalf | WindowMove::RightHalf => {
            let right = how == WindowMove::RightHalf;
            let (x, y, width, height) = pc::half_of_screen(&window, right).ok_or("Das Fenster ließ sich nicht verschieben.")?;
            pc::window_action(&window, WindowVerb::Place { x, y, width, height })?;
            if right { "rechts" } else { "links" }
        }
        WindowMove::OtherScreen => {
            let screens = crate::capture::display_rects_main_first(app);
            if screens.len() < 2 {
                return Ok(Done::No("Es ist nur ein Bildschirm angeschlossen.".into()));
            }
            let (x, y, width, height) = next_screen(&screens, overlay::rect_of(window.hwnd));
            pc::window_action(&window, WindowVerb::MoveTo { x, y, width, height })?;
            "auf dem anderen Bildschirm"
        }
        WindowMove::Previous | WindowMove::Desktop => return Ok(Done::Ai),
    };
    Ok(Done::Did(format!("{what} {did}")))
}

type Rect = (i32, i32, i32, i32);

/// The screen after the one the window's middle is on.
fn next_screen(screens: &[Rect], window: Option<Rect>) -> Rect {
    let now = window.and_then(|(x, y, width, height)| {
        let (cx, cy) = (x + width / 2, y + height / 2);
        screens.iter().position(|s| cx >= s.0 && cy >= s.1 && cx < s.0 + s.2 && cy < s.1 + s.3)
    });
    screens[now.map_or(1, |at| at + 1) % screens.len()]
}

/// Players that go full screen with F, and come back with Esc.
const BY_LETTER: &[&str] = &["vlc", "mpv"];
/// Windows' own programs for pictures and videos.
const VIEWERS: &[&str] = &["microsoft.media.player", "video.ui", "photos", "microsoft.photos"];

/// A video goes full screen by its player's own key, a browser by F11; an app without either is
/// made as large as it gets.
fn full_screen(window: &pc::Target) -> Result<(), String> {
    const PLAYERS: &[&str] = &["YouTube", "Netflix", "Twitch", "Disney+", "Prime Video"];
    let press = |keys: &str| pc::send_input(window, &[pc::parse_combo(keys)?], 1, None).map(|_| ());
    if is_app(&window.label, BY_LETTER) {
        return press("f");
    }
    if is_browser(window) {
        // Only with the page under the keyboard: in a text field it would be an "f".
        if PLAYERS.iter().any(|site| window.label.contains(site)) && pc::focused(Duration::from_millis(500)).is_some_and(|f| !f.writes && !f.secret) {
            let full = pc::fills_display(window.hwnd);
            press("f")?;
            // The site without a video on it ("YouTube – Startseite") has nothing to enlarge.
            if full || turned(window, !full, Duration::from_millis(1500)) {
                return Ok(());
            }
        }
        return press("f11");
    }
    if pc::is_explorer(&window.label) {
        return press("f11");
    }
    if is_app(&window.label, &["powerpnt"]) {
        return press("f5");
    }
    if is_app(&window.label, VIEWERS) {
        let full = pc::fills_display(window.hwnd);
        press("f11")?;
        if turned(window, !full, Duration::from_millis(900)) {
            return Ok(());
        }
    }
    pc::window_action(window, pc::WindowVerb::Maximize)
}

/// Waits until the window fills its display (or doesn't anymore).
fn turned(window: &pc::Target, full: bool, patience: Duration) -> bool {
    let asked = Instant::now();
    while pc::fills_display(window.hwnd) != full {
        if asked.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// "Vollbild aus": Esc ends a video's or a presentation's, F11 the browser's own.
fn leave_full_screen(window: &pc::Target) -> Result<Done, String> {
    if !pc::fills_display(window.hwnd) {
        if is_browser(window) {
            return Ok(Done::Did("Ist kein Vollbild".into()));
        }
        // "Vollbild" made it as large as it gets.
        pc::window_action(window, pc::WindowVerb::Restore)?;
        return Ok(Done::Did("Fenster wieder normal groß".into()));
    }
    let explorer = pc::is_explorer(&window.label);
    let by_f11 = is_browser(window) || explorer || is_app(&window.label, VIEWERS);
    if !by_f11 && !is_app(&window.label, BY_LETTER) && !is_app(&window.label, &["powerpnt"]) {
        return Ok(Done::Ai);
    }
    let press = |keys: &str| pc::send_input(window, &[pc::parse_combo(keys)?], 1, None).map(|_| ());
    if !explorer {
        press("esc")?;
    }
    if by_f11 && (explorer || !turned(window, false, Duration::from_millis(1000))) {
        press("f11")?;
    }
    Ok(Done::Did("Vollbild aus".into()))
}

fn show_desktop() -> Result<(), String> {
    #[cfg(windows)]
    // On a thread of its own: Windows' shell needs another kind of COM than NOVA Live's.
    return std::thread::spawn(crate::dock::toggle_desktop).join().map_err(|_| "Der Desktop ließ sich nicht zeigen.".to_string())?;
    #[cfg(not(windows))]
    Err("Das geht nur unter Windows.".into())
}

/// "Enter", "Kopieren", "Drück Strg S": into the window in front, never by itself where Enter
/// runs a command.
pub fn press(keys: &str, did: &str) -> Result<Done, String> {
    let Some(front) = front_window() else { return Ok(Done::Ai) };
    if let Some(no) = hands_off(&front) {
        return Ok(no);
    }
    if !goes_there(keys, pc::runs_what_is_typed(&front), pc::is_dialog(front.hwnd)) || sends_or_deletes(&front.label, keys) || (keys != "esc" && grave(&front)) {
        return Ok(Done::Ai);
    }
    // After "Drück Tab" the keyboard is on a button, and Enter or the space bar is the click on it.
    // On a file in Explorer it is the double click.
    let starts = |name: &str| keys == "enter" && pc::opens_files(&front.label) && super::clicks::starts_a_program(&front.label, name, Hand::Double);
    if matches!(keys, "enter" | "space") && pc::focused(Duration::from_millis(300)).is_some_and(|on| on.pressed && super::clicks::for_the_ai(&front, &on.name, Hand::Left) || starts(&on.name)) {
        return Ok(Done::Ai);
    }
    // "Tippe …", "Drück Enter": in Explorer's address bar that is a command in two sentences.
    if keys == "enter" && super::writing::enter_runs_it(&front) {
        return Ok(Done::Ai);
    }
    match zoom(&front.label, keys, did) {
        Zoom::Keys(keys) => {
            pc::send_input(&front, &[pc::parse_combo(keys)?], 1, None)?;
        }
        Zoom::Wheel(turns) => ctrl_wheel(&front, turns)?,
        Zoom::Unclear => return Ok(Done::Ai),
    }
    // Something that never had a name: the program asks for one, nothing is saved yet.
    if keys == "ctrl+s" && asks(&front) {
        return Ok(Done::Did("Wie soll es heißen? Sag „Schreib“ und den Namen, dann „Drück Enter“.".into()));
    }
    Ok(Done::Did(did.into()))
}

/// Whether Live presses that by itself where what is typed `runs`, or in a `dialog`. Letters and the
/// space bar are buttons there ("n": Nicht speichern), and what is meant for the window behind it
/// (Strg+S) is lost. Enter is said to it on purpose, once `grave` has looked at what it asks.
fn goes_there(keys: &str, runs: bool, dialog: bool) -> bool {
    TERMINAL_KEYS.contains(&keys) || (!runs && (!dialog || matches!(keys, "enter" | "tab" | "shift+tab")))
}

/// Keys that send what is written there or delete: as little for Live alone as the words for it, and
/// "Strg T" is soon heard as "Strg D". (Enter is how the user sends something with their own word.)
fn sends_or_deletes(label: &str, keys: &str) -> bool {
    match keys {
        "ctrl+enter" | "alt+s" => pc::talks_to_others(label),
        "ctrl+d" => pc::is_explorer(label) || ["(outlook)", "(olk)", "(hxoutlook)"].iter().any(|app| label.ends_with(app)),
        _ => false,
    }
}

/// The title says that this was never saved ("Unbenannt - Paint", "Dokument1 - Word").
fn has_no_name(label: &str) -> bool {
    let title = label.to_lowercase();
    let title = title.trim_start_matches(['*', ' ']);
    let counted = ["dokument", "document", "mappe", "book", "präsentation", "presentation", "neu ", "new "];
    ["unbenannt", "untitled", "ohne titel"].iter().any(|none| title.contains(none)) || counted.iter().any(|name| title.strip_prefix(name).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

/// How long a program gets to ask for a name. The first dialog takes it a second or more, so it
/// gets that time where one has to come, or does as a rule: a browser saves the page that way.
fn time_to_ask(window: &pc::Target) -> Duration {
    Duration::from_millis(match window {
        window if has_no_name(&window.label) => 3000,
        window if is_browser(window) => 2000,
        _ => 500,
    })
}

/// Whether the program puts a dialog in front of its window.
fn asks(window: &pc::Target) -> bool {
    let patience = time_to_ask(window);
    let pressed = Instant::now();
    while pressed.elapsed() < patience {
        if front_window().is_some_and(|front| front.hwnd != window.hwnd && pc::is_dialog(front.hwnd)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

/// How a program is told to press these keys, or to zoom.
#[derive(Debug, PartialEq)]
enum Zoom<'a> {
    Keys(&'a str),
    /// So many turns of the wheel with Ctrl held.
    Wheel(i32),
    /// The AI finds the way.
    Unclear,
}

/// "Größer" and "Zoom rein" are Ctrl and plus in browsers and most programs. In Paint those make
/// the brush thicker, in Explorer the columns wider, and in Office they do nothing; Ctrl+0 hides
/// a column in Excel and moves the paragraph in Word.
fn zoom<'a>(label: &str, keys: &'a str, did: &str) -> Zoom<'a> {
    let turns = match keys {
        "ctrl+numplus" => 1,
        "ctrl+numminus" => -1,
        // "Drück Strg 0" is just that.
        "ctrl+0" if did == "Normale Größe" => 0,
        _ => return Zoom::Keys(keys),
    };
    let paint = is_app(label, &["mspaint"]);
    match turns {
        0 if paint || is_app(label, WHEEL_ZOOMS) => Zoom::Unclear,
        1 if paint => Zoom::Keys("ctrl+pageup"),
        -1 if paint => Zoom::Keys("ctrl+pagedown"),
        // One turn is ten percent in Office.
        turns if turns != 0 && is_app(label, WHEEL_ZOOMS) => Zoom::Wheel(if pc::is_explorer(label) { turns } else { turns * 2 }),
        _ => Zoom::Keys(keys),
    }
}

const WHEEL_ZOOMS: &[&str] = &["winword", "excel", "powerpnt", "onenote", "outlook", "soffice.bin", "explorer"];

fn ctrl_wheel(window: &pc::Target, turns: i32) -> Result<(), String> {
    const CTRL: input::Key = input::Key { scan: 0x1D, extended: false };
    // Not where the pointer is: over Office's ribbon the wheel goes through its tabs.
    let (x, y, width, height) = overlay::rect_of(window.hwnd).ok_or("Das Fenster ist nicht zu sehen.")?;
    let (x, y) = (x + width / 2, y + height / 2);
    // As in `wheel_now`: what was stopped before is over.
    input::reset();
    input::key(CTRL, true)?;
    std::thread::sleep(Duration::from_millis(30));
    let done = control::wheel_now(x, y, turns);
    std::thread::sleep(Duration::from_millis(30));
    let released = input::key(CTRL, false);
    done.and(released)
}

/// Where NOVA doesn't press or type anything, whoever asks.
pub fn hands_off(window: &pc::Target) -> Option<Done> {
    if pc::is_guarded_game(&window.label) {
        return Some(Done::No("In diesem Spiel drücke ich nichts: Sein Schutz gegen Schummeln könnte dein Konto sperren.".into()));
    }
    (!pc::accepts_input(&window.label)).then(|| Done::No("Hier drücke ich nichts: Das würde Windows selbst verändern.".into()))
}

pub fn tell(fact: Fact) -> Done {
    let (year, month, day, weekday, hour, minute) = now();
    Done::Did(match fact {
        Fact::Time => local::clock(local::Lang::De, hour, minute),
        Fact::Date => local::today(local::Lang::De, weekday, day, month, year),
    })
}

/// Year, month, day, weekday (Sunday is 0), hour and minute as the PC's clock shows them.
fn now() -> (u16, u16, u16, u16, u16, u16) {
    #[cfg(windows)]
    {
        // SAFETY: takes nothing and returns a filled struct.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        (t.wYear, t.wMonth, t.wDay, t.wDayOfWeek, t.wHour, t.wMinute)
    }
    #[cfg(not(windows))]
    (2026, 1, 1, 4, 0, 0)
}

pub fn timer<R: Runtime>(app: &AppHandle<R>, seconds: Option<u64>) -> Result<Done, String> {
    let Some(seconds) = seconds else {
        return Ok(Done::Did(if everyday::cancel_timers(None) > 0 { "Timer aus".into() } else { "Es läuft kein Timer.".into() }));
    };
    match everyday::start_timer(app, seconds.clamp(1, everyday::LONGEST_TIMER), "", false) {
        Ok(_) => Ok(Done::Did(format!("Timer: {}", everyday::duration_words(seconds)))),
        Err(problem) => Ok(Done::No(problem)),
    }
}

/// The screen the user works on, saved where Windows saves its own.
pub fn screenshot<R: Runtime>(app: &AppHandle<R>) -> Result<Done, String> {
    let folder = crate::dock::extras::screenshots_folder().ok_or("Der Ordner für Screenshots ist nicht zu finden.")?;
    let target = crate::capture::current_target(app);
    let picture = crate::capture::pixels_for_person(app, &target, &[overlay::GUIDE_LABEL, crate::island::ISLAND_LABEL])?;
    let png = crate::shell::encode_png(picture.width, picture.height, &picture.rgba)?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("Der Ordner für Screenshots fehlt: {e}"))?;
    let (year, month, day, _, hour, minute) = now();
    let name = |extra: String| folder.join(format!("Screenshot {year}-{month:02}-{day:02} {hour:02}{minute:02}{extra}.png"));
    let path = (0..200).map(|n| name(if n == 0 { String::new() } else { format!(" ({n})") })).find(|path| !path.exists()).ok_or("Der Screenshot ließ sich nicht speichern.")?;
    std::fs::write(&path, png).map_err(|e| format!("Der Screenshot ließ sich nicht speichern: {e}"))?;
    Ok(Done::Did("Screenshot gespeichert".into()))
}

/// "Stopp" while NOVA does nothing: the music or the video, if any plays. Said right after NOVA
/// was done, it was for NOVA.
pub fn halt(said: &str, since_work: Option<Duration>) -> Done {
    let for_nova = since_work.is_some_and(|since| since < Duration::from_secs(4));
    if !for_nova && command::stops_sound(said) && sound::playing().unwrap_or(false) && sound::control_heard("pause").is_ok() {
        return Done::Did("Pause".into());
    }
    if for_nova { Done::Did("Ist schon fertig.".into()) } else { Done::Did("Gerade läuft nichts. „Live beenden“ macht mich aus.".into()) }
}

/// The last thing done, for "nochmal" and "weiter".
pub enum Last {
    Command(Command, Instant),
    /// A request to the AI, or for a song or a video.
    Asked(String),
}

/// What "nochmal" (`or` is none) or "mehr" and "weiter" stand for after what was done last.
pub fn again(last: Option<&Last>, or: Option<Command>) -> Option<Command> {
    let Some(or) = or else {
        return match last {
            Some(Last::Command(command, _)) => Some(command.clone()),
            _ => None,
        };
    };
    match last {
        // "Pause" … "Weiter": the same song, and not the next one. Browsers say a little late that
        // nothing plays; `rather_on` knows it later.
        Some(Last::Command(Command::Media("pause"), at)) if or == Command::Media("next") && at.elapsed() < Duration::from_secs(10) => Some(Command::Media("play")),
        Some(Last::Command(command, at)) if at.elapsed() < Duration::from_secs(90) && goes_on(command) => Some(command.clone()),
        _ => Some(or),
    }
}

/// "Weiter" while a song or a video stands still, stopped by hand: on with it, and not the next one.
/// `music`: whether something plays, if that can be told.
pub fn rather_on(or: Command, last: Option<&Last>, music: impl FnOnce() -> Option<bool>) -> Command {
    if or != Command::Media("next") {
        return or;
    }
    let paused = music().map_or(matches!(last, Some(Last::Command(Command::Media("pause"), _))), |plays| !plays);
    if paused { Command::Media("play") } else { or }
}

/// Whether anything plays. Nobody knows of a player that Windows' media controls don't.
pub fn music() -> Option<bool> {
    let plays = sound::playing().ok()?;
    (plays || !front_window().is_some_and(|front| is_app(&front.label, QUIET_PLAYERS))).then_some(plays)
}

/// "Größer" … "Normale Größe": of the page again, and not of its window.
pub fn ends_zoom(said: &str, last: Option<&Last>) -> bool {
    command::normalize(said) == "normale größe" && matches!(last, Some(Last::Command(Command::Press { keys, .. }, at)) if at.elapsed() < Duration::from_secs(300) && keys.starts_with("ctrl+num"))
}

/// A command one says "mehr" or "weiter" after.
fn goes_on(command: &Command) -> bool {
    match command {
        Command::Scroll(how) => !matches!(how, Scroll::Top | Scroll::Bottom),
        Command::Media(action) => matches!(*action, "volume_up" | "volume_down" | "next" | "previous"),
        Command::Volume(Level::By(_)) | Command::Brightness(Level::By(_)) | Command::Tabs(_) => true,
        Command::Browser(step) => matches!(step, BrowserMove::NextTab | BrowserMove::PreviousTab | BrowserMove::Back | BrowserMove::Forward),
        Command::Press { keys, .. } => matches!(keys.as_str(), "ctrl+numplus" | "ctrl+numminus" | "pagedown" | "right" | "left" | "up" | "down" | "ctrl+z" | "ctrl+y"),
        _ => false,
    }
}

/// Worth doing a second time; "Stopp", the clock and the like aren't.
pub fn repeats(command: &Command) -> bool {
    !matches!(command, Command::Stop | Command::Halt | Command::Again(_) | Command::Tell(_) | Command::Dictation | Command::Numbers(_) | Command::Close(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_found_by_the_name_it_goes_by() {
        let window = |hwnd: isize, title: &str, process: &str| pc::WindowInfo { hwnd, title: title.into(), process: process.into(), pid: 1, app_pid: 1, hung: false, minimized: false, foreground: false };
        let windows = [
            window(1, "ELDEN RING bei Steam - Google Chrome", "chrome"), window(2, "Schnitt – Video-Editor", "videoeditor"), window(3, "Notizen.txt – Editor", "notepad"), window(4, "Rechner", "calculatorapp"), window(5, "main.rs - NOVA - Visual Studio Code", "code"), window(6, "Minecraft 1.21.4", "javaw"), window(7, "Minecraft Launcher", "minecraftlauncher"),
            window(8, "(3) WhatsApp – Mozilla Firefox", "firefox"), window(9, "Lebenslauf.docx - Word", "winword"), window(10, "Freunde - Discord", "discord"),
        ];
        for (name, meant) in [
            ("editor", Some(3)), ("taschenrechner", Some(4)), ("vs code", Some(5)), ("minecraft", Some(6)), ("whatsapp", Some(8)), ("lebenslauf", Some(9)), ("browser", Some(1)), ("elden ring", Some(1)), ("diskort", Some(10)),
            // Closed to the corner of the taskbar, and the browser shows a page about it.
            ("steam", None), ("spotify", None),
        ] {
            assert_eq!(window_meant(&windows, name).map(|window| window.hwnd), meant, "{name}");
        }
    }

    #[test]
    fn more_goes_on_with_what_was_done_last() {
        let last = |command| Last::Command(command, Instant::now());
        let down = Command::Scroll(Scroll::Down);
        assert_eq!(again(Some(&last(Command::Media("volume_up"))), Some(down.clone())), Some(Command::Media("volume_up")), "lauter … noch mehr");
        assert_eq!(again(Some(&last(Command::Open("paint".into()))), Some(down.clone())), Some(down.clone()), "nothing one can do more of");
        assert_eq!(again(None, Some(down.clone())), Some(down.clone()));
        assert_eq!(again(Some(&last(Command::Open("paint".into()))), None), Some(Command::Open("paint".into())), "nochmal is whatever it was");
        assert_eq!(again(None, None), None);
        let next = Command::Media("next");
        assert_eq!(again(Some(&last(Command::Media("pause"))), Some(next.clone())), Some(Command::Media("play")), "pause … weiter");
        assert_eq!(again(Some(&last(Command::Media("play"))), Some(next.clone())), Some(next.clone()));
        assert_eq!(rather_on(next.clone(), None, || Some(false)), Command::Media("play"), "paused with the space bar … weiter");
        assert_eq!(rather_on(next.clone(), None, || Some(true)), next);
        let paused = Last::Command(Command::Media("pause"), Instant::now().checked_sub(Duration::from_secs(60)).unwrap());
        assert_eq!(again(Some(&paused), Some(rather_on(next.clone(), Some(&paused), || Some(true)))), Some(next.clone()), "it plays again since, by hand");
        assert_eq!(again(Some(&paused), Some(rather_on(next.clone(), Some(&paused), || None))), Some(Command::Media("play")), "a player Windows knows nothing of");
        assert_eq!(again(Some(&last(next.clone())), Some(rather_on(next.clone(), None, || Some(false)))), Some(next.clone()), "nächstes Lied … weiter");
        assert_eq!(rather_on(down.clone(), None, || Some(false)), down, "nothing to do with the music");
        assert!(ends_zoom("Normale Größe", Some(&last(Command::Press { keys: "ctrl+numplus".into(), did: "Größer".into() }))));
        assert!(!ends_zoom("Normale Größe", Some(&last(Command::Open("paint".into())))), "the window's");
        assert!(!ends_zoom("Fenster wiederherstellen", Some(&last(Command::Press { keys: "ctrl+numplus".into(), did: "Größer".into() }))));
        assert_eq!(again(Some(&last(Command::Media("pause"))), Some(down.clone())), Some(down.clone()), "noch weiter runter");
        assert!(!repeats(&Command::Close(String::new())), "one window after the other would be gone");
    }

    #[test]
    fn the_wheel_turns_as_far_as_a_page() {
        assert_eq!(notches(pc::PageScroll::By(90), 1000, 1.0), -9, "down is minus");
        assert_eq!(notches(pc::PageScroll::By(-90), 1000, 1.0), 9);
        assert_eq!(notches(pc::PageScroll::By(30), 1000, 1.0), -3);
        assert_eq!(notches(pc::PageScroll::By(30), 200, 1.0), -2, "never so little that nobody sees it");
        assert_eq!(notches(pc::PageScroll::By(90), 2000, 2.0), -9, "at 200 % a turn goes twice as far, and nothing may be skipped");
    }

    #[test]
    fn the_end_is_where_nothing_moves_anymore() {
        let page = |line: usize| -> Vec<u8> { (0..100).flat_map(|i| if (i + line) % 7 == 0 { [40, 40, 40, 255] } else { [250, 250, 250, 255] }).collect() };
        assert!(!same_picture(&page(0), &page(3)));
        let mut blinks = page(3);
        blinks[..4].copy_from_slice(&[0, 0, 0, 255]);
        assert!(same_picture(&page(3), &blinks), "a cursor");
        assert!(!same_picture(&page(3), &[]), "the window has another size now");
    }

    #[test]
    fn the_next_tab_is_the_one_beside_it() {
        // Opera's and Vivaldi's Ctrl+Tab goes back and forth between the last two.
        for browser in ["Mail - Opera (opera)", "Mail - Vivaldi (vivaldi)", "Mail – Mozilla Firefox (firefox)", "Mail - Google Chrome (chrome)"] {
            assert_eq!((step_keys(browser, BrowserMove::NextTab), step_keys(browser, BrowserMove::PreviousTab)), ("ctrl+pagedown", "ctrl+pageup"), "{browser}");
        }
        assert_eq!(step_keys("Downloads (explorer)", BrowserMove::NextTab), "ctrl+tab");
    }

    #[test]
    fn a_tab_is_closed_where_the_user_is() {
        use BrowserMove::*;
        assert_eq!(whose("Downloads (explorer)", true, CloseTab), Whose::Its);
        assert_eq!(whose("Downloads (explorer)", false, CloseTab), Whose::Browsers, "Windows 10: it would close the window");
        assert_eq!(whose("notizen.txt – Editor (notepad)", true, CloseTab), Whose::Its);
        assert_eq!(whose("main.rs - nova - Visual Studio Code (code)", false, CloseTab), Whose::Its);
        assert_eq!(whose("PowerShell (windowsterminal)", false, CloseTab), Whose::Unclear);
        assert_eq!(whose("#allgemein - Discord (discord)", false, CloseTab), Whose::Browsers);
        assert_eq!(whose("main.rs - nova - Visual Studio Code (code)", false, NewTab), Whose::Browsers);
        assert_eq!(whose("Spotify Premium (spotify)", false, Back), Whose::Its);
        assert_eq!(whose("Bericht.docx - Word (winword)", false, Back), Whose::Unclear, "a page of the document");
        assert_eq!(whose("Bericht.docx - Word (winword)", false, NewTab), Whose::Browsers);
        assert_eq!(whose("Downloads (explorer)", false, Reload), Whose::Its);
    }

    #[test]
    fn the_window_before_is_no_overlay_and_no_small_video() {
        let usual = Stands::default();
        let front = Stands { in_front: true, ..usual };
        let overlay = Stands { overlay: true, ..usual };
        let video = Stands { floats: true, ..usual };
        let small = Stands { minimized: true, ..usual };
        assert_eq!(one_before(&[overlay, video, front, small, usual]), Some(4));
        assert_eq!(one_before(&[overlay, video, front, small]), Some(1), "better than nothing");
        assert_eq!(one_before(&[overlay, front, small]), Some(2), "it comes back up");
        assert_eq!(one_before(&[overlay, front]), None);
        assert_eq!(one_before(&[usual, usual]), Some(0), "with the desktop in front the topmost");
    }

    #[test]
    fn keys_that_send_or_delete_are_for_the_ai() {
        assert!(sends_or_deletes("Neue Nachricht - Gmail - Opera (opera)", "ctrl+enter"));
        assert!(sends_or_deletes("Angebot - Nachricht (HTML) (outlook)", "alt+s"));
        assert!(sends_or_deletes("Dokumente (explorer)", "ctrl+d"), "into the recycle bin");
        assert!(sends_or_deletes("Posteingang (olk)", "ctrl+d"));
        for (label, keys) in [("Dokument1 - Word (winword)", "ctrl+enter"), ("YouTube - Opera (opera)", "ctrl+d"), ("Dokumente (explorer)", "ctrl+t"), ("Discord (discord)", "enter"), ("Discord (discord)", "ctrl+s")] {
            assert!(!sends_or_deletes(label, keys), "{label} {keys}");
        }
    }

    #[test]
    fn a_dialog_gets_enter_but_no_letters() {
        for keys in ["enter", "tab", "esc", "down"] {
            assert!(goes_there(keys, false, true), "{keys}");
        }
        for keys in ["n", "space", "ctrl+s", "delete", "ctrl+v", "alt+f4"] {
            assert!(!goes_there(keys, false, true), "{keys}");
            assert!(goes_there(keys, false, false), "{keys}: a window is no dialog");
        }
        assert!(!goes_there("enter", true, true) && !goes_there("enter", true, false), "a command would run");
        assert!(goes_there("esc", true, true));
    }

    #[test]
    fn a_picture_without_a_name_isnt_saved_yet() {
        for label in ["Unbenannt - Paint (mspaint)", "*Unbenannt – Editor (notepad)", "Untitled - Notepad (notepad)", "Dokument1 - Word (winword)", "Mappe2 - Excel (excel)", "*neu 1 - Notepad++ (notepad++)"] {
            assert!(has_no_name(label), "{label}");
        }
        for label in ["haus.png - Paint (mspaint)", "Dokumente (explorer)", "Neue Ideen.docx - Word (winword)", "Bookmarks - Opera (opera)"] {
            assert!(!has_no_name(label), "{label}");
        }
        let time = |label: &str| time_to_ask(&pc::Target { hwnd: 0, pid: 0, label: label.into() }).as_millis();
        assert_eq!((time("Unbenannt - Paint (mspaint)"), time("Rezept - Opera (opera)"), time("haus.png - Paint (mspaint)")), (3000, 2000, 500));
    }

    #[test]
    fn zooming_does_nothing_else_anywhere() {
        let paint = "Unbenannt - Paint (mspaint)";
        assert_eq!(zoom(paint, "ctrl+numplus", "Größer"), Zoom::Keys("ctrl+pageup"), "Ctrl and plus make the brush thicker there");
        assert_eq!(zoom(paint, "ctrl+numminus", "Kleiner"), Zoom::Keys("ctrl+pagedown"));
        assert_eq!(zoom("Mappe1 - Excel (excel)", "ctrl+numminus", "Kleiner"), Zoom::Wheel(-2));
        assert_eq!(zoom("Mappe1 - Excel (excel)", "ctrl+0", "Normale Größe"), Zoom::Unclear, "it hides a column");
        assert_eq!(zoom("Mappe1 - Excel (excel)", "ctrl+0", "Strg+0"), Zoom::Keys("ctrl+0"), "asked for by name");
        assert_eq!(zoom("Mail - Opera (opera)", "ctrl+0", "Normale Größe"), Zoom::Keys("ctrl+0"));
        assert_eq!(zoom("Mail - Opera (opera)", "ctrl+numplus", "Größer"), Zoom::Keys("ctrl+numplus"));
        assert_eq!(zoom(paint, "ctrl+z", "Rückgängig"), Zoom::Keys("ctrl+z"));
    }

    /// Windows' own editor, in front; gone with the test, however that ends.
    #[cfg(windows)]
    struct Editor(std::process::Child, pc::Target);

    #[cfg(windows)]
    impl Editor {
        fn open() -> Self {
            let quiet = std::process::Stdio::null;
            let child = std::process::Command::new("notepad.exe").stdout(quiet()).stderr(quiet()).spawn().unwrap();
            let mut editor = Editor(child, pc::Target { hwnd: 0, pid: 0, label: String::new() });
            let started = Instant::now();
            editor.1 = loop {
                match pc::windows().iter().find(|w| w.pid == editor.0.id()).map(labelled) {
                    Some(window) => break window,
                    None => assert!(started.elapsed() < Duration::from_secs(15), "the editor didn't open"),
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            pc::window_action(&editor.1, pc::WindowVerb::Focus).unwrap();
            editor
        }
    }

    #[cfg(windows)]
    impl Drop for Editor {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(windows)]
    fn said(done: Result<Done, String>) -> String {
        match done {
            Ok(Done::Did(what)) => what,
            Ok(Done::No(why)) | Err(why) => format!("no: {why}"),
            Ok(Done::Ai) => "the AI".into(),
        }
    }

    /// `cargo test --lib -- --ignored a_real_program_asks`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_real_program_asks_for_a_name_and_the_keys_go_there() {
        let editor = Editor::open();
        let window = &editor.1;
        let wait_for = |what: &str, fits: &dyn Fn(&pc::Target) -> bool| {
            let asked = Instant::now();
            loop {
                match front_window() {
                    Some(front) if fits(&front) => return front,
                    front => assert!(asked.elapsed() < Duration::from_secs(8), "{what}: {:?}", front.map(|f| f.label)),
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        pc::send_input(window, &[], 1, Some("Hallo")).unwrap();
        let answer = said(press("ctrl+s", "Gespeichert"));
        assert!(answer.starts_with("Wie soll es heißen?"), "nothing is saved yet: {answer}");
        let dialog = wait_for("its dialog", &|front| front.hwnd != window.hwnd);
        assert_eq!(dialog.pid, window.pid);
        assert_eq!(said(press("esc", "Esc")), "Esc");
        wait_for("the editor again", &|front| front.hwnd == window.hwnd);
    }

    /// `cargo test --lib -- --ignored a_long_text_is_scrolled`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_long_text_is_scrolled_to_its_end_and_back() {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, SendMessageW};
        const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;
        let editor = Editor::open();
        // SAFETY: a query for a child window, and one that hands nothing over.
        let first_line = || unsafe {
            let field = FindWindowExW(Some(HWND(editor.1.hwnd as *mut core::ffi::c_void)), None, windows::core::w!("Edit"), windows::core::PCWSTR::null()).unwrap();
            SendMessageW(field, EM_GETFIRSTVISIBLELINE, Some(WPARAM(0)), Some(LPARAM(0))).0
        };
        // Once it has moved from there and stands still: a loaded PC takes its time with keys.
        let after = |before: isize| {
            let asked = Instant::now();
            let mut last = before;
            loop {
                std::thread::sleep(Duration::from_millis(150));
                let now = first_line();
                if (now != before && now == last) || asked.elapsed() > Duration::from_secs(5) {
                    return now;
                }
                last = now;
            }
        };
        let text: Vec<String> = (0..600).map(|line| format!("Zeile {line} {}", "x".repeat(line % 60))).collect();
        pc::send_input(&editor.1, &[], 1, Some(&text.join("\n"))).unwrap();
        let end = first_line();
        pc::send_input(&editor.1, &[pc::parse_combo("ctrl+home").unwrap()], 1, None).unwrap();
        assert_eq!(after(end), 0);
        assert_eq!(said(scroll(Scroll::Down)), "Runter");
        let page = after(0);
        assert!((10..60).contains(&page), "about a page: {page}");
        assert_eq!(said(scroll(Scroll::Bottom)), "Ganz unten");
        let end = after(page);
        assert!(end > 500, "one go of the wheel is only 150 lines: {end}");
        assert_eq!(said(scroll(Scroll::Top)), "Ganz oben");
        assert_eq!(after(end), 0);
    }

    #[test]
    fn levels_stay_between_nothing_and_everything() {
        assert_eq!((changed(Level::To(30), 80), changed(Level::By(-20), 10), changed(Level::By(25), 90), changed(Level::To(250), 0)), (30, 0, 100, 100));
    }

    #[test]
    fn a_window_goes_to_the_next_screen_and_around() {
        let screens = [(0, 0, 1920, 1080), (1920, 0, 2560, 1440)];
        assert_eq!(next_screen(&screens, Some((100, 100, 800, 600))), screens[1]);
        assert_eq!(next_screen(&screens, Some((2000, 100, 800, 600))), screens[0]);
        assert_eq!(next_screen(&screens, None), screens[1]);
    }
}
