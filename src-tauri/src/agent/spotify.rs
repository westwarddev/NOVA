//! Spotify through its own desktop app, read and pressed via Windows UI
//! Automation. Spotify's Web API isn't open to apps like NOVA (five users per
//! app, and playback needs Premium), while this works with any account.
//!
//! Elements are found by where they are and what their links point to, not by
//! their labels, so it works in every language. Pressing something brings
//! Spotify to the front whatever NOVA does, so the window that was in front
//! comes back afterwards, and none of this runs during a game.

use std::time::{Duration, Instant};

use super::pc::{self, Target, WindowVerb};

type Element = (String, String, Option<String>);

const STARTING: Duration = Duration::from_secs(15);
const RESULTS: Duration = Duration::from_secs(8);
const CONFIRMING: Duration = Duration::from_secs(6);
const RESULTS_CHANGE: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Song,
    Album,
    Playlist,
    Artist,
}

impl Kind {
    pub fn parse(raw: &str) -> Option<Kind> {
        match raw {
            "song" | "track" | "single" => Some(Kind::Song),
            "album" => Some(Kind::Album),
            "playlist" => Some(Kind::Playlist),
            "artist" | "band" => Some(Kind::Artist),
            _ => None,
        }
    }

    /// The end of the search tab's link. Songs come from "all results", where Spotify ranks best.
    fn tab(self) -> Option<&'static str> {
        match self {
            Kind::Song => None,
            Kind::Album => Some("/albums"),
            Kind::Playlist => Some("/playlists"),
            Kind::Artist => Some("/artists"),
        }
    }

    fn link(self) -> &'static str {
        match self {
            Kind::Song => "/track/",
            Kind::Album => "/album/",
            Kind::Playlist => "/playlist/",
            Kind::Artist => "/artist/",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Shuffle,
    Repeat,
    Like,
}

fn links_to(element: &Element, part: &str) -> bool {
    element.0 == "link" && element.2.as_deref().is_some_and(|value| value.contains(part))
}

/// The last of the search tabs: results come after it.
fn tabs_end(elements: &[Element]) -> Option<usize> {
    elements.iter().rposition(|element| links_to(element, "/search/"))
}

fn pick_tab(elements: &[Element], tab: &str) -> Option<usize> {
    elements.iter().position(|element| links_to(element, "/search/") && element.2.as_deref().is_some_and(|value| value.ends_with(tab)))
}

/// The play button of the first result of this kind. In a list and on a card it
/// comes just before the result's link; on the top result, right after it.
fn pick_result(elements: &[Element], kind: Kind) -> Option<usize> {
    let start = tabs_end(elements)? + 1;
    let link = start + elements[start..].iter().position(|element| links_to(element, kind.link()))?;
    let is_button = |index: &usize| elements[*index].0 == "button";
    (start..link).rev().take(3).find(is_button).or_else(|| (link..elements.len()).find(is_button))
}

/// The player bar, found from its progress slider ("0:12/2:02"), which comes after
/// add, shuffle, back, play, next and repeat in every language.
fn pick_control(elements: &[Element], control: Control) -> Option<usize> {
    let progress = elements.iter().position(|(kind, _, value)| kind == "slider" && value.as_deref().is_some_and(|value| value.contains('/') && value.contains(':')))?;
    if control == Control::Repeat {
        return (0..progress).rev().find(|index| elements[*index].0 == "checkbox");
    }
    let mut buttons = (0..progress).rev().filter(|index| elements[*index].0 == "button");
    // Back from the slider: next, play, back, shuffle, add.
    buttons.nth(if control == Control::Shuffle { 3 } else { 4 })
}

/// What is in the user's library, in order: "Lieblingssongs Angeheftet Playlist • name".
/// Those are the buttons before the player bar's first control whose label has the type's dot.
fn library(elements: &[Element]) -> Vec<&str> {
    let player = pick_control(elements, Control::Like).unwrap_or(elements.len());
    elements[..player].iter().filter(|(kind, name, _)| kind == "button" && name.contains(" • ")).map(|(_, name, _)| name.as_str()).collect()
}

fn pick_library(elements: &[Element], wanted: &str) -> Option<usize> {
    let wanted = wanted.to_lowercase();
    let player = pick_control(elements, Control::Like).unwrap_or(elements.len());
    elements[..player].iter().position(|(kind, name, _)| kind == "button" && name.contains(" • ") && name.to_lowercase().contains(&wanted))
}

/// A playlist's own big play button, on the page opened from the library. The
/// page's heading is what tells it from the page before: there, "Zu Lieblingssongs
/// hinzufügen" names it too, and pressing that would change the user's library.
fn pick_page_play(elements: &[Element], wanted: &str) -> Option<usize> {
    let wanted = wanted.to_lowercase();
    let bar_end = elements.iter().rposition(|(kind, ..)| kind == "slider")?;
    let heading = (bar_end..elements.len()).find(|index| elements[*index].0 == "text" && elements[*index].1.to_lowercase().contains(&wanted))?;
    (heading..elements.len()).find(|index| elements[*index].0 == "button" && elements[*index].1.to_lowercase().contains(&wanted))
}

fn read(target: &Target) -> Result<Vec<Element>, String> {
    crate::shell::with_com(false, || pc::read_window(target))
}

/// For waiting: a page that is just being built up can't be read for a moment, and that is no
/// reason to give the song up.
fn glance(target: &Target) -> Vec<Element> {
    read(target).unwrap_or_default()
}

fn press(target: &Target, pick: &dyn Fn(&[Element]) -> Option<usize>) -> Result<Option<String>, String> {
    crate::shell::with_com(false, || pc::act_on(target, pick, None))
}

/// Runs `action` until it gives something or the time is up.
fn wait_for<T>(limit: Duration, mut action: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let started = Instant::now();
    loop {
        // "Stopp" while Spotify still starts or searches: no song after that.
        crate::control::input::called_off()?;
        if let Some(found) = action()? {
            return Ok(Some(found));
        }
        if started.elapsed() >= limit {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn spotify_window() -> Option<pc::WindowInfo> {
    pc::windows().into_iter().find(|window| window.process == "spotify")
}

pub const NOT_READY: &str = "Spotify war nicht rechtzeitig bereit. Bist du dort angemeldet?";

/// Spotify's window, with the app started if it wasn't running. The list of
/// elements only fills after it has been asked for once, so that's waited for too.
fn open_spotify() -> Result<Target, String> {
    if spotify_window().is_none() {
        crate::shell::open_system_link("spotify:").map_err(|_| "Spotify ist auf diesem PC nicht installiert.".to_string())?;
    }
    let found = wait_for(STARTING, || Ok(spotify_window()))?;
    found.ok_or("Spotify ist nicht rechtzeitig aufgegangen.")?;
    let target = pc::pick_window(&pc::windows(), "spotify")?;
    let ready = wait_for(STARTING, || Ok(glance(&target).iter().any(|(kind, ..)| kind == "slider").then_some(())))?;
    ready.ok_or(NOT_READY)?;
    Ok(target)
}

/// Runs `work` on Spotify and leaves things as they were: the same window in
/// front, and Spotify minimized again if it was.
fn with_spotify<T>(work: impl FnOnce(&Target) -> Result<T, String>) -> Result<T, String> {
    let windows = pc::windows();
    let previous = windows.iter().find(|window| window.foreground && window.process != "spotify").map(|window| window.hwnd.to_string());
    let minimized = windows.iter().any(|window| window.process == "spotify" && window.minimized);
    let there = windows.iter().any(|window| window.process == "spotify" && !window.minimized);
    let target = open_spotify()?;
    if !there {
        // Spotify ignores clicks from outside while it's minimized.
        pc::show_quietly(&target, true)?;
        std::thread::sleep(Duration::from_millis(500));
    }
    let result = work(&target);
    // Twice: Spotify can come forward again a moment after the press.
    for _ in 0..2 {
        if minimized {
            let _ = pc::show_quietly(&target, false);
        }
        if let Some(window) = previous.as_ref().and_then(|id| pc::pick_window(&pc::windows(), id).ok()) {
            let _ = pc::window_action(&window, WindowVerb::Focus);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    result
}

fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether Spotify shows the search for this query. Its search field says so;
/// the window's title doesn't, because that names the song while one plays.
fn shows_search(elements: &[Element], query: &str) -> bool {
    let wanted = letters(query);
    elements.iter().any(|(kind, _, value)| kind == "dropdown" && value.as_deref().is_some_and(|value| letters(value) == wanted)) && tabs_end(elements).is_some()
}

/// The first result's link, to tell new results from the ones still showing.
fn first_result(elements: &[Element], kind: Kind) -> Option<String> {
    let start = tabs_end(elements)? + 1;
    elements[start..].iter().find(|element| links_to(element, kind.link())).and_then(|element| element.2.clone())
}

/// Whether the song that kept playing can be what was asked for, as when it's
/// asked for twice: its title (before " · ") is part of the search.
fn fits_search(track: &str, query: &str) -> bool {
    let title = letters(track.split(" · ").next().unwrap_or(track));
    !title.is_empty() && letters(query).contains(&title)
}

/// What Spotify reports through Windows' media controls: the track and whether it
/// plays. That's all there is; which playlist or album it comes from isn't told.
/// Asked of Spotify itself: the player Windows shows can be a video paused in the browser.
#[derive(Debug, Clone, PartialEq)]
struct Now {
    track: String,
    playing: bool,
}

/// None too when Windows can't say: between two songs it now and then can't for a moment, and a
/// song that had just begun was reported as failed, and started a second time.
fn spotify_now() -> Option<Now> {
    crate::media::platform::state_from("spotify").ok()?.map(|state| Now { track: state.track(), playing: state.is_playing() })
}

/// "Play" is said to Spotify then, and not to the video that stands still in the browser behind it.
pub fn in_front() -> bool {
    pc::windows().iter().any(|window| window.foreground && window.process == "spotify")
}

/// Plays on what was paused. Just opened, Spotify has nothing to go on with: the AI picks something.
pub fn go_on() -> Result<&'static str, String> {
    if spotify_now().is_some_and(|now| now.playing) {
        return Ok("Läuft schon");
    }
    crate::media::platform::control_from("spotify", "play").map_err(|_| "In Spotify ist gerade nichts, was weiterlaufen kann")?;
    Ok("Weiter")
}

/// How Spotify changed from before the press to now.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// Another track plays than before: something started.
    New(String),
    /// The track that was paused plays again. A result's or a page's play button
    /// only resumes when it belongs to what is loaded (anything else would start
    /// from its beginning), so this is the asked-for playlist, album or song
    /// continuing where it was paused.
    Resumed(String),
    /// The track that played still plays: the press changed nothing that shows.
    Same(String),
    /// The track that played is paused now. Pressing play on what already plays
    /// pauses it, so what was asked for was already on.
    Paused(String),
    /// Nothing plays.
    Silent,
}

impl Change {
    fn between(before: Option<&Now>, now: Option<&Now>) -> Change {
        let same_track = |now: &Now| before.is_some_and(|before| before.track == now.track);
        let played = before.is_some_and(|before| before.playing);
        match now {
            Some(now) if now.playing && !same_track(now) => Change::New(now.track.clone()),
            Some(now) if now.playing && played => Change::Same(now.track.clone()),
            Some(now) if now.playing => Change::Resumed(now.track.clone()),
            Some(now) if played && same_track(now) => Change::Paused(now.track.clone()),
            _ => Change::Silent,
        }
    }

    /// Whether this can be believed once it has held for a moment. Right after the
    /// press Spotify may still name the old track while it switches, so these wait
    /// a little for a new one; "same" and "silent" wait the whole time.
    fn settles(&self) -> bool {
        matches!(self, Change::Resumed(_) | Change::Paused(_))
    }
}

/// How it came to play.
#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    Started,
    Resumed,
    AlreadyOn,
}

/// Whether the change means it worked. Never judged by which track it is for a
/// playlist, album or artist: those start or continue anywhere in them.
fn judge(change: &Change, query: Option<&str>) -> Result<(How, String), String> {
    match change {
        Change::New(track) => Ok((How::Started, track.clone())),
        Change::Resumed(track) => Ok((How::Resumed, track.clone())),
        Change::Paused(track) => Ok((How::AlreadyOn, track.clone())),
        // A song asked for again while it plays.
        Change::Same(track) if query.is_some_and(|query| fits_search(track, query)) => Ok((How::AlreadyOn, track.clone())),
        Change::Same(track) => Err(format!("Spotify spielt weiter {track}; das hat nichts geändert. Versuch es noch mal.")),
        Change::Silent => Err("NOVA hat auf Abspielen gedrückt, aber Spotify spielt noch nicht. Ohne Premium läuft vielleicht erst Werbung.".into()),
    }
}

/// What was asked for: a kind and a search, or something from the library (no kind).
struct Asked<'a> {
    kind: Option<Kind>,
    name: &'a str,
}

impl Asked<'_> {
    fn label(&self) -> String {
        match self.kind {
            Some(Kind::Song) => String::new(),
            Some(Kind::Album) => format!("The album “{}”", self.name),
            Some(Kind::Playlist) => format!("The playlist “{}”", self.name),
            Some(Kind::Artist) => format!("Music by “{}”", self.name),
            None => format!("“{}”", self.name),
        }
    }

    /// Short and true, for NOVA AI to repeat.
    fn say(&self, how: How, track: &str) -> String {
        let label = self.label();
        match (label.is_empty(), how) {
            (true, How::Started) => format!("Now playing: {track}."),
            (true, How::Resumed) => format!("Now playing: {track} (continued where it was paused)."),
            (true, How::AlreadyOn) => format!("{track} was already playing and keeps playing."),
            (false, How::Started) => format!("{label} plays, starting with: {track}."),
            (false, How::Resumed) => format!("{label} plays, continuing at: {track} (where it was paused)."),
            (false, How::AlreadyOn) => format!("{label} was already playing and keeps playing (now: {track})."),
        }
    }
}

/// What plays after a press, and what NOVA AI is told about it.
#[derive(Debug, Clone)]
pub struct Played {
    pub track: String,
    pub said: String,
}

/// Waits for Spotify to show what the press did, and says it.
fn confirm_playing(before: Option<&Now>, asked: &Asked) -> Result<Played, String> {
    const SETTLING: Duration = Duration::from_millis(2000);
    let started = Instant::now();
    let mut held: Option<(Change, Instant)> = None;
    let change = loop {
        let change = Change::between(before, spotify_now().as_ref());
        let since = match &held {
            Some((last, since)) if *last == change => *since,
            _ => Instant::now(),
        };
        let done = matches!(change, Change::New(_)) || (change.settles() && since.elapsed() >= SETTLING) || started.elapsed() >= CONFIRMING;
        if done {
            break change;
        }
        held = Some((change, since));
        std::thread::sleep(Duration::from_millis(300));
    };
    let query = asked.kind.map(|_| asked.name);
    let (how, mut track) = judge(&change, query)?;
    if let Change::Paused(_) = change {
        // The press paused what was already on; play it on from where it is.
        crate::media::platform::control_from("spotify", "play").map_err(|e| format!("{track} lief schon und ist jetzt angehalten; weiterspielen ging nicht: {e}"))?;
        if let Some(now) = wait_for(Duration::from_secs(3), || Ok(spotify_now().filter(|now| now.playing)))? {
            track = now.track;
        }
    }
    Ok(Played { said: asked.say(how, &track), track })
}

/// Searches for `query` and plays the first result of this kind.
pub fn play(query: &str, kind: Kind) -> Result<Played, String> {
    let before = spotify_now();
    with_spotify(|target| {
        let old_result = first_result(&glance(target), Kind::Song);
        let link = format!("spotify:search:{}", crate::shell::encode_query(query));
        crate::shell::open_system_link_owned(&link)?;
        let mut shown = wait_for(RESULTS / 2, || Ok(shows_search(&glance(target), query).then_some(())))?;
        // Spotify sometimes drops a link it gets while it's busy.
        if shown.is_none() {
            crate::shell::open_system_link_owned(&link)?;
            shown = wait_for(RESULTS, || Ok(shows_search(&glance(target), query).then_some(())))?;
        }
        if shown.is_none() {
            let field = read(target)?.into_iter().find(|(kind, ..)| kind == "dropdown").and_then(|element| element.2);
            return Err(format!("Spotify hat die Suche nicht rechtzeitig gezeigt (im Suchfeld steht {field:?})."));
        }
        // The search field changes before the results do, and pressing now would
        // start something from the search before. The same search gives the same
        // first result, so this only waits so long.
        let replaced = wait_for(RESULTS_CHANGE, || Ok(first_result(&glance(target), Kind::Song).filter(|result| Some(result) != old_result.as_ref())))?;
        if replaced.is_none() && first_result(&read(target)?, Kind::Song).is_none() {
            return Err(format!("Spotify hat zu „{query}“ keine Lieder gefunden."));
        }
        // New results still settle for a moment; the first one can move.
        std::thread::sleep(Duration::from_millis(400));
        if let Some(tab) = kind.tab() {
            press(target, &|elements| pick_tab(elements, tab))?.ok_or("Die Suche in Spotify sieht anders aus, als NOVA sie kennt.")?;
            std::thread::sleep(Duration::from_millis(1500));
        }
        let pressed = wait_for(RESULTS, || press(target, &|elements| pick_result(elements, kind)))?;
        pressed.ok_or_else(|| format!("Spotify hat zu „{query}“ nichts dieser Art gefunden."))?;
        confirm_playing(before.as_ref(), &Asked { kind: Some(kind), name: query })
    })
}

/// Presses shuffle, repeat or add-to-library in the player bar. Says how the button reads now.
pub fn control(action: Control) -> Result<String, String> {
    with_spotify(|target| {
        press(target, &|elements| pick_control(elements, action))?.ok_or("Die Wiedergabeleiste von Spotify ist nicht zu sehen. Ist etwas geladen?")?;
        std::thread::sleep(Duration::from_millis(700));
        let elements = read(target)?;
        Ok(pick_control(&elements, action).map_or_else(String::new, |index| elements[index].1.clone()))
    })
}

/// The playlists, albums and artists in the user's library.
pub fn library_items() -> Result<Vec<String>, String> {
    with_spotify(|target| Ok(library(&read(target)?).into_iter().map(str::to_string).collect()))
}

/// Opens something from the user's library and plays it.
pub fn play_from_library(wanted: &str) -> Result<Played, String> {
    let before = spotify_now();
    with_spotify(|target| {
        press(target, &|elements| pick_library(elements, wanted))?.ok_or_else(|| format!("„{wanted}“ ist nicht in deiner Spotify-Bibliothek."))?;
        let pressed = wait_for(RESULTS, || press(target, &|elements| pick_page_play(elements, wanted)))?;
        pressed.ok_or_else(|| format!("Spotify hat „{wanted}“ geöffnet, aber NOVA findet dort keinen Knopf zum Abspielen."))?;
        confirm_playing(before.as_ref(), &Asked { kind: None, name: wanted })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: &str, name: &str, value: Option<&str>) -> Element {
        (kind.into(), name.into(), value.map(str::to_string))
    }

    /// As the app really shows it: the player bar, the tabs and results of a search.
    fn bar() -> Vec<Element> {
        vec![
            // While something plays, the title names that instead of the search.
            e("document", "Mamma Mia • HUGEL", Some("https://xpui.app.spotify.com/index.html")),
            e("dropdown", "Was möchtest du wiedergeben?", Some("Blinding+Lights")),
            e("button", "Lieblingssongs Angeheftet Playlist • /_ucax", None),
            e("button", "어디에 최고가 있나요 Playlist • /_ucax", None),
            e("button", "Fluxxwave Single • Clovis Reyes", None),
            e("button", "Ansicht „Aktueller Titel“", None),
            e("button", "Zur Playlist hinzufügen", None),
            e("button", "Shuffle für „어디에 최고가 있나요“ aktivieren", None),
            e("button", "Zurück", None),
            e("button", "Play", None),
            e("button", "Weiter", None),
            e("checkbox", "Wiederholen aktivieren", None),
            e("text", "0:12", None),
            e("slider", "Fortschritt ändern", Some("0:12/2:02")),
            e("button", "Lyrics", None),
            e("slider", "Lautstärke ändern", Some("0:00")),
        ]
    }

    fn tabs() -> Vec<Element> {
        ["", "/tracks", "/playlists", "/albums", "/artists", "/genres"].iter().map(|end| e("link", "Tab", Some(&format!("https://xpui.app.spotify.com/search/Blinding%2BLights{end}")))).collect()
    }

    fn all_results() -> Vec<Element> {
        [
            bar(),
            tabs(),
            vec![
                e("cell", "Blinding Lights", None),
                e("link", "Blinding Lights", Some("https://xpui.app.spotify.com/intl-de/track/0VjIjW4GlUZAMYd2vXMi3b")),
                e("cell", "Song • The Weeknd", None),
                e("link", "The Weeknd", Some("https://xpui.app.spotify.com/intl-de/artist/1Xyo4u8uXC1ZmMpatF05PJ")),
                e("cell", "Play", None),
                e("button", "Play", None),
                e("button", "Blinding Lights (Funny Indian Remix) wiedergeben", None),
                e("cell", "Blinding Lights (Funny Indian Remix)", None),
                e("link", "Blinding Lights (Funny Indian Remix)", Some("https://xpui.app.spotify.com/intl-de/track/2g5pvlmBju3Jj9bipyGYPQ")),
            ],
        ]
        .concat()
    }

    fn name_of(elements: &[Element], index: Option<usize>) -> &str {
        &elements[index.unwrap()].1
    }

    #[test]
    fn plays_the_top_song_not_the_player_bars_button() {
        let elements = all_results();
        let index = pick_result(&elements, Kind::Song).unwrap();
        assert_eq!(elements[index].1, "Play");
        assert!(index > tabs_end(&elements).unwrap(), "the one in the results, after the tabs");
    }

    #[test]
    fn plays_a_song_listed_after_another_top_result() {
        let elements = [
            bar(),
            tabs(),
            vec![
                e("button", "Queen wiedergeben", None),
                e("link", "Queen", Some("https://xpui.app.spotify.com/intl-de/artist/1dfeR4HaWDbWqFHLkxsg1d")),
                e("text", "Künstler*in", None),
                e("button", "Mehr Optionen", None),
                e("text", "x", None),
                e("text", "y", None),
                e("text", "z", None),
                e("button", "Bohemian Rhapsody wiedergeben", None),
                e("cell", "Bohemian Rhapsody", None),
                e("link", "Bohemian Rhapsody", Some("https://xpui.app.spotify.com/intl-de/track/abc")),
            ],
        ]
        .concat();
        assert_eq!(name_of(&elements, pick_result(&elements, Kind::Song)), "Bohemian Rhapsody wiedergeben");
    }

    #[test]
    fn plays_from_the_card_on_a_results_tab() {
        for (kind, card, play, link) in [
            (Kind::Album, "Greatest Hits II 1991 • Queen", "Greatest Hits II von Queen abspielen", "https://xpui.app.spotify.com/intl-de/album/36ezh7pwcktRIhXmL2AFhp"),
            (Kind::Playlist, "Queen: Greatest Hits Von Queen", "Queen: Greatest Hits wiedergeben", "https://xpui.app.spotify.com/playlist/595cY5S1FpMpiEIWsk6dG7"),
            (Kind::Artist, "Queen Künstler*in", "Queen wiedergeben", "https://xpui.app.spotify.com/intl-de/artist/1dfeR4HaWDbWqFHLkxsg1d"),
        ] {
            let elements = [bar(), tabs(), vec![e("checkbox", "Genres", None), e("button", card, None), e("button", play, None), e("link", "Result", Some(link)), e("button", "Next card", None)]].concat();
            assert_eq!(name_of(&elements, pick_result(&elements, kind)), play);
        }
    }

    #[test]
    fn finds_nothing_without_results() {
        assert_eq!(pick_result(&bar(), Kind::Song), None);
        assert_eq!(pick_result(&[bar(), tabs()].concat(), Kind::Song), None);
    }

    #[test]
    fn finds_the_search_tabs_by_their_links() {
        let elements = all_results();
        assert_eq!(elements[pick_tab(&elements, "/albums").unwrap()].2.as_deref(), Some("https://xpui.app.spotify.com/search/Blinding%2BLights/albums"));
        assert_eq!(pick_tab(&bar(), "/albums"), None);
    }

    #[test]
    fn finds_the_player_controls_in_any_language() {
        let elements = bar();
        assert_eq!(name_of(&elements, pick_control(&elements, Control::Shuffle)), "Shuffle für „어디에 최고가 있나요“ aktivieren");
        assert_eq!(name_of(&elements, pick_control(&elements, Control::Repeat)), "Wiederholen aktivieren");
        assert_eq!(name_of(&elements, pick_control(&elements, Control::Like)), "Zur Playlist hinzufügen");
        // The volume slider isn't the progress slider, and without a bar there's nothing to press.
        assert_eq!(pick_control(&[e("slider", "Lautstärke", Some("0:00"))], Control::Shuffle), None);
    }

    #[test]
    fn reads_the_library_and_finds_in_it() {
        let elements = bar();
        assert_eq!(library(&elements).len(), 3);
        assert_eq!(library(&elements)[0], "Lieblingssongs Angeheftet Playlist • /_ucax");
        assert_eq!(name_of(&elements, pick_library(&elements, "lieblingssongs")), "Lieblingssongs Angeheftet Playlist • /_ucax");
        assert_eq!(pick_library(&elements, "Gibt es nicht"), None);
    }

    #[test]
    fn plays_a_page_from_its_own_button() {
        let elements = [bar(), vec![e("text", "Lieblingssongs", None), e("button", "Lieblingssongs wiedergeben", None), e("button", "Smart Shuffle für „Lieblingssongs“ aktivieren", None)]].concat();
        assert_eq!(name_of(&elements, pick_page_play(&elements, "Lieblingssongs")), "Lieblingssongs wiedergeben");
        assert_eq!(pick_page_play(&bar(), "Lieblingssongs"), None, "the library entry itself comes before the bar");
        // Still on a search page: this button changes the library, so it must never be chosen.
        let search = [bar(), vec![e("button", "Zu „Lieblingssongs“ hinzufügen", None)]].concat();
        assert_eq!(pick_page_play(&search, "Lieblingssongs"), None);
    }

    #[test]
    fn knows_when_the_search_shows() {
        assert!(shows_search(&all_results(), "Blinding Lights"));
        assert!(shows_search(&all_results(), "blinding lights!"));
        assert!(!shows_search(&all_results(), "Queen"));
        assert!(!shows_search(&all_results(), "Blinding"), "not the whole search");
        assert!(!shows_search(&bar(), "Blinding Lights"));
    }

    #[test]
    fn tells_new_results_from_old_ones() {
        assert_eq!(first_result(&all_results(), Kind::Song).as_deref(), Some("https://xpui.app.spotify.com/intl-de/track/0VjIjW4GlUZAMYd2vXMi3b"));
        assert_eq!(first_result(&all_results(), Kind::Playlist), None);
        assert_eq!(first_result(&bar(), Kind::Song), None);
    }

    #[test]
    fn the_old_song_only_counts_if_it_was_asked_for() {
        assert!(fits_search("Thriller · Michael Jackson", "Thriller Michael Jackson"));
        assert!(fits_search("Thriller · Michael Jackson", "thriller"));
        assert!(!fits_search("Thriller · Michael Jackson", "Numb Linkin Park"));
        assert!(!fits_search("", "Numb"));
    }

    fn now(track: &str, playing: bool) -> Now {
        Now { track: track.into(), playing }
    }

    const TOUGH: &str = "Tough · Quavo, Lil Durk";

    #[test]
    fn a_paused_playlist_that_resumes_counts_as_playing() {
        // The reported case: "Tough" was paused, the playlist's play button continued it.
        let change = Change::between(Some(&now(TOUGH, false)), Some(&now(TOUGH, true)));
        assert_eq!(change, Change::Resumed(TOUGH.into()));
        assert!(change.settles());
        let (how, track) = judge(&change, Some("Rap Mix")).unwrap();
        assert_eq!((how, track.as_str()), (How::Resumed, TOUGH));
        let said = Asked { kind: Some(Kind::Playlist), name: "Rap Mix" }.say(how, &track);
        assert_eq!(said, format!("The playlist “Rap Mix” plays, continuing at: {TOUGH} (where it was paused)."));
        // From the library it's the same, and no track name is ever expected.
        assert_eq!(judge(&change, None).unwrap().0, How::Resumed);
    }

    #[test]
    fn a_new_track_counts_whatever_it_is() {
        for before in [None, Some(now(TOUGH, false)), Some(now(TOUGH, true))] {
            let change = Change::between(before.as_ref(), Some(&now("Numb · Linkin Park", true)));
            assert_eq!(change, Change::New("Numb · Linkin Park".into()));
            assert_eq!(judge(&change, Some("Rap Mix")).unwrap().0, How::Started, "a playlist can start with any of its songs");
        }
        let said = Asked { kind: Some(Kind::Album), name: "Hybrid Theory" }.say(How::Started, "Papercut · Linkin Park");
        assert_eq!(said, "The album “Hybrid Theory” plays, starting with: Papercut · Linkin Park.");
        assert_eq!(Asked { kind: Some(Kind::Song), name: "Numb" }.say(How::Started, "Numb · Linkin Park"), "Now playing: Numb · Linkin Park.");
    }

    #[test]
    fn pressing_what_already_plays_paused_it_and_is_resumed() {
        let change = Change::between(Some(&now(TOUGH, true)), Some(&now(TOUGH, false)));
        assert_eq!(change, Change::Paused(TOUGH.into()));
        assert!(change.settles());
        assert_eq!(judge(&change, None).unwrap().0, How::AlreadyOn);
        let said = Asked { kind: None, name: "Lieblingssongs" }.say(How::AlreadyOn, TOUGH);
        assert_eq!(said, format!("“Lieblingssongs” was already playing and keeps playing (now: {TOUGH})."));
    }

    #[test]
    fn the_same_track_playing_on_only_counts_for_that_song() {
        let change = Change::between(Some(&now(TOUGH, true)), Some(&now(TOUGH, true)));
        assert_eq!(change, Change::Same(TOUGH.into()));
        assert!(!change.settles(), "the old track may still show for a moment, so this waits");
        assert_eq!(judge(&change, Some("Tough Quavo")).unwrap().0, How::AlreadyOn);
        assert!(judge(&change, Some("Rap Mix")).is_err());
        assert!(judge(&change, None).is_err());
    }

    #[test]
    fn nothing_playing_is_not_success() {
        for (before, after) in [(None, None), (None, Some(now(TOUGH, false))), (Some(now(TOUGH, false)), Some(now(TOUGH, false))), (Some(now(TOUGH, true)), None)] {
            let change = Change::between(before.as_ref(), after.as_ref());
            assert_eq!(change, Change::Silent, "{before:?} -> {after:?}");
            assert!(!change.settles());
            assert!(judge(&change, Some("Rap Mix")).is_err());
        }
        // Another track paused isn't "what played got paused".
        assert_eq!(Change::between(Some(&now(TOUGH, true)), Some(&now("Numb", false))), Change::Silent);
    }

    #[test]
    fn kinds_come_from_the_tool() {
        assert_eq!(Kind::parse("album"), Some(Kind::Album));
        assert_eq!(Kind::parse("track"), Some(Kind::Song));
        assert_eq!(Kind::parse("podcast"), None);
    }

    /// Plays songs for real, in a row, counts how many are right, and pauses.
    /// `cargo test --lib -- --ignored spotify_many --nocapture`
    #[test]
    #[ignore]
    fn spotify_many() {
        let front = || pc::windows().iter().find(|w| w.foreground).map(|w| w.process.clone()).unwrap_or_default();
        let mut right = 0;
        let songs = [("Thriller Michael Jackson", "Thriller"), ("Lose Yourself Eminem", "Lose Yourself"), ("Numb Linkin Park", "Numb")];
        for (query, expected) in songs {
            let started = Instant::now();
            let outcome = play(query, Kind::Song);
            right += usize::from(outcome.as_ref().is_ok_and(|played| played.track.to_lowercase().contains(&expected.to_lowercase())));
            eprintln!("{query}: {outcome:?} in {} ms | in front: {} | minimized: {:?}", started.elapsed().as_millis(), front(), spotify_window().map(|w| w.minimized));
            std::thread::sleep(Duration::from_millis(1500));
        }
        eprintln!("=== {right} of {}", songs.len());
        if crate::media::platform::state().unwrap().is_some_and(|state| state.is_playing()) {
            eprintln!("pause: {:?}", crate::media::platform::control("toggle"));
        }
        eprintln!("end, in front: {} | minimized: {:?}", front(), spotify_window().map(|w| w.minimized));
    }

}
