//! What NOVA Live does at once, without asking the AI: a fixed set of plain
//! commands. Everything else, and anything that sends, deletes, buys or types
//! into a terminal, goes to the AI, which asks as always.

use super::count;
use super::dictate::{self, Typed};
use super::{names, places};

/// A web site NOVA Live knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub name: &'static str,
    pub home: &'static str,
    /// `{}` is the query; none: the site has no search page NOVA can open.
    pub search: Option<&'static str>,
}

/// Names as they are said, and how the recognition sometimes writes them.
const SITES: &[(&[&str], Site)] = &[
    (&["youtube", "you tube", "yt", "jutub", "youtub"], Site { name: "YouTube", home: "https://www.youtube.com/", search: Some("https://www.youtube.com/results?search_query={}") }),
    (&["pinterest", "pinterist", "pinteres", "pin interest", "pinterest de"], Site { name: "Pinterest", home: "https://www.pinterest.de/", search: Some("https://www.pinterest.de/search/pins/?q={}") }),
    (&["google", "gugel", "googel"], Site { name: "Google", home: "https://www.google.com/", search: Some("https://www.google.com/search?q={}") }),
    (&["google maps", "maps", "karten"], Site { name: "Google Maps", home: "https://www.google.com/maps", search: Some("https://www.google.com/maps/search/{}") }),
    (&["amazon", "amazone", "amazon de"], Site { name: "Amazon", home: "https://www.amazon.de/", search: Some("https://www.amazon.de/s?k={}") }),
    (&["ebay", "e bay"], Site { name: "eBay", home: "https://www.ebay.de/", search: Some("https://www.ebay.de/sch/i.html?_nkw={}") }),
    (&["wikipedia", "wiki"], Site { name: "Wikipedia", home: "https://de.wikipedia.org/", search: Some("https://de.wikipedia.org/w/index.php?search={}") }),
    (&["twitch"], Site { name: "Twitch", home: "https://www.twitch.tv/", search: Some("https://www.twitch.tv/search?term={}") }),
    (&["reddit", "redit"], Site { name: "Reddit", home: "https://www.reddit.com/", search: Some("https://www.reddit.com/search/?q={}") }),
    (&["netflix"], Site { name: "Netflix", home: "https://www.netflix.com/", search: Some("https://www.netflix.com/search?q={}") }),
    (&["tiktok", "tik tok", "tick tock"], Site { name: "TikTok", home: "https://www.tiktok.com/", search: Some("https://www.tiktok.com/search?q={}") }),
    (&["instagram", "insta"], Site { name: "Instagram", home: "https://www.instagram.com/", search: Some("https://www.instagram.com/explore/search/keyword/?q={}") }),
    (&["github", "git hub"], Site { name: "GitHub", home: "https://github.com/", search: Some("https://github.com/search?q={}") }),
    (&["twitter", "x", "x com"], Site { name: "X", home: "https://x.com/", search: Some("https://x.com/search?q={}") }),
    (&["gmail", "google mail"], Site { name: "Gmail", home: "https://mail.google.com/", search: Some("https://mail.google.com/mail/u/0/#search/{}") }),
    (&["chatgpt", "chat gpt"], Site { name: "ChatGPT", home: "https://chatgpt.com/", search: None }),
    (&["store", "microsoft store", "windows store", "app store", "ms store"], Site { name: "Microsoft Store", home: "ms-windows-store://home", search: Some("ms-windows-store://search/?query={}") }),
    (&["google bilder", "bildersuche"], Site { name: "Google Bilder", home: "https://images.google.com/", search: Some("https://www.google.com/search?udm=2&q={}") }),
    (&["spotify web", "open spotify"], Site { name: "Spotify", home: "https://open.spotify.com/", search: Some("https://open.spotify.com/search/{}") }),
];

pub fn site(name: &str) -> Option<Site> {
    let name = name.trim();
    SITES.iter().find(|(names, _)| names.contains(&name)).map(|(_, site)| *site)
}

pub fn site_names() -> impl Iterator<Item = &'static str> {
    SITES.iter().map(|(names, _)| names[0])
}

/// Where a search can go by name: the sites, and pages that are apps as well ("Such auf Spotify nach …").
fn place_to_search(name: &str) -> Option<Site> {
    let name = page_name(name);
    site(name).or_else(|| names::page(name)).filter(|site| site.search.is_some() || self::site(name).is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Ends NOVA Live.
    Stop,
    /// "Stopp" while NOVA does nothing: about the music, the numbers, or nothing at all.
    Halt,
    /// A known site, a web address or an app.
    Open(String),
    /// On a named site, or else where the user is.
    Search { query: String, site: Option<Site> },
    Scroll(Scroll),
    /// Browser tabs and pages: keys go to the browser in front only.
    Browser(BrowserMove),
    /// So many tabs further (or back).
    Tabs(i32),
    /// The browser's tab by its place from the left.
    Tab(u32),
    /// `media_control` actions: volume and what plays.
    Media(&'static str),
    Volume(Level),
    Brightness(Level),
    /// A window by its app or title; empty: the one in front.
    Close(String),
    /// Brings an open app to the front, or opens it.
    SwitchTo(String),
    /// Like `Close`: empty is the window in front.
    Window { name: String, how: WindowMove },
    /// Keys for the window in front, and what to say about them.
    Press { keys: String, did: String },
    /// A button, link or entry by its name; empty: wherever the pointer is.
    Click { name: String, how: Hand },
    /// Puts a number on everything that can be clicked, or takes them away.
    Numbers(bool),
    /// From now on everything said is written down.
    Dictation,
    Type(Typed),
    /// The last command once more; if there is none to repeat, this.
    Again(Option<Box<Command>>),
    Tell(Fact),
    /// Seconds; none: the running ones are called off.
    Timer(Option<u64>),
    /// Into the folder Bilder\\Screenshots, as Windows does it.
    Screenshot,
}

/// Percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    To(u32),
    By(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMove {
    Minimize,
    Maximize,
    Restore,
    FullScreen,
    LeftHalf,
    RightHalf,
    OtherScreen,
    /// The window that was in front before.
    Previous,
    /// Everything out of the way.
    Desktop,
}

/// Which click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Left,
    Double,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Time,
    Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    Down,
    Up,
    /// "Ein bisschen runter".
    BitDown,
    BitUp,
    /// "Viel weiter runter".
    FarDown,
    FarUp,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserMove {
    NewTab,
    NextTab,
    PreviousTab,
    CloseTab,
    ReopenTab,
    Back,
    Forward,
    Reload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Fast(Command),
    /// For the AI (with its confirmations).
    Ai,
    /// Nothing to do: a cough, "äh", the wake word alone.
    Nothing,
}

/// Words that never take the fast path: they send, delete, buy or command.
const CAREFUL: &[&str] = &[
    "schick", "send", "senden", "sende", "verschick", "post", "teil", "lösch", "loesch", "entfern", "delete", "remove", "kauf", "bestell", "bezahl", "zahl", "überweis", "buy", "order",
    "terminal", "konsole", "powershell", "cmd", "kommandozeile", "eingabeaufforderung", "befehl", "install", "deinstall", "formatier", "herunterfahren", "neustart", "neu starten", "abmelden",
];
/// Those of them that count in a search too: "Such nach Autoteilen" buys and shares nothing.
const COMMAND_LINES: &[&str] = &["terminal", "konsole", "powershell", "cmd", "kommandozeile", "eingabeaufforderung"];

/// Lower case, letters, digits, dots and spaces; the wake word and politeness cut off.
pub fn normalize(text: &str) -> String {
    let lower = text.to_lowercase().replace(['’', '\''], "");
    let kept: String = lower.chars().map(|c| if c.is_alphanumeric() || c == '.' { c } else { ' ' }).collect();
    let mut words: Vec<&str> = kept.split_whitespace().map(|w| w.trim_end_matches('.')).filter(|w| !w.is_empty()).collect();
    loop {
        let before = words.len();
        while matches!(words.first(), Some(&("hey" | "hallo" | "ok" | "okay" | "nova" | "heinova" | "hainova" | "heynova" | "bitte" | "mal" | "äh" | "ähm" | "also" | "und" | "jetzt"))) {
            words.remove(0);
        }
        while matches!(words.last(), Some(&("bitte" | "nova" | "mal" | "danke" | "jetzt"))) {
            words.pop();
        }
        if words.len() == before {
            break;
        }
    }
    // "Öffne bitte den Store", "Such mal schnell nach …": politeness inside a command too.
    words.retain(|w| *w != "bitte");
    // "Öffner Pint" was "Öffne Paint".
    if words.len() > 1 && matches!(words[0], "öffner" | "öffnet" | "offne" | "öffen" | "eröffne") {
        words[0] = "öffne";
    }
    if let Some((_, verb)) = words.first().and_then(|first| VERBS_AS_ONE.iter().find(|(said, _)| said == first)) {
        words[0] = verb;
    }
    // "Neuer Tap", "Tap zu": what the recognizer makes of "Tab".
    if words.first().is_some_and(|first| !SEARCH_VERBS.contains(first)) {
        for word in words.iter_mut() {
            match *word {
                "tap" | "täb" => *word = "tab",
                "taps" | "täbs" => *word = "tabs",
                _ => {}
            }
        }
    }
    let mut at = 1;
    while words.len() > 2 && at < words.len() - 1 {
        match words[at] {
            soft if SOFT_WORDS.contains(&soft) => {
                words.remove(at);
            }
            "mir" | "uns" => at += 1,
            _ => break,
        }
    }
    polite(&words.join(" "))
}

/// Verbs of commands in their other forms, as one.
const VERBS_AS_ONE: &[(&str, &str)] = &[("scrolle", "scroll"), ("scrol", "scroll"), ("skroll", "scroll"), ("klicke", "klick"), ("klickt", "klick"), ("drücke", "drück"), ("wechsle", "wechsel"), ("wechsele", "wechsel"), ("minimiere", "minimier"), ("maximiere", "maximier"), ("stelle", "stell"), ("mache", "mach"), ("wähle", "wähl"), ("kopiere", "kopier"), ("markiere", "markier"), ("pausiere", "pausier")];

/// Said between a command's verb and what it is about.
const SOFT_WORDS: &[&str] = &["mal", "doch", "kurz", "schnell", "einfach", "eben", "gleich", "jetzt"];

/// Asked rather than told: "Kannst du YouTube öffnen?", "Ich will nach Minecraft suchen".
const ASKING: &[&str] = &["kannst du ", "könntest du ", "kannste ", "würdest du ", "magst du ", "ich will ", "ich möchte ", "ich würde gern ", "ich würde gerne "];
/// The verb at the end of such a question, and the command it makes: before and after the rest.
const AS_COMMAND: &[(&str, &str, &str)] = &[
    ("öffnen", "öffne", ""), ("starten", "starte", ""), ("aufmachen", "mach", " auf"), ("suchen", "such", ""), ("googeln", "google", ""),
    ("zeigen", "zeig mir", ""), ("schließen", "schließ", ""), ("zumachen", "mach", " zu"), ("beenden", "beende", ""), ("klicken", "klick", ""), ("drücken", "drück", ""), ("minimieren", "minimier", ""), ("maximieren", "maximier", ""), ("wechseln", "wechsel", ""),
];

/// "kannst du mir youtube öffnen" → "öffne youtube"; anything else as it is.
fn polite(said: &str) -> String {
    let unchanged = || said.to_string();
    if said.contains(" und ") || said.contains(" dann ") {
        return unchanged();
    }
    let Some(rest) = ASKING.iter().find_map(|a| said.strip_prefix(a)) else { return unchanged() };
    let mut words: Vec<&str> = rest.split(' ').collect();
    while words.first().is_some_and(|w| *w == "mir" || SOFT_WORDS.contains(w)) {
        words.remove(0);
    }
    // "Kannst du lauter machen?", "Kannst du runter scrollen?"
    let rest = words.join(" ");
    if fixed(&rest).or_else(|| measured(&rest)).is_some() {
        return rest;
    }
    let Some(last) = words.pop() else { return unchanged() };
    match AS_COMMAND.iter().find(|(asked, ..)| *asked == last) {
        Some((_, verb, after)) if !words.is_empty() => format!("{verb} {}{after}", words.join(" ")),
        _ => unchanged(),
    }
}

/// One phrase can hold several commands: "Öffne Pinterest und such nach Porsche".
/// Only when every part is one NOVA Live knows; otherwise the whole phrase is one.
pub fn parse_all(text: &str) -> Vec<Parsed> {
    // "Schreib Tom und Jerry": all of it is to be written.
    if dictate::typed(text).is_some() {
        return vec![parse(text)];
    }
    let said = normalize(text);
    let mut parts: Vec<Parsed> = said.split(" und dann ").flat_map(|p| p.split(" dann ")).flat_map(|p| p.split(" und ")).map(parse).collect();
    // What is typed after something opened needs that to be there first: the AI looks.
    if parts.len() < 2 || !parts.iter().all(|p| matches!(p, Parsed::Fast(command) if !matches!(command, Command::Type(_) | Command::Dictation))) {
        return vec![parse(text)];
    }
    // "Öffne Pinterest und such nach …": straight to Pinterest's search.
    let mut merged: Vec<Parsed> = Vec::new();
    for part in parts.drain(..) {
        if let (Some(Parsed::Fast(Command::Open(name))), Parsed::Fast(Command::Search { query, site: None })) = (merged.last(), &part) {
            // Spotify as well: its search opens it.
            if let Some(site) = site(name).or_else(|| (name == "spotify").then(|| place_to_search(name))?).filter(|s| s.search.is_some()) {
                let query = query.clone();
                merged.pop();
                merged.push(Parsed::Fast(Command::Search { query, site: Some(site) }));
                continue;
            }
        }
        merged.push(part);
    }
    merged
}

/// The site a browser window shows, by its title ("Porsche – Pinterest – Opera"). Pages say what
/// they belong to at the beginning or at the end; "Amazon baut ein Rechenzentrum" is a newspaper's.
pub fn site_in_title(title: &str) -> Option<Site> {
    const BROWSERS: &[&str] = &["google chrome", "microsoft edge", "opera", "opera gx", "mozilla firefox", "firefox", "brave", "vivaldi", "arc"];
    // The label's "(chrome)", and the zero-width space Edge has in its name.
    let title = title.to_lowercase().replace('\u{200b}', "");
    let title = title.rfind(" (").filter(|_| title.ends_with(')')).map_or(title.as_str(), |at| &title[..at]);
    let mut parts: Vec<&str> = title.split(['–', '—', '|', '·']).flat_map(|p| p.split(" - ")).map(str::trim).filter(|p| !p.is_empty()).collect();
    // Edge names the profile too: "… - Persönlich - Microsoft Edge".
    let browser = parts.iter().rposition(|p| BROWSERS.contains(p));
    if let Some(at) = browser.filter(|at| *at > 0) {
        let edge = parts[at] == "microsoft edge";
        parts.truncate(at);
        if edge && parts.len() > 1 && (parts.last().is_some_and(|p| matches!(*p, "persönlich" | "personal" | "arbeit" | "work" | "inprivate") || p.starts_with("profil"))) {
            parts.pop();
        }
    }
    let ends = |part: &str, name: &str| part.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', ':']) || matches!(rest, " suche" | " search" | " shopping"));
    let named = |part: &str| SITES.iter().map(|(_, site)| *site).chain(names::pages()).filter(|site| site.name.len() > 2 && ends(part, &site.name.to_lowercase())).max_by_key(|site| site.name.len());
    parts.last().and_then(|part| named(part)).or_else(|| parts.first().and_then(|part| named(part)))
}

pub fn parse(text: &str) -> Parsed {
    match understood(text) {
        // "Mal weiter" is no next song, and "Mal ein neues Fenster" belongs to a house.
        Parsed::Fast(command) if paints(text) && (matches!(command, Command::Window { .. } | Command::Press { .. } | Command::Tab(_) | Command::Tabs(_) | Command::Again(Some(_))) || fits_a_picture(text, &command)) => Parsed::Ai,
        parsed => parsed,
    }
}

fn understood(text: &str) -> Parsed {
    let said = normalize(text);
    if said.is_empty() || said.chars().count() < 2 {
        return Parsed::Nothing;
    }
    if is_stop(&said) {
        return Parsed::Fast(Command::Stop);
    }
    // "Hey NOVA, live" once more: it is on already.
    if is_live_start(&said) {
        return Parsed::Nothing;
    }
    if dictate::begins(&said) {
        return Parsed::Fast(Command::Dictation);
    }
    // Only words for a text field, so what they say doesn't matter here.
    if let Some(typed) = dictate::typed(text) {
        return Parsed::Fast(Command::Type(typed));
    }
    if let Some(on) = numbers(&said) {
        return Parsed::Fast(Command::Numbers(on));
    }
    let words: Vec<&str> = said.split(' ').collect();
    let careful = if SEARCH_VERBS.contains(&words[0]) && !words.contains(&"und") { COMMAND_LINES } else { CAREFUL };
    if words.iter().any(|w| careful.iter().any(|c| w.starts_with(c))) {
        return Parsed::Ai;
    }
    if let Some(command) = fixed(&said).or_else(|| fixed(&light(&said)?)).or_else(|| measured(&said)) {
        return Parsed::Fast(command);
    }
    if is_halt(&said) || matches!(said.as_str(), "ende" | "beenden") {
        return Parsed::Fast(Command::Halt);
    }
    // Said into the room: nothing to do, and nothing for the AI.
    if matches!(said.as_str(), "fertig" | "danke schön" | "dankeschön" | "vielen dank") {
        return Parsed::Nothing;
    }
    if let Some(command) = window(&said).or_else(|| close(&said)).or_else(|| click(&said)) {
        return Parsed::Fast(command);
    }
    if let Some((site, query)) = search(&said) {
        return match query {
            Some(query) => Parsed::Fast(Command::Search { query, site }),
            // "Such auf YouTube" without words: just the site.
            None => site.map_or(Parsed::Ai, |s| Parsed::Fast(Command::Open(s.name.to_lowercase()))),
        };
    }
    if let Some(name) = switch(&said) {
        return Parsed::Fast(Command::SwitchTo(name));
    }
    if let Some(name) = open(&said) {
        return Parsed::Fast(Command::Open(name));
    }
    Parsed::Ai
}

/// How the recognizer writes "live" (measured with NOVA's own voice: "Laif" → "Live",
/// "Leif" → "Life", "Hey Nova, live" → "Heinova, live").
const LIVE_WORDS: &[&str] = &["live", "life", "leif", "laif", "lajf", "lyfe", "livemodus", "lifemodus"];
/// Words that may stand around it in a request to start it.
const LIVE_FILLERS: &[&str] = &[
    "hey", "hallo", "hi", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "jetzt", "doch", "du", "ich", "will", "möchte", "würde", "gern", "gerne", "kannst", "könntest", "den", "die", "das", "dem", "der", "einen", "in", "im", "zum", "zur", "modus", "mode", "an", "ein", "starte", "start", "starten", "aktiviere", "aktivieren", "mach", "mache", "machen", "schalt", "schalte", "schalten", "einschalten", "geh", "gehe", "gehen", "go", "wechsel", "wechsle", "wechseln", "geht", "los", "lass", "uns", "nach", "auf", "äh", "ähm", "also", "und",
    "öffne", "öffnen", "oeffne", "anmachen", "anschalten", "beginne", "beginnen", "mir", "dich",
];

/// "Live", "Hey NOVA, live", "Starte bitte den Live-Modus", "Kannst du in den Live-Modus gehen":
/// a short request with "live" in it and nothing else that means something. "Spiel Live-Musik"
/// or "Zeig mir Live-Videos" are something else and go on as usual.
pub fn is_live_start(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words = live_words(&lower);
    if words.is_empty() || words.len() > 8 {
        return false;
    }
    // A single letter is the recognizer's noise ("D life").
    let plain = words.iter().any(|w| LIVE_WORDS.contains(w)) && words.iter().all(|w| LIVE_WORDS.contains(w) || LIVE_FILLERS.contains(w) || w.chars().count() == 1);
    plain || live_misheard(&words)
}

/// The words of a phrase in lower case. "Novalive", "NovaLive": the recognizer also writes both
/// words as one.
fn live_words(lower: &str) -> Vec<&str> {
    let apart = |word| ["nova", "nowa", "nofa"].iter().find(|name| str::strip_prefix(word, **name).is_some_and(|live| LIVE_WORDS.contains(&live))).map_or(["", word], |name| [name, &word[name.len()..]]);
    lower.split(|c: char| !c.is_alphanumeric()).flat_map(apart).filter(|w| !w.is_empty()).collect()
}

/// What "NOVA" becomes in front of "Live" (measured 2026-12-21 with NOVA's own voice: "Öffne nur
/// live", "Öffnen nur bei live", "Öffne Manova Live"; Luca heard "kann ich nicht öffnen" then).
const NAME_MISHEARD: &[&str] = &["nur", "nora", "noah", "noa", "nover", "nower", "nowa", "nofa", "nuva", "nova", "novar", "nowar", "norwa", "nava", "manova", "innova", "inova", "genova"];
const OPENS: &[&str] = &["öffne", "öffnen", "öffnet", "offne", "offen", "oeffne", "starte", "start", "starten", "aktiviere", "mach"];
/// About NOVA Live, or to end it: not to start it.
const NOT_NOW: &[&str] = &["nicht", "nie", "kein", "keine", "ohne", "aus", "zu", "beende", "beenden", "stopp", "stop", "stoppe", "schließ", "schließe", "schließen", "verlasse", "was", "wie", "wann", "wo", "wer", "warum", "wieso", "ist", "war", "hat", "über", "von", "erzähl", "erklär", "what", "how", "about", "is"];

/// "Öffne manu live", "Öffnen nur wir live": something to open that is "live" and that nobody
/// knows. Only asked once no site, app or game has that name; then NOVA Live is what was meant.
pub fn perhaps_live(name: &str) -> bool {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let [before @ .., last] = words.as_slice() else { return false };
    // "Twitch live" is about Twitch.
    LIVE_WORDS.contains(last) && (1..=3).contains(&before.len()) && !before.iter().any(|w| NOT_NOW.contains(w) || w.chars().any(|c| c.is_ascii_digit())) && site(&before.join(" ")).is_none()
}

/// "NOVA Live" as the recognizer mangles it, with "Live" as the last thing said (but for "Modus",
/// "auf", "öffnen").
fn live_misheard(words: &[&str]) -> bool {
    let mut words = words;
    while let [rest @ .., "modus" | "mode" | "auf" | "an" | "öffnen" | "starten" | "bitte"] = words {
        words = rest;
    }
    let [before @ .., last] = words else { return false };
    let mut before = before;
    // What is left of the name's second syllable.
    if let [rest @ .., name, "bei" | "ver" | "wer" | "war" | "va" | "wa" | "over"] = before {
        if NAME_MISHEARD.contains(name) {
            before = &before[..rest.len() + 1];
        }
    }
    let [others @ .., name] = before else { return false };
    if !NAME_MISHEARD.contains(name) || others.iter().any(|w| NOT_NOW.contains(w)) {
        return false;
    }
    let live = LIVE_WORDS.contains(last);
    let opens = others.iter().any(|w| OPENS.contains(w));
    let known = others.iter().all(|w| OPENS.contains(w) || LIVE_FILLERS.contains(w) || *w == "mir" || w.chars().count() == 1);
    if name.ends_with("nova") {
        // The name is clear, so little is needed of the rest: "Öffne Nova Leibe", "Hi Nova. If the Nova Live."
        let nearly = last.chars().count() <= 5 && ["la", "le", "li", "ly"].iter().any(|start| last.starts_with(start));
        return (live && others.len() <= 4) || (nearly && opens && known);
    }
    live && known && (opens || others.is_empty())
}

/// "Öffne Paint und mal ein Haus": what opens is done at once, the AI gets the rest. The
/// opening, if the phrase begins with one and goes on.
pub fn lead(text: &str) -> Option<Command> {
    const BREAKS: &[&str] = &[" und dann ", " und ", " dann ", ", ", ". ", "! ", "? "];
    // Lower case for these letters only, so every place stays where it is.
    let lower = text.to_ascii_lowercase();
    let at = BREAKS.iter().filter_map(|b| lower.find(b)).min()?;
    // The rest has to say something ("Öffne Paint, bitte" is the opening alone).
    if normalize(text.get(at + 1..)?).chars().count() < 3 {
        return None;
    }
    match parse(text.get(..at)?) {
        Parsed::Fast(command @ Command::Open(_)) => Some(command),
        _ => None,
    }
}

/// "Stopp" also stands for what plays; "Warte" and "Fertig" only for NOVA.
pub fn stops_sound(text: &str) -> bool {
    normalize(text).split(' ').any(|w| matches!(w, "stopp" | "stop" | "halt" | "aus" | "anhalten"))
}

/// Whether what is asked needs a look at the screen: the AI gets a picture along with the
/// words then, instead of having to ask for one first.
pub fn about_the_screen(text: &str) -> bool {
    const SAYS_SO: &[&str] = &[
        "klick", "drück", "drueck", "zeichn", "male", "tipp", "wähl", "markier", "zieh", "verschieb", "füll", "bildschirm", "button", "knopf", "schaltfläche", "siehst", "schau", "guck", "hier", "oben", "unten", "links", "rechts",
    ];
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // "Mal ein Haus" is the verb, "Mach mal lauter" isn't.
    words.iter().any(|w| SAYS_SO.iter().any(|s| w.starts_with(s))) || words.windows(2).any(|pair| pair[0] == "mal" && (ARTICLES.contains(&pair[1]) || matches!(pair[1], "mir" | "noch" | "darin" | "da")))
}

/// "Mal" as the verb ("Mal ein Haus", "Mal weiter"), not the little word ("Mal lauter").
fn paints(text: &str) -> bool {
    let lower = text.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "hey" | "nova" | "ok" | "okay" | "und" | "dann" | "jetzt" | "bitte" | "ja" | "also"));
    match words.next() {
        Some("male" | "zeichne") => true,
        Some("mal") => words.next().is_some_and(|next| ARTICLES.contains(&next) || matches!(next, "mir" | "uns" | "weiter")),
        _ => false,
    }
}

/// What can be about the picture as well while that is in front, and then is: "Mach es kleiner",
/// "Heller", "Schieb das Haus nach links", "Alles weg", "Zurück". Not where the window or the screen is named.
pub fn fits_a_picture(text: &str, command: &Command) -> bool {
    const OTHERS: &[&str] = &["fenster", "bildschirm", "monitor", "display", "helligkeit", "bildschirmhelligkeit", "desktop", "zoom", "seite", "ansicht", "app", "programm", "browser", "tab"];
    // "Die Fenster" are those of the house: the program has one.
    if normalize(text).replace("die fenster", "").split(' ').any(|w| OTHERS.contains(&w) || w.starts_with("minimier") || w.starts_with("maximier")) {
        return false;
    }
    match command {
        Command::Window { how, .. } => matches!(how, WindowMove::Minimize | WindowMove::Maximize | WindowMove::LeftHalf | WindowMove::RightHalf | WindowMove::Desktop),
        // The last one is "Nächstes Bild".
        Command::Press { keys, did } => matches!((keys.as_str(), did.as_str()), ("ctrl+numplus" | "ctrl+numminus", _) | ("right", "Weiter")),
        Command::Brightness(Level::By(_)) => true,
        // The browser behind Paint would come up and leave its page.
        Command::Browser(BrowserMove::Back) => true,
        _ => false,
    }
}

/// "Weiter" after such a wish means the song.
pub fn about_sound(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    ["spiel", "musik", "lied", "song", "titel", "album", "playlist", "podcast", "video", "youtube", "spotify", "lauter", "leiser"].iter().any(|word| wish.contains(word))
}

/// "Stopp", "Halt", "Hör auf": what NOVA is doing right now, not Live itself.
pub fn is_halt(text: &str) -> bool {
    let said = normalize(text);
    let mut words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "nova" | "hey" | "nein" | "bitte" | "ok" | "okay" | "sofort" | "mal" | "jetzt" | "und")).collect();
    words.dedup();
    matches!(words.join(" ").as_str(), "stopp" | "stop" | "stoppen" | "halt" | "halt stopp" | "halt stop" | "halt an" | "anhalten" | "warte" | "abbrechen" | "abbruch" | "brich ab" | "brich das ab" | "hör auf" | "hör auf damit" | "aufhören" | "lass das" | "lass es" | "vergiss es" | "vergiss das" | "schluss" | "aus")
}

/// "Stopp", "Live beenden": NOVA is to be quiet, also in the middle of a reply it reads aloud.
pub fn enough(text: &str) -> bool {
    // "Tschüss!" may as well be NOVA's own voice, out of the speakers.
    is_halt(text) || (parse_all(text) == [Parsed::Fast(Command::Stop)] && normalize(text).split(' ').any(|w| matches!(w, "live" | "mikrofon")))
}

/// What words heard while NOVA works on something are for.
#[derive(Debug, Clone, PartialEq)]
pub enum Meanwhile {
    /// Talk in the room, a video, a remark: NOVA goes on.
    Nothing,
    /// A wish: it comes after what NOVA does now.
    After,
    /// "Nein, mal eine Katze": the work stops, this instead.
    Instead(String),
    /// Live ends.
    End,
}

/// How a wish begins.
const WISHES: &[&str] = &[
    "mach", "mal", "zeichne", "zeichen", "schreib", "öffne", "start", "spiel", "such", "stell", "setz", "füg", "nimm", "klick", "geh", "schließ", "schliess", "lösch", "entfern", "änder", "zeig", "sag", "lies", "füll", "färb", "tipp", "speicher", "druck", "kopier", "verschieb",
    "schick", "bring", "leg", "schalt", "radier", "wechsel", "wechsle", "dreh", "erstell", "bau", "pack", "häng", "ersetz", "scroll", "beend", "minimier", "maximier",
];

/// NOVA's microphone stays open while it works, and a sentence from a video must not end a
/// drawing halfway. So: wishes wait their turn, and only a plain no takes its place.
pub fn meanwhile(text: &str) -> Meanwhile {
    let said = text.to_lowercase();
    let mut words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let is_live = live_words(&said).iter().any(|w| LIVE_WORDS.contains(w) || matches!(*w, "mikrofon" | "mikrophon" | "mikro"));
    if is_live && is_stop(&normalize(text)) {
        return Meanwhile::End;
    }
    let fillers = |w: &str| matches!(w, "hey" | "nova" | "ok" | "okay" | "und" | "dann" | "danach" | "jetzt" | "bitte" | "ja" | "aber" | "also" | "ach" | "äh" | "ähm" | "noch" | "auch" | "gleich" | "lieber" | "sondern");
    let mut no = false;
    while let Some(first) = words.first().copied() {
        if matches!(first, "nein" | "nee" | "ne" | "nö" | "stopp" | "stop" | "halt" | "quatsch" | "falsch") {
            no = true;
        } else if !fillers(first) {
            break;
        }
        words.remove(0);
    }
    let rest = words.join(" ");
    // "Mal sehen", "Mach weiter so": nothing to do.
    if words.len() < 2 || ["mal sehen", "mal gucken", "mal schauen", "mal kucken", "mach weiter", "mach mal weiter", "mach schnell", "mach hin", "mach ruhig", "sag mal", "geht "].iter().any(|idle| rest.starts_with(idle)) {
        return Meanwhile::Nothing;
    }
    let wish = WISHES.iter().any(|w| words[0].starts_with(w)) || ["kannst du ", "könntest du ", "kannste ", "ich will ", "ich möchte ", "ich hätte gern", "mit einem ", "mit einer ", "ohne "].iter().any(|w| rest.starts_with(w));
    match (wish, no) {
        (true, true) => Meanwhile::Instead(rest),
        (true, false) => Meanwhile::After,
        (false, _) => Meanwhile::Nothing,
    }
}

/// Words around an answer that change nothing about it.
const AROUND_AN_ANSWER: &[&str] = &[
    "hey", "nova", "bitte", "danke", "mal", "doch", "jetzt", "aber", "und", "also", "dann", "einfach", "lieber", "ruhig", "es", "das", "sie", "ihn", "ihm", "ihr", "die", "den", "mail", "nachricht", "bild", "ich", "du", "will", "möchte", "auf", "fall", "darfst", "ab", "los", "raus",
];

/// Said while a question of NOVA's waits for a click: yes, no, or nothing of the kind. "Ja, schick
/// sie ab" is an answer and no wish for afterwards.
pub fn answers(text: &str) -> Option<bool> {
    let said = text.to_lowercase();
    let (mut yes, mut no) = (false, false);
    for word in said.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        match word {
            "ja" | "jo" | "jap" | "jep" | "jawohl" | "klar" | "genau" | "gern" | "gerne" | "ok" | "okay" | "passt" | "richtig" => yes = true,
            "nein" | "nee" | "ne" | "nö" | "nicht" | "keinen" | "ablehnen" | "abgelehnt" | "niemals" => no = true,
            "mach" | "machs" | "tu" | "tus" | "schick" | "schicke" | "schicken" | "abschicken" | "senden" | "sende" | "absenden" | "erlaub" | "erlaube" | "erlauben" | "erlaubt" | "bestätige" | "bestätigen" => yes = true,
            word if AROUND_AN_ANSWER.contains(&word) => {}
            _ => return None,
        }
    }
    if no { Some(false) } else { yes.then_some(true) }
}

/// Ends NOVA Live: by its name, the microphone's, or a goodbye. A bare "Stopp" is about what
/// NOVA does (`is_halt`): said a moment after it was done, it used to end Live.
fn is_stop(said: &str) -> bool {
    let said = said.strip_prefix("danke ").unwrap_or(said);
    ends_live(said) || matches!(
        said,
        "live aus" | "live beenden" | "live stopp" | "live stop" | "live stoppen" | "live ende" | "live schließen" | "live ausschalten" | "live ausmachen" | "beende live" | "stopp live" | "stop live" | "schließ live" | "mach live aus" | "schalt live aus" | "live modus aus" | "live modus beenden" | "beende den live modus"
            | "livemodus aus" | "livemodus beenden" | "beende nova live" | "beende den livemodus" | "mikrofon aus" | "mikro aus" | "mach das mikrofon aus" | "mach das mikro aus" | "hör auf zuzuhören" | "hör nicht mehr zu" | "nicht mehr zuhören" | "tschüss" | "tschüs" | "das wars" | "das war s" | "das war es" | "das war alles" | "das wars für heute" | "schluss für heute" | "ciao" | "tschau" | "auf wiedersehen"
    )
}

/// "Mach NOVA Live aus", "Schließ NOVA Live", "Schalt dich aus", "Life beenden", "Du kannst
/// aufhören zuzuhören": a short request to end it, in whatever words, and nothing else that
/// means something ("Beende das Spiel live").
fn ends_live(said: &str) -> bool {
    const ENDS: &[&str] = &["aus", "beende", "beenden", "beendet", "stopp", "stop", "stoppe", "stoppen", "ende", "schließ", "schließe", "schließen", "ausschalten", "abschalten", "ausmachen", "zumachen", "verlasse", "verlassen"];
    const MICROPHONE: &[&str] = &["mikrofon", "mikrophon", "mikro"];
    const HEARS: &[&str] = &["zuhören", "zuzuhören", "mithören", "mitzuhören", "lauschen"];
    // "Live" once more, as the recognizer writes it right behind the name ("Öffne Nova Leibe").
    const NEARLY: &[&str] = &["leben", "lebe", "leib", "leibe", "liebe", "lief"];
    const BESIDE: &[&str] = &["wieder", "mehr", "nicht", "zu", "ab", "raus", "hör", "höre", "aufhören", "brauchst", "musst", "sofort"];
    let words = live_words(said);
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let nearly = words.windows(2).any(|pair| pair[0] == "nova" && NEARLY.contains(&pair[1]));
    let only_that = words.len() <= 8 && words.iter().all(|w| [ENDS, MICROPHONE, HEARS, BESIDE, LIVE_WORDS, LIVE_FILLERS, NAME_MISHEARD].iter().any(|list| list.contains(w)) || (nearly && NEARLY.contains(w)));
    // "Geh zu Live" isn't "Mach Live zu".
    let ends = has(ENDS) || words.last() == Some(&"zu");
    // "Schließ dich an" is something else.
    let dich = words.contains(&"dich") && !has(&["schließ", "schließe"]);
    only_that && ((ends && (has(LIVE_WORDS) || has(MICROPHONE) || nearly || dich)) || (dich && words.last() == Some(&"ab")) || (has(HEARS) && has(&["auf", "aufhören", "nicht", "stopp", "stop"])))
}

/// "Mach die Musik aus" and "Spiel das nächste Lied" are "Musik aus" and "nächste Lied".
fn light(said: &str) -> Option<String> {
    let words: Vec<&str> = said.split(' ').collect();
    let first = words.iter().position(|w| !matches!(*w, "mach" | "spiel" | "spiele" | "spring" | "geh" | "gehe" | "schalt" | "stell" | "dreh" | "zeig" | "mir" | "zum" | "zur" | "zu" | "die" | "das" | "den" | "der" | "ein" | "einen" | "eine" | "es"))?;
    let rest: Vec<&str> = words[first..].iter().filter(|w| !matches!(**w, "die" | "das" | "den" | "der" | "wieder" | "mal")).copied().collect();
    // "Mach weiter" is about the task before, not about the next song.
    let clear = rest.len() > 1 || matches!(rest.first(), Some(&("pause" | "vollbild" | "stumm" | "desktop")));
    (first > 0 || rest.len() < words.len()).then(|| rest.join(" ")).filter(|_| clear)
}

fn press(keys: &str, did: &str) -> Command {
    Command::Press { keys: keys.into(), did: did.into() }
}

fn fixed(said: &str) -> Option<Command> {
    use BrowserMove::*;
    let window = |how| Command::Window { name: String::new(), how };
    let again = |or: Option<Command>| Command::Again(or.map(Box::new));
    Some(match said {
        "runter" | "nach unten" | "scroll runter" | "scroll nach unten" | "weiter runter" | "noch weiter runter" | "scrollen" | "scroll" | "runter scrollen" | "nach unten scrollen" | "weiter nach unten" | "scroll weiter runter" | "scroll weiter nach unten" | "down" | "scroll down" => Command::Scroll(Scroll::Down),
        "hoch" | "rauf" | "nach oben" | "scroll hoch" | "scroll nach oben" | "weiter hoch" | "noch weiter hoch" | "hoch scrollen" | "nach oben scrollen" | "weiter nach oben" | "scroll weiter hoch" | "scroll weiter nach oben" | "up" | "scroll up" => Command::Scroll(Scroll::Up),
        "ganz nach oben" | "ganz oben" | "zum anfang" | "an den anfang" | "nach ganz oben" | "scroll ganz nach oben" | "scroll ganz hoch" | "ganz hoch" => Command::Scroll(Scroll::Top),
        "ganz nach unten" | "ganz unten" | "zum ende" | "ans ende" | "nach ganz unten" | "scroll ganz nach unten" | "scroll ganz runter" | "ganz runter" => Command::Scroll(Scroll::Bottom),
        "neuer tab" | "neuen tab" | "neues tab" | "tab auf" | "neuer tab auf" | "mach einen neuen tab auf" | "öffne einen neuen tab" | "öffne neuen tab" | "new tab" => Command::Browser(NewTab),
        "nächster tab" | "nächsten tab" | "tab weiter" | "nächstes tab" | "tab wechseln" | "wechsel den tab" | "wechsel tab" | "anderer tab" | "next tab" => Command::Browser(NextTab),
        "vorheriger tab" | "vorherigen tab" | "voriger tab" | "vorigen tab" | "letzter tab" | "letzten tab" | "tab zurück" | "vorheriges tab" | "previous tab" => Command::Browser(PreviousTab),
        "tab zu" | "tab schließen" | "schließ den tab" | "schließe den tab" | "schließ tab" | "schließ diesen tab" | "mach den tab zu" | "close tab" => Command::Browser(CloseTab),
        "tab wieder auf" | "tab wieder öffnen" | "letzten tab wieder auf" | "öffne den letzten tab wieder" | "öffne den tab wieder" | "mach den tab wieder auf" | "geschlossenen tab öffnen" => Command::Browser(ReopenTab),
        "zurück" | "geh zurück" | "gehe zurück" | "eine seite zurück" | "seite zurück" | "back" | "go back" => Command::Browser(Back),
        "vor" | "vorwärts" | "geh vor" | "eine seite vor" | "forward" => Command::Browser(Forward),
        "neu laden" | "aktualisieren" | "lade neu" | "lad neu" | "seite neu laden" | "lade die seite neu" | "lad die seite neu" | "seite aktualisieren" | "reload" => Command::Browser(Reload),
        "lauter" | "mach lauter" | "lauter machen" | "louder" => Command::Media("volume_up"),
        "leiser" | "mach leiser" | "leiser machen" | "quieter" => Command::Media("volume_down"),
        "stumm" | "ton aus" | "mute" | "stummschalten" => Command::Media("mute"),
        "ton an" | "unmute" | "ton wieder an" | "stumm aus" => Command::Media("unmute"),
        "pause" | "pausiere" | "pausier" | "pausieren" | "musik aus" | "musik stoppen" | "musik pausieren" | "musik anhalten" | "stopp die musik" | "stopp musik" | "stopp das video" | "stopp video" | "halt die musik an" | "halt musik an" | "halt das video an" | "halt video an" | "video aus" | "video stoppen" | "video pausieren" | "video anhalten"
        | "pausier die musik" | "pausier musik" | "pausier das video" | "pausier video" | "halt an" | "anhalten" => Command::Media("pause"),
        "weiterspielen" | "spiel weiter" | "spiele weiter" | "musik an" | "musik weiter" | "video weiter" | "lied weiter" | "play" | "abspielen" | "fortsetzen" => Command::Media("play"),
        "nächstes lied" | "nächste lied" | "nächsten lied" | "nächster song" | "nächsten song" | "nächster titel" | "nächsten titel" | "nächstes video" | "nächste video" | "nächsten video" | "überspringen" | "überspring das lied" | "überspring lied" | "überspring das" | "lied überspringen" | "anderes lied" | "skip" | "next" => Command::Media("next"),
        "vorheriges lied" | "vorherige lied" | "voriges lied" | "vorheriger song" | "vorherigen song" | "letztes lied" | "letzte lied" | "vorheriger titel" | "vorheriges video" | "lied zurück" => Command::Media("previous"),
        "minimieren" | "minimier" | "fenster klein" | "fenster kleiner" | "fenster minimieren" | "fenster weg" | "klein machen" => window(WindowMove::Minimize),
        "maximieren" | "maximier" | "fenster groß" | "fenster größer" | "fenster maximieren" | "groß machen" => window(WindowMove::Maximize),
        "fenster wiederherstellen" | "fenster normal" | "normale größe" | "stell das fenster wieder her" | "stell fenster her" => window(WindowMove::Restore),
        "vollbild" | "vollbildmodus" | "vollbild an" | "vollbild aus" | "vollbild beenden" | "vollbildmodus an" | "vollbildmodus aus" | "ganzer bildschirm" | "video groß" | "video vollbild" | "video in vollbild" | "fullscreen" | "full screen" => window(WindowMove::FullScreen),
        "fenster links" | "fenster nach links" | "fenster auf linke seite" | "fenster linke hälfte" | "fenster linke seite" => window(WindowMove::LeftHalf),
        "fenster rechts" | "fenster nach rechts" | "fenster auf rechte seite" | "fenster rechte hälfte" | "fenster rechte seite" => window(WindowMove::RightHalf),
        "anderer bildschirm" | "anderer monitor" | "fenster auf anderen bildschirm" | "fenster auf anderen monitor" | "auf den anderen bildschirm" | "auf den anderen monitor" | "auf anderen bildschirm" | "auf anderen monitor" | "fenster rüber" => window(WindowMove::OtherScreen),
        "nächstes fenster" | "nächste fenster" | "anderes fenster" | "fenster wechseln" | "wechsel das fenster" | "wechsel fenster" | "letztes fenster" | "letzte fenster" | "vorheriges fenster" | "voriges fenster" | "fenster davor" => window(WindowMove::Previous),
        "desktop" | "zeig desktop" | "zeig den desktop" | "zeig mir den desktop" | "desktop zeigen" | "desktop anzeigen" | "alles minimieren" | "minimier alles" | "minimier alle fenster" | "alle fenster minimieren" | "alles klein" | "alles weg" | "fenster weg alle" => window(WindowMove::Desktop),
        "enter" | "eingabetaste" | "return" => press("enter", "Enter"),
        "escape" | "esc" | "drück escape" | "menü zu" => press("esc", "Esc"),
        "leertaste" => press("space", "Leertaste"),
        "kopieren" | "kopier" | "kopier das" | "kopier es" | "das kopieren" | "copy" => press("ctrl+c", "Kopiert"),
        "einfügen" | "füg ein" | "füge ein" | "füg das ein" | "füge das ein" | "füg es ein" | "füge es ein" | "hier einfügen" | "das einfügen" | "paste" => press("ctrl+v", "Eingefügt"),
        "ausschneiden" | "schneid das aus" | "schneide das aus" | "das ausschneiden" => press("ctrl+x", "Ausgeschnitten"),
        "rückgängig" | "mach das rückgängig" | "mach es rückgängig" | "mach rückgängig" | "das rückgängig machen" | "rückgängig machen" | "undo" => press("ctrl+z", "Rückgängig"),
        "redo" | "wiederherstellen" | "stell das wieder her" => press("ctrl+y", "Wiederhergestellt"),
        "alles markieren" | "markier alles" | "alles auswählen" | "wähl alles aus" | "select all" => press("ctrl+a", "Alles markiert"),
        "speichern" | "speicher" | "speicher das" | "speichere das" | "speicher es" | "das speichern" | "abspeichern" | "speicher das ab" | "save" => press("ctrl+s", "Gespeichert"),
        "neues fenster" | "öffne ein neues fenster" | "neues fenster öffnen" => press("ctrl+n", "Neues Fenster"),
        "nächste seite" => press("pagedown", "Nächste Seite"),
        "nächste folie" | "nächstes bild" | "nächste bild" => press("right", "Weiter"),
        "vorherige folie" | "vorige folie" | "letzte folie" | "vorheriges bild" | "voriges bild" | "vorherige bild" => press("left", "Zurück"),
        "zoom rein" | "zoom ran" | "reinzoomen" | "ranzoomen" | "hineinzoomen" | "mach die schrift größer" | "schrift größer" | "seite größer" | "text größer" | "mach das größer" | "größer" | "größer machen" => press("ctrl+numplus", "Größer"),
        "zoom raus" | "rauszoomen" | "herauszoomen" | "mach die schrift kleiner" | "schrift kleiner" | "seite kleiner" | "text kleiner" | "mach das kleiner" | "kleiner" | "kleiner machen" => press("ctrl+numminus", "Kleiner"),
        "zoom zurücksetzen" | "zoom zurück" | "zoom normal" | "normaler zoom" => press("ctrl+0", "Normale Größe"),
        "screenshot" | "screenshot machen" | "mach einen screenshot" | "mach ein screenshot" | "bildschirmfoto" | "mach ein bildschirmfoto" | "bildschirmfoto machen" => Command::Screenshot,
        // `normalize` cuts "mal" off the end: "noch mal" arrives as "noch".
        "nochmal" | "nochmals" | "noch" | "noch einmal" | "noch eins" | "wiederholen" | "wiederhol das" | "mach das nochmal" | "das nochmal" | "das gleiche nochmal" => again(None),
        "noch mehr" | "mehr" | "noch weiter" | "noch ein stück" | "noch ein bisschen" | "ein bisschen mehr" | "noch etwas" | "scroll weiter" | "weiter scrollen" => again(Some(Command::Scroll(Scroll::Down))),
        "weiter" => again(Some(Command::Media("next"))),
        "wie spät ist es" | "wie spät ist es gerade" | "wie spät haben wir es" | "wie spät" | "wie viel uhr ist es" | "wieviel uhr ist es" | "uhrzeit" => Command::Tell(Fact::Time),
        "welcher tag ist heute" | "welchen tag haben wir heute" | "welches datum ist heute" | "welches datum haben wir heute" | "der wievielte ist heute" | "datum" => Command::Tell(Fact::Date),
        "timer aus" | "timer stopp" | "timer stoppen" | "timer abbrechen" | "timer beenden" | "stopp den timer" | "stopp timer" | "brich den timer ab" | "beende den timer" | "mach den timer aus" => Command::Timer(None),
        _ => return None,
    })
}

/// Commands with a size in them: "Lautstärke auf 30", "ein bisschen runter", "drei Tabs weiter".
fn measured(said: &str) -> Option<Command> {
    loudness(said).or_else(|| scrolled(said)).or_else(|| tabs(said)).or_else(|| timer(said)).or_else(|| keys(said))
}

const A_BIT: &[&str] = &["bisschen", "wenig", "etwas", "stück", "stückchen", "minimal", "bissl", "tick"];
const A_LOT: &[&str] = &["viel", "deutlich", "richtig", "weit", "ordentlich"];

fn only(words: &[&str], fine: &[&str]) -> bool {
    words.iter().all(|w| fine.contains(w) || A_BIT.contains(w) || A_LOT.contains(w) || count::number(w).is_some())
}

/// "Lautstärke auf 30 Prozent", "mach auf 50 Prozent", "viel lauter", "Musik um 20 leiser",
/// "volle Lautstärke", and the same for the screen's brightness.
fn loudness(said: &str) -> Option<Command> {
    const SOUND: &[&str] = &["lautstärke", "ton", "musik", "sound", "volume", "video", "lied"];
    const LIGHT: &[&str] = &["helligkeit", "bildschirmhelligkeit"];
    const SCREEN: &[&str] = &["bildschirm", "monitor", "display"];
    const AROUND: &[&str] = &["mach", "stell", "setz", "setze", "dreh", "drehe", "regel", "die", "den", "das", "der", "es", "auf", "um", "prozent", "ein", "noch", "machen", "stellen", "von", "wieder", "bitte", "ganz", "volle", "voll", "maximum", "maximale", "halbe", "hälfte", "die", "runter", "hoch", "rauf", "höher", "niedriger", "lauter", "leiser", "laut", "leise", "heller", "dunkler", "hell", "dunkel"];
    let words: Vec<&str> = said.split(' ').collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let sound = has(SOUND) || has(&["lauter", "leiser", "laut", "leise"]);
    let light = has(LIGHT) || has(&["heller", "dunkler"]) || (has(SCREEN) && has(&["hell", "dunkel"]));
    let every: Vec<&str> = [SOUND, LIGHT, SCREEN, AROUND].concat();
    if words.len() > 9 || sound && light || !only(&words, &every) {
        return None;
    }
    // "ein" is a word around it here, not a one.
    let amount = words.iter().filter(|w| !matches!(**w, "ein" | "eine" | "einen")).find_map(|w| count::number(w)).filter(|n| *n <= 100);
    let up = has(&["lauter", "heller", "hoch", "rauf", "höher"]);
    let down = has(&["leiser", "dunkler", "runter", "niedriger"]);
    let wrap = |level| if light { Command::Brightness(level) } else { Command::Volume(level) };
    // "Auf 50 Prozent" alone is the volume: nothing else is asked for that way.
    let bare = has(&["prozent"]) && has(&["auf"]) && !light;
    if !(sound || light || bare) {
        return None;
    }
    if up || down {
        // "Hoch" alone moves the page.
        let by = match amount {
            // "Mach lauter auf 50".
            Some(to) if has(&["auf"]) => return Some(wrap(Level::To(to))),
            Some(by) => by as i32,
            None if has(A_BIT) => 5,
            None if has(A_LOT) => 25,
            None => 10,
        };
        return Some(wrap(Level::By(if up { by } else { -by })));
    }
    if let Some(to) = amount.filter(|_| has(&["auf", "prozent"]) || words.len() == 2) {
        return Some(wrap(Level::To(to)));
    }
    if has(&["volle", "voll", "maximum", "maximale"]) || (has(&["ganz"]) && has(&["laut", "hell"])) {
        return Some(wrap(Level::To(100)));
    }
    if has(&["halbe", "hälfte"]) {
        return Some(wrap(Level::To(50)));
    }
    (has(&["ganz"]) && has(&["leise", "dunkel"])).then(|| wrap(Level::To(if light { 0 } else { 10 })))
}

/// "Ein bisschen runter", "scroll ein Stück hoch", "viel weiter runter".
fn scrolled(said: &str) -> Option<Command> {
    const AROUND: &[&str] = &["scroll", "scrollen", "geh", "mal", "ein", "kleines", "weiter", "noch", "runter", "hoch", "rauf", "nach", "unten", "oben", "herunter", "hinunter", "hinauf", "die", "seite", "mehr", "langsam"];
    let words: Vec<&str> = said.split(' ').collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    if words.len() > 7 || !only(&words, AROUND) || words.iter().any(|w| !AROUND.contains(w) && count::number(w).is_some()) {
        return None;
    }
    let down = has(&["runter", "unten", "herunter", "hinunter"]);
    let up = has(&["hoch", "oben", "rauf", "hinauf"]);
    if down == up {
        return None;
    }
    let how = match (has(A_BIT) || has(&["langsam"]), has(A_LOT)) {
        (true, _) => if down { Scroll::BitDown } else { Scroll::BitUp },
        (_, true) => if down { Scroll::FarDown } else { Scroll::FarUp },
        // A bare "unten" or "oben" is a place, not a direction.
        _ if has(&["scroll", "scrollen", "nach", "runter", "hoch", "rauf", "herunter", "hinunter", "hinauf"]) => if down { Scroll::Down } else { Scroll::Up },
        _ => return None,
    };
    Some(Command::Scroll(how))
}

/// "Tab drei", "der dritte Tab", "drei Tabs weiter", "zwei Tabs zurück".
fn tabs(said: &str) -> Option<Command> {
    const AROUND: &[&str] = &["tab", "tabs", "nummer", "der", "den", "dem", "zum", "zu", "auf", "geh", "wechsel", "in", "öffne", "zeig", "mir", "nimm", "weiter", "zurück", "vor", "nach", "rechts", "links"];
    let words: Vec<&str> = said.split(' ').collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    if words.len() > 7 || !has(&["tab", "tabs"]) {
        return None;
    }
    let mut which = None;
    for word in &words {
        if AROUND.contains(word) {
            continue;
        }
        match count::place(word).map(|n| (n, true)).or_else(|| count::number(word).map(|n| (n, false))) {
            Some(found) if which.is_none() => which = Some(found),
            _ => return None,
        }
    }
    let (number, place) = which.filter(|(n, _)| (1..=40).contains(n))?;
    match (has(&["zurück", "links"]), has(&["weiter", "vor", "rechts"])) {
        (false, false) if place || has(&["tab"]) => Some(Command::Tab(number)),
        (true, false) if !place => Some(Command::Tabs(-(number as i32))),
        (false, true) if !place => Some(Command::Tabs(number as i32)),
        _ => None,
    }
}

/// "Timer fünf Minuten", "Stell einen Timer auf anderthalb Stunden", "Zehn-Minuten-Timer",
/// "Weck mich in 20 Minuten". With what it is for, the AI does it.
fn timer(said: &str) -> Option<Command> {
    let words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "stell" | "setz" | "setze" | "mach" | "starte" | "start" | "mir" | "einen" | "den" | "auf" | "für" | "von" | "über" | "mit" | "in" | "und" | "bitte" | "ab" | "jetzt" | "nem")).collect();
    let rest = match words.as_slice() {
        ["timer", rest @ ..] | [rest @ .., "timer"] => rest,
        ["weck" | "wecke", "mich", rest @ ..] => rest,
        _ => return None,
    };
    duration(rest).filter(|s| (1..=24 * 3600).contains(s)).map(|s| Command::Timer(Some(s)))
}

/// Seconds: "5 minuten", "zwei stunden 30 minuten", "eine halbe stunde".
fn duration(words: &[&str]) -> Option<u64> {
    let mut seconds = 0u64;
    let mut amount: Option<f64> = None;
    if words.is_empty() {
        return None;
    }
    for word in words {
        let unit = match *word {
            "sekunde" | "sekunden" => 1.0,
            "minute" | "minuten" => 60.0,
            "stunde" | "stunden" => 3600.0,
            "viertelstunde" => { seconds += 900; amount = None; continue }
            "dreiviertelstunde" => { seconds += 2700; amount = None; continue }
            "halbe" | "halben" => { amount = Some(0.5); continue }
            "anderthalb" | "eineinhalb" => { amount = Some(1.5); continue }
            "zweieinhalb" => { amount = Some(2.5); continue }
            word => { amount = Some(f64::from(count::number(word)?)); continue }
        };
        seconds += (amount.take()? * unit).round() as u64;
    }
    // "Timer 5" alone: minutes.
    if let Some(left) = amount {
        if seconds > 0 {
            return None;
        }
        seconds = (left * 60.0) as u64;
    }
    Some(seconds)
}

/// "Drück Enter", "Drück Steuerung S", "Strg C", "Drück F5", "Pfeil runter".
fn keys(said: &str) -> Option<Command> {
    let words: Vec<&str> = said.split(' ').collect();
    let asked = matches!(words[0], "drück" | "press");
    let rest: Vec<&str> = words.iter().skip(usize::from(asked)).filter(|w| !matches!(**w, "plus" | "die" | "taste" | "auf" | "mal" | "und" | "den" | "tasten" | "drücken")).copied().collect();
    if rest.is_empty() || rest.len() > 5 {
        return None;
    }
    let (mut modifiers, mut key): (Vec<&str>, Option<String>) = (Vec::new(), None);
    let mut at = 0;
    while at < rest.len() {
        let next = rest.get(at + 1).copied();
        let found = match rest[at] {
            "strg" | "steuerung" | "control" | "ctrl" => { modifiers.push("ctrl"); at += 1; continue }
            "shift" | "umschalt" | "umschalttaste" | "schift" => { modifiers.push("shift"); at += 1; continue }
            "alt" => { modifiers.push("alt"); at += 1; continue }
            "enter" | "eingabe" | "eingabetaste" | "return" => "enter".to_string(),
            "escape" | "esc" => "esc".into(),
            "leertaste" | "space" => "space".into(),
            "tab" | "tabulator" | "tabulatortaste" if asked || !modifiers.is_empty() => "tab".into(),
            "rücktaste" | "backspace" => "backspace".into(),
            "pfeil" | "pfeiltaste" => {
                at += 1;
                match next? { "runter" | "unten" => "down", "hoch" | "oben" | "rauf" => "up", "links" => "left", "rechts" => "right", _ => return None }.into()
            }
            "pos1" => "home".into(),
            // "F5" also comes as "F 5".
            "f" if next.and_then(count::number).is_some_and(|n| (1..=12).contains(&n)) => { at += 1; format!("f{}", count::number(next?)?) }
            word if word.len() <= 3 && word.starts_with('f') && word[1..].parse::<u32>().is_ok_and(|n| (1..=12).contains(&n)) => word.to_string(),
            word if word.len() == 1 && word.chars().all(|c| c.is_ascii_alphanumeric()) && (asked || !modifiers.is_empty()) => word.to_string(),
            _ => return None,
        };
        if key.replace(found).is_some() {
            return None;
        }
        at += 1;
    }
    let key = key?;
    // A bare word that also is a key ("Eingabe", "Return") has to be asked for, or stand with others.
    if !asked && modifiers.is_empty() && !rest.contains(&"pfeil") {
        return None;
    }
    let keys = modifiers.iter().copied().chain([key.as_str()]).collect::<Vec<_>>().join("+");
    let shown = match key.as_str() { "enter" => "Enter", "esc" => "Esc", "space" => "Leertaste", "tab" => "Tab", "backspace" => "Rücktaste", "down" => "Pfeil runter", "up" => "Pfeil hoch", "left" => "Pfeil links", "right" => "Pfeil rechts", "home" => "Pos1", other => other }.to_string();
    let shown = if shown.chars().count() <= 3 && shown.starts_with(|c: char| c.is_ascii_lowercase()) { shown.to_uppercase() } else { shown };
    let did = modifiers.iter().map(|m| match *m { "ctrl" => "Strg", "shift" => "Umschalt", _ => "Alt" }).chain([shown.as_str()]).collect::<Vec<_>>().join("+");
    Some(Command::Press { keys, did })
}

/// "Zeig Nummern" (true), "Nummern weg" (false).
fn numbers(said: &str) -> Option<bool> {
    let words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "mir" | "die" | "alle" | "wieder" | "mal" | "überall" | "alles" | "auf" | "dem" | "bildschirm")).collect();
    match words.as_slice() {
        ["nummern" | "zahlen" | "nummerier" | "nummeriere" | "nummerieren"]
        | ["zeig" | "zeige" | "mach" | "blend" | "blende" | "klick", "nummern" | "zahlen"]
        | ["nummern" | "zahlen", "an" | "ein" | "zeigen" | "anzeigen" | "einblenden" | "drauf" | "her"]
        | ["mach" | "blend" | "blende" | "schalt", "nummern" | "zahlen", "an" | "ein" | "drauf"] => Some(true),
        ["nummern" | "zahlen", "aus" | "weg" | "ausblenden" | "verstecken" | "ausschalten"] | ["mach" | "blend" | "blende" | "schalt" | "nimm" | "tu", "nummern" | "zahlen", "aus" | "weg"] | ["versteck" | "verstecke" | "ohne" | "keine", "nummern" | "zahlen"] => Some(false),
        _ => None,
    }
}

/// While numbers stand on the screen: "die Drei", "Klick auf zwölf", "Doppelklick die 4".
pub fn picked(text: &str) -> Option<(u32, Hand)> {
    const AROUND: &[&str] = &["die", "der", "das", "den", "nummer", "zahl", "klick", "auf", "drück", "nimm", "nehm", "wähl", "aus", "ja", "bei", "mach", "öffne", "mal", "bitte", "an", "ich", "will", "möchte"];
    let mut hand = Hand::Left;
    let mut number = None;
    let said = normalize(text);
    if said.split(' ').count() > 7 {
        return None;
    }
    for word in said.split(' ') {
        match word {
            "doppelklick" | "doppelt" | "doppel" => hand = Hand::Double,
            "rechtsklick" | "rechte" | "maustaste" => hand = Hand::Right,
            // The recognizer's idea of a short "sechs".
            "sex" if number.is_none() => number = Some(6),
            word => match count::number(word).or_else(|| count::place(word)) {
                Some(found) if number.is_none() && !matches!(word, "ein" | "eine" | "einen" | "einer") => number = Some(found),
                _ if AROUND.contains(&word) => {}
                _ => return None,
            },
        }
    }
    number.filter(|n| *n > 0).map(|n| (n, hand))
}

/// What stands for the window in front rather than for a name.
fn in_front(name: &str) -> bool {
    matches!(name, "" | "fenster" | "das fenster" | "dieses fenster" | "aktuelle fenster" | "das" | "es" | "das hier" | "dies" | "dieses" | "hier" | "app" | "die app" | "programm" | "das programm" | "ding")
}

/// A window named in a command: empty for the one in front, none if that is no name.
fn window_name(said: &str) -> Option<String> {
    let said = said.trim();
    if in_front(said) {
        return Some(String::new());
    }
    let name = ARTICLES.iter().find_map(|a| said.strip_prefix(&format!("{a} "))).unwrap_or(said);
    let name = name.strip_suffix(" fenster").or_else(|| name.strip_prefix("fenster von ")).unwrap_or(name);
    if in_front(name) {
        return Some(String::new());
    }
    let first = name.split(' ').next().unwrap_or_default();
    // "Geh zu deinem Bruder", "Mach mir zu": nothing that is a window.
    let vague = name.split(' ').count() > 3 || ARTICLES.contains(&first) || ["mein", "dein", "sein", "unser"].iter().any(|w| first.starts_with(w)) || matches!(name, "alles" | "alle" | "nicht" | "tür" | "licht" | "mir" | "dir" | "ihm" | "ihr" | "ihnen" | "uns" | "bett" | "schule" | "arbeit" | "auf");
    (!vague && name.chars().count() > 1).then(|| name.to_string())
}

/// "Minimier Discord", "Mach das Fenster groß", "Spotify maximieren".
fn window(said: &str) -> Option<Command> {
    let between = |before: &str, after: &str| said.strip_prefix(before).and_then(|rest| rest.strip_suffix(after));
    let (name, how) = if let Some(name) = said.strip_prefix("minimier ").or_else(|| said.strip_suffix(" minimieren")).or_else(|| between("mach ", " klein")).or_else(|| between("mach ", " kleiner")) {
        (name, WindowMove::Minimize)
    } else if let Some(name) = said.strip_prefix("maximier ").or_else(|| said.strip_suffix(" maximieren")).or_else(|| between("mach ", " groß")).or_else(|| between("mach ", " größer")) {
        (name, WindowMove::Maximize)
    } else if let Some(name) = between("mach ", " auf vollbild").or_else(|| between("mach ", " in vollbild")).or_else(|| between("mach ", " vollbild")) {
        (name, WindowMove::FullScreen)
    } else if let Some(name) = ["mach ", "schieb ", "pack ", "setz ", "leg "].iter().find_map(|verb| said.strip_prefix(verb)?.strip_suffix(" nach links").or_else(|| said.strip_prefix(verb)?.strip_suffix(" auf die linke seite"))) {
        (name, WindowMove::LeftHalf)
    } else if let Some(name) = ["mach ", "schieb ", "pack ", "setz ", "leg "].iter().find_map(|verb| said.strip_prefix(verb)?.strip_suffix(" nach rechts").or_else(|| said.strip_prefix(verb)?.strip_suffix(" auf die rechte seite"))) {
        (name, WindowMove::RightHalf)
    } else {
        let name = ["mach ", "schieb ", "pack ", "setz ", "leg ", "verschieb "].iter().find_map(|verb| {
            let rest = said.strip_prefix(verb)?;
            [" auf den anderen bildschirm", " auf den anderen monitor", " auf den zweiten bildschirm", " auf den zweiten monitor"].iter().find_map(|to| rest.strip_suffix(to))
        })?;
        (name, WindowMove::OtherScreen)
    };
    Some(Command::Window { name: window_name(name)?, how })
}

/// "Wechsel zu Discord", "Hol Spotify nach vorne", "Geh zu Word".
fn switch(said: &str) -> Option<String> {
    let name = ["wechsel zu ", "wechsel zum ", "wechsel zur ", "wechsel auf ", "wechsel in ", "wechsel nach ", "spring zu ", "geh zurück zu ", "zurück zu ", "geh wieder zu ", "geh zu ", "gehe zu "]
        .iter()
        .find_map(|verb| said.strip_prefix(verb))
        .or_else(|| ["hol ", "hole ", "bring ", "zeig ", "mach "].iter().find_map(|verb| {
            let rest = said.strip_prefix(verb)?;
            [" nach vorne", " nach vorn", " in den vordergrund", " wieder vor", " her"].iter().find_map(|end| rest.strip_suffix(end))
        }))
        .or_else(|| said.strip_suffix(" nach vorne").or_else(|| said.strip_suffix(" nach vorn")))?;
    let name = name.strip_prefix("mir ").unwrap_or(name);
    window_name(name).filter(|name| !name.is_empty() && site(name).is_none())
}

const CLICK_VERBS: &[(&str, Hand)] = &[
    ("mach einen doppelklick auf ", Hand::Double), ("doppelklick auf ", Hand::Double), ("doppelklick ", Hand::Double), ("klick doppelt auf ", Hand::Double),
    ("mach einen rechtsklick auf ", Hand::Right), ("rechtsklick auf ", Hand::Right), ("rechtsklick ", Hand::Right), ("klick rechts auf ", Hand::Right),
    ("rechtsklicke auf ", Hand::Right), ("klick mit rechts auf ", Hand::Right), ("klick mit der rechten maustaste auf ", Hand::Right), ("klick nochmal auf ", Hand::Left), ("klick noch einmal auf ", Hand::Left),
    ("klick auf ", Hand::Left), ("klick in ", Hand::Left), ("klick ", Hand::Left), ("drück auf ", Hand::Left), ("drück ", Hand::Left), ("tipp auf ", Hand::Left), ("tippe auf ", Hand::Left), ("wähl ", Hand::Left),
];
/// Words of a place or a look: what is meant shows only on the screen, and the AI sees it.
const ONLY_SEEN: &[&str] = &[
    "oben", "unten", "links", "rechts", "hier", "da", "dort", "daneben", "darunter", "darüber", "drüber", "drunter", "erste", "ersten", "erstes", "zweite", "zweiten", "dritte", "dritten", "letzte", "letzten", "letztes", "das", "es", "ihn", "sie", "irgendwo", "mitte", "rote", "roten", "blaue", "blauen", "grüne", "grünen", "gelbe", "gelben",
    "bild", "video", "drauf", "darauf", "stelle", "neben", "unter", "über", "große", "großen", "kleine", "kleinen", "und", "dann", "was", "wo", "der", "die", "den", "dem", "mit", "von", "irgendwas", "etwas", "dieses", "diesen", "diese",
];
const PARTS: &[&str] = &["button", "knopf", "schaltfläche", "link", "reiter", "tab", "feld", "textfeld", "menü", "menüpunkt", "symbol", "icon", "eintrag", "option", "punkt", "ordner", "datei", "wort"];

/// "Klick auf Anmelden", "Doppelklick auf Bilder", "Drück auf den Knopf Weiter", "Klick".
fn click(said: &str) -> Option<Command> {
    let here = match said {
        "klick" | "klicken" | "klick hier" | "hier klicken" | "linksklick" | "klick da" | "draufklicken" | "klick drauf" => Some(Hand::Left),
        "doppelklick" | "doppelklicken" | "doppelt klicken" | "klick doppelt" => Some(Hand::Double),
        "rechtsklick" | "rechte maustaste" | "rechts klicken" | "mach einen rechtsklick" => Some(Hand::Right),
        _ => None,
    };
    if let Some(how) = here {
        return Some(Command::Click { name: String::new(), how });
    }
    let (rest, how) = match CLICK_VERBS.iter().find_map(|(verb, how)| said.strip_prefix(verb).map(|rest| (rest, *how))) {
        Some(found) => found,
        None => (said.strip_suffix(" anklicken")?, Hand::Left),
    };
    // "Wähl Rot aus", "Klick Speichern an".
    let rest = if said.starts_with("wähl ") { rest.strip_suffix(" aus").unwrap_or(rest) } else { rest.strip_suffix(" an").unwrap_or(rest) };
    let mut words: Vec<&str> = rest.split(' ').collect();
    while words.len() > 1 && (ARTICLES.contains(&words[0]) || PARTS.contains(&words[0]) || matches!(words[0], "auf" | "namens" | "mit" | "nummer")) {
        words.remove(0);
    }
    if words.len() > 1 && words.last().is_some_and(|w| PARTS.contains(w)) {
        words.pop();
    }
    // "Klick auf die Drei": what is written there is the digit.
    let name = match words.as_slice() {
        [one] if count::number(one).is_some() && !matches!(*one, "ein" | "eine" | "einen") => count::number(one)?.to_string(),
        words => words.join(" "),
    };
    let clear = !matches!(name.as_str(), "" | "auf" | "an" | "in") && words.len() <= 5 && !words.iter().any(|w| ONLY_SEEN.contains(w)) && !(words.len() == 1 && PARTS.contains(&words[0]));
    clear.then_some(Command::Click { name, how })
}

/// Half a sentence: whoever says "Such auf YouTube nach …" and takes a breath goes on.
pub fn unfinished(text: &str) -> bool {
    const BARE: &[&str] = &[
        "öffne", "öffne mir", "starte", "start", "such", "suche", "such nach", "suche nach", "such mir", "such im", "mach", "schreib", "schreibe", "tippe", "tipp", "tipp auf", "klick auf", "drück", "drück auf", "wähl", "schließ", "schließe", "spiel", "spiele", "spiel mir", "zeig mir", "zeig", "wechsel zu", "wechsel", "geh auf", "geh zu", "geh", "stell", "stell einen timer",
        "stell einen timer auf", "stell den timer auf", "timer auf", "timer für", "lautstärke auf", "lautstärke", "stell die lautstärke auf", "mach die lautstärke auf", "ich will", "ich möchte", "kannst du", "könntest du", "kannst du mir", "doppelklick auf", "rechtsklick auf", "minimier", "hol", "bring", "schreib hier", "zeichne", "zeichne mir", "lies",
    ];
    /// No sentence ends with one of these. ("Mach das zu", "Ton an" do end so, and stay out.)
    const GO_ON: &[&str] = &["und", "oder", "dann", "nach", "bei", "mit", "für", "von", "vom", "beim", "zum", "zur", "im", "am", "einem", "einen", "einer", "ein", "eine", "dem", "den", "des", "dass", "wenn", "weil", "mein", "meine", "meinen", "meinem", "sowie"];
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let last = words.last().copied().unwrap_or_default();
    let said = normalize(text);
    // "Öffne Paint und mal …": what to paint is still to come. (`normalize` cuts that "mal" off.)
    let part = words[words.iter().rposition(|w| matches!(*w, "und" | "dann" | "nova")).map_or(0, |at| at + 1)..].join(" ");
    if words.len() <= 14 && matches!(part.as_str(), "mal" | "mal mir" | "male" | "male mir" | "zeichne" | "zeichne mir") {
        return true;
    }
    if said.is_empty() || is_halt(text) || is_stop(&said) {
        return false;
    }
    // "Minimier" is whole for the window in front; so is "Spiel" for nothing at all.
    if BARE.contains(&said.as_str()) {
        return fixed(&said).is_none();
    }
    // A question ends in "von"? ("Was hältst du davon" doesn't.) Short ones only: a sentence
    // from a video that breaks off is nothing to wait for.
    GO_ON.contains(&last) && fixed(&said).is_none() && said.split(' ').count() <= 14
}

/// A name on a button that sends, deletes, buys or runs something: never clicked just so.
pub fn careful(name: &str) -> bool {
    normalize(name).split(' ').any(|w| CAREFUL.iter().any(|c| w.starts_with(c)))
}

/// After the beginning of a sentence ("Such nach …") something whole of its own: "Öffne YouTube"
/// isn't what to search for, the user thought better of it.
pub fn starts_anew(start: &str, text: &str) -> bool {
    const VERBS: &[&str] = &["öffne", "starte", "such", "suche", "google", "schließ", "klick", "doppelklick", "rechtsklick", "scroll", "spiel", "spiele", "minimier", "maximier", "wechsel", "timer", "lauter", "leiser", "pause", "live"];
    let said = normalize(text);
    let first = said.split(' ').next().unwrap_or_default();
    // What is written down can begin with any word.
    let writes = ["schreib", "tipp"].iter().any(|w| normalize(start).starts_with(w));
    // "Mach … lauter": the verb is still missing there.
    let whole = !matches!(first, "lauter" | "leiser" | "pause" | "timer") || !matches!(normalize(start).as_str(), "mach" | "stell" | "stell einen" | "schalt");
    !writes && whole && VERBS.contains(&first) && parse_all(text).iter().all(|p| matches!(p, Parsed::Fast(_)))
}

/// The rest of a sentence, put behind its beginning.
pub fn joined(start: &str, rest: &str) -> String {
    format!("{} {}", start.trim().trim_end_matches(['.', ',', '!', '?', '…', ':']), rest.trim())
}

/// What to ask when nothing came after such a beginning; none: it goes on its way as it is.
pub fn asks_back(text: &str) -> Option<&'static str> {
    let said = normalize(text);
    let first = said.split(' ').next()?;
    let few = said.split(' ').count() <= 5;
    if !few {
        return None;
    }
    Some(match first {
        "öffne" | "starte" | "start" => "Was soll ich öffnen?",
        "such" | "suche" => "Wonach soll ich suchen?",
        "schreib" | "schreibe" | "tippe" => "Was soll ich schreiben?",
        "klick" | "drück" | "doppelklick" | "rechtsklick" | "tipp" => "Worauf soll ich klicken?",
        "schließ" | "schließe" => "Was soll ich schließen?",
        "spiel" | "spiele" => "Was soll ich spielen?",
        "wechsel" => "Wohin soll ich wechseln?",
        "male" => "Was soll ich malen?",
        "timer" => "Wie lange soll der Timer laufen?",
        "lautstärke" => "Wie laut soll es sein?",
        "stell" if said.contains("timer") => "Wie lange soll der Timer laufen?",
        "stell" | "mach" if said.contains("lautstärke") => "Wie laut soll es sein?",
        _ => return None,
    })
}

/// A sentence without the "und" it broke off with.
pub fn without_dangling(text: &str) -> &str {
    let trimmed = text.trim().trim_end_matches(['.', ',', '!', '?', '…', ' ']);
    let lower = trimmed.to_lowercase();
    // Only where lower case didn't change any length ("ẞ"), so the place is the same.
    [" und mal", " und mal mir", " und male", " und zeichne", " und dann", " und", " oder", " dann"].iter().find(|end| lower.len() == trimmed.len() && lower.ends_with(**end)).map_or(text, |end| &trimmed[..trimmed.len() - end.len()])
}

/// What can be done beside NOVA's work without getting in its way: the sound and the clock.
pub fn beside_work(text: &str) -> Option<Command> {
    // One of these alone is as likely talk in the room.
    if matches!(normalize(text).as_str(), "next" | "skip" | "play" | "weiter" | "halt an" | "anhalten") {
        return None;
    }
    match parse_all(text).as_slice() {
        [Parsed::Fast(command @ (Command::Media(_) | Command::Volume(_) | Command::Tell(_) | Command::Timer(_)))] => Some(command.clone()),
        _ => None,
    }
}

const SEARCH_VERBS: &[&str] = &["such mal", "suche mal", "such", "suche", "sucht", "google mal", "google", "googel", "finde", "find", "search for", "search", "zeig mir bilder von", "zeig mir videos von", "zeig mir videos über"];
/// These search only with a place: "Schau bei Amazon nach Schuhen", "Zeig mir auf YouTube Katzen".
const LOOK_VERBS: &[&str] = &["schau", "guck", "kuck", "zeig mir", "zeige mir"];
/// After a search and an "und", these begin what to do with it: no words to search for.
const GOES_ON: &[&str] = &["spiel", "spiele", "öffne", "klick", "mach", "zeig", "lies", "sag", "erzähl", "schreib", "schick", "kopier", "starte", "scroll", "drück", "nimm", "wähl", "leg", "speicher", "dann", "gib", "fass"];
/// "Such Bilder von Katzen": pictures and videos have places of their own.
const KINDS: &[(&str, &str)] = &[("bilder von ", "google bilder"), ("bildern von ", "google bilder"), ("fotos von ", "google bilder"), ("videos von ", "youtube"), ("videos über ", "youtube"), ("videos zu ", "youtube"), ("ein video über ", "youtube"), ("einem video über ", "youtube")];
const ARTICLES: &[&str] = &["einem", "einen", "einer", "eine", "ein", "dem", "den", "der", "die", "das", "des"];

/// "Such im Internet nach …": anywhere but on the page in front.
const ON_THE_WEB: &[&str] = &["im internet", "im netz", "im web", "online", "im browser"];
/// Where the user is anyway, and words that say nothing about what to search for.
const RIGHT_HERE: &[&str] = &["mir", "uns", "mal", "nochmal", "noch mal", "noch einmal", "hier", "bitte", "auf der seite", "auf dieser seite", "hier auf der seite", "danach", "jetzt"];
/// No words to search for: what is meant shows only in what was said before.
const NOTHING_TO_SEARCH: &[&str] = &["was", "etwas", "es", "das", "ihn", "sie", "hier", "mal", "nochmal", "weiter", "wieder", "danach", "anderes", "was anderes", "etwas anderes", "das hier", "irgendwas"];
/// Something of the user's own, on this PC: the AI has the search for files.
const OWN_THINGS: &[&str] = &["datei", "dateien", "ordner", "dokument", "dokumente", "mein", "meine", "meinen", "meinem", "meiner", "unsere", "unseren", "unserem"];
const ON_THIS_PC: &[&str] = &["auf meinem ", "auf dem pc", "auf dem computer", "auf dem rechner", "auf der festplatte", "in meinen ", "in meinem ", "im explorer", "im ordner", "in den downloads", "in downloads", "in dokumenten", "in den dokumenten", "auf dem desktop"];

/// What goes into the search field of the page in front while it is still being said. Not "auf
/// YouT…" and "in Dis…": where to search, and that is no search on this page.
pub fn to_type_along(said: &str) -> Option<String> {
    let (None, Some(query)) = search(said)? else { return None };
    (!matches!(query.split(' ').next(), Some("auf" | "bei" | "in" | "im" | "nach" | "mir" | "mal"))).then_some(query)
}

/// "such nach X", "such auf YouTube nach X", "such X auf Pinterest", "google X":
/// the site if one is named, and the words (none yet: still being said).
pub fn search(said: &str) -> Option<(Option<Site>, Option<String>)> {
    let searches = |verbs: &[&'static str]| verbs.iter().find(|v| said == **v || said.starts_with(&format!("{v} "))).copied();
    let looks = |verb: &&str| {
        let rest = said[verb.len()..].trim();
        ["auf ", "bei ", "in ", "im "].iter().filter_map(|prep| rest.strip_prefix(prep)).any(|after| {
            let words: Vec<&str> = after.split(' ').collect();
            words.len() > 1 && (1..words.len().min(4)).any(|n| place_to_search(&words[..n].join(" ")).is_some())
        })
    };
    let verb = searches(SEARCH_VERBS).or_else(|| searches(LOOK_VERBS).filter(looks))?;
    let mut rest = said[verb.len()..].trim().to_string();
    // "Finde heraus, wie …" is a question, no search in the field in front.
    if matches!(rest.split(' ').next(), Some("heraus" | "raus")) {
        return None;
    }
    let mut site_named = if verb.contains("bilder") { site("google bilder") } else if verb.contains("videos") { site("youtube") } else { None };
    // "Such mir im Internet mal …".
    let cut = |rest: &str, words: &[&str]| words.iter().find_map(|w| rest.strip_prefix(w).filter(|after| after.starts_with(' ')).map(|after| after.trim().to_string()));
    loop {
        if let Some(after) = cut(&rest, RIGHT_HERE) {
            rest = after;
        } else if let Some(after) = cut(&rest, ON_THE_WEB) {
            site_named = site_named.or_else(|| site("google"));
            rest = after;
        } else {
            break;
        }
    }
    if ON_THIS_PC.iter().any(|place| format!("{rest} ").contains(place)) {
        return None;
    }
    if let Some((kind, place)) = KINDS.iter().find(|(kind, _)| rest.strip_prefix("nach ").unwrap_or(&rest).starts_with(kind)) {
        rest = rest.strip_prefix("nach ").unwrap_or(&rest)[kind.len()..].to_string();
        site_named = site(place);
    }
    // "Such auf YouTube nach …": the words are still to come.
    if ["auf ", "bei ", "in ", "im "].iter().any(|prep| rest.starts_with(prep)) {
        rest = rest.strip_suffix(" nach").unwrap_or(&rest).to_string();
    }
    // "auf YouTube nach …", "bei Amazon nach …", "in Wikipedia nach …", "auf YouTube Lofi"
    for prep in ["auf ", "bei ", "in ", "im "] {
        let Some(after) = rest.strip_prefix(prep) else { continue };
        let words: Vec<&str> = after.split(' ').collect();
        // The longest name first: "Google Maps" before "Google".
        let named = (1..=words.len().min(3)).rev().find_map(|n| Some((place_to_search(&words[..n].join(" "))?, words[n..].join(" "))));
        if let Some((found, query)) = named {
            site_named = Some(found);
            rest = query;
        } else if words.iter().skip(1).take(4).any(|w| *w == "nach") {
            // "Such in Discord nach Max": in an app, not for all of these words at Google.
            return None;
        }
        break;
    }
    let mut query = rest.strip_prefix("nach ").map(str::to_string).unwrap_or(rest);
    if query == "nach" {
        query.clear();
    }
    for end in [" raus", " heraus"] {
        query = query.strip_suffix(end).map(str::to_string).unwrap_or(query);
    }
    for end in ON_THE_WEB {
        if let Some(before) = query.strip_suffix(end).filter(|q| q.ends_with(' ')) {
            query = before.trim().to_string();
            site_named = site_named.or_else(|| site("google"));
        }
    }
    // "… auf Pinterest" at the end, also of "Bilder von Katzen auf Pinterest".
    if site_named.is_none() || query.contains(" auf ") {
        for prep in [" auf ", " bei ", " in ", " im "] {
            if let Some((q, name)) = query.rsplit_once(prep) {
                if let Some(found) = place_to_search(name) {
                    site_named = Some(found);
                    query = q.to_string();
                    break;
                }
            }
        }
    }
    if query.split(' ').next().is_some_and(|first| OWN_THINGS.contains(&first)) || ["der ", "die ", "dem ", "den ", "einer ", "einem ", "eine ", "einen "].iter().any(|a| query.strip_prefix(a).is_some_and(|q| q.split(' ').next().is_some_and(|first| OWN_THINGS.contains(&first)))) {
        return None;
    }
    // "Such nach Lofi und spiel das erste": more than a search, and the AI does all of it.
    if query.split_once(" und ").is_some_and(|(_, then)| GOES_ON.contains(&then.split(' ').next().unwrap_or_default())) {
        return None;
    }
    let mut words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
    if NOTHING_TO_SEARCH.contains(&words.join(" ").as_str()) {
        words.clear();
    }
    // "nach einem …": the article alone is not yet something to search for.
    while words.first().is_some_and(|w| ARTICLES.contains(w)) {
        words.remove(0);
    }
    let query = corrected(&words.join(" "));
    // "Google" alone opens Google; "Such" alone is still being said.
    if query.is_empty() {
        return Some((site_named.or_else(|| verb.starts_with("google").then(|| site("google")).flatten()), None));
    }
    Some((site_named, Some(query)))
}

const OPEN_VERBS: &[&str] = &["öffne mir", "öffne", "öffnen", "oeffne", "offne", "starte mir", "starte", "start", "geh auf", "gehe auf", "geh zu", "gehe zu", "geh in", "gehe in", "geh ins", "gehe ins", "zeig mir", "zeige mir", "ruf", "rufe", "lass uns", "lass", "open", "go to", "mach mir", "mach"];
/// Said before the name and no part of it.
const BEFORE_A_NAME: &[&str] = &["mir", "uns", "nochmal", "noch mal", "noch einmal", "wieder", "erstmal", "erst mal", "dann", "auch", "auch noch", "noch", "mal", "doch", "lieber", "stattdessen", "gerade", "jetzt", "für mich", "einfach", "schnell", "kurz", "bitte"];
/// The page or the app of that name; "den Ordner …" is looked at by whoever opens it.
const WHAT_IS_NAMED: &[&str] = &[
    "seite von", "webseite von", "website von", "homepage von", "internetseite von", "startseite von", "app von", "seite", "webseite", "website", "homepage", "internetseite", "app", "programm", "spiel", "anwendung", "software",
];
/// A new tab is what a page opens in anyway.
const IN_A_NEW_TAB: &[&str] = &[" in einem neuen tab", " in einem neuen fenster", " im neuen tab", " in neuem tab", " in einem tab"];

/// "YouTube Seite", "YouTube-Webseite": the page's name.
fn page_name(name: &str) -> &str {
    ["seite", "webseite", "website", "homepage", "app"].iter().find_map(|end| name.strip_suffix(end)?.strip_suffix(' ')).filter(|name| site(name).is_some() || names::page(name).is_some()).unwrap_or(name)
}

/// The name in "mir nochmal die Seite von YouTube".
fn name_said(said: &str) -> Option<String> {
    let mut name = said.trim();
    loop {
        let shorter = BEFORE_A_NAME.iter().chain(ARTICLES).find_map(|w| name.strip_prefix(w)?.strip_prefix(' '));
        match shorter {
            Some(shorter) if !shorter.is_empty() => name = shorter.trim(),
            _ => break,
        }
    }
    let after_kind = WHAT_IS_NAMED.iter().find_map(|w| name.strip_prefix(w)?.strip_prefix(' ')).map(|rest| ARTICLES.iter().find_map(|a| rest.strip_prefix(a)?.strip_prefix(' ')).unwrap_or(rest));
    let mut name = after_kind.unwrap_or(name);
    for end in [" nochmal", " noch mal", " noch einmal", " noch", " wieder", " für mich", " auch", " gerade", " stattdessen"].iter().chain(IN_A_NEW_TAB) {
        name = name.strip_suffix(end).unwrap_or(name);
    }
    // "Öffne Paint Paint": said twice, or heard twice.
    let twice: Vec<&str> = name.split(' ').collect();
    if twice.len() % 2 == 0 && twice[..twice.len() / 2] == twice[twice.len() / 2..] {
        name = &name[..name.len() / 2];
    }
    // "Einen YouTube-Tab", "ein Chrome-Fenster".
    name = name.strip_suffix(" tab").filter(|name| site(name).is_some()).or_else(|| name.strip_suffix(" fenster").filter(|name| names::is_an_app(name))).unwrap_or(name);
    // "Meine Downloads", "meinen Browser", "mein YouTube", "mein Spotify": NOVA knows which. "Mein
    // Projekt" the AI finds, and "meine Fotos" are pictures rather than the app.
    let own = ["meinen ", "meinem ", "meiner ", "meine ", "mein ", "unsere ", "unseren "].iter().find_map(|w| name.strip_prefix(w));
    if own.is_some() && places::place(name).is_some() {
        return Some(name.to_string());
    }
    if let Some(rest) = own {
        let program = names::is_an_app(rest) && !matches!(rest, "fotos" | "kalender" | "mail");
        return (program || places::place(rest).is_some() || site(page_name(rest)).is_some()).then(|| page_name(rest).to_string());
    }
    Some(page_name(name).to_string())
}

/// "Paint öffnen", "Discord starten": the verb at the end.
fn opened_last(said: &str) -> Option<String> {
    let name = [" öffnen", " starten", " aufmachen", " aufrufen"].iter().find_map(|verb| said.strip_suffix(verb))?.trim();
    let name = name_said(name)?;
    // "Datei öffnen" is about something in the app in front.
    let vague = matches!(name.as_str(), "datei" | "ordner" | "fenster" | "link" | "bild" | "projekt" | "das" | "es" | "das hier" | "neu");
    (!vague && is_a_name(&name)).then_some(name)
}

/// Short enough for a name, and without the words that make it a sentence.
fn is_a_name(name: &str) -> bool {
    const SENTENCES: &[&str] = &["und", "oder", "dann", "wie", "was", "wo", "wenn", "dass", "nicht", "von", "vom", "aus", "ich", "du", "mal", "male", "zeichne", "schreib", "schreibe", "such", "suche", "mach", "klick", "spiele"];
    // "Einstellungen für die Maus".
    if places::place(name).is_some() {
        return true;
    }
    let words: Vec<&str> = name.split(' ').collect();
    let someones = ["mein", "dein", "sein", "unser"].iter().any(|w| words[0].starts_with(w));
    // "Red Dead Redemption 2" has four words, "Paint ein Haus malen" as well.
    !name.is_empty() && words.len() <= 4 && !someones && !words.iter().any(|w| SENTENCES.contains(w)) && !ARTICLES.contains(&words[0]) && (words.len() < 4 || !words.iter().any(|w| ARTICLES.contains(w)))
}

/// "öffne Pinterest", "geh auf YouTube", "mach Spotify auf", "starte Discord", "ruf Gmail auf".
fn open(said: &str) -> Option<String> {
    let Some(verb) = OPEN_VERBS.iter().find(|v| said.starts_with(&format!("{v} "))) else { return opened_last(said) };
    let mut name = said[verb.len()..].trim();
    match *verb {
        // "Mach mal YouTube an" is said too; "Mach das Licht an" is none of NOVA's pages.
        "mach" | "mach mir" => {
            let on = || name.strip_suffix(" an").filter(|name| name_said(name).is_some_and(|n| site(&n).is_some() || names::page(&n).is_some()));
            name = name.strip_suffix(" auf").or_else(on)?.trim();
        }
        "ruf" | "rufe" => name = name.strip_suffix(" auf")?.trim(),
        "lass" | "lass uns" => return opened_last(name),
        _ => {}
    }
    let name = name.strip_suffix(" auf").unwrap_or(name).trim();
    let bare = name_said(name)?;
    if !is_a_name(&bare) {
        return None;
    }
    let known = site(&bare).is_some();
    if verb.starts_with("zeig") && !known {
        // "Zeig mir die Datei von gestern", "Zeig mir Bilder" are no names; "zeig mir meine Bilder" is.
        let own = name.starts_with("mein");
        let place = places::place(&bare);
        if (ARTICLES.contains(&name.split(' ').next()?) && place.is_none()) || (!own && place.is_some_and(places::Place::is_also_a_word)) {
            return None;
        }
    }
    // "Geh auf Videos" is a tab of the page in front rather than a folder.
    if matches!(*verb, "geh auf" | "gehe auf") && places::place(&bare).is_some_and(places::Place::is_also_a_word) {
        return None;
    }
    Some(bare)
}

const CLOSE_VERBS: &[&str] = &["schließ", "schließe", "schliess", "schliesse", "beende", "close"];

/// "Schließ Paint", "Mach Discord zu", "Beende Spotify", "Paint schließen"; the window in front
/// for "Schließ das Fenster" and "Mach das zu".
fn close(said: &str) -> Option<Command> {
    let name = if said == "mach zu" {
        ""
    } else if let Some(name) = said.strip_prefix("mach ").and_then(|rest| rest.strip_suffix(" zu")) {
        name
    } else if let Some(verb) = CLOSE_VERBS.iter().find(|v| said.starts_with(&format!("{v} "))) {
        &said[verb.len()..]
    } else if let Some(name) = [" schließen", " zumachen", " beenden"].iter().find_map(|verb| said.strip_suffix(verb)) {
        name
    } else {
        // "Fenster zu", "Discord zu": a word and "zu", so that talk doesn't close anything.
        said.strip_suffix(" zu").filter(|name| matches!(*name, "fenster" | "das fenster") || (!name.contains(' ') && name.chars().count() >= 4 && !in_front(name)))?
    };
    let name = name.trim();
    let name = ["die app ", "das programm ", "das spiel "].iter().find_map(|kind| name.strip_prefix(kind)).unwrap_or(name);
    // A page is a tab: the browser stays.
    if matches!(name, "die seite" | "seite" | "diese seite" | "die webseite" | "den tab" | "tab" | "den reiter") {
        return Some(Command::Browser(BrowserMove::CloseTab));
    }
    window_name(name).map(Command::Close)
}

/// Endings of files, which look like those of web addresses: "Rechnung.pdf" is no page.
const FILE_ENDINGS: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "odt", "ods", "odp", "png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "svg", "wav", "flac", "mkv", "avi", "mov", "zip", "rar", "exe", "msi", "iso", "csv", "json", "xml", "html", "psd", "blend", "log", "ini", "bat", "lnk"];

/// "Rechnung.pdf": the name of a file rather than of an app or a page.
pub fn is_file(name: &str) -> bool {
    name.replace(" punkt ", ".").rsplit_once('.').is_some_and(|(before, end)| !before.is_empty() && (FILE_ENDINGS.contains(&end) || matches!(end, "mp3" | "mp4" | "7z")))
}

/// A spoken web address: "heise.de", "heise punkt de", "heise de".
pub fn address(name: &str) -> Option<String> {
    let mut joined = name.replace(" punkt ", ".").replace(" .", ".").replace(". ", ".");
    // The full stop isn't always written. Only endings that aren't words as well.
    if !joined.contains('.') {
        let (host, tld) = joined.split_once(' ').filter(|(_, tld)| matches!(*tld, "de" | "com" | "net" | "org" | "at" | "ch"))?;
        joined = format!("{host}.{tld}");
    }
    // "Mein Schiff.de" is one name; "web.de Mail" is more than an address.
    let last = joined.rsplit(' ').next()?;
    if !last.contains('.') || is_file(name) {
        return None;
    }
    let joined = joined.replace(' ', "");
    let (host, tld) = joined.rsplit_once('.')?;
    let fine = !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.') && (2..=6).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic());
    // Umlauts are written another way in addresses ("müller.de").
    fine.then(|| url::Url::parse(&format!("https://{joined}/")).ok()).flatten().map(String::from)
}

/// Names the recognizer gets wrong now and then (heard with NOVA's own voice: "Minecraft" →
/// "Minikraft", "Lofi" → "Lufi"), set right before they are searched for.
const HEARD_AS: &[(&str, &str)] = &[
    ("minicraft", "minecraft"), ("minikraft", "minecraft"), ("maincraft", "minecraft"), ("mainkraft", "minecraft"), ("mein craft", "minecraft"), ("mein kraft", "minecraft"),
    ("lufi", "lofi"), ("low fi", "lofi"), ("lo fi", "lofi"),
    ("fortnait", "fortnite"), ("fortneit", "fortnite"), ("fort nite", "fortnite"),
    ("robloks", "roblox"), ("roblocks", "roblox"),
    ("pinterist", "pinterest"), ("jutub", "youtube"),
];

/// The words as meant, where the recognizer is known to mishear a name.
pub fn corrected(query: &str) -> String {
    let mut words = format!(" {} ", query.to_lowercase());
    for (heard, meant) in HEARD_AS {
        words = words.replace(&format!(" {heard} "), &format!(" {meant} "));
    }
    words.trim().to_string()
}

/// The search page of a site, with the words in it.
pub fn search_url(site: Option<Site>, query: &str) -> String {
    let template = site.and_then(|s| s.search).unwrap_or("https://www.google.com/search?q={}");
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    // A plus is a space only behind a web page's "?": in a path and in the Store's links it stays one.
    let in_a_query = template.starts_with("https://") && template.split_once("{}").is_some_and(|(before, _)| before.contains('?') && !before.contains('#'));
    template.replace("{}", &if in_a_query { encoded } else { encoded.replace('+', "%20") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopp_means_the_work_and_live_only_by_name() {
        for said in ["Stopp!", "Nein, stopp.", "Hey NOVA, stopp", "Halt", "Stopp, stopp!", "Hör auf damit", "Brich ab"] {
            assert!(is_halt(said), "{said}");
            assert_eq!(meanwhile(said), Meanwhile::Nothing, "{said}");
        }
        for said in ["Live beenden", "Live aus", "Stopp die Musik", "Mach weiter", "Zeichne ein Haus", "Tschüss", ""] {
            assert!(!is_halt(said), "{said}");
        }
    }

    fn fast(text: &str) -> Command {
        match parse(text) {
            Parsed::Fast(c) => c,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn opens_sites_and_apps() {
        assert_eq!(fast("Öffne Pinterest."), Command::Open("pinterest".into()));
        assert_eq!(fast("Hey NOVA, geh auf YouTube!"), Command::Open("youtube".into()));
        assert_eq!(fast("Mach Spotify auf"), Command::Open("spotify".into()));
        assert_eq!(fast("starte Discord bitte"), Command::Open("discord".into()));
        assert_eq!(fast("Öffne heise.de"), Command::Open("heise.de".into()));
        assert_eq!(site("pinterist").unwrap().name, "Pinterest");
        assert_eq!(address("heise punkt de").as_deref(), Some("https://heise.de/"));
        assert_eq!(address("pinterest"), None);
        // Not a name: the AI works out what is meant.
        assert_eq!(parse("Zeig mir die Datei von gestern"), Parsed::Ai);
        assert_eq!(parse("Mach das Licht heller"), Parsed::Ai);
    }

    #[test]
    fn searches_where_the_user_says() {
        assert_eq!(fast("Such nach einem Porsche"), Command::Search { query: "porsche".into(), site: None });
        assert_eq!(fast("Such auf YouTube nach Lofi Musik"), Command::Search { query: "lofi musik".into(), site: site("youtube") });
        assert_eq!(fast("such rote Sneaker auf Pinterest"), Command::Search { query: "rote sneaker".into(), site: site("pinterest") });
        assert_eq!(fast("Google Wetter Berlin"), Command::Search { query: "wetter berlin".into(), site: None });
        assert_eq!(fast("Such bei Amazon nach einer Maus"), Command::Search { query: "maus".into(), site: site("amazon") });
        assert_eq!(fast("Such auf YouTube"), Command::Open("youtube".into()));
        assert_eq!(search_url(site("youtube"), "lofi musik"), "https://www.youtube.com/results?search_query=lofi+musik");
        assert_eq!(search_url(None, "Größe & Preis"), "https://www.google.com/search?q=Gr%C3%B6%C3%9Fe+%26+Preis");
        // Still being said: the words so far, or none yet.
        assert_eq!(search("such nach einem por"), Some((None, Some("por".into()))));
        assert_eq!(search("such nach"), Some((None, None)));
        assert_eq!(search("such nach einem"), Some((None, None)));
        assert_eq!(search("öffne youtube"), None);
        // Typed along only once it is clear that it is for the page in front.
        for (said, typed) in [("such nach por", Some("por")), ("such rote sneaker", Some("rote sneaker")), ("such auf", None), ("such auf you", None), ("such auf youtube nach lo", None), ("such in dis", None), ("such bei", None), ("such", None)] {
            assert_eq!(to_type_along(said).as_deref(), typed, "{said}");
        }
        // In an app or a file: no words for Google.
        for said in ["Such in Discord nach Max", "Such in der Datei nach Preis", "Such bei Steam in der Bibliothek nach Portal"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn the_name_is_found_in_what_is_said_around_it() {
        for (said, name) in [
            ("Öffne die YouTube-Seite", "youtube"), ("Öffne die Webseite von YouTube", "youtube"), ("Geh auf die Seite von Amazon", "amazon"), ("Öffne nochmal YouTube", "youtube"), ("Öffne wieder Discord", "discord"), ("Öffne erstmal Paint", "paint"), ("Öffne auch noch Paint", "paint"), ("Öffne lieber YouTube", "youtube"), ("Öffne für mich Paint", "paint"), ("Öffne Discord gerade", "discord"), ("Öffne YouTube nochmal", "youtube"), ("Öffne Paint noch mal", "paint"), ("Öffne Paint Paint", "paint"), ("Öffne mein Spotify", "spotify"), ("Öffne einen YouTube-Tab", "youtube"), ("Öffne ein Chrome-Fenster", "chrome"), ("Mach mir YouTube auf", "youtube"), ("Ruf YouTube auf", "youtube"), ("Lass uns YouTube öffnen", "youtube"),
            ("Mach mal YouTube an", "youtube"), ("Öffne YouTube in einem neuen Tab", "youtube"), ("Öffne die Spotify App", "spotify"), ("Starte das Spiel Fortnite", "fortnite"), ("Öffne meine Downloads", "downloads"), ("Öffne den Ordner Downloads", "ordner downloads"), ("Zeig mir meine Bilder", "bilder"), ("Zeig mir den Papierkorb", "papierkorb"), ("Starte Red Dead Redemption 2", "red dead redemption 2"),
            ("Öffne die Einstellungen für die Maus", "einstellungen für die maus"), ("Geh auf den Desktop", "desktop"), ("Öffne X", "x"), ("Öffne die Webseite heise.de", "heise.de"),
        ] {
            assert_eq!(fast(said), Command::Open(name.into()), "{said}");
        }
        // Another wish in it, somebody's something, the page in front, talk.
        for said in ["Öffne Paint und zeichne", "Öffne mein Projekt", "Öffne die Datei von gestern", "Geh auf Videos", "Zeig mir Bilder", "Mach das Licht an", "Geh zu deinem Bruder", "Lass uns gehen", "Ruf Mama an"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn a_file_is_no_web_page() {
        for (said, page) in [("heise de", "https://heise.de/"), ("web.de", "https://web.de/"), ("mein schiff.de", "https://meinschiff.de/"), ("müller.de", "https://xn--mller-kva.de/"), ("www.heise.de", "https://www.heise.de/")] {
            assert_eq!(address(said).as_deref(), Some(page), "{said}");
        }
        for said in ["rechnung.pdf", "rechnung punkt pdf", "setup.exe", "web.de mail", "urlaub.jpg", "lied.mp3", "paint 3d", "google chrome"] {
            assert_eq!(address(said), None, "{said}");
        }
        assert!(is_file("rechnung.pdf") && is_file("lied.mp3") && !is_file("heise.de") && !is_file("paint.net") && !is_file(".pdf"));
    }

    #[test]
    fn only_the_words_to_search_for_are_searched() {
        let on = |query: &str, name: Option<&str>| Command::Search { query: query.into(), site: name.map(|name| place_to_search(name).unwrap()) };
        for (said, meant) in [
            ("Such mir ein Rezept für Pfannkuchen", on("rezept für pfannkuchen", None)), ("Such im Internet nach Kino Köln", on("kino köln", Some("google"))), ("Such online nach Schuhen", on("schuhen", Some("google"))), ("Such Schuhe im Internet", on("schuhe", Some("google"))), ("Such hier nach dem Preis", on("preis", None)), ("Such auf der Seite nach Preis", on("preis", None)),
            ("Such auf YouTube Lofi", on("lofi", Some("youtube"))), ("Such auf Spotify nach Daft Punk", on("daft punk", Some("spotify"))), ("Such Daft Punk bei Spotify", on("daft punk", Some("spotify"))), ("Such bei Kleinanzeigen nach einem Fahrrad", on("fahrrad", Some("kleinanzeigen"))), ("Such auf Google Maps Pizzeria", on("pizzeria", Some("google maps"))),
            ("Schau mal bei Amazon nach Schuhen", on("schuhen", Some("amazon"))), ("Zeig mir auf YouTube Katzenvideos", on("katzenvideos", Some("youtube"))), ("Such auf Instagram nach Katzen", on("katzen", Some("instagram"))), ("Such nach Hänsel und Gretel", on("hänsel und gretel", None)),
        ] {
            assert_eq!(fast(said), meant, "{said}");
        }
        // On this PC, no words yet, a question, and more than a search: for the AI.
        for said in ["Such nach der Datei Rechnung", "Such meine Fotos vom Urlaub", "Such im Explorer nach Rechnung", "Such auf meinem PC nach Rechnungen", "Such weiter", "Such was", "Such nochmal", "Finde heraus, wie alt der Papst ist", "Such auf YouTube nach Lofi und spiel das erste Video ab", "Schau mal nach dem Wetter"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        assert_eq!(search("such meine fotos"), None, "nothing is typed along either");
    }

    #[test]
    fn a_search_goes_into_an_address_as_it_belongs_there() {
        assert_eq!(search_url(site("google maps"), "pizza köln"), "https://www.google.com/maps/search/pizza%20k%C3%B6ln");
        assert_eq!(search_url(site("store"), "paint 3d"), "ms-windows-store://search/?query=paint%203d");
        assert_eq!(search_url(site("gmail"), "von max"), "https://mail.google.com/mail/u/0/#search/von%20max");
        assert_eq!(search_url(place_to_search("spotify"), "daft punk"), "spotify:search:daft%20punk");
        assert_eq!(search_url(site("amazon"), "usb kabel"), "https://www.amazon.de/s?k=usb+kabel");
    }

    #[test]
    fn the_page_in_front_is_told_from_the_browser_around_it() {
        for (title, name) in [
            ("Amazon.de: sneaker - Google Chrome (chrome)", Some("Amazon")), ("Sneaker | eBay - Google Chrome (chrome)", Some("eBay")), ("Rocket League - Twitch - Google Chrome (chrome)", Some("Twitch")), ("pizza köln - Google Maps - Google Chrome (chrome)", Some("Google Maps")), ("porsche - Google Suche - Google Chrome (chrome)", Some("Google")),
            ("Lofi - YouTube – Persönlich – Microsoft\u{200b} Edge (msedge)", Some("YouTube")), ("(3) Lofi - YouTube - Opera (opera)", Some("YouTube")), ("Porsche – Pinterest — Mozilla Firefox (firefox)", Some("Pinterest")), ("YouTube - Google Chrome (chrome)", Some("YouTube")),
            ("Neuer Tab - Google Chrome (chrome)", None), ("Amazon baut ein Rechenzentrum | heise online - Google Chrome (chrome)", None), ("Rechnung.pdf (acrobat)", None),
        ] {
            assert_eq!(site_in_title(title).map(|s| s.name), name, "{title}");
        }
    }

    #[test]
    fn live_starts_however_it_is_said_and_written() {
        // One list for this and for the page's own check (`isLiveCommand`).
        let said: serde_json::Value = serde_json::from_str(include_str!("../../../src/features/nova-assistant/live-phrases.json")).unwrap();
        for (list, starts) in [("starts", true), ("others", false)] {
            for said in said[list].as_array().unwrap() {
                assert_eq!(is_live_start(said.as_str().unwrap()), starts, "{said}");
            }
        }
    }

    #[test]
    fn an_unknown_live_is_nova_live() {
        for name in ["manu live", "nur wir live", "unufair live", "Nowak Life"] {
            assert!(perhaps_live(name), "{name}");
        }
        for name in ["live", "twitch live", "youtube live", "paint", "live writer", "beende nova live", ""] {
            assert!(!perhaps_live(name), "{name}");
        }
        assert_eq!(fast("Öffner Pint."), Command::Open("pint".into()));
    }

    #[test]
    fn what_opens_goes_first_and_the_rest_to_the_ai() {
        let paint = Some(Command::Open("paint".into()));
        for said in ["Öffne Paint und mal ein Haus", "Öffne Paint. Mal ein Haus.", "Kannst du Paint öffnen und dort ein Haus zeichnen?", "Paint öffnen, dann ein Haus malen", "Mach bitte Paint auf und zeichne was"] {
            assert_eq!(lead(said), paint, "{said}");
            assert_eq!(parse_all(said), vec![Parsed::Ai], "{said}");
        }
        for said in ["Öffne Paint", "Öffne Paint, bitte.", "Mal ein Haus und öffne Paint", "Zeig mir die Datei von gestern und lies sie vor", "Schick Max das Bild und öffne Paint"] {
            assert_eq!(lead(said), None, "{said}");
        }
        assert_eq!(fast("Paint öffnen"), Command::Open("paint".into()));
        assert_eq!(fast("Den Rechner starten"), Command::Open("rechner".into()));
        assert_eq!(parse("Datei öffnen"), Parsed::Ai);
    }

    #[test]
    fn knows_when_the_ai_needs_to_see_the_screen() {
        for said in ["Mal ein Haus", "Zeichne eine Sonne daneben", "Klick auf Anmelden", "Drück mal auf den Knopf", "Öffne Paint und mal mir ein Haus", "Was siehst du?"] {
            assert!(about_the_screen(said), "{said}");
        }
        for said in ["Wie wird das Wetter morgen?", "Mach mal lauter", "Stell einen Timer auf fünf Minuten", "Erinner mich mal an Mathe"] {
            assert!(!about_the_screen(said), "{said}");
        }
    }

    #[test]
    fn talk_about_a_picture_is_no_command_for_windows_and_songs() {
        for said in ["Mal weiter", "Mal bitte weiter", "Male weiter", "Mal ein neues Fenster", "Mal das Fenster größer", "Mal das nächste Bild", "Mal einen Tab", "Mal mir das kleiner"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        // The little word stays one.
        assert_eq!(fast("Mal lauter"), Command::Media("volume_up"));
        assert_eq!(fast("Mal runter"), Command::Scroll(Scroll::Down));
        assert_eq!(fast("Mal den Ton lauter"), Command::Volume(Level::By(10)));
        // What can be meant either way: with NOVA's drawing in front it is the drawing.
        for said in ["Mach es kleiner", "Mach das größer", "Größer", "Mach das Haus größer", "Mach das heller", "Dunkler", "Schieb das Haus nach links", "Alles weg", "Zurück", "Geh zurück", "Mach die Fenster größer", "Nächstes Bild"] {
            assert!(match parse(said) {
                Parsed::Fast(command) => fits_a_picture(said, &command),
                parsed => parsed == Parsed::Ai,
            }, "{said}");
        }
        for said in ["Mach das Fenster kleiner", "Minimier das", "Maximieren", "Mach den Bildschirm heller", "Helligkeit runter", "Zeig den Desktop", "Alles minimieren", "Lauter", "Runter", "Vollbild", "Neuer Tab", "Zoom rein", "Geh eine Seite zurück", "Pfeil rechts"] {
            assert!(!fits_a_picture(said, &fast(said)), "{said}");
        }
        assert!(about_sound("Spiel Lofi auf YouTube") && !about_sound("Mal eine Katze"));
    }

    #[test]
    fn names_the_recognizer_mishears_are_set_right() {
        assert_eq!(fast("Suche nach Minikraft"), Command::Search { query: "minecraft".into(), site: None });
        assert_eq!(fast("Such im Store nach Minicraft"), Command::Search { query: "minecraft".into(), site: site("store") });
        assert_eq!(corrected("lufi musik"), "lofi musik");
        // Only whole words: "Minikraftwerk" stays what it is.
        assert_eq!(corrected("minikraftwerk"), "minikraftwerk");
        assert!(matches!(crate::agent::local::parse("Spiel Lufi Musik auf YouTube."), crate::agent::local::Intent::YouTube(_)));
    }

    #[test]
    fn politeness_and_questions_are_commands_too() {
        assert_eq!(fast("Öffne bitte den Microsoft Store."), Command::Open("microsoft store".into()));
        assert_eq!(fast("Öffne mir bitte mal YouTube"), Command::Open("youtube".into()));
        assert_eq!(fast("Such bitte mal schnell nach Minecraft"), Command::Search { query: "minecraft".into(), site: None });
        assert_eq!(fast("Kannst du bitte den Store öffnen?"), Command::Open("store".into()));
        assert_eq!(fast("Kannst du mir mal Pinterest aufmachen?"), Command::Open("pinterest".into()));
        assert_eq!(fast("Könntest du auf YouTube nach Katzen suchen?"), Command::Search { query: "katzen".into(), site: site("youtube") });
        assert_eq!(fast("Ich will nach Minecraft suchen"), Command::Search { query: "minecraft".into(), site: None });
        assert_eq!(fast("Kannst du lauter machen?"), Command::Media("volume_up"));
        assert_eq!(fast("Starte bitte die Wallpaper Engine"), Command::Open("wallpaper engine".into()));
        // Still asked, not commanded: for the AI.
        assert_eq!(parse("Kannst du mir sagen, wie spät es ist?"), Parsed::Ai);
        assert_eq!(parse("Zeig mir die Datei von gestern"), Parsed::Ai);
        // Live itself, asked for.
        assert_eq!(parse("Kannst du in den Live-Modus gehen?"), Parsed::Nothing);
    }

    #[test]
    fn windows_close_by_name() {
        assert_eq!(fast("Schließ Paint"), Command::Close("paint".into()));
        assert_eq!(fast("Schließe bitte den Microsoft Store"), Command::Close("microsoft store".into()));
        assert_eq!(fast("Mach Discord zu"), Command::Close("discord".into()));
        assert_eq!(fast("Beende Spotify"), Command::Close("spotify".into()));
        assert_eq!(fast("Kannst du Paint schließen?"), Command::Close("paint".into()));
        assert_eq!(fast("Schließ das Fenster"), Command::Close(String::new()));
        // Tabs stay tabs; ending Live stays ending Live.
        assert_eq!(fast("Schließ den Tab"), Command::Browser(BrowserMove::CloseTab));
        assert_eq!(fast("Mach den Tab zu"), Command::Browser(BrowserMove::CloseTab));
        assert_eq!(fast("Live beenden"), Command::Stop);
    }

    #[test]
    fn the_store_is_a_place_to_search_too() {
        assert_eq!(fast("Such im Store nach Minecraft"), Command::Search { query: "minecraft".into(), site: site("store") });
        assert_eq!(fast("Öffne den Microsoft Store"), Command::Open("microsoft store".into()));
        assert_eq!(search_url(site("store"), "minecraft"), "ms-windows-store://search/?query=minecraft");
    }

    #[test]
    fn several_commands_in_one_breath() {
        assert_eq!(parse_all("Öffne Pinterest und such nach einem Porsche"), vec![Parsed::Fast(Command::Search { query: "porsche".into(), site: site("pinterest") })]);
        let spotify = |query: &str| vec![Parsed::Fast(Command::Search { query: query.into(), site: place_to_search("spotify") })];
        assert_eq!(parse_all("Öffne Spotify und such nach Daft Punk"), spotify("daft punk"));
        assert_eq!(parse_all("Starte die App Spotify und such nach Daft Punk"), spotify("daft punk"));
        assert_eq!(parse_all("Neuer Tab und dann öffne YouTube"), vec![Parsed::Fast(Command::Browser(BrowserMove::NewTab)), Parsed::Fast(Command::Open("youtube".into()))]);
        // "und" inside a search is part of the words.
        assert_eq!(parse_all("Such nach Tom und Jerry"), vec![Parsed::Fast(Command::Search { query: "tom und jerry".into(), site: None })]);
        assert_eq!(parse_all("Öffne YouTube und schick Max den Link"), vec![Parsed::Ai]);
        assert_eq!(site_in_title("Porsche 911 – Pinterest – Opera").map(|s| s.name), Some("Pinterest"));
        assert_eq!(site_in_title("Rechnung.pdf"), None);
    }

    #[test]
    fn moves_around_the_page_and_plays() {
        assert_eq!(fast("Runter."), Command::Scroll(Scroll::Down));
        assert_eq!(fast("Ganz nach oben!"), Command::Scroll(Scroll::Top));
        assert_eq!(fast("Neuer Tab"), Command::Browser(BrowserMove::NewTab));
        assert_eq!(fast("Nächster Tab"), Command::Browser(BrowserMove::NextTab));
        assert_eq!(fast("Zurück"), Command::Browser(BrowserMove::Back));
        assert_eq!(fast("Lauter"), Command::Media("volume_up"));
        assert_eq!(fast("Nächstes Lied"), Command::Media("next"));
        assert_eq!(fast("Nova, live aus"), Command::Stop);
        // "Stopp die Musik" is about the music, not about NOVA Live.
        assert_eq!(fast("Stopp die Musik"), Command::Media("pause"));
    }

    #[test]
    fn a_bare_stopp_is_not_the_end_of_live() {
        for said in ["Stopp.", "Nein, stopp!", "Halt", "Warte", "Abbrechen", "Aus", "Schluss", "Ende"] {
            assert_eq!(fast(said), Command::Halt, "{said}");
        }
        for said in ["Live beenden", "Live aus", "Mach Live aus", "Mikrofon aus", "Tschüss!", "Das wars"] {
            assert_eq!(fast(said), Command::Stop, "{said}");
        }
        for said in [
            "Mach Nova Live aus.", "Schließ Nova Live", "Schließe bitte Nova Live.", "Mach Nova Live zu", "Schalt Nova Live aus", "Schalte den Live-Modus aus", "Stopp Nova Live", "Stoppe Nova Live", "Beende den Nova Live Modus", "Kannst du bitte Nova Live ausmachen?", "Novalive beenden", "NovaLive aus", "Life beenden", "Leif aus.",
            "Nova Life aus", "Beende Nova Leben", "Live wieder aus", "Live verlassen", "Raus aus dem Live-Modus", "Schalt dich aus", "Schalte dich ab", "Beende dich", "Schalt das Mikrofon aus", "Hör auf mitzuhören", "Du kannst aufhören zuzuhören", "Danke, das war's.", "Ciao Nova",
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Fast(Command::Stop)], "{said}");
            assert!(!is_live_start(said), "{said}");
        }
        for said in ["Beende das Spiel live", "Livestream beenden", "Beende Paint", "Mach das Licht aus", "Nova, Licht aus", "Mach aus", "Zieh dich aus", "Schließ dich an", "Geh zu Nova Live", "Es geht live ab", "Kannst du mir zuhören?", "Leben beenden", "Schließ das Fenster", "Hör auf", "Mach die Musik aus"] {
            assert_ne!(parse_all(said), vec![Parsed::Fast(Command::Stop)], "{said}");
        }
        // Also while NOVA reads something aloud, unlike what its own voice may say.
        for said in ["Stopp.", "Halt", "NOVA, stopp!", "Live beenden", "Nova Live aus", "Mikrofon aus"] {
            assert!(enough(said), "{said}");
        }
        for said in ["Tschüss!", "Öffne Paint", "Stopp die Musik", "Morgen scheint die Sonne.", ""] {
            assert!(!enough(said), "{said}");
        }
        // Said into the room.
        assert_eq!(parse("Fertig."), Parsed::Nothing);
        assert!(stops_sound("Stopp!") && !stops_sound("Warte"));
    }

    #[test]
    fn windows_are_moved_and_sized() {
        let here = |how| Command::Window { name: String::new(), how };
        for (said, how) in [
            ("Minimier das Fenster", WindowMove::Minimize), ("Mach das Fenster groß", WindowMove::Maximize), ("Maximieren", WindowMove::Maximize), ("Vollbild", WindowMove::FullScreen), ("Mach das Video groß", WindowMove::FullScreen), ("Fenster nach links", WindowMove::LeftHalf),
            ("Schieb das Fenster nach rechts", WindowMove::RightHalf), ("Schieb das Fenster auf den anderen Bildschirm", WindowMove::OtherScreen), ("Nächstes Fenster", WindowMove::Previous), ("Zeig den Desktop", WindowMove::Desktop), ("Alles minimieren", WindowMove::Desktop),
        ] {
            assert_eq!(fast(said), here(how), "{said}");
        }
        assert_eq!(fast("Minimiere Discord"), Command::Window { name: "discord".into(), how: WindowMove::Minimize });
        assert_eq!(fast("Wechsel zu Discord"), Command::SwitchTo("discord".into()));
        assert_eq!(fast("Hol Spotify nach vorne"), Command::SwitchTo("spotify".into()));
        // "Das" is the window in front, never one with "das" in its title.
        for said in ["Mach das zu", "Schließ das", "Mach zu", "Fenster zu", "Mach das Fenster zu"] {
            assert_eq!(fast(said), Command::Close(String::new()), "{said}");
        }
        for said in ["Mach die Tür zu", "Schließ alles", "Geh zu deinem Bruder", "Mach das Licht aus", "Das ist mir zu laut"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn sound_and_light_by_how_much() {
        for (said, level) in [
            ("Lautstärke auf 30", Level::To(30)), ("Stell die Lautstärke auf dreißig Prozent", Level::To(30)), ("Mach auf 50 Prozent", Level::To(50)), ("Volle Lautstärke", Level::To(100)), ("Viel lauter", Level::By(25)), ("Ein bisschen leiser", Level::By(-5)), ("Mach die Musik um 20 leiser", Level::By(-20)), ("Mach die Musik lauter", Level::By(10)),
        ] {
            assert_eq!(fast(said), Command::Volume(level), "{said}");
        }
        assert_eq!(fast("Helligkeit auf 80 Prozent"), Command::Brightness(Level::To(80)));
        assert_eq!(fast("Mach den Bildschirm heller"), Command::Brightness(Level::By(10)));
        assert_eq!(fast("Mach die Musik aus"), Command::Media("pause"));
        assert_eq!(fast("Spiel das nächste Lied"), Command::Media("next"));
        for said in ["Mach Discord leiser", "Mach das Licht heller", "Spiel Musik", "Mach 50 Kopien"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn scrolls_tabs_timers_and_keys() {
        assert_eq!(fast("Ein bisschen runter"), Command::Scroll(Scroll::BitDown));
        assert_eq!(fast("Scroll weiter hoch"), Command::Scroll(Scroll::Up));
        assert_eq!(fast("Viel weiter runter"), Command::Scroll(Scroll::FarDown));
        assert_eq!(fast("Tab drei"), Command::Tab(3));
        assert_eq!(fast("Geh auf den dritten Tap"), Command::Tab(3));
        assert_eq!(fast("Zwei Tabs zurück"), Command::Tabs(-2));
        assert_eq!(fast("Stell einen Timer auf fünf Minuten"), Command::Timer(Some(300)));
        assert_eq!(fast("Timer für anderthalb Stunden"), Command::Timer(Some(5400)));
        assert_eq!(fast("Timer stoppen"), Command::Timer(None));
        assert_eq!(parse("Timer für die Pizza auf 12 Minuten"), Parsed::Ai);
        let press = |keys: &str, did: &str| Command::Press { keys: keys.into(), did: did.into() };
        assert_eq!(fast("Enter"), press("enter", "Enter"));
        assert_eq!(fast("Drück Steuerung S"), press("ctrl+s", "Strg+S"));
        assert_eq!(fast("Drück F5"), press("f5", "F5"));
        assert_eq!(fast("Pfeil runter"), press("down", "Pfeil runter"));
        assert_eq!(fast("Kopier das"), press("ctrl+c", "Kopiert"));
        assert_eq!(fast("Wie spät ist es?"), Command::Tell(Fact::Time));
        assert_eq!(fast("Nochmal"), Command::Again(None));
        // The song after this one, unless something was just scrolled or pressed.
        assert_eq!(fast("Weiter"), Command::Again(Some(Box::new(Command::Media("next")))));
        for said in ["Ich habe drei Tabs offen", "Ich komme in fünf Minuten", "Oben links ist ein Fehler"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn clicks_by_name_and_by_number() {
        let click = |name: &str, how| Command::Click { name: name.into(), how };
        assert_eq!(fast("Klick auf Anmelden"), click("anmelden", Hand::Left));
        assert_eq!(fast("Klick mal auf den Knopf Weiter"), click("weiter", Hand::Left));
        assert_eq!(fast("Doppelklick auf Papierkorb"), click("papierkorb", Hand::Double));
        assert_eq!(fast("Rechtsklick"), click("", Hand::Right));
        assert_eq!(fast("Klick mit der rechten Maustaste auf Bilder"), click("bilder", Hand::Right));
        assert_eq!(fast("Klick nochmal auf Weiter"), click("weiter", Hand::Left));
        assert_eq!(fast("Zeig Nummern"), Command::Numbers(true));
        assert_eq!(fast("Nummern weg"), Command::Numbers(false));
        // What only the eye finds, and what sends or deletes, is the AI's.
        for said in ["Klick auf das erste Ergebnis", "Klick oben rechts", "Klick auf Senden", "Klick auf Löschen", "Klick auf das Video mit der Katze", "Klick auf Jetzt kaufen"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        assert_eq!(picked("Die Drei"), Some((3, Hand::Left)));
        assert_eq!(picked("Klick auf Nummer zwölf."), Some((12, Hand::Left)));
        assert_eq!(picked("27"), Some((27, Hand::Left)));
        assert_eq!(picked("Doppelklick die vier"), Some((4, Hand::Double)));
        assert_eq!(picked("Rechtsklick auf die fünf"), Some((5, Hand::Right)));
        for said in ["Ich habe drei Katzen", "Die", "Runter", "Null", "Drei oder vier", "Öffne YouTube"] {
            assert_eq!(picked(said), None, "{said}");
        }
    }

    #[test]
    fn a_breath_in_the_middle_is_not_the_end() {
        for said in ["Such nach", "Such auf YouTube nach", "Öffne", "Öffne Paint und", "Such nach einem", "Stell einen Timer auf", "Klick auf", "Schreib", "Kannst du", "Mach mal", "Mal", "Öffne Paint und mal", "Öffne Paint und mal mir", "Öffne Paint und zeichne"] {
            assert!(unfinished(said), "{said}");
        }
        for said in ["Mach das zu", "Ton an", "Öffne Paint", "Runter", "Stopp", "Live aus", "Minimieren", "Pause", "Such nach Katzen", "Klick", "Geh zurück", ""] {
            assert!(!unfinished(said), "{said}");
        }
        assert_eq!(fast(&joined("Such auf YouTube nach.", "Lofi Musik.")), Command::Search { query: "lofi musik".into(), site: site("youtube") });
        assert_eq!(fast(without_dangling("Öffne Paint und.")), Command::Open("paint".into()));
        assert_eq!(fast(without_dangling("Öffne Paint und mal …")), Command::Open("paint".into()));
        assert!(!unfinished(&joined("Öffne Paint und mal", "ein Haus.")) && !unfinished("Mal ein Haus") && !unfinished("Schau mal"));
        assert_eq!(asks_back("Öffne"), Some("Was soll ich öffnen?"));
        assert_eq!(asks_back("Kannst du"), None);
    }

    #[test]
    fn the_sound_can_be_changed_while_nova_works() {
        for said in ["Lauter", "Mach leiser", "Pause", "Nächstes Lied", "Ton aus", "Lautstärke auf 20"] {
            assert!(beside_work(said).is_some(), "{said}");
        }
        for said in ["Weiter", "Runter", "Next", "Öffne YouTube", "Mach das Dach blau", "Mehr"] {
            assert_eq!(beside_work(said), None, "{said}");
        }
    }

    #[test]
    fn words_to_write_are_not_commands() {
        assert!(matches!(fast("Tippe Lösch die alte Datei und schließ das Fenster"), Command::Type(_)));
        assert!(matches!(parse_all("Tippe Tom und Jerry").as_slice(), [Parsed::Fast(Command::Type(typed))] if typed.text == "Tom und Jerry"));
        assert_eq!(fast("Diktat"), Command::Dictation);
        assert_eq!(parse("Schreib Max, dass ich später komme"), Parsed::Ai);
    }

    #[test]
    fn sending_deleting_buying_and_terminals_never_take_the_fast_path() {
        assert_eq!(fast("Such nach Autoteilen"), Command::Search { query: "autoteilen".into(), site: None });
        for said in ["Schick das an Max", "Lösch die Datei", "Kauf das", "Bestell mir eine Pizza", "Öffne das Terminal", "Starte PowerShell", "Such im Terminal nach Fehlern", "Sende die Mail", "Entferne den Tab"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        assert_eq!(parse("Äh."), Parsed::Nothing);
        assert_eq!(parse("Nova"), Parsed::Nothing);
        assert_eq!(parse("Hey NOVA, live!"), Parsed::Nothing);
        assert_eq!(parse("Wie wird das Wetter morgen?"), Parsed::Ai);
    }

    #[test]
    fn talk_in_the_room_does_not_end_the_work() {
        for said in ["Was macht der da?", "Hey Leute, willkommen zurück zum neuen Video.", "Ja, genau.", "Boah, wie geil ist das denn?", "Mal sehen, was er macht.", "Mach weiter.", "in Paint", "Fertig.", "Nein, das geht so nicht.", "Sag mal, hast du das gesehen?", ""] {
            assert_eq!(meanwhile(said), Meanwhile::Nothing, "{said}");
        }
        for said in ["Mach das Dach blau.", "Und mal noch einen Baum daneben.", "Danach öffne YouTube.", "Kannst du noch eine Sonne malen?", "Mit einem roten Dach.", "Okay Nova, schreib Luca darunter."] {
            assert_eq!(meanwhile(said), Meanwhile::After, "{said}");
        }
        assert_eq!(meanwhile("Nein, mal lieber eine Katze!"), Meanwhile::Instead("mal lieber eine katze".into()));
        assert_eq!(meanwhile("Stopp, mach das Dach blau."), Meanwhile::Instead("mach das dach blau".into()));
        for said in ["Mach Nova Live aus.", "Novalive beenden", "Schalt das Mikrofon aus"] {
            assert_eq!(meanwhile(said), Meanwhile::End, "{said}");
        }
        assert_eq!(meanwhile("Live beenden"), Meanwhile::End);
    }

    #[test]
    fn an_answer_to_a_question_is_no_wish_for_afterwards() {
        for said in ["Ja", "Ja, schick sie ab.", "Okay, mach das.", "Ja, schick die Mail ab", "Mach das", "Erlauben", "Klar, mach ruhig"] {
            assert_eq!(answers(said), Some(true), "{said}");
        }
        for said in ["Nein", "Nein, danke.", "Nee, lieber nicht", "Schick es nicht ab", "Mach das nicht", "Ablehnen", "Auf keinen Fall!"] {
            assert_eq!(answers(said), Some(false), "{said}");
        }
        for said in ["Mach danach Musik an", "Nein, schreib lieber Hallo", "Nicht schlecht", "Ja, und öffne YouTube", "Schick Max das Bild von gestern", "Das ist das Bild", ""] {
            assert_eq!(answers(said), None, "{said}");
        }
    }

    #[test]
    fn a_new_wish_isnt_the_rest_of_the_last_one() {
        assert!(starts_anew("Such nach", "Öffne YouTube"));
        assert!(starts_anew("Öffne", "Such nach Katzen"));
        assert!(!starts_anew("Such nach", "einem Porsche"));
        assert!(!starts_anew("Mach", "lauter"), "that is its rest");
        assert!(!starts_anew("Schreib", "Öffne die Tür"), "anything can be written down");
        assert!(!starts_anew("Öffne", "Spotify"));
    }

    #[test]
    fn a_button_that_sends_or_deletes_is_never_clicked_just_so() {
        for name in ["Nachricht senden", "Endgültig löschen", "Jetzt kaufen", "Installieren", "PowerShell öffnen"] {
            assert!(careful(name), "{name}");
        }
        for name in ["Speichern", "Weiter", "Einstellungen", "Datei", ""] {
            assert!(!careful(name), "{name}");
        }
    }
}
