//! What NOVA Live does with the PC by itself, without the AI: windows, keys, tabs, scrolling,
//! sound and light, the clock. Whatever fails here (an `Err`) goes to the AI, which finds
//! another way; only `Done::No` is the last word.

use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{AppHandle, Runtime};

use super::command::{self, BrowserMove, Command, Fact, Level, Scroll, WindowMove};
use super::{capitalized, front_browser, front_window, is_browser, labelled, names, window_to_use, Done};
use crate::agent::{everyday, local, pc, tools};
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
    let Some(window) = window_to_use() else { return Ok(Done::No("Es ist kein Fenster da, das ich scrollen kann.".into())) };
    if is_browser(&window) && pc::scroll_page(&window, page).is_ok() {
        return Ok(Done::Did(did.into()));
    }
    let (x, y, height) = over(&window).ok_or("Das Fenster ist nicht zu sehen.")?;
    control::wheel_now(x, y, notches(page, height))?;
    Ok(Done::Did(did.into()))
}

/// Turns of the wheel for that part of a window so high: about a hundred pixels each.
fn notches(page: pc::PageScroll, height: i32) -> i32 {
    match page {
        pc::PageScroll::By(part) => {
            let turns = (f64::from(height) * f64::from(part.abs()) / 100.0 / 100.0).round().clamp(2.0, 40.0) as i32;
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
    let (keys, did) = match step {
        BrowserMove::NewTab => ("ctrl+t", "Neuer Tab"),
        BrowserMove::NextTab => ("ctrl+tab", "Nächster Tab"),
        BrowserMove::PreviousTab => ("ctrl+shift+tab", "Voriger Tab"),
        BrowserMove::CloseTab => ("ctrl+w", "Tab geschlossen"),
        BrowserMove::ReopenTab => ("ctrl+shift+t", "Tab wieder da"),
        BrowserMove::Back => ("alt+left", "Zurück"),
        BrowserMove::Forward => ("alt+right", "Vor"),
        BrowserMove::Reload => ("f5", "Neu geladen"),
    };
    // Explorer, Spotify and Windows' settings go back and forward with the same keys.
    let pages = |w: &pc::Target| ["(explorer)", "(spotify)", "(systemsettings)"].iter().any(|app| w.label.ends_with(app));
    let own = matches!(step, BrowserMove::Back | BrowserMove::Forward).then(front_window).flatten().filter(pages);
    let Some(target) = own.or_else(any_browser) else { return Ok(Done::Ai) };
    pc::send_input(&target, &[pc::parse_combo(keys)?], 1, None)?;
    Ok(Done::Did(did.into()))
}

/// The browser in front, or the one nearest to it: "Neuer Tab" with Discord in front means it.
fn any_browser() -> Option<pc::Target> {
    front_browser().or_else(|| pc::browser_window(&pc::windows()).ok())
}

pub fn tabs(by: i32) -> Result<Done, String> {
    let Some(browser) = any_browser() else { return Ok(Done::Ai) };
    pc::send_input(&browser, &[pc::parse_combo(if by < 0 { "ctrl+shift+tab" } else { "ctrl+tab" })?], by.unsigned_abs().min(40), None)?;
    Ok(Done::Did(format!("{} Tabs {}", by.unsigned_abs(), if by < 0 { "zurück" } else { "weiter" })))
}

/// The browsers know Ctrl+1 to Ctrl+8; from there on it is counted.
pub fn tab(number: u32) -> Result<Done, String> {
    let Some(browser) = any_browser() else { return Ok(Done::Ai) };
    pc::send_input(&browser, &[pc::parse_combo(&format!("ctrl+{}", number.clamp(1, 8)))?], 1, None)?;
    if number > 8 {
        pc::send_input(&browser, &[pc::parse_combo("ctrl+tab")?], number - 8, None)?;
    }
    Ok(Done::Did(format!("Tab {number}")))
}

pub fn media<R: Runtime>(app: &AppHandle<R>, action: &str) -> Result<Done, String> {
    let prepared = tools::prepare(app, "media_control", &json!({ "action": action }))?;
    tools::execute(app, &prepared.action)?;
    Ok(Done::Did(
        match action {
            "volume_up" => "Lauter",
            "volume_down" => "Leiser",
            "mute" => "Ton aus",
            "unmute" => "Ton an",
            "pause" => "Pause",
            "play" => "Weiter",
            "next" => "Nächster Titel",
            "previous" => "Voriger Titel",
            other => other,
        }
        .into(),
    ))
}

/// `now` percent, changed as asked.
fn changed(level: Level, now: u32) -> u32 {
    match level {
        Level::To(to) => to.min(100),
        Level::By(by) => (now as i32 + by).clamp(0, 100) as u32,
    }
}

pub fn volume(level: Level) -> Result<Done, String> {
    let now = (sound::volume()?.level * 100.0).round() as u32;
    let to = changed(level, now);
    sound::set_volume(Some(to as f32 / 100.0), Some(false))?;
    Ok(Done::Did(format!("Lautstärke {to} %")))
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
    let windows = pc::windows();
    pc::pick_window(&windows, name).ok().or_else(|| {
        let program = names::closest(name, windows.iter().map(|w| w.process.as_str()))?.to_string();
        windows.iter().find(|w| w.process == program).map(labelled)
    })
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
        let Some(before) = all.iter().find(|w| Some(pc::main_window(w.hwnd)) != front && !w.minimized).map(labelled) else {
            return Ok(Done::No("Es ist kein anderes Fenster offen.".into()));
        };
        pc::window_action(&before, WindowVerb::Focus)?;
        return Ok(Done::Did("Anderes Fenster".into()));
    }
    let window = if name.is_empty() { window_to_use() } else { open_window(name) };
    let Some(window) = window else {
        return Ok(if name.is_empty() { Done::No("Es ist kein Fenster offen.".into()) } else { Done::Ai });
    };
    let what = if name.is_empty() { "Fenster".to_string() } else { capitalized(name) };
    let did = match how {
        WindowMove::Minimize => {
            pc::window_action(&window, WindowVerb::Minimize)?;
            "minimiert"
        }
        WindowMove::Maximize => {
            pc::window_action(&window, WindowVerb::Maximize)?;
            "maximiert"
        }
        WindowMove::Restore => {
            pc::window_action(&window, WindowVerb::Restore)?;
            "wieder normal groß"
        }
        WindowMove::FullScreen => {
            full_screen(&window)?;
            return Ok(Done::Did("Vollbild".into()));
        }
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

/// A video goes full screen by its player's own key, a browser by F11; an app without either is
/// made as large as it gets.
fn full_screen(window: &pc::Target) -> Result<(), String> {
    const PLAYERS: &[&str] = &["YouTube", "Netflix", "Twitch", "Disney+", "Prime Video"];
    let by_letter = if is_browser(window) {
        // Only with the page under the keyboard: in a text field it would be an "f".
        PLAYERS.iter().any(|site| window.label.contains(site)) && pc::focused(Duration::from_millis(500)).is_some_and(|f| !f.writes && !f.secret)
    } else {
        ["(vlc)", "(mpv)"].iter().any(|app| window.label.ends_with(app))
    };
    if by_letter {
        return pc::send_input(window, &[pc::parse_combo("f")?], 1, None).map(|_| ());
    }
    if is_browser(window) || pc::is_explorer(&window.label) {
        return pc::send_input(window, &[pc::parse_combo("f11")?], 1, None).map(|_| ());
    }
    if window.label.ends_with("(powerpnt)") {
        return pc::send_input(window, &[pc::parse_combo("f5")?], 1, None).map(|_| ());
    }
    pc::window_action(window, pc::WindowVerb::Maximize)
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
    // In a dialog Enter, the space bar and letters are its buttons: the AI looks at what it asks.
    if (pc::runs_what_is_typed(&front) || pc::is_dialog(front.hwnd)) && !TERMINAL_KEYS.contains(&keys) {
        return Ok(Done::Ai);
    }
    // "Tippe …", "Drück Enter": in Explorer's address bar that is a command in two sentences.
    if keys == "enter" && super::writing::enter_runs_it(&front) {
        return Ok(Done::Ai);
    }
    pc::send_input(&front, &[pc::parse_combo(keys)?], 1, None)?;
    Ok(Done::Did(did.into()))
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
    if !for_nova && command::stops_sound(said) && sound::state().ok().flatten().is_some_and(|media| media.playing()) && sound::control("pause").is_ok() {
        return Done::Did("Pause".into());
    }
    if for_nova { Done::Did("Ist schon fertig.".into()) } else { Done::Did("Gerade läuft nichts. „Live beenden“ macht mich aus.".into()) }
}

/// The last thing done, for "nochmal" and "weiter".
pub enum Last {
    Command(Command, Instant),
    /// A request to the AI.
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
        Some(Last::Command(command, at)) if at.elapsed() < Duration::from_secs(90) && goes_on(command) => Some(command.clone()),
        _ => Some(or),
    }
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
    fn more_goes_on_with_what_was_done_last() {
        let last = |command| Last::Command(command, Instant::now());
        let down = Command::Scroll(Scroll::Down);
        assert_eq!(again(Some(&last(Command::Media("volume_up"))), Some(down.clone())), Some(Command::Media("volume_up")), "lauter … noch mehr");
        assert_eq!(again(Some(&last(Command::Open("paint".into()))), Some(down.clone())), Some(down.clone()), "nothing one can do more of");
        assert_eq!(again(None, Some(down.clone())), Some(down.clone()));
        assert_eq!(again(Some(&last(Command::Open("paint".into()))), None), Some(Command::Open("paint".into())), "nochmal is whatever it was");
        assert_eq!(again(None, None), None);
        assert!(!repeats(&Command::Close(String::new())), "one window after the other would be gone");
    }

    #[test]
    fn the_wheel_turns_as_far_as_a_page() {
        assert_eq!(notches(pc::PageScroll::By(90), 1000), -9, "down is minus");
        assert_eq!(notches(pc::PageScroll::By(-90), 1000), 9);
        assert_eq!(notches(pc::PageScroll::By(30), 1000), -3);
        assert_eq!(notches(pc::PageScroll::By(30), 200), -2, "never so little that nobody sees it");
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
