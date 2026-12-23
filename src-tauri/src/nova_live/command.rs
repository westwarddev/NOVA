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
    // "Geh auf amazon.de und such Kopfhörer": the same site by its address.
    let host = name.strip_prefix("www.").unwrap_or(name);
    let here = |home: &str| host.contains('.') && home.strip_prefix("https://").is_some_and(|home| home.strip_prefix("www.").unwrap_or(home).trim_end_matches('/') == host);
    SITES.iter().find(|(names, site)| names.contains(&name) || here(site.home)).map(|(_, site)| *site)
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
    /// "Vollbild aus".
    NoFullScreen,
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
    "terminal", "konsole", "powershell", "cmd", "kommandozeile", "eingabeaufforderung", "befehl", "install", "setup", "deinstall", "formatier", "herunterfahren", "neustart", "restart", "abmelden",
    // The same on other buttons: "Absenden", "Einreichen", "Zur Kasse".
    "absend", "abschick", "versend", "weiterleit", "einreich", "submit", "veröffentlich", "publish", "buchen", "kasse", "checkout", "kostenpflichtig", "kündig", "spende", "leeren", "uninstall",
    // What costs money by other names: a bid counts at once, and so does a rented film.
    "vorbestell", "gebot", "bieten", "mitbieten", "leihen", "mieten", "purchase", "preorder", "subscribe", "abonnieren", "donate",
];
/// Those of them that count in a search too: "Such nach Autoteilen" buys and shares nothing.
/// Names that only begin like one of those: "Postman", "Kaufland". To open what is called so, or to
/// move its window, sends, deletes and buys nothing. A button of such a name stays with
/// the AI (`careful`), and so does each other word of what was said ("Postfach leeren").
const ONLY_NAMES: &[&str] = &["sendung", "sender", "postman", "posteingang", "postfach", "poster", "postbank", "kaufland", "kaufhaus", "teilnehm", "befehlsblock"];
const COMMAND_LINES: &[&str] = &["terminal", "konsole", "powershell", "cmd", "kommandozeile", "eingabeaufforderung"];

/// Lower case, letters, digits, dots and spaces; the wake word and politeness cut off.
pub fn normalize(text: &str) -> String {
    let text = without_tag(text);
    let lower: Vec<char> = text.to_lowercase().replace(['’', '\''], "").replace(" & ", " und ").replace('%', " prozent ").chars().collect();
    let digit = |at: Option<usize>| at.and_then(|at| lower.get(at)).is_some_and(char::is_ascii_digit);
    let kept: String = lower
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            // "1,5 Stunden" is one number, and not a one and a five.
            ',' if digit(i.checked_sub(1)) && digit(Some(i + 1)) => '.',
            c if c.is_alphanumeric() || *c == '.' => *c,
            // "C++" and "Notepad++" are other things than "C" and "Notepad". "Strg+C" are two keys.
            '+' if lower.get(i + 1) == Some(&'+') && i > 0 && lower[i - 1].is_alphanumeric() || i > 1 && lower[i - 1] == '+' && lower[i - 2].is_alphanumeric() => '+',
            _ => ' ',
        })
        .collect();
    let kept = so_many_times(&kept);
    let mut words: Vec<&str> = kept.split_whitespace().map(|w| w.trim_end_matches('.')).filter(|w| !w.is_empty() && !HESITATION.contains(w)).collect();
    // "Öffne, öffne Paint", "Such nach, nach Katzen": begun twice. "Runter, runter" is meant so.
    words.dedup_by(|a, b| a == b && (matches!(*a, "öffne" | "starte" | "schließ" | "such" | "suche" | "geh" | "mach" | "nach" | "auf") || ARTICLES.contains(a)));
    let explains = words.first().is_some_and(|w| matches!(*w, "jetzt" | "und" | "dann" | "so" | "also"));
    loop {
        let before = words.len();
        while words.first().is_some_and(|w| CALLS.contains(w)) {
            words.remove(0);
        }
        // "Schließ NOVA" is about NOVA's own window; "Stopp, NOVA" only calls her.
        // "Klick auf Nicht jetzt" is a button.
        while matches!(words.last(), Some(&("bitte" | "nova" | "mal" | "danke" | "dankeschön" | "jetzt"))) && !words.ends_with(&["auf", "nicht", "jetzt"]) && !(words.len() == 2 && words[1] == "nova" && ABOUT_A_WINDOW.contains(&words[0])) {
            words.pop();
        }
        if words.len() > 3 && words.ends_with(&["bitte", "schnell"]) {
            words.truncate(words.len() - 2);
        }
        if words.len() == before {
            break;
        }
    }
    // "Öffne bitte den Store", "Such mal schnell nach …": politeness inside a command too.
    words.retain(|w| !matches!(*w, "bitte" | "bidde"));
    // "Sei so lieb und öffne Paint", "Wärst du so nett und öffnest Paint?"
    if let Some(at) = words.iter().position(|w| *w == "und").filter(|at| *at + 2 < words.len() && matches!(&words[..*at], ["sei" | "wärst" | "bist", .., "so", "lieb" | "nett" | "gut"])) {
        words.drain(..=at);
        if ASKED_AS.iter().any(|(asked, _)| *asked == words[0]) {
            words.insert(1, "du");
        }
    }
    // "Ja, mach mal lauter", "So, dann öffne Paint", "Nein, zurück": what is meant comes after it.
    // "Noah, öffne Paint" was "NOVA, öffne Paint".
    if let Some(at) = words.iter().position(|w| !CHATTER.contains(w) && !CALLS.contains(w) && (*w == "nur" || !NAME_MISHEARD.contains(w))).filter(|at| *at > 0) {
        let rest = words[at..].join(" ");
        let moves = || matches!(fixed(&rest).or_else(|| measured(&rest)), Some(Command::Scroll(_) | Command::Browser(_) | Command::Volume(_) | Command::Media("volume_up" | "volume_down" | "next" | "previous")));
        // "Gut, nächster Tab", "Ja, nächstes Lied."
        let plain = || words.len() - at > 1 && (times(&rest).is_some() || matches!(known(&rest), Some(Command::Browser(_) | Command::Tab(_) | Command::Tabs(_) | Command::Media("next" | "previous") | Command::Tell(_) | Command::Timer(_))));
        // "Danke, das war's."
        let ends = words[..at].contains(&"danke") && is_stop(&rest);
        if ends || plain() || (words.len() - at > 1 && begins_command(words[at])) || (matches!(words[at - 1], "ja" | "nein" | "nee") && moves()) {
            words.drain(..at);
        }
    }
    // "Öffne als nächstes Paint."
    if let Some(at) = words.windows(2).position(|pair| pair == ["als", "nächstes"]).filter(|_| words.len() > 3) {
        words.drain(at..at + 2);
    }
    // "Öffner Pint" was "Öffne Paint".
    if words.len() > 1 && matches!(words[0], "öffner" | "offner" | "öffnet" | "offne" | "öffen" | "eröffne") {
        words[0] = "öffne";
    }
    as_it_was_said(&mut words);
    // "Machst du mal lauter?", "Öffnest du mir Paint?" But "Jetzt öffnest du Paint" explains it to somebody.
    if words.len() > 2 && words[1] == "du" && !explains {
        if let Some((_, verb)) = ASKED_AS.iter().find(|(asked, _)| *asked == words[0]) {
            words[0] = verb;
            words.remove(1);
        }
    }
    // "Tu mal Paint aufmachen", "Tu Discord weg."
    if words.len() > 2 && matches!(words[0], "tu" | "tue") {
        if AS_COMMAND.iter().any(|(asked, ..)| words.last() == Some(asked)) {
            words[0] = "kannst";
            words.insert(1, "du");
        } else {
            words[0] = "mach";
        }
    }
    // "Suchen nach Katzen", "Klicken auf Weiter", "Geht auf YouTube": an ending too many, as it is heard.
    if words.len() > 2 && matches!(words[1], "nach" | "auf") {
        words[0] = match words[0] {
            "suchen" => "such",
            "klicken" => "klick",
            "geht" | "gehen" => "geh",
            verb => verb,
        };
    }
    if let Some((_, verb)) = words.first().and_then(|first| VERBS_AS_ONE.iter().find(|(said, _)| said == first)) {
        words[0] = verb;
    }
    for word in words.iter_mut().skip(1) {
        if let Some((_, full)) = SHORT_ARTICLES.iter().find(|(short, _)| short == word) {
            *word = full;
        }
    }
    // "Klick noch einmal auf Weiter": as one word, like "nochmal".
    if words.first().is_some_and(|first| matches!(*first, "klick" | "doppelklick" | "rechtsklick" | "drück")) {
        // Not the button "Noch einmal" itself. The "mal" of "Enter noch mal" is gone by now.
        while let Some(at) = words.windows(2).position(|pair| matches!(pair, ["noch", "einmal" | "mal"])).filter(|at| words[at - 1] != "auf") {
            words[at] = "nochmal";
            words.remove(at + 1);
        }
        if words.len() > 2 && words.last() == Some(&"noch") {
            words.pop();
        }
    }
    let searches = words.first().is_some_and(|first| SEARCH_VERBS.contains(first));
    // "Öffne Paint, okay?", "Mach lauter, ja". But "Klick auf Okay" is a button.
    if words.first().is_some_and(|first| begins_command(first)) && !searches && !matches!(words[0], "klick" | "doppelklick" | "rechtsklick" | "drück" | "wähl" | "spiel") {
        while words.len() > 2 && matches!(words.last(), Some(&("ok" | "okay" | "ja" | "gell" | "ne" | "eine" | "einmal" | "verstanden" | "schnell" | "sofort" | "endlich" | "bitteschön"))) {
            words.pop();
        }
    }
    // "Discord an", "Spotify ausmachen."
    if let [name @ .., what @ ("an" | "anmachen" | "aus" | "ausmachen")] = words.as_slice() {
        if is_program(&name.join(" ")) && !THINGS.contains(&name[0]) {
            let what = if what.starts_with("an") { "an" } else { "aus" };
            words.pop();
            words.push(what);
            words.insert(0, "mach");
        }
    }
    // "Schalt die Musik ab" is off; "Musik ab!" is on.
    if words.len() > 2 && matches!(words[0], "schalt" | "stell" | "dreh") && words.last() == Some(&"ab") {
        words.pop();
        words.push("aus");
    }
    if words.len() > 2 && words[0] == "schalt" && words.last() == Some(&"ein") {
        words.pop();
        words.push("an");
    }
    // "Wechsel wieder zu Paint."
    if words.len() > 3 && matches!(words[0], "wechsel" | "geh") && words[1] == "wieder" {
        words.remove(1);
    }
    // "Mach des zu", as one says it in the south.
    if words.len() > 1 && words[1] == "des" && begins_command(words[0]) {
        words[1] = "das";
    }
    // "Neuer Tap", "Tap zu": what the recognizer makes of "Tab".
    if !searches {
        for word in words.iter_mut() {
            match *word {
                "tap" | "täb" => *word = "tab",
                "taps" | "täbs" => *word = "tabs",
                "mucke" => *word = "musik",
                _ => {}
            }
        }
    }
    // "Bitte einmal Paint öffnen."
    while words.len() > 2 && SOFT_WORDS.contains(&words[0]) && AS_COMMAND.iter().any(|(asked, ..)| *asked != "googeln" && words.last() == Some(asked)) {
        words.remove(0);
    }
    let mut at = 1;
    while words.len() > 2 && at < words.len() - 1 {
        match words[at] {
            // "Geh schon mal vor" is said to somebody going out.
            "schon" if words[at + 1] == "mal" => break,
            soft if SOFT_WORDS.contains(&soft) => {
                words.remove(at);
            }
            "mir" | "uns" => at += 1,
            _ => break,
        }
    }
    // "Mach das mal leiser", "Mach die Musik doch kurz aus". After "und" it is the verb ("… und mal ein Haus").
    if words.first().is_some_and(|first| begins_command(first)) && !searches {
        let named = matches!(words[0], "klick" | "doppelklick" | "rechtsklick" | "drück" | "wähl" | "öffne" | "starte" | "start");
        let mut at = 2;
        while at + 1 < words.len() {
            let soft = words[at] == "mal" || (!named && SOFT_WORDS.contains(&words[at]));
            if soft && !matches!(words[at - 1], "und" | "dann" | "noch") {
                words.remove(at);
            } else {
                at += 1;
            }
        }
        // "Scroll dann runter"; "Drück nochmal Enter", "Klick wieder auf Weiter".
        let presses = matches!(words[0], "klick" | "doppelklick" | "rechtsklick" | "drück");
        // "Klick auf Weiter drauf."
        if presses && words.len() > 3 && words[1] == "auf" && words.last() == Some(&"drauf") {
            words.pop();
        }
        while words.len() > 2 && (words[1] == "dann" || (presses && (matches!(words[1], "nochmal" | "wieder" | "auch" | "noch") || (matches!(words[1], "da" | "hier" | "dort") && words[2] == "auf"))) || (words[1] == "nochmal" && matches!(words[0], "geh" | "zeig" | "wechsel" | "scroll"))) {
            words.remove(1);
        }
        // "Lad die Seite nochmal neu", "Mach nochmal lauter"; "Spiel das Lied nochmal ab" is from its start.
        if words.last().is_some_and(|w| matches!(*w, "neu" | "lauter" | "leiser" | "heller" | "dunkler" | "größer" | "kleiner" | "runter" | "hoch" | "unten" | "oben" | "zurück" | "pause")) {
            words.retain(|w| *w != "nochmal");
        }
        // "Öffne Paint mal kurz", "Drück Enter nochmal."
        while words.len() > 2 && !matches!(words[words.len() - 2], "auf" | "zu" | "in" | "und" | "dann" | "noch") && !ARTICLES.contains(&words[words.len() - 2]) && words.last().is_some_and(|w| matches!(*w, "mal" | "kurz" | "eben" | "doch" | "einfach" | "gleich" | "schnell") || (presses && *w == "nochmal")) {
            words.pop();
        }
        // "Mach mir mal Paint auf."
        if words.len() > 3 && words[1] == "mir" && matches!(words[0], "mach" | "stell" | "schließ" | "starte" | "stopp" | "dreh") {
            words.remove(1);
        }
    }
    polite(&words.join(" "))
}

/// Whole commands as the recognizer hears them now and then, set right where nothing else can have
/// been meant. (Of 500 spoken by synthetic voices, these came more than once or would be common.)
fn as_it_was_said(words: &mut Vec<&str>) {
    let meant: &[&str] = match words.as_slice() {
        ["leise"] => &["leiser"],
        ["pausa"] => &["pause"],
        ["helle"] => &["heller"],
        ["dunkle"] => &["dunkler"],
        ["unter"] => &["runter"],
        ["neue", "tab" | "tap"] => &["neuer", "tab"],
        ["nächste", "tab" | "tap"] => &["nächster", "tab"],
        ["vorige" | "vorherige" | "letzte", "tab" | "tap"] => &["voriger", "tab"],
        ["druck" | "duck" | "drift" | "track", "enter"] => &["drück", "enter"],
        ["druck" | "duck" | "drift" | "track", "escape"] => &["drück", "escape"],
        ["musik", "on"] => &["musik", "an"],
        ["next" | "nächster", "song" | "sound"] => &["nächster", "song"],
        ["zum" | "sum" | "summen", "rein"] => &["zoom", "rein"],
        ["zum" | "sum" | "summen", "raus"] => &["zoom", "raus"],
        ["voll", "bild"] => &["vollbild"],
        ["zeig", "nummer"] => &["zeig", "nummern"],
        ["liebe", "beenden"] => &["live", "beenden"],
        ["verkleinere" | "verkleiner" | "verkleinert", "das", "fenster"] => &["fenster", "kleiner"],
        ["vergrößere" | "vergrößer" | "vergrößert", "das", "fenster"] => &["fenster", "größer"],
        ["point", what @ ("öffnen" | "starten" | "schließen" | "auf" | "zu")] => {
            *words = vec!["paint", what];
            return;
        }
        ["öffne" | "starte" | "schließ", "point"] => {
            words[1] = "paint";
            return;
        }
        // "Kick auf Weiter"; the site is only called "Kick".
        ["kick", "auf", _, ..] => {
            words[0] = "klick";
            return;
        }
        // "Nach YouTube auf" was "Mach YouTube auf"; "Of my Instagram", "Startet Spotify" and "Starke Discord".
        ["nach", name @ .., "auf" | "zu" | "aus"] if is_program(&name.join(" ")) => {
            words[0] = "mach";
            return;
        }
        ["startet" | "starke", name @ ..] if is_program(&name.join(" ")) => {
            words[0] = "starte";
            return;
        }
        ["of", name] | ["of", "a" | "my" | "the", name] if is_program(name) || *name == "pint" => {
            *words = vec!["öffne", name];
            return;
        }
        _ => return,
    };
    *words = meant.to_vec();
}

/// "Such nach Katzen, okay?", "Öffne Paint, ja?": what hangs on behind a comma is no part of it.
fn without_tag(text: &str) -> &str {
    let whole = text.trim_end_matches(|c: char| !c.is_alphanumeric());
    let Some((before, tag)) = whole.rsplit_once([',', '.', '!']) else { return text };
    let tag = tag.trim().to_lowercase();
    let asked = text.trim_end().ends_with('?');
    if tag.is_empty() || before.trim().is_empty() || !(matches!(tag.as_str(), "okay" | "ok" | "ja" | "ne" | "nä" | "gell" | "verstanden" | "los" | "na los" | "mach schon" | "aber schnell" | "aber flott" | "aber dalli" | "hopp" | "hopp hopp" | "zack zack" | "danke dir") || (asked && matches!(tag.as_str(), "oder" | "nicht wahr"))) || !text[before.len() + 1..].starts_with(char::is_whitespace) {
        return text;
    }
    before
}

/// "Drei mal", "3 mal" and "3x" as one word, so that this "mal" isn't taken for the little one.
/// "5 mal 5" stays a sum, and what is searched for ("Nexus 5X") as it is.
fn so_many_times(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.iter().any(|w| SEARCH_VERBS.contains(w) || matches!(*w, "suchen" | "googeln" | "spiel")) {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for (at, word) in words.iter().enumerate() {
        // "Tab drei mal", "Füg das ein mal": the little word after all.
        let named = at > 1 && matches!(words[at - 2], "tab" | "nummer") || at > 0 && words[at - 1] == "ein";
        let sum = named || words.get(at + 1).is_some_and(|next| count::number(next).is_some());
        match out.last_mut() {
            Some(before) if *word == "mal" && !sum && count::number(before).is_some() => before.push_str("mal"),
            _ => out.push(match word.strip_suffix('x').filter(|n| !sum && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
                Some(often) => format!("{often}mal"),
                None => word.to_string(),
            }),
        }
    }
    out.join(" ")
}

/// The wake word and small words in front of a command.
const CALLS: &[&str] = &["hey", "hallo", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "also", "und", "jetzt"];
const HESITATION: &[&str] = &["äh", "ähm", "öh", "öhm", "ehm", "hm", "hmm", "mhm", "mh"];
/// Said before a command, but words of their own: only cut off where a command follows.
const CHATTER: &[&str] = &["ja", "jo", "nein", "nee", "ne", "nö", "so", "komm", "dann", "danach", "gut", "super", "ach", "oh", "ey", "hi", "moin", "naja", "doch", "danke", "sorry", "entschuldigung", "genau", "cool", "perfekt", "nun", "los", "na", "schon", "hopp", "zuerst", "erstmal", "digga", "mann", "bruder", "digger", "bro", "alter", "yo", "liebe"];
const ABOUT_A_WINDOW: &[&str] = &["öffne", "starte", "schließ", "schließe", "minimier", "minimiere", "maximier", "maximiere"];
const SHORT_ARTICLES: &[(&str, &str)] = &[("nen", "einen"), ("ne", "eine"), ("nem", "einem"), ("ner", "einer"), ("dat", "das"), ("dit", "das"), ("det", "das"), ("uff", "auf"), ("ma", "mal"), ("zua", "zu"), ("nunter", "runter"), ("nauf", "hoch"), ("bisserl", "bisschen")];

/// "Klick nicht auf Senden", "Such nicht nach Katzen", "Schließ nie Discord": told not to. The
/// button "Nicht speichern" is one all the same.
fn refuses(said: &str) -> bool {
    let words: Vec<&str> = said.split(' ').collect();
    // "Klick nicht" looked for a button with "nicht" in its name.
    if words.len() == 2 && begins_command(words[0]) && matches!(words[1], "nicht" | "nichts" | "nie" | "niemals" | "nirgends") {
        return true;
    }
    if words.len() < 3 || !begins_command(words[0]) {
        return false;
    }
    let after = usize::from(matches!(words[1], "bloß" | "ja" | "auch" | "besser" | "lieber"));
    let Some(no) = words.get(1 + after) else { return false };
    if !matches!(*no, "nicht" | "nie" | "niemals" | "kein" | "keine" | "keinen" | "nirgends") {
        return false;
    }
    let rest = &words[2 + after..];
    !matches!(words[0], "klick" | "doppelklick" | "rechtsklick" | "drück" | "wähl") || matches!(rest, ["auf" | "mehr" | "da" | "hier" | "die" | "den" | "das", ..]) || keys(&format!("drück {}", rest.join(" "))).is_some()
}

/// The verbs commands begin with, as `VERBS_AS_ONE` leaves them and as they are said.
fn begins_command(word: &str) -> bool {
    const VERBS: &[&str] = &[
        "öffne", "starte", "start", "mach", "schließ", "beende", "such", "google", "spiel", "stell", "klick", "doppelklick", "rechtsklick", "scroll", "geh", "zeig", "wechsel", "minimier", "maximier", "pausier", "stopp", "halt", "dreh", "schalt", "lad", "drück", "wähl", "hol", "bring", "schieb", "verschieb", "pack", "kopier", "markier",
        "füg", "speicher", "überspring", "aktualisier", "kannst", "könntest", "kannste", "würdest",
    ];
    VERBS.contains(&word) || VERBS_AS_ONE.iter().any(|(said, _)| *said == word)
}

/// Verbs of commands in their other forms, as one.
const VERBS_AS_ONE: &[(&str, &str)] = &[
    ("scrolle", "scroll"), ("scrollt", "scroll"), ("scoll", "scroll"), ("schroll", "scroll"), ("click", "klick"), ("drückt", "drück"), ("fügt", "füg"), ("kopiert", "kopier"), ("speichert", "speicher"), ("wechselt", "wechsel"), ("zeigt", "zeig"), ("macht", "mach"), ("scrol", "scroll"), ("skroll", "scroll"), ("skrolle", "scroll"), ("klicke", "klick"), ("klickt", "klick"), ("drücke", "drück"), ("wechsle", "wechsel"), ("wechsele", "wechsel"), ("minimiere", "minimier"), ("maximiere", "maximier"), ("stelle", "stell"), ("mache", "mach"), ("wähle", "wähl"), ("kopiere", "kopier"),
    ("markiere", "markier"), ("pausiere", "pausier"), ("stoppe", "stopp"), ("stoppt", "stopp"), ("halte", "halt"), ("machs", "mach es"), ("zoome", "zoom"), ("zoomt", "zoom"), ("ofne", "öffne"), ("schließe", "schließ"), ("schließt", "schließ"), ("schlies", "schließ"), ("schliess", "schließ"), ("schliesse", "schließ"), ("schiebe", "schieb"), ("verschiebe", "verschieb"), ("schalte", "schalt"), ("lade", "lad"), ("spiele", "spiel"), ("suche", "such"), ("gehe", "geh"),
    ("hole", "hol"), ("bringe", "bring"), ("zeige", "zeig"), ("lege", "leg"), ("setze", "setz"), ("packe", "pack"), ("drehe", "dreh"), ("ziehe", "zieh"), ("überspringe", "überspring"), ("skippe", "skip"), ("googele", "google"), ("aktualisiere", "aktualisier"), ("doppelklicke", "doppelklick"), ("speichere", "speicher"), ("füge", "füg"), ("wiederhole", "wiederhol"),
    ("erhöhe", "erhöh"), ("verringere", "verringer"), ("reduziere", "reduzier"), ("senke", "senk"),
];

/// Not "Spielst du Minecraft?" and "Gehst du runter?": those are asked of people.
const ASKED_AS: &[(&str, &str)] = &[
    ("machst", "mach"), ("öffnest", "öffne"), ("startest", "starte"), ("schließt", "schließ"), ("zeigst", "zeig"), ("klickst", "klick"), ("scrollst", "scroll"), ("drückst", "drück"), ("stellst", "stell"), ("wechselst", "wechsel"), ("minimierst", "minimier"), ("maximierst", "maximier"), ("pausierst", "pausier"), ("holst", "hol"),
];

/// Said between a command's verb and what it is about.
const SOFT_WORDS: &[&str] = &["mal", "erst", "zuerst", "erstmal", "einmal", "doch", "kurz", "schnell", "einfach", "eben", "gleich", "jetzt", "halt", "endlich", "sofort", "schon", "mol", "amoi", "moi"];

/// Asked rather than told: "Kannst du YouTube öffnen?", "Ich will nach Minecraft suchen".
const ASKING: &[&str] = &["könnste ", "kannst du ", "könntest du ", "kannste ", "würdest du ", "magst du ", "ich will ", "ich möchte ", "ich würde ", "du sollst ", "du kannst ", "lass uns ", "kannst ", "lass "];
/// The verb at the end of such a question, and the command it makes: before and after the rest.
const AS_COMMAND: &[(&str, &str, &str)] = &[
    ("öffnen", "öffne", ""), ("starten", "starte", ""), ("aufmachen", "mach", " auf"), ("suchen", "such", ""), ("raussuchen", "such", ""), ("heraussuchen", "such", ""), ("googeln", "google", ""),
    ("zeigen", "zeig mir", ""), ("schließen", "schließ", ""), ("zumachen", "mach", " zu"), ("beenden", "beende", ""), ("klicken", "klick", ""), ("drücken", "drück", ""), ("minimieren", "minimier", ""), ("maximieren", "maximier", ""), ("wechseln", "wechsel", ""),
    ("machen", "mach", ""), ("anmachen", "mach", " an"), ("ausmachen", "mach", " aus"), ("anschalten", "schalt", " an"), ("einschalten", "schalt", " an"), ("ausschalten", "schalt", " aus"), ("stellen", "stell", ""), ("drehen", "dreh", ""), ("runterdrehen", "dreh", " runter"), ("hochdrehen", "dreh", " hoch"), ("aufdrehen", "dreh", " auf"), ("draufklicken", "klick", " drauf"), ("anklicken", "klick", ""), ("antippen", "klick", ""), ("spielen", "spiel", ""), ("abspielen", "spiel", " ab"), ("weiterspielen", "spiel", " weiter"),
    ("pausieren", "pausier", ""), ("stoppen", "stopp", ""), ("anhalten", "halt", " an"), ("überspringen", "überspring", ""), ("scrollen", "scroll", ""), ("runterscrollen", "scroll", " runter"), ("hochscrollen", "scroll", " hoch"), ("gehen", "geh", ""), ("zurückgehen", "geh", " zurück"), ("laden", "lad", ""), ("aktualisieren", "aktualisier", ""),
    ("kopieren", "kopier", ""), ("speichern", "speicher", ""), ("einfügen", "füg", " ein"), ("markieren", "markier", ""), ("auswählen", "wähl", " aus"), ("verschieben", "verschieb", ""), ("schieben", "schieb", ""), ("holen", "hol", ""), ("anzeigen", "zeig", " an"), ("ausblenden", "blend", " aus"), ("einblenden", "blend", " ein"), ("vergrößern", "mach", " größer"), ("verkleinern", "mach", " kleiner"),
    ("erhöhen", "erhöh", ""), ("verringern", "verringer", ""), ("reduzieren", "reduzier", ""), ("senken", "senk", ""),
];

/// "youtube öffnen" → "öffne youtube", "runterscrollen" → "scroll runter".
fn verb_first(words: &[&str]) -> Option<String> {
    let (last, rest) = words.split_last()?;
    let (_, verb, after) = AS_COMMAND.iter().find(|(asked, ..)| asked == last)?;
    // "Kannst du suchen?" is no command yet; "Kannst du runterscrollen?" is one.
    if rest.is_empty() {
        return (!after.is_empty() && matches!(*verb, "scroll" | "geh")).then(|| format!("{verb}{after}"));
    }
    Some(format!("{verb} {}{after}", rest.join(" ")))
}

/// "kannst du mir youtube öffnen" → "öffne youtube"; anything else as it is.
fn polite(said: &str) -> String {
    let unchanged = || said.to_string();
    let Some(rest) = ASKING.iter().find_map(|a| said.strip_prefix(a)) else { return unchanged() };
    // "Magst du Minecraft spielen?", "Lass mal Fortnite spielen" ask somebody along.
    if ["magst du ", "lass "].iter().any(|asks| said.starts_with(asks)) && said.ends_with(" spielen") {
        return unchanged();
    }
    let mut words: Vec<&str> = rest.split(' ').collect();
    loop {
        match words.as_slice() {
            ["für", "mich" | "uns", ..] => drop(words.drain(..2)),
            [soft, ..] if matches!(*soft, "mir" | "uns" | "gern" | "gerne" | "bitte" | "dann" | "auch" | "vielleicht" | "eventuell") || SOFT_WORDS.contains(soft) => drop(words.remove(0)),
            _ => break,
        }
    }
    let searches = matches!(words.last(), Some(&("suchen" | "googeln")));
    words.retain(|w| *w != "mal" && (searches || !matches!(*w, "vielleicht" | "eventuell")));
    // "Kannst du Paint und Word öffnen?"; anything else with an "und" is more than one thing.
    if said.contains(" und ") || said.contains(" dann ") {
        let Some((&"öffnen" | &"starten", names)) = words.split_last() else { return unchanged() };
        let names = names.join(" ");
        return if names.split(" und ").all(is_program) { format!("öffne {names}") } else { unchanged() };
    }
    let rest = words.join(" ");
    // "Kannst du bitte aufhören?" is a "Stopp" too.
    if matches!(rest.as_str(), "aufhören" | "damit aufhören" | "das abbrechen" | "das stoppen" | "abbrechen" | "stoppen" | "anhalten") {
        return if rest.ends_with("aufhören") { "aufhören" } else { "abbrechen" }.to_string();
    }
    if rest == "warten" {
        return "warte".to_string();
    }
    // "Kannst du lauter machen?", "Kannst du runter scrollen?"
    if fixed(&rest).or_else(|| fixed(&light(&rest)?)).or_else(|| measured(&rest)).is_some() {
        return rest;
    }
    // "Ich will auf YouTube (gehen)": to a place NOVA knows. "Ich will nach Hause" is none.
    let place = rest.strip_suffix(" gehen").unwrap_or(&rest);
    if let Some(name) = ["auf ", "zu "].iter().find_map(|to| place.strip_prefix(to)).filter(|name| site(name).is_some() || address(name).is_some()) {
        return format!("öffne {name}");
    }
    verb_first(&words).unwrap_or_else(unchanged)
}

/// One phrase can hold several commands: "Öffne Pinterest und such nach Porsche".
/// Only when every part is one NOVA Live knows; otherwise the whole phrase is one.
pub fn parse_all(text: &str) -> Vec<Parsed> {
    // "Schreib Tom und Jerry": all of it is to be written.
    if dictate::typed(text).is_some() {
        return vec![parse(text)];
    }
    let said = normalize(text);
    if let Some(repeated) = times(&said) {
        return repeated;
    }
    if let Some((name, how)) = open_where(&said) {
        return vec![Parsed::Fast(Command::Open(name)), Parsed::Fast(Command::Window { name: String::new(), how })];
    }
    if let Some(all) = one_verb(&said) {
        return all;
    }
    // "Drück Windows und D" is one press.
    if let Some(press) = said.strip_prefix("drück ").and_then(|_| keys(&said)) {
        return vec![Parsed::Fast(press)];
    }
    // "Öffne Paint, nein, Word": only the second is still wanted.
    if let Some((first, rest)) = taken_back(text) {
        let rest_said = normalize(rest);
        if let Parsed::Fast(first) = parse(first) {
            let again = |name: &str| if is_program(name) && !careful(name) { Some(name.to_string()) } else { None };
            return match (first, again(&rest_said)) {
                (Command::Open(_), Some(name)) => vec![Parsed::Fast(Command::Open(name))],
                (Command::Close(_), Some(name)) => vec![Parsed::Fast(Command::Close(name))],
                (Command::SwitchTo(_), Some(name)) => vec![Parsed::Fast(Command::SwitchTo(name))],
                _ if rest_said.is_empty() => vec![Parsed::Ai],
                _ => Some(parse_all(rest)).filter(|all| all.iter().all(|part| matches!(part, Parsed::Fast(_)))).unwrap_or_else(|| vec![Parsed::Ai]),
            };
        }
        // "Öffne YouTube und such nach Katzen, nein, nach Hunden."
        if first.contains(" und ") && parse_all(first).iter().all(|part| matches!(part, Parsed::Fast(_))) {
            return vec![Parsed::Ai];
        }
    }
    // "Öffne Paint und danach Word", "Paint sowie Word."
    let one_and = |said: &str| [" und danach ", " danach ", " und auch noch ", " und auch ", " und noch ", " sowie "].iter().fold(said.to_string(), |said, and| said.replace(and, " und "));
    let by_words = |said: &str| -> Vec<String> { one_and(said).split(" und dann ").flat_map(|p| p.split(" dann ")).flat_map(|p| p.split(" und ")).map(str::to_string).collect() };
    // "Öffne YouTube. Such nach Katzen.", "YouTube, Spotify und Discord": the recognizer's own full
    // stops and commas first, they are gone in `said`.
    let written: Vec<String> = sentences(text).iter().map(|part| normalize(part)).filter(|part| !part.is_empty()).flat_map(|part| by_words(&part)).collect();
    let Some(parts) = all_known(&written).or_else(|| all_known(&by_words(&said))).or_else(|| all_known(&run_together(&said))) else {
        // "Öffne den Editor. Schreib Hallo Welt.": no program is called all that.
        if parse(text) != Parsed::Fast(Command::Dictation) && sentences(text).iter().skip(1).any(|part| dictate::typed(part).is_some() || dictate::begins(part)) {
            return vec![Parsed::Ai];
        }
        // "Mach leiser, ich verstehe nichts": why, and nothing more to do.
        let reason = |rest: &str| ["ich ", "das ", "es ", "die ", "der ", "weil ", "sonst ", "denn "].iter().any(|w| rest.starts_with(w)) && !["ich will", "ich möchte", "ich brauch"].iter().any(|w| rest.starts_with(w));
        // Or first why: "Das ist zu laut, mach leiser".
        let told = match sentences(text).as_slice() {
            [first, why] if reason(&normalize(why)) => Some(*first),
            [why, then] if reason(&normalize(why)) => Some(*then),
            _ => None,
        };
        return match told {
            Some(told) => match parse(told) {
                Parsed::Fast(command @ (Command::Media(_) | Command::Volume(_) | Command::Brightness(_) | Command::Scroll(_) | Command::Window { .. })) => vec![Parsed::Fast(command)],
                _ => vec![parse(text)],
            },
            _ => vec![parse(text)],
        };
    };
    // "Such auf YouTube nach Lofi und spiel es ab": the play button would start whatever was on before.
    if parts.iter().any(|part| matches!(part, Command::Search { .. })) && parts.contains(&Command::Media("play")) {
        return vec![Parsed::Ai];
    }
    // "Öffne Spotify und spiel Musik ab": it has nothing to go on with yet, and the video that stands
    // still in the browser would.
    if parts.windows(2).any(|two| two[0] == Command::Open("spotify".into()) && two[1] == Command::Media("play")) {
        return vec![Parsed::Ai];
    }
    // "Such ein Video über Vulkane und mach es groß": the video is to be big, not the list of them.
    let bigger = |part: &Command| matches!(part, Command::Window { name, how: WindowMove::Maximize | WindowMove::FullScreen } if name.is_empty());
    if parts.iter().any(|part| matches!(part, Command::Search { site: Some(site), .. } if site.name == "YouTube")) && parts.iter().any(bigger) && !said.contains("fenster") {
        return vec![Parsed::Ai];
    }
    // "Öffne Pinterest und such nach …": straight to Pinterest's search. "Geh auf YouTube und
    // google Lofi" means YouTube's as well.
    let there = |place: Option<Site>| place.is_none() || place == site("google") && said.contains(" und google ");
    let mut merged: Vec<Command> = Vec::new();
    for part in parts {
        if let Some((name, query)) = match (merged.last(), &part) {
            (Some(Command::Open(name) | Command::SwitchTo(name)), Command::Search { query, site }) if there(*site) => Some((name, query)),
            _ => None,
        } {
            // Spotify as well: its search opens it.
            if let Some(site) = site(name).or_else(|| (name == "spotify").then(|| place_to_search(name))?).filter(|s| s.search.is_some()) {
                let query = query.clone();
                merged.pop();
                merged.push(Command::Search { query, site: Some(site) });
                continue;
            }
            // "Öffne Spotify und such Drake": in Spotify, not in the web.
            if ["spotify", "discord", "steam", "explorer", "store", "einstellungen", "whatsapp", "telegram", "teams", "outlook", "epic", "roblox", "downloads", "fotos", "kalender", "notizen"].iter().any(|own| name.contains(own)) {
                return vec![Parsed::Ai];
            }
        }
        // Said twice, to be sure: once is enough.
        if matches!(part, Command::Open(_) | Command::Close(_) | Command::Search { .. } | Command::Window { .. } | Command::Screenshot | Command::Timer(_)) && merged.last() == Some(&part) {
            continue;
        }
        merged.push(part);
    }
    merged.into_iter().map(Parsed::Fast).collect()
}

/// "Öffne Paint öffne Paint", "Geh auf YouTube such nach Lofi": without a stop or an "und" between
/// them. Not in what is searched for or clicked, which can be any words, nor in "Ich mach das zu".
fn run_together(said: &str) -> Vec<String> {
    let begins = |word: &str| matches!(word, "öffne" | "starte" | "schließ" | "minimier" | "scroll" | "such" | "mach" | "geh");
    let mut parts: Vec<String> = Vec::new();
    for word in said.split(' ') {
        match parts.last_mut() {
            None if !begins(word) || word == "such" => return Vec::new(),
            Some(part) if !begins(word) => {
                part.push(' ');
                part.push_str(word);
            }
            _ => parts.push(word.to_string()),
        }
    }
    parts
}

/// "Öffne Paint auf dem anderen Bildschirm", "Starte Discord links": what to open, and where.
fn open_where(said: &str) -> Option<(String, WindowMove)> {
    const WHERE: &[(&str, WindowMove)] = &[
        (" auf dem anderen bildschirm", WindowMove::OtherScreen), (" auf dem anderen monitor", WindowMove::OtherScreen), (" auf dem zweiten bildschirm", WindowMove::OtherScreen), (" auf dem zweiten monitor", WindowMove::OtherScreen), (" links", WindowMove::LeftHalf), (" rechts", WindowMove::RightHalf), (" im vollbild", WindowMove::FullScreen), (" in vollbild", WindowMove::FullScreen), (" in groß", WindowMove::Maximize), (" groß", WindowMove::Maximize),
    ];
    if !["öffne ", "starte "].iter().any(|verb| said.starts_with(verb)) {
        return None;
    }
    let (rest, how) = WHERE.iter().find_map(|(place, how)| Some((said.strip_suffix(place)?, *how)))?;
    match parse(rest) {
        // "Öffne Paint mach groß" are two.
        Parsed::Fast(Command::Open(name)) if !name.split(' ').any(|w| w == "mach") => Some((name, how)),
        _ => None,
    }
}

/// Whether a command is about the window in front: after "Öffne Paint und …" that is Paint's, once it is there.
pub fn about_the_front(command: &Command) -> bool {
    match command {
        Command::Window { name, .. } | Command::Close(name) | Command::Click { name, .. } => name.is_empty() || matches!(command, Command::Click { .. }),
        Command::Search { site, .. } => site.is_none(),
        Command::Scroll(_) | Command::Browser(_) | Command::Tabs(_) | Command::Tab(_) | Command::Press { .. } | Command::Numbers(true) | Command::Type(_) | Command::Dictation => true,
        _ => false,
    }
}

/// The commands of a phrase in parts, if there are several and NOVA Live knows each of them.
fn all_known(parts: &[String]) -> Option<Vec<Command>> {
    let mut known: Vec<Command> = Vec::new();
    for part in parts {
        match parse(part) {
            // "Geh auf YouTube und gib Lofi ein": its search is where that goes.
            Parsed::Fast(Command::Type(typed)) if part.starts_with("gib ") && !typed.enter && matches!(known.last(), Some(Command::Open(name)) if site(name).is_some_and(|site| site.search.is_some())) => known.push(Command::Search { query: corrected(&typed.text.to_lowercase()), site: None }),
            // What is typed after something opened needs that to be there first: the AI looks.
            Parsed::Fast(Command::Type(_) | Command::Dictation) => return None,
            // "Öffne Paint und Word", "Schließ Discord und Spotify."
            Parsed::Ai if is_program(part) && !careful(part) => match known.last()? {
                Command::Open(_) => known.push(Command::Open(part.clone())),
                Command::SwitchTo(_) => known.push(Command::SwitchTo(part.clone())),
                Command::Close(name) if !name.is_empty() => known.push(Command::Close(part.clone())),
                // "Minimier Discord und Spotify."
                Command::Window { name, how: how @ (WindowMove::Minimize | WindowMove::Maximize) } if !name.is_empty() => {
                    let how = *how;
                    known.push(Command::Window { name: part.clone(), how });
                }
                _ => return None,
            },
            // "Klick auf Weiter und Fertig", "… und Abbrechen": there these are buttons. And "Klick auf
            // Zustimmen und weiter" is one, and not the next song.
            _ if matches!(known.last(), Some(Command::Click { name, .. }) if !name.is_empty()) && matches!(part.as_str(), "fertig" | "abbrechen" | "okay" | "weiter" | "zurück" | "beenden" | "schließen" | "speichern" | "zahlen") => return None,
            // "Stopp, öffne Paint" stops first; "Öffne Paint und warte" stops nothing.
            Parsed::Fast(Command::Halt) if !known.is_empty() => {}
            Parsed::Nothing => {}
            Parsed::Fast(command) => known.push(command),
            Parsed::Ai => return None,
        }
    }
    (parts.len() > 1 && !known.is_empty()).then_some(known)
}

/// "Word und Excel öffnen", "Mach Roblox und Discord zu": the verb at the end is for all of them.
fn one_verb(said: &str) -> Option<Vec<Parsed>> {
    let (names, verb) = said.rsplit_once(' ')?;
    let opens = match verb {
        "öffnen" | "starten" | "aufmachen" | "auf" => true,
        "schließen" | "beenden" | "zumachen" | "zu" => false,
        _ => return None,
    };
    let names: Vec<&str> = names.strip_prefix("mach ").unwrap_or(names).split(" und ").map(|name| bare_name(name).0).collect();
    // A site is a tab in the browser, and that isn't closed for it.
    let meant = names.len() > 1 && names.iter().all(|name| is_program(name) && !careful(name) && (opens || site(name).is_none()));
    meant.then(|| names.iter().map(|name| Parsed::Fast(if opens { Command::Open(name.to_string()) } else { Command::Close(name.to_string()) })).collect())
}

/// "Öffne Paint, nein, Word", "Öffne Paint, ich meine Word": what was said first, and what is meant.
fn taken_back(text: &str) -> Option<(&str, &str)> {
    const BACK: &[&str] = &["nein", "nee", "ach nein", "quatsch", "ich meine", "ich meinte", "ich mein", "sorry", "entschuldigung", "tschuldigung"];
    // Lower case for these letters only, so every place stays where it is.
    let lower = text.to_ascii_lowercase();
    let (at, from) = BACK.iter().flat_map(|back| lower.match_indices(back).map(|(at, _)| (at, at + back.len()))).filter(|(at, from)| {
        lower[..*at].trim_end().ends_with([',', '.', '!', '?', '…', '-', '–']) && !lower[*from..].starts_with(char::is_alphanumeric)
    }).min()?;
    let (first, rest) = (text[..at].trim(), text[from..].trim_matches(|c: char| !c.is_alphanumeric()));
    (!normalize(first).is_empty()).then_some((first, rest))
}

/// The sentences and clauses of a phrase, as the recognizer's punctuation has them.
fn sentences(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    for (at, c) in text.char_indices() {
        // Not in "heise.de" or "1,5".
        if matches!(c, '.' | ',' | '!' | '?' | ';') && text[at + c.len_utf8()..].starts_with(char::is_whitespace) {
            parts.push(&text[from..at]);
            from = at + c.len_utf8();
        }
    }
    parts.push(&text[from..]);
    parts.into_iter().map(|part| part.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';'))).filter(|part| !part.is_empty()).collect()
}

/// "Zweimal zurück", "Drück dreimal Tab", "Zwei Seiten runter": the same so many times.
fn times(said: &str) -> Option<Vec<Parsed>> {
    let words: Vec<&str> = said.split(' ').collect();
    // "Öffne zwei neue Tabs."
    if let ["öffne", often, "tabs"] | ["öffne", often, "neue", "tabs"] | ["mach", often, "tabs", "auf"] | ["mach", often, "neue", "tabs", "auf"] = words.as_slice() {
        return count::number(often).filter(|often| (2..=10).contains(often)).map(|often| vec![Parsed::Fast(Command::Browser(BrowserMove::NewTab)); often as usize]);
    }
    let how_often = |word: &str| word.strip_suffix("mal").and_then(count::number);
    let (at, taken, often) = words.iter().enumerate().find_map(|(at, word)| {
        // "Einmal zurück" is once; "nochmal" and "manchmal" are no number.
        if let Some(often) = how_often(word) {
            return Some((at, 1, often));
        }
        let next = words.get(at + 1)?;
        let often = count::number(word)?;
        (*next == "mal" || matches!(*next, "seiten" | "lieder" | "songs" | "titel" | "videos")).then_some((at, if *next == "mal" { 2 } else { 1 }, often))
    })?;
    if !(1..=10).contains(&often) || words.len() > 7 {
        return None;
    }
    let one = match words.get(at + 1) {
        Some(&"seiten") => Some("seite"),
        Some(&("lieder" | "songs" | "titel")) => Some("ein lied"),
        Some(&"videos") => Some("ein video"),
        _ => None,
    };
    let mut rest: Vec<&str> = words[..at].to_vec();
    rest.extend(one);
    rest.extend(&words[at + taken + usize::from(one.is_some())..]);
    match parse(&rest.join(" ")) {
        // A click twice is a double click.
        Parsed::Fast(Command::Click { name, how: Hand::Left }) if often == 2 => Some(vec![Parsed::Fast(Command::Click { name, how: Hand::Double })]),
        Parsed::Fast(command @ (Command::Press { .. } | Command::Browser(_) | Command::Scroll(_) | Command::Media("next" | "previous" | "volume_up" | "volume_down"))) => Some(vec![Parsed::Fast(command); often as usize]),
        _ => None,
    }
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
    // "Lass uns gleich Fortnite spielen": said to a friend, and not now.
    if text.to_lowercase().contains("lass uns gleich ") {
        return Parsed::Ai;
    }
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
    if dictate::is_over(&said) {
        return Parsed::Nothing;
    }
    if NOISE.contains(&said.as_str()) {
        return Parsed::Nothing;
    }
    // "Gib bei Google Katzen ein" is a search, not words for the field the keyboard is in.
    if let Some((site, query)) = entered(&said) {
        let command_line = query.split(' ').any(|w| COMMAND_LINES.iter().any(|c| w.starts_with(c)));
        return if command_line { Parsed::Ai } else { Parsed::Fast(Command::Search { query: corrected(&without_small_words(&query)), site }) };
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
    if words.windows(2).any(|pair| pair == ["neu", "starten"]) {
        return Parsed::Ai;
    }
    let begins = |w: &str, list: &[&str]| list.iter().any(|c| w.starts_with(c));
    let (names, acts): (Vec<&str>, Vec<&str>) = words.iter().filter(|w| begins(w, careful)).partition(|w| begins(w, ONLY_NAMES));
    if !acts.is_empty() {
        return Parsed::Ai;
    }
    let parsed = meant(&said);
    let harmless = names.is_empty() || matches!(parsed, Parsed::Fast(Command::Open(_) | Command::SwitchTo(_) | Command::Window { .. }));
    if harmless { parsed } else { Parsed::Ai }
}

/// What a command means that has nothing in it one has to be careful with.
fn meant(said: &str) -> Parsed {
    let words: Vec<&str> = said.split(' ').collect();
    if let Some(command) = known(said) {
        return Parsed::Fast(command);
    }
    // "Musik ausmachen", "Auf Anmelden klicken", "Nach Katzen suchen": the verb at the end. Only
    // short ones, and searches only where they say so: "Ich muss den Schlüssel suchen" is talk.
    const TALK: &[&str] = &["ich", "du", "er", "wir", "ihr", "man", "muss", "musst", "müssen", "kann", "können", "soll", "sollen", "sollte", "will", "wollen", "würde", "darf", "zu", "nicht", "kein", "keine", "keinen", "gerade", "beim"];
    let words = if words.len() <= 8 && AS_COMMAND.iter().any(|(asked, ..)| words.last() == Some(asked)) && !words.iter().enumerate().any(|(i, w)| TALK.contains(w) && !(i == 0 && *w == "zu")) { words } else { Vec::new() };
    // "Klick auf Alles auswählen": there the verb is part of the button's name.
    if let Some(told) = verb_first(&words).filter(|_| !matches!(words[0], "klick" | "doppelklick" | "rechtsklick")) {
        let here = match *words.last().unwrap_or(&"") {
            "suchen" => matches!(words[0], "nach" | "auf" | "bei" | "im" | "in") || search(&told).is_some_and(|(site, _)| site.is_some()),
            "klicken" | "drücken" => words[0] == "auf" || words.len() == 2,
            "öffnen" | "starten" | "schließen" | "beenden" | "minimieren" | "maximieren" | "zumachen" | "aufmachen" | "spielen" => false,
            _ => words.len() <= 5,
        };
        if let Some(command) = known(&told).or_else(|| if here { click(&told).or_else(|| window(&told)).or_else(|| searched(&told)).or_else(|| switch(&told).map(Command::SwitchTo)) } else { None }) {
            return Parsed::Fast(command);
        }
    }
    if is_halt(said) || matches!(said, "ende" | "beenden") {
        return Parsed::Fast(Command::Halt);
    }
    // Said into the room: nothing to do, and nothing for the AI.
    if matches!(said, "fertig" | "danke schön" | "dankeschön" | "vielen dank" | "danke dir" | "super danke" | "ja danke" | "danke danke" | "super" | "perfekt" | "cool" | "geil" | "nice" | "krass" | "prima" | "sehr gut" | "sehr schön" | "gut gemacht" | "super gemacht") {
        return Parsed::Nothing;
    }
    if refuses(said) || not_now(said) {
        return Parsed::Ai;
    }
    // A click first: "Klick auf Schließen" closes nothing called "klick auf".
    if let Some(command) = click(said).or_else(|| window(said)).or_else(|| close(said)) {
        return Parsed::Fast(command);
    }
    if let Some(command) = searched(said) {
        return Parsed::Fast(command);
    }
    if let Some(name) = switch(said) {
        return Parsed::Fast(Command::SwitchTo(name));
    }
    if let Some(name) = game(said) {
        return Parsed::Fast(Command::Open(name));
    }
    if let Some(name) = open(said) {
        return Parsed::Fast(Command::Open(name));
    }
    Parsed::Ai
}

/// Sounds and single small words: a cough, somebody thinking aloud. The AI could only ask what
/// is meant, and would be busy with that when the real wish comes.
const NOISE: &[&str] = &["oh", "ah", "uh", "aha", "ach", "ach so", "achso", "puh", "uff", "boah", "ups", "tja", "naja", "na ja", "haha", "auf", "ab", "an", "zu", "in", "im", "mit", "von", "der", "die", "das", "ein", "eine", "einen", "ist", "es", "ich", "du", "er", "sie", "wir", "so", "da", "aber", "oder", "dass", "dann", "nur"];

/// What NOVA Live knows word for word, or by its numbers.
fn known(said: &str) -> Option<Command> {
    fixed(said).or_else(|| fixed(&light(said)?)).or_else(|| measured(said))
}

fn searched(said: &str) -> Option<Command> {
    match search(said)? {
        (site, Some(query)) => Some(Command::Search { query, site }),
        // "Such auf YouTube" without words: just the site.
        (site, None) => site.map(|s| Command::Open(s.name.to_lowercase())),
    }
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
    // "Twitch live" is about Twitch, and "Half-Life" is a game that isn't there.
    if matches!(before, [.., "half" | "second"]) {
        return false;
    }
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

/// "Öffne Paint um 5 Uhr", "Schließ Discord später", "Öffne Paint, wenn ich fertig bin": not now.
/// The button "Später" and the app "Uhr" are something else.
fn not_now(said: &str) -> bool {
    const LATER: &[&str] = &["später", "nachher", "morgen"];
    let words: Vec<&str> = said.split(' ').collect();
    if SEARCH_VERBS.contains(&words[0]) {
        // What is looked for can have a time in it: "Such nach Wetter morgen".
        return words.len() > 3 && LATER.contains(&words[1]) && matches!(words[2], "nach" | "auf" | "bei");
    }
    let named = words.len() < 3 || (matches!(words[words.len() - 2], "auf" | "nach") && words.len() == 3);
    words.iter().any(|w| matches!(*w, "wenn" | "sobald" | "falls" | "nachdem" | "bevor"))
        || words.windows(3).any(|w| (w[0] == "um" && w[2] == "uhr") || (w[0] == "in" && matches!(w[2], "minuten" | "minute" | "sekunden" | "stunden" | "stunde")))
        || (!named && (LATER.contains(&words[1]) || LATER.contains(&words[words.len() - 1])))
}

/// "Öffne Paint und mal ein Haus": what opens is done at once, the AI gets the rest. The
/// opening, if the phrase begins with one and goes on.
pub fn lead(text: &str) -> Option<Command> {
    let at = the_first_break(text)?;
    // The rest has to say something ("Öffne Paint, bitte" is the opening alone).
    if normalize(text.get(at + 1..)?).chars().count() < 3 {
        return None;
    }
    // "Öffne Paint, nein, warte": taken back. "Öffne Paint, sobald Word zu ist": not yet.
    let rest = normalize(&text[at + 1..]);
    if taken_back(text).is_some() || not_now(rest.split(' ').next().unwrap_or_default()) || rest.starts_with("aber erst") || rest.starts_with("erst wenn") {
        return None;
    }
    match parse(text.get(..at)?) {
        Parsed::Fast(command @ Command::Open(_)) => Some(command),
        _ => None,
    }
}

/// Where the first part of what was said ends.
fn the_first_break(text: &str) -> Option<usize> {
    const BREAKS: &[&str] = &[" und dann ", " und ", " dann ", ", ", ". ", "! ", "? "];
    // Lower case for these letters only, so every place stays where it is.
    let lower = text.to_ascii_lowercase();
    BREAKS.iter().filter_map(|b| lower.find(b)).min()
}

/// "Öffne Paint und mal ein Haus": the canvas that comes up is empty, and the AI's `draw` waits for
/// it by itself. So nobody has to, and there is nothing to look at.
pub fn draws_on_a_new_sheet(text: &str) -> bool {
    let in_paint = matches!(lead(text), Some(Command::Open(name)) if matches!(name.as_str(), "paint" | "ms paint" | "mspaint" | "microsoft paint"));
    in_paint && the_first_break(text).is_some_and(|at| paints(&text[at + 1..]) || ["malen", "zeichnen"].iter().any(|verb| normalize(text).ends_with(verb)))
}

/// "Öffne YouTube" … "Mach es wieder zu": in a browser that is the page, and its window would take
/// every other tab with it. Whoever wants that names the window or the program.
pub fn closes_only_that(text: &str) -> bool {
    !["fenster", "programm", "app", "anwendung"].iter().any(|whole| normalize(text).contains(whole))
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
        "fett", "kursiv", "unterstr", "schriftart", "schriftgr", "überschrift", "absatz", "untertitel", "überspring",
    ];
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // "Mal ein Haus" is the verb, "Mach mal lauter" isn't.
    words.iter().any(|w| SAYS_SO.iter().any(|s| w.starts_with(s))) || words.windows(2).any(|pair| pair[0] == "mal" && (ARTICLES.contains(&pair[1]) || matches!(pair[1], "mir" | "noch" | "darin" | "da"))) || points_at_it(&words)
}

/// "Was steht da?", "Welcher Film ist das?", "Lies das vor", "Fass die Seite zusammen", "Antworte ihm",
/// "Schick das ab": what is meant is what the user has in front of them. Only right behind the verb,
/// and nothing that may be meant without a look ("Lösch die Datei Rechnung.pdf"): once a stranger's
/// page was in the picture, guard.rs asks about more.
fn points_at_it(words: &[&str]) -> bool {
    const DOES: &[&str] = &["lies", "lese", "übersetz", "fass", "erklär", "lösch", "entfern", "schick", "send", "speicher", "druck", "antwort", "beantwort", "kopier"];
    const BETWEEN: &[&str] = &["mir", "uns", "mal", "bitte", "doch", "jetzt", "den", "die", "der", "diesen", "diese"];
    const IT: &[&str] = &["das", "dies", "dieses", "es", "ihm", "ihr", "ihnen", "alles", "seite", "webseite", "text", "artikel", "chat"];
    let asks = matches!(words, [.., "steht" | "stehen", "da" | "dort" | "drauf" | "drin"] | [_, .., "ist" | "sind", "das"]);
    asks || words.iter().enumerate().any(|(at, word)| DOES.iter().any(|does| word.starts_with(does)) && words[at + 1..].iter().find(|next| !BETWEEN.contains(next)).is_some_and(|next| IT.contains(next)))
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
    // Not anywhere in it: "Display".
    wish.starts_with("play ") || ["spiel", "musik", "lied", "song", "titel", "album", "playlist", "podcast", "video", "youtube", "spotify", "lauter", "leiser"].iter().any(|word| wish.contains(word))
}

/// "Stopp", "Halt", "Hör auf": what NOVA is doing right now, not Live itself.
pub fn is_halt(text: &str) -> bool {
    let said = normalize(text);
    let mut words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "nova" | "hey" | "nein" | "bitte" | "ok" | "okay" | "sofort" | "mal" | "jetzt" | "und" | "kurz")).collect();
    words.dedup();
    matches!(words.join(" ").as_str(), "stopp" | "stop" | "stoppen" | "stopp das" | "warte einen moment" | "halt" | "halt stopp" | "halt stop" | "halt an" | "anhalten" | "warte" | "abbrechen" | "abbruch" | "brich ab" | "brich das ab" | "hör auf" | "hör auf damit" | "aufhören" | "lass das" | "lass es" | "lass gut sein" | "lass es gut sein" | "vergiss es" | "vergiss das" | "schluss" | "aus")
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
    // "Tschüss" is said to people as well; Live and the microphone are NOVA's own.
    let is_live = live_words(&said).iter().any(|w| LIVE_WORDS.contains(w) || matches!(*w, "mikrofon" | "mikrophon" | "mikro" | "zuhören" | "zuzuhören"));
    if is_live && is_stop(&normalize(text)) {
        return Meanwhile::End;
    }
    let more = more_of_it(&words);
    let all = words.len();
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
    // "Stellt euch vor, …", "Spielt er heute?": talk between people.
    // "Nee, mach ich nicht", "Nein, geh du schon mal vor" as well.
    let of_others = words[0].ends_with('t') && !WISHES.contains(&words[0]) && matches!(words[1], "er" | "ihr" | "du" | "man" | "euch") || matches!(words[1], "ich" | "du");
    let wish = (!of_others && WISHES.iter().any(|w| words[0].starts_with(w))) || ["kannst du ", "könntest du ", "kannste ", "ich will ", "ich möchte ", "ich hätte gern", "mit einem ", "mit einer ", "ohne "].iter().any(|w| rest.starts_with(w));
    // "Nächster Tab", "YouTube öffnen": a command whatever it begins with.
    match (wish || is_command(&rest), no) {
        // As it was said: "Nein, schreib Hallo Max", "Nein, öffne example.com".
        (true, true) => Meanwhile::Instead(from_word(text, all - words.len()).to_string()),
        (true, false) => Meanwhile::After,
        (false, false) if more => Meanwhile::After,
        (false, _) => Meanwhile::Nothing,
    }
}

/// A sentence the AI got that may just as well be out of a video, or said to somebody in the room.
pub fn may_be_talk(text: &str) -> bool {
    const ASKED: &[&str] = &["erklär", "fass", "übersetz", "rechne", "erinner", "erzähl", "hilf", "ich brauch"];
    let said = text.to_lowercase();
    meanwhile(text) == Meanwhile::Nothing && !said.trim_end().ends_with('?') && !ASKED.iter().any(|w| said.starts_with(w))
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

/// What was said, from its word number `skip` on.
fn from_word(text: &str, skip: usize) -> &str {
    let mut inside = false;
    let mut starts = text.char_indices().filter(|(_, c)| {
        let begins = c.is_alphanumeric() && !inside;
        inside = c.is_alphanumeric();
        begins
    });
    let at = starts.nth(skip).map_or(text.len(), |(at, _)| at);
    text[at..].trim()
}

/// "Danach öffne YouTube": the command alone, so it needs no AI when its turn comes.
pub fn afterwards(text: &str) -> &str {
    let lower = text.to_lowercase();
    let skip = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take_while(|w| matches!(*w, "hey" | "nova" | "ok" | "okay" | "ja" | "und" | "dann" | "danach" | "nachher" | "später" | "gleich" | "jetzt" | "bitte")).count();
    let rest = from_word(text, skip);
    if skip > 0 && is_command(rest) { rest } else { text.trim() }
}

/// "Und daneben noch ein Baum", "Das Dach soll rot sein": the picture or the task goes on. Short
/// ones only, a sentence from a video is rarely one.
fn more_of_it(words: &[&str]) -> bool {
    const ADDS: &[&str] = &["und", "dann", "danach", "daneben", "dazu", "noch", "auch", "außerdem", "dahinter", "davor", "darunter", "darüber", "drumherum", "nova"];
    const SOMETHING: &[&str] = &["ein", "eine", "einen", "zwei", "drei", "vier", "fünf", "paar", "viele"];
    if words.len() < 2 || words.len() > 9 {
        return false;
    }
    let lead = words.iter().take_while(|w| ADDS.contains(w)).count();
    let adds = lead > 0 && words.get(lead).is_some_and(|w| SOMETHING.contains(w)) && !words.iter().any(|w| matches!(*w, "ist" | "war" | "sind" | "waren" | "hat" | "habe" | "haben"));
    let should = words.iter().any(|w| matches!(*w, "soll" | "sollen")) && matches!(words.last(), Some(&("sein" | "werden" | "haben")));
    adds || should
}

/// For the AI, or words to write down: whoever says so much may only be taking a breath. Anything
/// else NOVA does the moment it is said.
pub fn may_have_more(text: &str) -> bool {
    match parse_all(text).as_slice() {
        [Parsed::Ai] => true,
        [Parsed::Fast(Command::Type(typed))] => !typed.enter,
        _ => false,
    }
}

pub fn is_writing(text: &str) -> bool {
    matches!(parse(text), Parsed::Fast(Command::Type(_)))
}

/// After a whole wish: a command of its own, not more about the wish ("Mal ein Haus" – "Lauter").
pub fn stands_alone(text: &str) -> bool {
    is_command(text) || beside_work(text).is_some() || starts_anew("", text) || parse(text) == Parsed::Fast(Command::Stop)
}

/// Said twice because the first time took a while, it is meant once. "Runter, runter" is twice.
pub fn once_is_enough(parsed: &Parsed) -> bool {
    match parsed {
        Parsed::Fast(Command::Click { name, .. }) => !name.is_empty(),
        Parsed::Fast(command) => matches!(command, Command::Open(_) | Command::Search { .. } | Command::SwitchTo(_) | Command::Close(_) | Command::Window { .. } | Command::Numbers(_) | Command::Dictation | Command::Timer(_) | Command::Screenshot),
        Parsed::Ai | Parsed::Nothing => true,
    }
}

/// One or more of the commands NOVA Live knows, but for those that are also said into the room
/// ("noch mehr", "ganz oben").
fn is_command(said: &str) -> bool {
    parse_all(said).iter().all(|p| matches!(p, Parsed::Fast(command) if !matches!(command, Command::Scroll(_) | Command::Again(_) | Command::Halt | Command::Stop | Command::Media(_) | Command::Volume(_) | Command::Brightness(_) | Command::Tell(_) | Command::Timer(_))))
}

/// "Stopp, das ist falsch!", "Hör auf zu malen": said while NOVA works, that stops it, whatever
/// else is in it (`is_halt` only knows the bare word).
pub fn says_stop(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).skip_while(|w| matches!(*w, "hey" | "nova" | "nein" | "nee" | "oh" | "äh" | "ok" | "okay" | "bitte" | "ach")).collect();
    words.len() <= 7 && matches!(words.as_slice(), ["stopp" | "stop" | "stoppt" | "stoppe", ..] | ["hör" | "hört" | "höre", "auf", ..] | ["hör", "bitte" | "sofort" | "jetzt" | "mal", "auf", ..] | ["halt", "stopp" | "stop" | "nein" | "warte", ..])
}

/// "Sei still": NOVA's voice, while it reads something aloud. What it works on goes on.
pub fn hushes(text: &str) -> bool {
    let said = normalize(text);
    let words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "nova" | "hey" | "bitte" | "mal" | "jetzt" | "ok" | "okay")).collect();
    matches!(words.join(" ").as_str(), "sei still" | "sei ruhig" | "sei leise" | "still" | "ruhe" | "halt den mund" | "halt die klappe" | "nicht vorlesen" | "lies nicht vor" | "hör auf zu reden" | "hör auf zu sprechen" | "hör auf vorzulesen" | "hör auf zu lesen")
}

/// Said while a question of NOVA's waits, and no answer (`answers`): may this wish still be about
/// it? "Ja, und danach mal einen Baum", "Schick Max die Mail", "Klick auf Erlauben": then it takes
/// nothing back.
pub fn about_the_question(text: &str) -> bool {
    let said = normalize(text);
    let first = said.split(' ').find(|w| !matches!(*w, "nova" | "hey" | "bitte" | "dann")).unwrap_or_default();
    matches!(first, "ja" | "jo" | "klar" | "okay" | "ok" | "genau" | "gern" | "gerne") || ["schick", "send", "erlaub", "bestätig"].iter().any(|w| first.starts_with(w)) || matches!(parse(text), Parsed::Fast(Command::Click { .. }))
}

/// "Auf YouTube": where, said a moment after what to search for.
pub fn elsewhere(text: &str) -> bool {
    let said = normalize(text);
    ["auf ", "bei ", "in "].iter().find_map(|w| said.strip_prefix(w)).is_some_and(|name| site(name).is_some_and(|site| site.search.is_some()))
}

/// "Schuhen in Größe 40", said in one breath with "Such nach roten": more of what to search for,
/// not a question or a wish.
pub fn more_to_look_for(text: &str) -> bool {
    const OTHERWISE: &[&str] = &["was", "wie", "wer", "wo", "wann", "warum", "wieso", "welche", "welcher", "welches", "ich", "du", "er", "sie", "wir", "ihr", "das", "es", "ist", "sind", "hat", "ja", "nein", "ok", "okay", "gut", "danke", "bitte", "also", "aber", "ähm", "genau", "nova", "kannst", "könntest", "mach", "mal", "zeig", "schreib", "lies", "erklär", "sag"];
    let said = normalize(text);
    let first = said.split(' ').next().unwrap_or_default();
    !OTHERWISE.contains(&first) && said.split(' ').count() <= 5 && !stands_alone(text) && parse_all(text) == [Parsed::Ai] && meanwhile(text) == Meanwhile::Nothing
}

/// Ends NOVA Live: by its name, the microphone's, or a goodbye. A bare "Stopp" is about what
/// NOVA does (`is_halt`): said a moment after it was done, it used to end Live.
fn is_stop(said: &str) -> bool {
    let said = said.strip_prefix("danke ").unwrap_or(said);
    ends_live(said) || matches!(
        said,
        "hör auf zuzuhören" | "hör nicht mehr zu" | "nicht mehr zuhören" | "tschüss" | "tschüs" | "ciao" | "tschau" | "auf wiedersehen" | "das wars" | "das war s" | "das war es" | "das war alles" | "das wars dann" | "das wars erstmal" | "das wars für heute" | "schluss für heute" | "mach nova aus" | "schalt nova aus"
    )
}

/// "Mach NOVA Live aus", "Schließ NOVA Live", "Schalt dich aus", "Life beenden", "Du kannst
/// aufhören zuzuhören": a short request to end it, in whatever words, and nothing else that
/// means something ("Beende das Spiel live").
fn ends_live(said: &str) -> bool {
    const ENDS: &[&str] = &["aus", "beende", "beenden", "beendet", "stopp", "stop", "stoppe", "stoppen", "ende", "schließ", "schließe", "schließen", "ausschalten", "abschalten", "ausmachen", "zumachen", "verlass", "verlasse", "verlassen", "deaktivier", "deaktiviere", "deaktivieren"];
    const MICROPHONE: &[&str] = &["mikrofon", "mikrophon", "mikro"];
    const HEARS: &[&str] = &["zuhören", "zuzuhören", "mithören", "mitzuhören", "lauschen"];
    // "Live" once more, as the recognizer writes it right behind the name ("Öffne Nova Leibe").
    const NEARLY: &[&str] = &["leben", "lebe", "leib", "leibe", "liebe", "lief"];
    const BESIDE: &[&str] = &["wieder", "mehr", "nicht", "zu", "ab", "raus", "hör", "höre", "aufhören", "brauchst", "musst", "sofort", "stell", "stelle"];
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
    let first = words.iter().position(|w| !matches!(*w, "mach" | "spiel" | "spiele" | "spring" | "geh" | "gehe" | "schalt" | "stell" | "dreh" | "zeig" | "wechsel" | "mir" | "zum" | "zur" | "zu" | "die" | "das" | "den" | "der" | "ein" | "einen" | "eine" | "es"))?;
    let rest: Vec<&str> = words[first..].iter().filter(|w| !matches!(**w, "die" | "das" | "den" | "der" | "wieder" | "mal")).copied().collect();
    // "Mach weiter" is about the task before, not about the next song.
    let clear = rest.len() > 1 || matches!(rest.first(), Some(&("pause" | "vollbild" | "stumm" | "desktop")));
    let rest = (first > 0 || rest.len() < words.len()).then(|| rest.join(" ")).filter(|_| clear)?;
    // "Spiel das nächste Lied ab", "Mach das nächste Lied an".
    match rest.strip_suffix(" ab").or_else(|| rest.strip_suffix(" an")) {
        Some(whole) if rest.starts_with("nächste") || rest.starts_with("ander") => Some(whole.to_string()),
        _ => Some(rest),
    }
}

fn press(keys: &str, did: &str) -> Command {
    Command::Press { keys: keys.into(), did: did.into() }
}

fn fixed(said: &str) -> Option<Command> {
    use BrowserMove::*;
    let window = |how| Command::Window { name: String::new(), how };
    let again = |or: Option<Command>| Command::Again(or.map(Box::new));
    Some(match said {
        "wieder runter" | "geh wieder runter" | "weiter nach unten scrollen" | "roll runter" | "runterscrollen" | "eine seite runter" | "scroll eine seite runter" | "scroll auf der seite runter" | "runter" | "nach unten" | "scroll runter" | "scroll nach unten" | "weiter runter" | "noch weiter runter" | "scrollen" | "scroll" | "runter scrollen" | "nach unten scrollen" | "weiter nach unten" | "scroll weiter runter" | "scroll weiter nach unten" | "down" | "scroll down" => Command::Scroll(Scroll::Down),
        "wieder hoch" | "wieder rauf" | "geh wieder hoch" | "scroll zurück" | "hochscrollen" | "eine seite hoch" | "scroll eine seite hoch" | "scroll auf der seite hoch" | "hoch" | "rauf" | "nach oben" | "scroll hoch" | "scroll nach oben" | "weiter hoch" | "noch weiter hoch" | "hoch scrollen" | "nach oben scrollen" | "weiter nach oben" | "scroll weiter hoch" | "scroll weiter nach oben" | "up" | "scroll up" => Command::Scroll(Scroll::Up),
        "ganz nach oben" | "ganz oben" | "zum anfang" | "zum seitenanfang" | "zum anfang der seite" | "scroll zum anfang" | "scroll zum anfang der seite" | "scroll an den anfang" | "scroll an den anfang der seite" | "scroll nach ganz oben" | "bis ganz nach oben" | "bis ganz hoch" | "scroll bis ganz nach oben" | "scroll bis ganz oben" | "scroll bis zum anfang" | "geh zum anfang" | "geh an den anfang" | "an den anfang" | "nach ganz oben" | "scroll ganz nach oben" | "scroll ganz hoch" | "ganz hoch" => Command::Scroll(Scroll::Top),
        "ganz nach unten" | "ganz unten" | "zum ende" | "ganz ans ende" | "zum seitenende" | "zum ende der seite" | "ans ende der seite" | "scroll zum ende" | "scroll zum ende der seite" | "scroll ans ende" | "scroll ans ende der seite" | "scroll bis ans ende der seite" | "scroll bis zum ende der seite" | "scroll nach ganz unten" | "komplett runter" | "scroll komplett runter" | "scroll komplett nach unten" | "scroll bis zum schluss" | "bis ganz nach unten" | "bis ganz runter" | "bis ganz unten" | "scroll bis ganz nach unten" | "scroll bis ganz runter" | "scroll bis ganz unten" | "scroll bis zum ende" | "scroll bis ans ende" | "geh zum ende" | "geh ans ende" | "ans ende" | "nach ganz unten" | "scroll ganz nach unten" | "scroll ganz runter" | "ganz runter" => Command::Scroll(Scroll::Bottom),
        "neuer tab" | "neuen tab" | "neuen tab öffnen" | "einen neuen tab öffnen" | "neuen tab auf" | "tab öffnen" | "einen tab öffnen" | "noch ein tab" | "noch einen tab" | "mach noch einen tab auf" | "öffne noch einen tab" | "öffne einen tab" | "mach einen tab auf" | "noch einen neuen tab" | "neues tab" | "tab auf" | "neuer tab auf" | "mach einen neuen tab auf" | "öffne einen neuen tab" | "öffne neuen tab" | "new tab" => Command::Browser(NewTab),
        "nächster tab" | "nächsten tab" | "nächsten tab öffnen" | "öffne nächsten tab" | "auf nächsten tab" | "in nächsten tab" | "ein tab weiter" | "tab vor" | "einen tab weiter" | "tab nach rechts" | "tab weiter" | "nächstes tab" | "tab wechseln" | "wechsel den tab" | "wechsel tab" | "anderer tab" | "next tab" => Command::Browser(NextTab),
        "vorheriger tab" | "vorherigen tab" | "auf vorherigen tab" | "in vorherigen tab" | "auf letzten tab" | "einen tab zurück" | "ein tab zurück" | "tab nach links" | "voriger tab" | "vorigen tab" | "letzter tab" | "letzten tab" | "tab zurück" | "vorheriges tab" | "previous tab" => Command::Browser(PreviousTab),
        "tab zu" | "seite zu" | "tab schließen" | "den tab schließen" | "diesen tab schließen" | "tab weg" | "mach diesen tab zu" | "schließ den tab wieder" | "schließ diesen tab wieder" | "schließ den tab" | "schließe den tab" | "schließ tab" | "schließ diesen tab" | "mach den tab zu" | "close tab" => Command::Browser(CloseTab),
        "tab wieder auf" | "tab wiederherstellen" | "letzten tab wiederherstellen" | "öffne letzten geschlossenen tab" | "tab wieder öffnen" | "den tab wieder öffnen" | "letzten tab wieder öffnen" | "den letzten tab wieder öffnen" | "mach den letzten tab wieder auf" | "öffne den geschlossenen tab" | "öffne den geschlossenen tab wieder" | "öffne den tab nochmal" | "letzten tab wieder auf" | "öffne den letzten tab wieder" | "öffne den tab wieder" | "mach den tab wieder auf" | "mach tab wieder auf" | "mach letzten tab wieder auf" | "mach den geschlossenen tab wieder auf" | "geschlossenen tab öffnen" => Command::Browser(ReopenTab),
        "zurück" | "geh zurück" | "wieder zurück" | "geh wieder zurück" | "nochmal zurück" | "noch zurück" | "vorherige seite" | "geh auf vorherige seite" | "auf vorherige seite" | "zurück zur vorherigen seite" | "zurück zur letzten seite" | "einmal zurück" | "geh einmal zurück" | "geh eine seite zurück" | "gehe zurück" | "eine seite zurück" | "seite zurück" | "back" | "go back" => Command::Browser(Back),
        "vor" | "vorwärts" | "geh vor" | "wieder vor" | "einmal vor" | "geh eine seite vor" | "eine seite vor" | "forward" => Command::Browser(Forward),
        "neu laden" | "aktualisieren" | "aktualisier" | "aktualisier die seite" | "aktualisier diese seite" | "refresh" | "lad nochmal neu" | "lad das neu" | "lad diese seite neu" | "lad den tab neu" | "tab neu laden" | "nochmal neu laden" | "lad neu" | "seite neu laden" | "lad die seite neu" | "seite aktualisieren" | "reload" => Command::Browser(Reload),
        "lauter" | "mach lauter" | "lauter machen" | "louder" => Command::Media("volume_up"),
        "leiser" | "mach leiser" | "leiser machen" | "quieter" => Command::Media("volume_down"),
        "stumm" | "auf stumm" | "auf lautlos" | "stumm schalten" | "lautstärke aus" | "ton aus" | "ton weg" | "ton stumm" | "sound aus" | "pc stumm" | "lautlos" | "mute" | "stummschalten" => Command::Media("mute"),
        "ton an" | "ton ein" | "lautstärke an" | "unmute" | "sound an" | "stummschaltung aus" | "stummschaltung aufheben" | "ton wieder an" | "stumm aus" => Command::Media("unmute"),
        "pause" | "pausier" | "pausieren" | "auf pause" | "pause machen" | "pause drücken" | "drück pause" | "drück auf pause" | "drück die pause taste" | "pausier das" | "pausier es" | "video pause" | "musik pause" | "beende die musik" | "beende das video" | "beende das lied" | "musik beenden" | "video beenden" | "video auf pause" | "musik auf pause" | "lied auf pause" | "song auf pause" | "setz das video auf pause" | "setz die musik auf pause" | "setz das lied auf pause" | "pausier den song" | "film pause" | "stopp den film" | "stopp das lied" | "pausier den film" | "pausier das lied" | "lied aus" | "song aus" | "film anhalten" | "film stoppen" | "musik aus" | "musik stoppen" | "musik pausieren" | "musik anhalten" | "stopp die musik" | "stopp musik" | "stopp das video" | "stopp video" | "halt die musik an" | "halt musik an" | "halt das video an" | "halt video an" | "halt den film an" | "halt das lied an" | "musik stopp" | "video stopp" | "film stopp" | "video aus" | "video stoppen" | "video pausieren" | "video anhalten"
        | "pausier die musik" | "pausier musik" | "pausier das video" | "pausier video" | "halt an" | "anhalten" => Command::Media("pause"),
        "weiterspielen" | "spiel weiter" | "spiel das weiter" | "spiel es weiter" | "spiel ab" | "spiel das ab" | "spiel es ab" | "spiel das video" | "spiel den film" | "video ab" | "video an" | "video abspielen" | "video starten" | "film ab" | "film weiter" | "film abspielen" | "starte das video" | "starte den film" | "starte die musik" | "starte musik" | "musik starten" | "musik ab" | "musik abspielen" | "drück play" | "drück auf play" | "drück auf abspielen" | "drück start" | "drück auf wiedergabe" | "musik an" | "mach ein bisschen musik an" | "mach bisschen musik an" | "mach etwas musik an" | "musik weiter" | "video weiter" | "lied weiter" | "play" | "abspielen" | "fortsetzen" => Command::Media("play"),
        "video fortsetzen" | "musik fortsetzen" | "film fortsetzen" | "wiedergabe fortsetzen" | "weiter abspielen" | "spiel weiter ab" | "musik wieder an" | "video wieder an" | "setz das video fort" | "setz die musik fort" => Command::Media("play"),
        "nächstes lied" | "nächste lied" | "ein lied weiter" | "nächste song" | "nächste titel" | "nächster track" | "nächsten track" | "nächste track" | "ein video weiter" | "anderer song" | "anderen song" | "andere lied" | "anderes video" | "überspring" | "dieses lied überspringen" | "überspring dieses lied" | "diesen song überspringen" | "überspring den song" | "überspring es" | "song überspringen" | "titel überspringen" | "video überspringen" | "überspring das video" | "skip lied" | "skip song" | "skip das" | "skip das lied" | "skip den song" | "nächsten lied" | "nächster song" | "nächsten song" | "nächster titel" | "nächsten titel" | "nächstes video" | "nächste video" | "nächsten video" | "überspringen" | "überspring das lied" | "überspring lied" | "überspring das" | "lied überspringen" | "anderes lied" | "skip" | "next" => Command::Media("next"),
        "vorheriges lied" | "vorherige lied" | "ein lied zurück" | "ein video zurück" | "lied davor" | "letzter song" | "letzten song" | "vorherige song" | "vorheriger track" | "vorherige video" | "voriges video" | "voriges lied" | "vorheriger song" | "vorherigen song" | "letztes lied" | "letzte lied" | "vorheriger titel" | "vorheriges video" | "lied zurück" => Command::Media("previous"),
        "voriger song" | "voriger titel" | "vorigen song" | "vorigen titel" | "titel zurück" | "song zurück" => Command::Media("previous"),
        "minimieren" | "minimier" | "fenster klein" | "fenster kleiner" | "fenster minimieren" | "fenster weg" | "klein machen" => window(WindowMove::Minimize),
        "maximieren" | "maximier" | "mach groß" | "fenster groß" | "fenster größer" | "fenster maximieren" | "groß machen" => window(WindowMove::Maximize),
        "fenster wiederherstellen" | "fenster normal" | "normale größe" | "stell das fenster wieder her" | "stell fenster her" => window(WindowMove::Restore),
        "vollbild aus" | "vollbild beenden" | "vollbild weg" | "vollbildmodus aus" | "vollbild verlassen" | "vollbildmodus verlassen" | "vollbildmodus beenden" | "verlass den vollbildmodus" | "verlass das vollbild" | "raus aus dem vollbild" | "beende vollbild" | "beende vollbildmodus" | "geh aus dem vollbild raus" | "geh aus dem vollbild" | "geh raus aus dem vollbild" | "beende den vollbildmodus" | "beende das vollbild" => window(WindowMove::NoFullScreen),
        "vollbild" | "vollbildmodus" | "in vollbild" | "ins vollbild" | "in vollbildmodus" | "in den vollbildmodus" | "geh in den vollbildmodus" | "geh ins vollbild" | "video auf vollbild" | "video größer" | "film groß" | "film größer" | "film in vollbild" | "film auf vollbild" | "vollbild an" | "vollbildmodus an" | "ganzer bildschirm" | "video groß" | "video vollbild" | "video in vollbild" | "fullscreen" | "full screen" => window(WindowMove::FullScreen),
        "fenster links" | "fenster nach links" | "fenster auf linke seite" | "fenster linke hälfte" | "fenster linke seite" => window(WindowMove::LeftHalf),
        "fenster rechts" | "fenster nach rechts" | "fenster auf rechte seite" | "fenster rechte hälfte" | "fenster rechte seite" => window(WindowMove::RightHalf),
        "anderer bildschirm" | "anderer monitor" | "fenster auf anderen bildschirm" | "fenster auf anderen monitor" | "fenster auf zweiten monitor" | "fenster auf zweiten bildschirm" | "auf den anderen bildschirm" | "auf den anderen monitor" | "auf anderen bildschirm" | "auf anderen monitor" | "fenster rüber" => window(WindowMove::OtherScreen),
        "nächstes fenster" | "nächste fenster" | "andere fenster" | "zum anderen fenster" | "anderes fenster" | "fenster wechseln" | "wechsel das fenster" | "wechsel fenster" | "letztes fenster" | "letzte fenster" | "vorheriges fenster" | "voriges fenster" | "fenster davor" => window(WindowMove::Previous),
        "desktop" | "auf desktop" | "zurück zum desktop" | "zeig desktop" | "zeig den desktop" | "zeig mir den desktop" | "desktop zeigen" | "desktop anzeigen" | "alles minimieren" | "minimier alles" | "minimier alle fenster" | "alle fenster minimieren" | "alle fenster klein" | "alles klein" | "fenster weg alle" => window(WindowMove::Desktop),
        "enter" | "eingabetaste" | "return" => press("enter", "Enter"),
        "escape" | "esc" | "drück escape" | "menü zu" | "schließ das menü" | "menü schließen" => press("esc", "Esc"),
        "leertaste" => press("space", "Leertaste"),
        "kopieren" | "kopier" | "kopier den text" | "text kopieren" | "kopier das" | "kopier es" | "das kopieren" | "copy" => press("ctrl+c", "Kopiert"),
        "einfügen" | "füg ein" | "füg das ein" | "füg es ein" | "füg das hier ein" | "füg es hier ein" | "füg den text ein" | "füg den text hier ein" | "text einfügen" | "hier einfügen" | "das einfügen" | "paste" => press("ctrl+v", "Eingefügt"),
        "ausschneiden" | "schneid das aus" | "schneide das aus" | "schneide es aus" | "schneid es aus" | "das ausschneiden" => press("ctrl+x", "Ausgeschnitten"),
        "rückgängig" | "mach das wieder rückgängig" | "mach es wieder rückgängig" | "wieder rückgängig" | "letztes rückgängig machen" | "mach das letzte rückgängig" | "nochmal rückgängig" | "mach das rückgängig" | "mach es rückgängig" | "mach rückgängig" | "das rückgängig machen" | "rückgängig machen" | "undo" => press("ctrl+z", "Rückgängig"),
        "redo" | "wiederherstellen" | "stell das wieder her" => press("ctrl+y", "Wiederhergestellt"),
        "alles markieren" | "markier alles" | "alles auswählen" | "wähl alles aus" | "select all" => press("ctrl+a", "Alles markiert"),
        "speichern" | "speicher" | "speicher ab" | "speicher das" | "speicher die datei" | "speicher das dokument" | "datei speichern" | "dokument speichern" | "speicher es" | "das speichern" | "abspeichern" | "speicher das ab" | "speicher es ab" | "save" => press("ctrl+s", "Gespeichert"),
        "neues fenster" | "öffne ein neues fenster" | "mach ein neues fenster auf" | "neues fenster öffnen" => press("ctrl+n", "Neues Fenster"),
        "nächste seite" => press("pagedown", "Nächste Seite"),
        "nächste folie" | "nächstes bild" | "nächste bild" => press("right", "Weiter"),
        "vorherige folie" | "vorige folie" | "letzte folie" | "vorheriges bild" | "voriges bild" | "vorherige bild" => press("left", "Zurück"),
        "zoom rein" | "zoom ran" | "reinzoomen" | "ranzoomen" | "hineinzoomen" | "mach die schrift größer" | "schrift größer" | "seite größer" | "text größer" | "mach das größer" | "mach das hier größer" | "mach es größer" | "mach größer" | "größer" | "größer machen" | "noch größer" | "viel größer" | "etwas größer" | "bisschen größer" | "ein bisschen größer" => press("ctrl+numplus", "Größer"),
        "zoom raus" | "rauszoomen" | "herauszoomen" | "mach die schrift kleiner" | "schrift kleiner" | "seite kleiner" | "text kleiner" | "mach das kleiner" | "mach das hier kleiner" | "mach es kleiner" | "mach kleiner" | "kleiner" | "kleiner machen" | "noch kleiner" | "etwas kleiner" | "bisschen kleiner" | "ein bisschen kleiner" => press("ctrl+numminus", "Kleiner"),
        "zoom zurücksetzen" | "zoom zurück" | "zoom normal" | "normaler zoom" | "zoom 100 prozent" | "zoom auf 100 prozent" => press("ctrl+0", "Normale Größe"),
        "screenshot" | "einmal screenshot" | "screenshot machen" | "mach screenshot" | "screen shot" | "mach einen screenshot vom bildschirm" | "mach einen screenshot vom ganzen bildschirm" | "mach ein foto vom bildschirm" | "mach noch einen screenshot" | "mach einen screenshot davon" | "mach einen screenshot" | "mach ein screenshot" | "bildschirmfoto" | "mach ein bildschirmfoto" | "bildschirmfoto machen" => Command::Screenshot,
        // `normalize` cuts "mal" off the end: "noch mal" arrives as "noch".
        "nochmal" | "nochmals" | "noch" | "noch einmal" | "noch eins" | "wiederholen" | "wiederhol" | "wiederhol das" | "mach es nochmal" | "mach nochmal" | "mach das nochmal" | "das nochmal" | "klick nochmal" | "drück nochmal" | "klick noch" | "drück noch" | "das gleiche nochmal" => again(None),
        "noch mehr" | "mehr" | "noch weiter" | "noch ein stück" | "noch ein bisschen" | "ein bisschen mehr" | "noch etwas" | "scroll weiter" | "scroll noch weiter" | "weiter scrollen" => again(Some(Command::Scroll(Scroll::Down))),
        "weiter" => again(Some(Command::Media("next"))),
        "wie spät ist es" | "wie spät ist es gerade" | "wie spät ist es denn" | "wie spät ist es denn gerade" | "wie spät ist es eigentlich" | "wie spät haben wir" | "wie spät haben wir es" | "wie spät" | "wie spät is es" | "wie spät haben wirs" | "sag mal wie spät ist es" | "sag wie spät ist es" | "sag mal wie spät es ist" | "wie viel uhr" | "wie viel uhr is es" | "wie viel uhr ist es" | "wie viel uhr ist es gerade" | "wie viel uhr ist es denn" | "wie viel uhr ist es jetzt" | "wieviel uhr ist es" | "wie viel uhr haben wir" | "wieviel uhr haben wir" | "welche uhrzeit haben wir" | "was ist die uhrzeit" | "zeig mir die uhrzeit" | "sag mir die uhrzeit" | "sag die uhrzeit" | "sag mir wie spät es ist" | "uhrzeit" => Command::Tell(Fact::Time),
        "welcher tag ist heute" | "was ist heute für ein tag" | "was für ein tag ist heute" | "welcher wochentag ist heute" | "welches datum haben wir" | "welchen tag haben wir" | "den wievielten haben wir heute" | "den wievielten haben wir" | "was für ein datum haben wir heute" | "was für ein datum ist heute" | "was ist heute für ein datum" | "was ist das heutige datum" | "sag mir das datum" | "welchen tag haben wir heute" | "welches datum ist heute" | "welches datum haben wir heute" | "der wievielte ist heute" | "datum" => Command::Tell(Fact::Date),
        "timer aus" | "timer ab" | "timer stopp" | "timer anhalten" | "timer ausmachen" | "timer weg" | "timer stoppen" | "timer abbrechen" | "timer beenden" | "stopp den timer" | "stopp timer" | "brich den timer ab" | "beende den timer" | "mach den timer aus" => Command::Timer(None),
        _ => return None,
    })
}

/// Commands with a size in them: "Lautstärke auf 30", "ein bisschen runter", "drei Tabs weiter".
fn measured(said: &str) -> Option<Command> {
    loudness(said).or_else(|| scrolled(said)).or_else(|| tabs(said)).or_else(|| timer(said)).or_else(|| keys(said))
}

const A_BIT: &[&str] = &["bisschen", "bissel", "bissle", "wenig", "etwas", "stück", "stückchen", "minimal", "bissl", "tick", "ticken"];
const A_LOT: &[&str] = &["viel", "deutlich", "richtig", "weit", "ordentlich"];

fn only(words: &[&str], fine: &[&str]) -> bool {
    words.iter().all(|w| fine.contains(w) || A_BIT.contains(w) || A_LOT.contains(w) || count::number(w).is_some())
}

/// "Lautstärke auf 30 Prozent", "mach auf 50 Prozent", "viel lauter", "Musik um 20 leiser",
/// "volle Lautstärke", and the same for the screen's brightness.
fn loudness(said: &str) -> Option<Command> {
    const SOUND: &[&str] = &["lautstärke", "ton", "musik", "sound", "volume", "video", "lied", "song"];
    const LIGHT: &[&str] = &["helligkeit", "bildschirmhelligkeit"];
    const SCREEN: &[&str] = &["bildschirm", "monitor", "display"];
    const AROUND: &[&str] = &["mach", "a", "kleines", "plus", "minus", "dieses", "nochmal", "doch", "lieber", "vielleicht", "ticken", "stell", "setz", "setze", "dreh", "drehe", "regel", "die", "den", "das", "der", "es", "auf", "um", "prozent", "ein", "noch", "machen", "stellen", "von", "wieder", "bitte", "ganz", "volle", "voll", "maximum", "maximale", "halbe", "hälfte", "die", "runter", "hoch", "rauf", "höher", "niedriger", "lauter", "leiser", "laut", "leise", "heller", "dunkler", "hell", "dunkel", "erhöh", "verringer", "reduzier", "senk", "erhöhen", "verringern", "reduzieren", "senken", "max", "maximal", "minimum", "min"];
    let mut words: Vec<&str> = said.split(' ').collect();
    // "Mach das hier leiser", "Mach den PC lauter", "Mach alles leiser."
    if matches!(words[0], "mach" | "stell") && words.iter().any(|w| matches!(*w, "lauter" | "leiser")) {
        words.retain(|w| !matches!(*w, "hier" | "alles" | "pc" | "computer" | "laptop" | "rechner"));
    }
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let sound = has(SOUND) || has(&["lauter", "leiser", "laut", "leise"]);
    // "Bildschirm auf 50 Prozent" is about its light, not about the sound.
    let light = has(LIGHT) || has(&["heller", "dunkler"]) || (has(SCREEN) && has(&["hell", "dunkel", "prozent"]));
    let every: Vec<&str> = [SOUND, LIGHT, SCREEN, AROUND].concat();
    if words.len() > 9 || sound && light || !only(&words, &every) {
        return None;
    }
    // "ein" is a word around it here, not a one.
    let amount = words.iter().filter(|w| !matches!(**w, "ein" | "eine" | "einen")).find_map(|w| count::number(w)).filter(|n| *n <= 100);
    // "Mach leise", "Stell das laut": a good deal, but not all of it.
    let much = words.len() <= 3 && has(&["mach", "stell"]) && !has(&["ganz", "volle", "voll", "halbe"]) && !light;
    let up = has(&["lauter", "heller", "hoch", "rauf", "höher", "erhöh", "erhöhen", "plus"]) || (words[0] == "dreh" && words.last() == Some(&"auf") && has(SOUND)) || (much && has(&["laut"]));
    let down = has(&["leiser", "dunkler", "runter", "niedriger", "verringer", "reduzier", "senk", "verringern", "reduzieren", "senken", "minus"]) || (much && has(&["leise"]));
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
            // "Lautstärke ganz runter": all the way.
            None if has(&["ganz"]) && has(&["hoch", "rauf", "runter"]) && !has(&["kleines"]) => return Some(wrap(Level::To(if up { 100 } else if light { 0 } else { 5 }))),
            None if has(A_LOT) || has(&["laut", "leise"]) => 25,
            None => 10,
        };
        return Some(wrap(Level::By(if up { by } else { -by })));
    }
    if let Some(to) = amount.filter(|_| has(&["auf", "prozent"]) || words.len() == 2) {
        return Some(wrap(Level::To(to)));
    }
    if has(&["minimum", "min"]) {
        return Some(wrap(Level::To(if light { 0 } else { 5 })));
    }
    if has(&["volle", "voll", "maximum", "maximale", "maximal", "max"]) || (has(&["ganz"]) && has(&["laut", "hell"])) {
        return Some(wrap(Level::To(100)));
    }
    if has(&["halbe", "hälfte"]) {
        return Some(wrap(Level::To(50)));
    }
    (has(&["ganz"]) && has(&["leise", "dunkel"])).then(|| wrap(Level::To(if light { 0 } else { 10 })))
}

/// "Ein bisschen runter", "scroll ein Stück hoch", "viel weiter runter".
fn scrolled(said: &str) -> Option<Command> {
    const AROUND: &[&str] = &["scroll", "scrollen", "geh", "mal", "ein", "kleines", "weiter", "noch", "runter", "hoch", "rauf", "nach", "unten", "oben", "herunter", "hinunter", "hinauf", "die", "seite", "mehr", "langsam", "wieder", "nochmal", "schnell"];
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
    // "Öffne ein neues Tab", "Mach mal neuen Tab": whatever stands around it.
    if words.iter().any(|w| matches!(*w, "neu" | "neuer" | "neuen" | "neues")) && words.iter().all(|w| matches!(*w, "tab" | "neu" | "neuer" | "neuen" | "neues" | "ein" | "einen" | "noch" | "mach" | "öffne" | "auf" | "mir")) {
        return Some(Command::Browser(BrowserMove::NewTab));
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
    // "Öffne einen Tab" is any tab, not the first one.
    let a_tab = !place && has(&["ein", "eine", "einen"]);
    match (has(&["zurück", "links"]), has(&["weiter", "vor", "rechts"])) {
        (false, false) if !a_tab && (place || has(&["tab"])) => Some(Command::Tab(number)),
        (true, false) if !place => Some(Command::Tabs(-(number as i32))),
        (false, true) if !place => Some(Command::Tabs(number as i32)),
        _ => None,
    }
}

/// "Timer fünf Minuten", "Stell einen Timer auf anderthalb Stunden", "Zehn-Minuten-Timer",
/// "Weck mich in 20 Minuten". With what it is for, the AI does it.
fn timer(said: &str) -> Option<Command> {
    let words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "stell" | "setz" | "setze" | "mach" | "starte" | "start" | "mir" | "einen" | "den" | "auf" | "für" | "von" | "über" | "mit" | "in" | "und" | "bitte" | "ab" | "jetzt" | "nem" | "an" | "stellen" | "machen" | "starten")).collect();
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
    // The unit before, for "zwei Minuten dreißig".
    let mut last = 0.0;
    if words.is_empty() {
        return None;
    }
    for word in words {
        let unit = match *word {
            "sekunde" | "sekunden" | "sek" => 1.0,
            "minute" | "minuten" | "min" => 60.0,
            "stunde" | "stunden" | "std" => 3600.0,
            "viertelstunde" => { seconds += 900; amount = None; continue }
            "dreiviertelstunde" => { seconds += 2700; amount = None; continue }
            "halbe" | "halben" => { amount = Some(0.5); continue }
            "dreiviertel" => { amount = Some(0.75); continue }
            "anderthalb" | "eineinhalb" => { amount = Some(1.5); continue }
            half if half.strip_suffix("einhalb").and_then(count::number).is_some() => { amount = half.strip_suffix("einhalb").and_then(count::number).map(|whole| f64::from(whole) + 0.5); continue }
            // Two numbers in a row are no time NOVA understands: better the AI than the wrong one.
            _ if amount.is_some() => return None,
            word => { amount = Some(count::number(word).map(f64::from).or_else(|| word.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0))?); continue }
        };
        // "5 Minuten und einen auf 10 Minuten" are two timers, not one of 15.
        if last > 0.0 && unit >= last {
            return None;
        }
        seconds += (amount.take()? * unit).round() as u64;
        last = unit;
    }
    // "Timer 5" alone: minutes.
    if let Some(left) = amount {
        if seconds > 0 && (last < 60.0 || left >= 60.0) {
            return None;
        }
        seconds += if seconds > 0 { left * last / 60.0 } else { left * 60.0 } as u64;
    }
    Some(seconds)
}

/// "Drück Enter", "Drück Steuerung S", "Strg C", "Drück F5", "Pfeil runter".
fn keys(said: &str) -> Option<Command> {
    // "Mach mal Enter", "Mach Strg Z."
    if let Some(pressed) = said.strip_prefix("mach ").filter(|rest| matches!(rest.split(' ').next(), Some("enter" | "escape" | "leertaste" | "strg" | "steuerung"))) {
        return keys(&format!("drück {pressed}"));
    }
    // "Drück dreimal runter": the arrow, there is no button of that name.
    if let Some(arrow) = said.strip_prefix("drück ").filter(|rest| matches!(*rest, "runter" | "hoch" | "links" | "rechts")) {
        return keys(&format!("drück pfeil {arrow}"));
    }
    let words: Vec<&str> = said.split(' ').collect();
    // Windows' own key belongs to no window, so the AI's keys refuse it. What it does has names.
    if let Some(rest) = said.strip_prefix("drück ") {
        match rest.split(' ').filter(|w| !matches!(*w, "die" | "auf" | "mal" | "und" | "plus" | "taste")).collect::<Vec<_>>().as_slice() {
            ["windows" | "windowstaste"] => return Some(Command::Open("startmenü".into())),
            ["windows" | "windowstaste", "d"] => return Some(Command::Window { name: String::new(), how: WindowMove::Desktop }),
            _ => {}
        }
    }
    // "Enter-Taste", "Pfeiltaste runter": named so, it can only be the key.
    let asked = matches!(words[0], "drück" | "press") || (words.len() == 2 && words[1] == "taste") || (matches!(words[0], "pfeiltaste" | "entertaste") && words.len() <= 3);
    // "Strg Plus" is the key; "Strg plus S" is only how it is said.
    let last = words.len() - 1;
    let rest: Vec<&str> = words.iter().enumerate().skip(usize::from(matches!(words[0], "drück" | "press"))).filter(|(i, w)| **w != "plus" || (*i == last && last > 0)).map(|(i, w)| if *w == "auf" && i > 0 && words[i - 1] == "bild" { &"hoch" } else { w }).filter(|w| !matches!(**w, "die" | "taste" | "auf" | "mal" | "und" | "den" | "ein" | "einmal" | "tasten" | "drücken" | "nach")).copied().collect();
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
            "enter" | "entertaste" | "eingabe" | "eingabetaste" | "return" | "returntaste" => "enter".to_string(),
            "escape" | "esc" | "escapetaste" => "esc".into(),
            "leertaste" | "space" => "space".into(),
            "tab" | "tabtaste" | "tabulator" | "tabulatortaste" if asked || !modifiers.is_empty() => "tab".into(),
            "rücktaste" | "backspace" => "backspace".into(),
            "pfeil" | "pfeiltaste" => {
                at += 1;
                match next? { "runter" | "unten" => "down", "hoch" | "oben" | "rauf" => "up", "links" => "left", "rechts" => "right", _ => return None }.into()
            }
            "plus" | "minus" if modifiers.contains(&"ctrl") => format!("num{}", rest[at]),
            "pos1" => "home".into(),
            "pos" if next == Some("1") || next == Some("eins") => { at += 1; "home".into() }
            "ende" if asked => "end".into(),
            "bild" if asked => {
                at += 1;
                match next? { "runter" | "ab" | "unten" => "pagedown", "hoch" | "auf" | "oben" | "rauf" => "pageup", _ => return None }.into()
            }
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
    if !asked && modifiers.is_empty() && !rest.contains(&"pfeil") && !(rest.len() == 1 && matches!(rest[0], "f5" | "f11")) {
        return None;
    }
    let keys = modifiers.iter().copied().chain([key.as_str()]).collect::<Vec<_>>().join("+");
    let shown = match key.as_str() { "enter" => "Enter", "esc" => "Esc", "space" => "Leertaste", "tab" => "Tab", "backspace" => "Rücktaste", "down" => "Pfeil runter", "up" => "Pfeil hoch", "left" => "Pfeil links", "right" => "Pfeil rechts", "home" => "Pos1", "end" => "Ende", "pagedown" => "Bild runter", "pageup" => "Bild hoch", "numplus" => "Plus", "numminus" => "Minus", other => other }.to_string();
    let shown = if shown.chars().count() <= 3 && shown.starts_with(|c: char| c.is_ascii_lowercase()) { shown.to_uppercase() } else { shown };
    let did = modifiers.iter().map(|m| match *m { "ctrl" => "Strg", "shift" => "Umschalt", _ => "Alt" }).chain([shown.as_str()]).collect::<Vec<_>>().join("+");
    Some(Command::Press { keys, did })
}

/// "Zeig Nummern" (true), "Nummern weg" (false).
fn numbers(said: &str) -> Option<bool> {
    let words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "mir" | "die" | "alle" | "wieder" | "mal" | "überall" | "alles" | "auf" | "dem" | "bildschirm" | "nochmal" | "doch")).collect();
    match words.as_slice() {
        ["nummern" | "zahlen" | "nummerier" | "nummeriere" | "nummerieren"]
        | ["zeig" | "zeige" | "mach" | "blend" | "blende" | "klick", "nummern" | "zahlen"]
        | ["zeig" | "zeige", "nummern" | "zahlen", "an"]
        | ["nummern" | "zahlen", "an" | "ein" | "zeigen" | "anzeigen" | "einblenden" | "drauf" | "her"]
        | ["mach" | "blend" | "blende" | "schalt", "nummern" | "zahlen", "an" | "ein" | "drauf"] => Some(true),
        ["nummern" | "zahlen", "aus" | "weg" | "ausblenden" | "verstecken" | "ausschalten"] | ["mach" | "blend" | "blende" | "schalt" | "nimm" | "tu", "nummern" | "zahlen", "aus" | "weg"] | ["versteck" | "verstecke" | "ohne" | "keine", "nummern" | "zahlen"] => Some(false),
        _ => None,
    }
}

/// While numbers stand on the screen: "die Drei", "Klick auf zwölf", "Doppelklick die 4".
pub fn picked(text: &str) -> Option<(u32, Hand)> {
    const AROUND: &[&str] = &["die", "der", "das", "den", "nummer", "zahl", "klick", "auf", "drück", "nimm", "nehm", "wähl", "aus", "ja", "bei", "mach", "öffne", "mal", "bitte", "an", "ich", "will", "möchte", "dann", "nochmal", "drauf", "mir", "klicken", "anklicken", "drücken", "nehmen", "öffnen"];
    let mut hand = Hand::Left;
    let mut number = None;
    let said = normalize(text);
    if said.split(' ').count() > 7 {
        return None;
    }
    // "Zwei und zwanzig", as it is written now and then.
    let one_word = |pair: &[&str]| -> Option<u32> { if let [one, "und", ten] = pair { count::number(&format!("{one}und{ten}")) } else { None } };
    let mut words: Vec<&str> = said.split(' ').collect();
    if let Some(at) = words.windows(3).position(|pair| one_word(pair).is_some()) {
        number = one_word(&words[at..at + 3]);
        words.drain(at..at + 3);
    }
    for word in words {
        match word {
            "doppelklick" | "doppelt" | "doppel" | "zweimal" => hand = Hand::Double,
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
    matches!(name, "" | "fenster" | "das fenster" | "das fenster hier" | "das wieder" | "dieses fenster" | "aktuelle fenster" | "das aktuelle fenster" | "ganze fenster" | "das ganze fenster" | "offene fenster" | "das offene fenster" | "ganze programm" | "das ganze programm" | "das" | "es" | "das hier" | "dies" | "dieses" | "hier" | "app" | "die app" | "programm" | "das programm" | "ding")
}

/// Programs as people call them. Only for what is said without a verb of its own ("Word" in
/// "Öffne Paint und Word") or with an article: "der Editor" is one, "der Kreis" is in a picture.
const PROGRAMS: &[&str] = &[
    "paint", "paint 3d", "word", "excel", "powerpoint", "power point", "outlook", "onenote", "teams", "discord", "spotify", "steam", "epic games", "chrome", "google chrome", "firefox", "edge", "microsoft edge", "opera", "opera gx", "brave", "notepad", "notizblock", "wordpad", "mail", "kamera", "fotos", "uhr", "einstellungen", "systemsteuerung", "taskmanager", "whatsapp",
    "whats app", "telegram", "signal", "skype", "zoom", "slack", "obs", "vlc", "blender", "gimp", "photoshop", "premiere", "after effects", "illustrator", "visual studio", "visual studio code", "vs code", "vscode", "minecraft", "roblox", "fortnite", "valorant", "papierkorb", "itunes", "audacity", "unity", "notion", "obsidian",
    "acrobat", "acrobat reader", "adobe reader", "libre office", "libreoffice", "thunderbird", "xbox", "battle net", "canva", "capcut", "davinci resolve", "da vinci resolve", "fl studio", "figma", "lupe", "bildschirmtastatur",
];
/// What the last word of a program's name often is: "Epic Games Launcher", "Wallpaper Engine".
const PROGRAM_KINDS: &[&str] = &["launcher", "browser", "player", "mediaplayer", "explorer", "dateiexplorer", "editor", "manager", "rechner", "taschenrechner", "kalender", "app", "studio", "engine", "client", "store", "tool"];

pub fn is_program(name: &str) -> bool {
    name.split(' ').count() <= 4 && (PROGRAMS.contains(&name) || site(name).is_some() || (name.split(' ').next_back().is_some_and(|last| PROGRAM_KINDS.contains(&last)) && !name.split(' ').next().is_some_and(begins_command)))
}

/// Words that are in no program's name: with one of them, more was said than a name.
const NO_NAME: &[&str] = &[
    "und", "oder", "dann", "in", "im", "ins", "mit", "ohne", "von", "vom", "für", "auf", "bei", "zu", "zum", "zur", "nach", "an", "am", "ab", "wie", "was", "wer", "wo", "wann", "warum", "dass", "nein", "nicht", "nichts", "nix", "ist", "sind", "kann", "ich", "du", "er", "wir", "ihr", "mich", "dich", "sich", "mir", "dir", "uns",
    "euch", "voll", "ganz", "weit", "schnell", "richtig", "statt", "anstatt", "sondern", "aber", "als", "damit", "sagt", "geht", "klappt", "funktioniert", "der", "die", "das", "den", "dem", "des", "einen", "einem", "einer", "eine", "ein", "dieses", "diesen", "diese", "dieser", "alles", "alle", "allen", "etwas", "irgendwas", "es", "hier", "da", "dort", "nochmal", "wieder", "doch", "links", "rechts", "neben", "oben", "unten", "neu", "durch", "frei", "beide", "beides", "ihn", "ihm", "ihnen", "sie", "this", "the", "please",
];
/// What stands on the screen or in the room rather than being a program or a window. Apps are
/// found by a part of their name too: "Öffne das Bild" was the Bildschirmlupe, "den Link" the
/// Smartphone-Link.
const THINGS: &[&str] = &[
    "startmenü", "pdf", "präsentation", "tabelle", "datei", "dokument", "programm", "malprogramm", "zeichenprogramm", "schreibprogramm", "app", "anwendung", "irgendein", "irgendeine", "irgendeinen", "bild", "foto", "video", "film", "lied", "song", "musik", "playlist", "link", "seite", "webseite", "website", "internetseite", "tab", "tabs", "reiter", "such", "fenster", "menü", "vollbild", "chat", "nachricht", "nachrichten", "mail", "mails", "projekt", "spiel", "ergebnis", "suche", "suchleiste", "aufnahme", "download", "prozess", "timer", "pc", "computer", "laptop", "handy", "motor", "anruf", "vertrag", "kopfhörer", "lautsprecher", "headset", "boxen", "englisch", "deutsch", "diktat", "auto", "tür", "türe", "tor", "runde", "kiste", "truhe", "inventar", "minute", "stream", "livestream",
    "licht", "augen", "mund", "klappe", "schublade", "kühlschrank", "dose", "flasche", "heizung", "rolladen", "rollladen", "gardinen", "vorhang", "bett", "schule", "arbeit", "hause", "mama", "papa", "oma", "opa", "essen", "bühne", "keinen",
];
const ORDINALS: &[&str] = &["leere", "leeren", "leeres", "oberste", "obersten", "oberstes", "unterste", "untersten", "unterstes", "mittlere", "mittleren", "erste", "ersten", "erstes", "zweite", "zweiten", "zweites", "dritte", "dritten", "drittes", "vierte", "vierten", "letzte", "letzten", "letztes", "nächste", "nächsten", "nächstes", "vorherige", "vorherigen", "andere", "anderen", "anderes", "neue", "neuen", "neues", "geschlossenen", "aktuelle", "aktuellen"];

/// Whether that can be the name of an app or a window, and nothing else was said. Games begin with
/// "The" ("The Witcher 3", "The Sims 4").
fn is_name(name: &str) -> bool {
    let first = name.split(' ').next().unwrap_or_default();
    // "Öffne zweimal Paint."
    if name.split(' ').any(|w| w.strip_suffix("mal").is_some_and(|often| count::number(often).is_some())) {
        return false;
    }
    // "Schließ zwei Tabs", "Öffne einen privaten Tab."
    if name.rsplit(' ').next().is_some_and(|last| matches!(last, "tab" | "tabs" | "fenster")) {
        return false;
    }
    // "Datei-Explorer", "Video Player": those are.
    let thing = THINGS.contains(&first) && !(name.contains(' ') && is_program(name));
    PROGRAMS.contains(&name) || (name.chars().count() > 1 && !thing && !ORDINALS.contains(&first) && !name.strip_prefix("the ").unwrap_or(name).split(' ').any(|w| NO_NAME.contains(&w)) && !["mein", "dein", "sein", "unser", "euer", "eure"].iter().any(|w| first.starts_with(w)))
}

/// A name without the words around it, and whether an article stood before it.
fn bare_name(said: &str) -> (&str, bool) {
    let mut name = said.trim();
    loop {
        let before = name;
        for end in [" nochmal", " noch einmal", " wieder", " für mich", " auch", " in einem neuen tab", " im neuen tab", " in neuem tab", " in einem tab", " im browser", " jetzt", " gerade"] {
            name = name.strip_suffix(end).unwrap_or(name);
        }
        for start in ["nochmal ", "noch einmal ", "wieder ", "gerade ", "mir ", "auch ", "noch ", "lieber ", "stattdessen ", "erstmal ", "dann "] {
            name = name.strip_prefix(start).unwrap_or(name);
        }
        if name == before {
            break;
        }
    }
    let (name, article) = ARTICLES.iter().find_map(|a| name.strip_prefix(a)?.strip_prefix(' ')).map_or((name, false), |name| (name, true));
    let kind = ["seite ", "website ", "webseite ", "internetseite ", "homepage ", "app ", "programm ", "anwendung ", "spiel "].iter().find_map(|kind| name.strip_prefix(kind)).filter(|rest| is_name(rest));
    let name = kind.unwrap_or(name);
    // "Die Discord App"; but "Whats App" and "Cash App" are called so.
    let name = name.strip_suffix(" app").filter(|name| !matches!(*name, "whats" | "cash" | "xbox")).unwrap_or(name);
    // "Das Paint Programm", "der Chrome Browser".
    let name = [" programm", " browser", " client"].iter().find_map(|kind| name.strip_suffix(kind)).filter(|name| is_program(name)).unwrap_or(name);
    // "Die App Notizen" is a name whatever stands before it.
    (name, article && kind.is_none())
}

/// A window named in a command: empty for the one in front, none if that is no name.
fn window_name(said: &str) -> Option<String> {
    let said = said.trim();
    if in_front(said) {
        return Some(String::new());
    }
    // "Schließ die Fenster": more than the one in front.
    if matches!(said, "die fenster" | "diese fenster" | "die programme" | "die apps") {
        return None;
    }
    let said = said.strip_suffix(" wieder").unwrap_or(said);
    let whole = ARTICLES.iter().find_map(|a| said.strip_prefix(a)?.strip_prefix(' ')).unwrap_or(said);
    let named = whole.strip_suffix(" fenster").or_else(|| whole.strip_prefix("fenster von "));
    let (name, article) = if let Some(name) = named { (bare_name(name).0, false) } else { bare_name(said) };
    if in_front(name) {
        return Some(String::new());
    }
    // NOVA's own windows aren't among those it can move, and a page about a nova isn't meant.
    if name == "nova" {
        return None;
    }
    // "Das obere Fenster": which one that is, is seen on the screen only.
    if named.is_some() && ["ober", "unter", "recht", "link", "hinter", "vorder", "mittler", "groß", "klein"].iter().any(|w| name.strip_prefix(w).is_some_and(|end| matches!(end, "e" | "en" | "es"))) {
        return None;
    }
    // "Das blaue Fenster", "das nervige Fenster": the same.
    if named.is_some() && said.starts_with("das ") && !name.contains(' ') && name.ends_with('e') && !is_program(name) {
        return None;
    }
    // "Geh zu deinem Bruder", "Mach den Kreis größer": nothing that is a window.
    (name.split(' ').count() <= 3 && is_name(name) && (!article || is_program(name))).then(|| name.to_string())
}

/// "Minimier Discord", "Mach das Fenster groß", "Spotify maximieren".
fn window(said: &str) -> Option<Command> {
    let between = |before: &str, after: &str| said.strip_prefix(before).and_then(|rest| rest.strip_suffix(after));
    let moved = |to: &[&str]| {
        let verb = ["mach ", "schieb ", "verschieb ", "pack ", "setz ", "leg ", "zieh ", "beweg ", "stell ", "tu ", "bring ", "hol "].iter().find_map(|verb| said.strip_prefix(verb));
        // "Discord nach links": without a verb only what surely is a program.
        let name = to.iter().find_map(|to| verb.and_then(|rest| rest.strip_suffix(to)).or_else(|| said.strip_suffix(to).filter(|name| is_program(name))));
        // "Schieb Discord weiter nach links", "… rüber auf den anderen Monitor", "… ganz nach rechts."
        name.map(|name| [" weiter", " rüber", " ganz"].iter().find_map(|how| name.strip_suffix(how)).unwrap_or(name))
    };
    let (name, how) = if let Some(name) = said.strip_prefix("minimier ").or_else(|| said.strip_suffix(" minimieren")).or_else(|| between("mach ", " ganz klein")).or_else(|| between("mach ", " klein")).or_else(|| between("mach ", " kleiner")) {
        (name, WindowMove::Minimize)
    } else if let Some(name) = said.strip_prefix("maximier ").or_else(|| said.strip_suffix(" maximieren")).or_else(|| between("mach ", " ganz groß")).or_else(|| between("mach ", " groß")).or_else(|| between("mach ", " größer")) {
        (name, WindowMove::Maximize)
    } else if let Some(name) = between("mach ", " auf vollbild").or_else(|| between("mach ", " in vollbild")).or_else(|| between("mach ", " vollbild")) {
        (name, WindowMove::FullScreen)
    } else if let Some(name) = moved(&[" nach links", " auf die linke seite", " auf die linke hälfte", " in die linke hälfte", " links hin", " links"]) {
        (name, WindowMove::LeftHalf)
    } else if let Some(name) = moved(&[" nach rechts", " auf die rechte seite", " auf die rechte hälfte", " in die rechte hälfte", " rechts hin", " rechts"]) {
        (name, WindowMove::RightHalf)
    } else if let Some(name) = moved(&[" auf den anderen bildschirm rüber", " auf den anderen monitor rüber", " zum anderen bildschirm", " zum anderen monitor", " auf den anderen bildschirm", " auf den anderen monitor", " auf den zweiten bildschirm", " auf den zweiten monitor", " auf den nächsten bildschirm", " auf den nächsten monitor", " auf monitor 2", " auf monitor zwei", " auf bildschirm 2", " auf bildschirm zwei", " auf anderen bildschirm", " auf anderen monitor", " rüber"]) {
        (name, WindowMove::OtherScreen)
    } else {
        // "Mach Discord weg": out of the way, not closed.
        let name = between("mach ", " weg").or_else(|| between("tu ", " weg")).filter(|name| is_program(name))?;
        (name, WindowMove::Minimize)
    };
    Some(Command::Window { name: window_name(name)?, how })
}

/// "Wechsel zu Discord", "Hol Spotify nach vorne", "Geh zu Word".
fn switch(said: &str) -> Option<String> {
    let name = ["wechsel zurück zu ", "wechsel zu ", "wechsel zum ", "wechsel zur ", "wechsel auf ", "wechsel in ", "wechsel nach ", "spring zu ", "geh zurück zu ", "geh rüber zu ", "rüber zu ", "zurück zu ", "zurück zum ", "zurück zur ", "zurück in ", "geh wieder zu ", "geh zu ", "geh in "]
        .iter()
        .find_map(|verb| said.strip_prefix(verb).filter(|name| !matches!(*verb, "geh in " | "rüber zu " | "zurück zum " | "zurück zur " | "zurück in ") || is_program(name)))
        .or_else(|| ["hol ", "bring ", "zeig ", "mach "].iter().find_map(|verb| {
            let rest = said.strip_prefix(verb)?;
            [" nach vorne", " nach vorn", " in den vordergrund", " wieder vor", " her"].iter().find_map(|end| rest.strip_suffix(end)).or_else(|| rest.strip_suffix(" zurück").filter(|name| is_program(bare_name(name).0)))
        }))
        // "Vielleicht hol Discord nach vorne" names no window so.
        .or_else(|| said.strip_suffix(" nach vorne").or_else(|| said.strip_suffix(" nach vorn")).filter(|name| name.split(' ').count() <= 2 || is_program(bare_name(name).0)))
        .or_else(|| said.strip_prefix("wechsel ").filter(|name| is_program(name)))
        // "Zeig mir Word" with Word open means that one, not another empty one.
        .or_else(|| said.strip_prefix("zeig mir ").filter(|name| is_program(name)))?;
    let name = name.strip_prefix("mir ").unwrap_or(name);
    // "Geh zu Discord zurück."
    let name = name.strip_suffix(" zurück").unwrap_or(name);
    window_name(name).filter(|name| !name.is_empty() && site(name).is_none())
}

const CLICK_VERBS: &[(&str, Hand)] = &[
    ("mach einen doppelklick auf ", Hand::Double), ("klick zweimal auf ", Hand::Double), ("klick zwei mal auf ", Hand::Double), ("klick 2 mal auf ", Hand::Double), ("doppelt klicken auf ", Hand::Double), ("doppelklick auf ", Hand::Double), ("doppelklick ", Hand::Double), ("klick doppelt auf ", Hand::Double),
    ("mach einen rechtsklick auf ", Hand::Right), ("rechtsklick auf ", Hand::Right), ("rechtsklick ", Hand::Right), ("klick rechts auf ", Hand::Right),
    ("rechtsklicke auf ", Hand::Right), ("klick mit rechts auf ", Hand::Right), ("klick mit der rechten maustaste auf ", Hand::Right),
    ("linksklick auf ", Hand::Left), ("klick links auf ", Hand::Left), ("klick auf ", Hand::Left), ("klick in ", Hand::Left), ("klick ins ", Hand::Left), ("klick im ", Hand::Left), ("klick ", Hand::Left), ("drück auf ", Hand::Left), ("drück ", Hand::Left), ("tipp auf ", Hand::Left), ("tippe auf ", Hand::Left), ("wähl ", Hand::Left),
];
/// Words of a place or a look: what is meant shows only on the screen, and the AI sees it.
const ONLY_SEEN: &[&str] = &[
    "oben", "unten", "links", "rechts", "hier", "da", "dort", "daneben", "darunter", "darüber", "drüber", "drunter", "erste", "ersten", "erstes", "zweite", "zweiten", "dritte", "dritten", "letzte", "letzten", "letztes", "das", "es", "ihn", "sie", "irgendwo", "mitte", "rote", "roten", "blaue", "blauen", "grüne", "grünen", "gelbe", "gelben",
    "geht", "klappt", "geklappt", "funktioniert", "sagt", "ganze", "passiert", "nichts", "dreimal", "einfach", "überall", "wieder", "bild", "video", "drauf", "darauf", "stelle", "neben", "unter", "über", "große", "großen", "kleine", "kleinen", "und", "dann", "was", "wo", "der", "die", "den", "dem", "mit", "von", "irgendwas", "etwas", "dieses", "diesen", "diese",
];
const PARTS: &[&str] = &["button", "knopf", "schaltfläche", "link", "reiter", "tab", "feld", "textfeld", "menü", "menüpunkt", "symbol", "icon", "eintrag", "option", "punkt", "ordner", "datei", "wort", "farbe"];

/// What a thing is, and never part of what is written on it: "den Knopf Weiter". The others can be:
/// "Link kopieren", "Neuer Ordner".
const ONLY_KINDS: &[&str] = &["button", "knopf", "schaltfläche", "reiter", "menüpunkt", "symbol", "icon", "eintrag", "wort", "farbe"];

/// "Ordner Bilder", "YouTube Tab", "Chat mit Mama", "Kanal Allgemein": the name without what it is,
/// where nothing is called all that.
pub fn without_kind(name: &str) -> Option<&str> {
    let first = name.split_once(' ').filter(|(kind, _)| PARTS.contains(kind) || matches!(*kind, "chat" | "kanal" | "server" | "gruppe")).map(|(_, rest)| rest);
    let first = first.map(|rest| rest.strip_prefix("mit ").or_else(|| rest.strip_prefix("von ")).unwrap_or(rest));
    first.or_else(|| name.rsplit_once(' ').filter(|(_, kind)| PARTS.contains(kind)).map(|(rest, _)| rest))
}

/// Whether that word of `ONLY_SEEN` may as well be written on a button.
fn on_a_button(words: &[&str], at: usize) -> bool {
    let next = words.get(at + 1).copied();
    match words[at] {
        // "Zustimmen und weiter", "Netzwerk und Internet". But "Weiter und schreib Hallo".
        "und" => at > 0 && matches!(words.len() - at, 2 | 3) && next.is_some_and(|word| !begins_command(word) && !matches!(word, "und" | "dann" | "danach" | "auf" | "fertig" | "abbrechen" | "okay" | "ok" | "schreib" | "tippe" | "tipp" | "gib" | "sag" | "lies" | "warte" | "nimm" | "tu" | "lass" | "ich")),
        // "Den Chat mit Mama".
        "mit" | "von" if words[..at] == ["chat"] => next.is_some(),
        // "Öffnen mit". But "das Video mit der Katze", and "Weiter mit Google" logs in.
        "mit" => at > 0 && words[at - 1] == "öffnen",
        // "Über uns", "Von vorne".
        "über" | "von" => at == 0 && next.is_some(),
        // "Bild einfügen", "Video hochladen". Otherwise it is the one that is on the screen.
        "bild" | "video" => at == 0 && words.len() == 2 && next.is_some_and(|word| word.len() > 4 && word.ends_with("en")),
        _ => false,
    }
}

/// "Klick auf Anmelden", "Doppelklick auf Bilder", "Drück auf den Knopf Weiter", "Klick".
fn click(said: &str) -> Option<Command> {
    // "Drück Tab, Tab, Enter": several keys, and no button "Enter".
    if said.starts_with("drück ") && said.split(' ').filter(|w| matches!(*w, "enter" | "tab" | "escape" | "leertaste" | "strg" | "backspace")).count() > 1 {
        return None;
    }
    let here = match said {
        "klick" | "klicken" | "klick hier" | "hier klicken" | "linksklick" | "klick da" | "draufklicken" | "klick drauf" | "klick da drauf" | "klick hier drauf" | "hier drauf klicken" | "da drauf klicken" | "klick darauf" | "klick einmal" | "drück drauf" | "drück da drauf" => Some(Hand::Left),
        "doppelklick" | "doppelklicken" | "doppelt klicken" | "klick doppelt" | "klick zweimal" | "zweimal klicken" | "doppelklick hier" | "doppelklick da" | "doppelklick drauf" | "doppelklick hier drauf" | "doppelklick da drauf" | "mach einen doppelklick" => Some(Hand::Double),
        "rechtsklick" | "rechtsklick hier" | "rechtsklick da" | "rechtsklick drauf" | "rechtsklick hier drauf" | "rechtsklick da drauf" | "rechte maustaste" | "rechts klicken" | "mach einen rechtsklick" => Some(Hand::Right),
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
    // "Drück Entf", "Drück Windows R": keys NOVA has to look at first, and no button's name.
    if said.starts_with("drück") && rest.split(' ').any(|w| matches!(w, "strg" | "steuerung" | "alt" | "shift" | "umschalt" | "windows" | "windowstaste" | "taste" | "entf" | "mich" | "daumen" | "zum")) {
        return None;
    }
    // "Jetzt klickt ihr auf Speichern": somebody in a video tells others.
    if rest.split(' ').next().is_some_and(|w| matches!(w, "ihr" | "wir" | "ich" | "man" | "sie" | "er" | "fester")) {
        return None;
    }
    // The menu is called "Datei" and the command in it "Speichern unter".
    if matches!(rest, "datei" | "menü" | "das menü" | "speichern unter" | "optionen") {
        return Some(Command::Click { name: rest.trim_start_matches("das ").to_string(), how });
    }
    let mut words: Vec<&str> = rest.split(' ').collect();
    // "Den Link Impressum" is a link. "Link kopieren" can be all of the name.
    let mut told = false;
    while words.len() > 1 && (ARTICLES.contains(&words[0]) || ONLY_KINDS.contains(&words[0]) || (told && PARTS.contains(&words[0])) || matches!(words[0], "auf" | "namens" | "mit" | "nummer")) {
        told |= ARTICLES.contains(&words[0]);
        words.remove(0);
    }
    if words.len() > 1 && words.last().is_some_and(|w| ONLY_KINDS.contains(w) || (told && PARTS.contains(w))) {
        words.pop();
    }
    // "Klick auf die Drei": what is written there is the digit.
    let name = match words.as_slice() {
        [one] if count::number(one).is_some() && !matches!(*one, "ein" | "eine" | "einen") => count::number(one)?.to_string(),
        words => words.join(" "),
    };
    // "Drück ab!", "Drück zu!": no button is called that, but "Weiter zu PayPal" has the word in it.
    let clear = !matches!(name.as_str(), "" | "auf" | "an" | "in" | "weg") && (said.contains(" auf ") || !matches!(name.as_str(), "ab" | "zu" | "aus" | "rein" | "raus" | "durch" | "um" | "nach" | "du" | "mich" | "dich")) && words.len() <= 5 && !words.iter().enumerate().any(|(at, w)| ONLY_SEEN.contains(w) && !on_a_button(&words, at)) && !(words.len() == 1 && PARTS.contains(&words[0]) && !words[0].ends_with("feld"));
    clear.then_some(Command::Click { name, how })
}

/// Only the beginning of a command: nothing in it to do yet.
const BARE: &[&str] = &[
    "öffne", "öffne mir", "starte", "start", "such", "suche", "such nach", "suche nach", "such mir", "such im", "mach", "schreib", "schreibe", "tippe", "tipp", "tipp auf", "klick auf", "drück", "drück auf", "wähl", "schließ", "schließe", "spiel", "spiele", "spiel mir", "zeig mir", "zeig", "wechsel zu", "wechsel", "geh auf", "geh zu", "geh", "stell", "stell einen timer",
    "stell einen timer auf", "stell den timer auf", "timer auf", "timer für", "lautstärke auf", "lautstärke", "stell die lautstärke auf", "mach die lautstärke auf", "ich will", "ich möchte", "kannst du", "könntest du", "kannst du mir", "doppelklick auf", "rechtsklick auf", "minimier", "hol", "bring", "schreib hier", "zeichne", "zeichne mir", "lies",
];

/// "Such auf YouTube …", "Mach die Musik …", "Öffne die …": a verb and what it is about, but not
/// yet what to do with it.
fn lacks_the_rest(said: &str) -> bool {
    // "Öffne YouTube und such …"
    if let Some((_, verb)) = said.rsplit_once(" und ").filter(|(_, verb)| !verb.contains(' ')) {
        return begins_command(verb) && !matches!(verb, "minimier" | "maximier" | "pausier" | "stopp" | "stoppe" | "halt" | "scroll" | "klick" | "kopier" | "speicher" | "aktualisier");
    }
    let words: Vec<&str> = said.split(' ').collect();
    match words.as_slice() {
        ["schieb" | "verschieb" | "pack" | "leg" | "zieh" | "dreh" | "setz" | "lad" | "gib"] => true,
        ["schieb" | "verschieb" | "pack" | "leg" | "zieh" | "dreh" | "setz" | "stell" | "lad" | "hol" | "bring", "die" | "das" | "den"] => true,
        ["schieb" | "verschieb" | "pack" | "leg" | "zieh", .., "fenster"] | ["lad", "die", "seite"] => true,
        ["geh", "in"] | ["wechsel", "auf" | "in"] | ["helligkeit" | "lautstärke", "auf"] | ["ich", "will" | "möchte" | "würde", "gern" | "gerne" | "mal"] => true,
        ["mach", "einen" | "ein" | "eine", "neuen" | "neues" | "neue"] | ["mach" | "stell" | "starte", "einen" | "den", "timer"] | ["mach" | "stell" | "starte", "einen" | "den", "timer", "auf" | "für"] => true,
        ["such", "auf" | "bei" | "in" | "im"] => true,
        ["öffne" | "starte" | "schließ" | "klick" | "drück" | "such" | "zeig" | "spiel" | "mach" | "wechsel" | "minimier" | "maximier", .., "die" | "der"] => true,
        ["mach" | "stell" | "schalt" | "dreh", "die" | "den" | "das", "musik" | "ton" | "sound" | "lautstärke" | "helligkeit" | "bildschirm" | "fenster" | "tab" | "video" | "lied"] => true,
        ["öffne" | "starte", "die" | "das", "website" | "webseite" | "seite" | "app" | "programm" | "spiel"] => true,
        ["mach", name] => is_program(name),
        // A page to search, and not yet what for. Without the rest it is opened after the pause.
        [verb, ..] => SEARCH_VERBS.contains(verb) && matches!(search(said), Some((Some(_), None))),
        [] => false,
    }
}

/// Half a sentence: whoever says "Such auf YouTube nach …" and takes a breath goes on.
pub fn unfinished(text: &str) -> bool {
    /// These go on their way as they are when nothing follows, without a question.
    const HALF: &[&str] = &["neuer", "nächster", "nächstes", "nächste", "vorheriger", "vorheriges", "timer", "einen timer", "zeig mir bilder"];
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
    if said.is_empty() || is_halt(text) || is_stop(&said) || dictate::is_whole(text) {
        return false;
    }
    // "Schreib hier rein": and what?
    if dictate::waits(text) {
        return true;
    }
    // "Schreib mit" begins a dictation, and what is said next belongs into it. "Gib Berlin ein",
    // "Blend die Nummern ein": the verb's other half.
    let whole = last == "ein" && !matches!(said.as_str(), "gib ein" | "tipp ein" | "tippe ein") && ["gib", "füg", "schalt", "blend", "nummern", "zahlen", "tipp"].iter().any(|verb| said.starts_with(verb) || said.contains(&format!(" und {verb}")));
    if dictate::begins(&said) || whole {
        return false;
    }
    if lacks_the_rest(&said) {
        return true;
    }
    // "Minimier" is whole for the window in front; so is "Spiel" for nothing at all. And "Schreib
    // danke" says what to write.
    if BARE.contains(&said.as_str()) || HALF.contains(&said.as_str()) {
        return fixed(&said).is_none() && dictate::typed(text).is_none();
    }
    // A question ends in "von"? ("Was hältst du davon" doesn't.) Short ones only: a sentence
    // from a video that breaks off is nothing to wait for.
    // "Klick auf Öffnen mit" is Explorer's.
    GO_ON.contains(&last) && !said.ends_with(" öffnen mit") && fixed(&said).is_none() && said.split(' ').count() <= 14
}

/// A name on a button that sends, deletes, buys or runs something: never clicked just so.
pub fn careful(name: &str) -> bool {
    to_be_careful(name, &[])
}

/// The same for an app that is to be started: "Postman" is fine, a terminal or an installer never.
pub fn careful_to_start(title: &str) -> bool {
    to_be_careful(title, ONLY_NAMES)
}

fn to_be_careful(name: &str, but: &[&str]) -> bool {
    let name = normalize(name);
    // "DiscordSetup.exe" is one word.
    let anywhere = ["neu starten", "in den papierkorb", "to trash", "to recycle bin", "setup", "install"].iter().any(|words| name.contains(words));
    anywhere || name.split(' ').any(|w| CAREFUL.iter().any(|c| w.starts_with(c)) && !but.iter().any(|fine| w.starts_with(fine)))
}

/// After the beginning of a sentence ("Such nach …") something whole of its own: "Öffne YouTube"
/// isn't what to search for, the user thought better of it.
pub fn starts_anew(start: &str, text: &str) -> bool {
    const VERBS: &[&str] = &["öffne", "starte", "such", "suche", "google", "schließ", "klick", "doppelklick", "rechtsklick", "scroll", "spiel", "spiele", "minimier", "maximier", "wechsel", "timer", "lauter", "leiser", "pause", "live"];
    let said = normalize(text);
    let first = said.split(' ').next().unwrap_or_default();
    // What is written down can begin with any word.
    let writes = dictate::waits(start) || ["schreib", "tipp"].iter().any(|w| normalize(start).starts_with(w));
    // "Öffne YouTube und …" – "such nach Katzen": that is how it goes on, and both are wanted.
    if without_dangling(start).len() < start.trim().trim_end_matches(['.', ',', '!', '?', '…', ' ']).len() && parse_all(without_dangling(start)).iter().any(|p| matches!(p, Parsed::Fast(_))) {
        return false;
    }
    // "Mach … lauter": the verb is still missing there.
    let whole = !matches!(first, "lauter" | "leiser" | "pause" | "timer") || !matches!(normalize(start).as_str(), "mach" | "stell" | "stell einen" | "schalt");
    !writes && whole && VERBS.contains(&first) && parse_all(text).iter().all(|p| matches!(p, Parsed::Fast(_)))
}

/// The rest of a sentence, put behind its beginning.
pub fn joined(start: &str, rest: &str) -> String {
    let start = start.trim().trim_end_matches(['.', ',', '!', '?', '…', ':']);
    // "Schreib hier rein" – "Ein Bier bitte": those are the words themselves.
    format!("{start}{} {}", if dictate::words_follow(start) { ":" } else { "" }, rest.trim())
}

/// What to ask when nothing came after such a beginning; none: it goes on its way as it is.
pub fn asks_back(text: &str) -> Option<&'static str> {
    let said = normalize(text);
    let first = said.split(' ').next()?;
    if dictate::waits(text) {
        return Some("Was soll ich schreiben?");
    }
    let few = said.split(' ').count() <= 5;
    if !few {
        return None;
    }
    Some(match first {
        "starte" | "start" | "mach" if said.contains(" timer") => "Wie lange soll der Timer laufen?",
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
        // "Kannst du …" and then nothing: the AI could only ask as well, and would be busy with it
        // when the rest comes.
        _ if !BARE.contains(&said.as_str()) => return None,
        "zeichne" => "Was soll ich zeichnen?",
        "zeig" => "Was soll ich zeigen?",
        _ => "Was soll ich machen?",
    })
}

/// A sentence without the "und" it broke off with.
pub fn without_dangling(text: &str) -> &str {
    let trimmed = text.trim().trim_end_matches(['.', ',', '!', '?', '…', ' ']);
    let lower = trimmed.to_lowercase();
    // Only where lower case didn't change any length ("ẞ"), so the place is the same.
    [" und mal", " und mal mir", " und male", " und zeichne", " und dann", " und", " oder", " dann"].iter().find(|end| lower.len() == trimmed.len() && lower.ends_with(**end)).map_or(text, |end| &trimmed[..trimmed.len() - end.len()])
}

/// Counts even if it sounded like the PC itself: "Stopp", and what one calls out into a video that
/// drowns it ("Leiser", "Pause"). A video says that of all things next to never, and it does no harm.
/// `writes`: in a dictation those are words like any other.
pub fn said_to_a_video(text: &str, writes: bool) -> bool {
    let to_the_sound = || matches!(beside_work(text), Some(Command::Media("volume_up" | "volume_down" | "mute" | "unmute" | "pause") | Command::Volume(Level::By(_))));
    is_halt(text) || says_stop(text) || !writes && to_the_sound()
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

const SEARCH_VERBS: &[&str] = &["such mal", "suche mal", "such", "suche", "sucht", "google mal", "google", "googel", "finde", "find", "search for", "search"];
/// "Such Bilder von Katzen": pictures and videos have places of their own.
const KINDS: &[(&str, &str)] = &[
    ("bilder von ", "google bilder"), ("bildern von ", "google bilder"), ("fotos von ", "google bilder"), ("ein bild von ", "google bilder"), ("einem bild von ", "google bilder"), ("ein foto von ", "google bilder"), ("einem foto von ", "google bilder"),
    ("videos von ", "youtube"), ("videos über ", "youtube"), ("videos zu ", "youtube"), ("ein video von ", "youtube"), ("einem video von ", "youtube"), ("ein video über ", "youtube"), ("einem video über ", "youtube"), ("ein video zu ", "youtube"), ("ein youtube video von ", "youtube"), ("ein youtube video über ", "youtube"),
];
const ARTICLES: &[&str] = &["einem", "einen", "einer", "eine", "ein", "dem", "den", "der", "die", "das", "des"];

/// What is searched for is on this PC, or only the user knows it: "meine Rechnung", "das Bild von
/// gestern", "die Datei Haus.pdf". And "Finde ich gut" searches for nothing.
fn not_on_the_web(query: &str) -> bool {
    let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
    let bare: Vec<&str> = words.iter().skip_while(|w| ARTICLES.contains(w)).copied().collect();
    let Some(first) = bare.first() else { return false };
    let mine = ["mein", "dein", "unser"].iter().any(|w| first.strip_prefix(w).is_some_and(|end| matches!(end, "" | "e" | "en" | "em" | "er" | "es")));
    let said = matches!(*first, "ich" | "du" | "er" | "wir" | "ihr" | "dir" | "dich" | "mich" | "mir" | "uns" | "euch" | "such" | "aus" | "raus" | "heraus" | "weiter" | "danach" | "das" | "es" | "noch" | "nochmal") || matches!(bare.as_slice(), ["was" | "etwas", "anderes" | "anderem"] | ["was" | "hier" | "da" | "dort"]);
    let file = matches!(*first, "datei" | "dateien" | "ordner" | "dokument" | "dokumente") || [".pdf", ".docx", ".doc", ".txt", ".png", ".jpg", ".xlsx", ".pptx", ".zip", ".mp4", ".mp3"].iter().any(|end| bare.iter().any(|w| w.len() > end.len() && w.ends_with(end)));
    let taken = matches!(*first, "bild" | "bilder" | "bildern" | "foto" | "fotos" | "video" | "videos" | "screenshot" | "screenshots" | "pdf" | "gestern" | "heute" | "vorgestern" | "letzter" | "letztem" | "letzten") && words.last().is_some_and(|w| matches!(*w, "gestern" | "heute" | "vorgestern" | "woche" | "monat" | "jahr" | "urlaub"));
    // "Such mir einen Film aus" is about choosing one.
    mine || said || file || taken || (words.len() > 1 && words.last() == Some(&"aus")) || matches!(words[0], "mit" | "per")
}

/// "nach katzen und klick auf das erste": what follows the "und" is something else to do.
fn goes_on_with_more(query: &str) -> bool {
    const THEN: &[&str] = &["klick", "klicke", "öffne", "spiel", "spiele", "mach", "mache", "scroll", "scrolle", "geh", "gehe", "zeig", "zeige", "schreib", "schreibe", "lies", "speicher", "speichere", "sortier", "sortiere", "kopier", "kopiere", "drück", "drücke", "wähl", "wähle", "nimm", "sag", "lad", "lade", "starte", "stell", "leg", "füg", "füge", "fass", "filter", "filtere", "such", "suche", "schließ", "schließe", "schau", "guck", "erklär", "vergleich", "vergleiche", "übersetz", "buch", "buche", "ruf", "druck", "drucke", "merk", "notier", "trag", "setz", "lass"];
    // "Lofi und auf Google nach Wetter": two searches.
    let elsewhere = [" und auf ", " und bei "].iter().any(|and| query.split_once(and).is_some_and(|(_, rest)| rest.contains(" nach ")));
    elsewhere || query.contains(" und dann ") || query.split(" und ").skip(1).any(|rest| rest.split(' ').next().is_some_and(|w| THEN.contains(&w)))
}

/// What goes into the search field of the page in front while it is still being said. Not "auf
/// YouT…" and "in Dis…": where to search, and that is no search on this page.
pub fn to_type_along(said: &str) -> Option<String> {
    let (None, Some(query)) = search(said)? else { return None };
    (!matches!(query.split(' ').next(), Some("auf" | "bei" | "in" | "im" | "nach" | "mir" | "mal"))).then_some(query)
}

/// "such nach X", "such auf YouTube nach X", "such X auf Pinterest", "google X":
/// the site if one is named, and the words (none yet: still being said).
pub fn search(said: &str) -> Option<(Option<Site>, Option<String>)> {
    // "Schau mal auf YouTube nach Katzen", "YouTube such Katzen": as clear where the site is known.
    let on_a_site = |rest: &str| ["auf ", "bei ", "in "].iter().find_map(|prep| rest.strip_prefix(prep)).is_some_and(|rest| leading_site(rest).is_some_and(|(_, rest)| rest.starts_with("nach ")));
    if let Some(rest) = ["schau ", "guck ", "kuck "].iter().find_map(|verb| said.strip_prefix(verb)) {
        return if on_a_site(rest) { search(&format!("such {rest}")) } else { None };
    }
    if let Some((found, rest)) = leading_site(said).filter(|(_, rest)| ["such ", "suche "].iter().any(|verb| rest.starts_with(verb))) {
        let (_, query) = search(rest)?;
        return Some((Some(found), query));
    }
    // "Zeig mir Bilder von Hunden", "Zeig mir Katzenvideos auf YouTube"; "Zeig mir das Video auf
    // YouTube" is one that was talked about.
    let on_a_page = |rest: &str| rest.strip_prefix("auf ").and_then(leading_site).is_some_and(|(_, words)| !words.is_empty()) || rest.rsplit_once(" auf ").is_some_and(|(words, name)| (place_to_search(name).is_some() || name == "der karte") && !words.split(' ').any(|w| matches!(w, "das" | "den" | "die" | "der" | "alle")));
    let shown = ["zeig mir ", "zeig "].iter().find_map(|verb| said.strip_prefix(verb)).filter(|rest| KINDS.iter().any(|(kind, _)| rest.starts_with(kind)) || on_a_page(rest));
    let (verb, rest) = match shown {
        Some(rest) => ("zeig", rest),
        None => {
            let verb = SEARCH_VERBS.iter().find(|v| said == **v || said.strip_prefix(**v).is_some_and(|rest| rest.starts_with(' ')))?;
            (*verb, said[verb.len()..].trim())
        }
    };
    // "Suche beenden", "Suche öffnen": the search is the thing there.
    if verb == "such" && matches!(rest, "starten" | "öffnen" | "beenden" | "abbrechen" | "schließen" | "leeren" | "löschen" | "zurück" | "weg" | "zu" | "auf") {
        return None;
    }
    let googles = verb.starts_with("goog");
    // "Google öffnen", "Google Drive aufmachen", "Google Chrome nach links": the page or the program itself.
    const DONE_WITH: &[&str] = &[" öffnen", " starten", " aufmachen", " aufrufen", " auf", " schließen", " zumachen", " beenden", " zu", " minimieren", " maximieren", " nach vorne", " nach links", " nach rechts"];
    if let Some(name) = DONE_WITH.iter().find_map(|done| said.strip_suffix(done)).filter(|_| verb == "google") {
        let product = name.strip_prefix("google ").is_some_and(|what| matches!(what, "drive" | "docs" | "sheets" | "tabellen" | "slides" | "übersetzer" | "translate" | "kalender" | "fotos" | "mail" | "meet" | "play" | "play store" | "earth" | "lens" | "classroom" | "konto"));
        if product || is_program(name) || name == "google" {
            return None;
        }
    }
    // "Google Chrome im Vollbild", "Google Chrome Erweiterungen": more often the browser than a search.
    if said.starts_with("google chrome") || (googles && ["öffnen und ", "starten und ", "aufmachen und "].iter().any(|then| rest.contains(then))) {
        return None;
    }
    // "Google Maps Berlin", "Google Bilder Katzen."
    if let Some((found, query)) = leading_site(said).filter(|(found, _)| googles && found.name != "Google") {
        let query = ["nach ", "von "].iter().find_map(|w| query.strip_prefix(w)).unwrap_or(query);
        return Some((Some(found), Some(corrected(query)).filter(|query| !query.is_empty())));
    }
    // "Google ist langsam" is about Google; "Google, was ist ein Quasar" isn't.
    // "Google das mal": what was talked about just now, and only the AI knows that.
    // "Google ich nachher", "Google doch mal": said to somebody, and nothing to look for.
    const NO_QUERY: &[&str] = &["ich", "du", "das", "es", "doch", "mal", "halt", "eben", "einfach", "schnell", "gleich", "nachher", "später", "selber", "selbst"];
    if !rest.is_empty() && rest.split(' ').all(|w| NO_QUERY.contains(&w)) {
        return None;
    }
    if googles && (matches!(rest, "nicht" | "das nicht" | "es nicht" | "das" | "es" | "das hier" | "einfach" | "danach" | "das einfach") || rest.split(' ').next().is_some_and(|w| matches!(w, "ist" | "war" | "hat" | "sagt" | "meint" | "findet" | "weiß" | "nervt" | "spinnt" | "auf" | "zu" | "macht"))) {
        return None;
    }
    let mut rest = rest.to_string();
    if !googles {
        // "Such mir ein Rezept raus."
        while let Some(after) = ["mir ", "uns ", "hier ", "da ", "dort ", "darauf ", "mal ", "nochmal ", "noch mal ", "noch einmal ", "lieber ", "stattdessen ", "auch ", "noch ", "dann ", "erstmal "].iter().find_map(|start| rest.strip_prefix(start)).filter(|_| rest != "da vinci").or_else(|| rest.strip_prefix("wieder ").filter(|after| ["auf ", "bei ", "in ", "nach "].iter().any(|next| after.starts_with(next)))) {
            rest = after.to_string();
        }
        for end in [" raus", " heraus"] {
            rest = rest.strip_suffix(end).unwrap_or(&rest).to_string();
        }
        // "Such auf dieser Seite nach dem Preis", "Such auf meinem PC …": in what is on the screen or on the PC.
        const HERE: &[&str] = &[
            "auf dieser", "auf der seite", "auf der festplatte", "auf mein", "auf dem pc", "auf dem computer", "auf dem rechner", "auf dem laptop", "auf dem desktop", "in dies", "in dem ", "in mein", "in den einstellungen", "in den downloads", "in den dokumenten", "in downloads", "im text", "im ordner", "im explorer", "im dokument",
        ];
        // "Such den Preis auf der Seite", "Finde die Rechnung auf meinem PC."
        const HERE_LAST: &[&str] = &["seite", "festplatte", "pc", "computer", "rechner", "laptop", "downloads", "dokumenten", "dateien", "text", "dokument", "explorer"];
        let last: Vec<&str> = rest.rsplit(' ').take(3).collect();
        let at_the_end = matches!(last.as_slice(), [place, "der" | "dieser" | "dem" | "diesem" | "den" | "meinem" | "meinen" | "meiner", "auf" | "in"] if HERE_LAST.contains(place)) || matches!(last.as_slice(), ["text" | "dokument" | "explorer", "im", ..]);
        if at_the_end || HERE.iter().any(|here| rest.starts_with(here)) {
            return None;
        }
        // "Such mit Google nach Katzen."
        if let Some(with) = ["mit ", "per ", "über "].iter().find_map(|with| rest.strip_prefix(with)).filter(|after| leading_site(after).is_some_and(|(_, after)| after.starts_with("nach "))) {
            rest = format!("auf {with}");
        }
        // "Such YouTube nach Katzen": the "auf" is easily lost.
        if leading_site(&rest).is_some_and(|(_, after)| after.starts_with("nach ")) {
            rest = format!("auf {rest}");
        }
    }
    let mut site_named = None;
    // "Such im Internet nach …", "… online nach …": not in the page that is open.
    for web in ["im internet", "im netz", "im web", "online", "auf der karte"] {
        let found = rest.strip_prefix(web).filter(|after| after.is_empty() || after.starts_with(' ')).map(str::to_string).or_else(|| rest.strip_suffix(web).filter(|before| before.ends_with(' ')).map(str::to_string));
        if let Some(without) = found {
            rest = without.trim().to_string();
            site_named = site(if web == "auf der karte" { "maps" } else { "google" });
        }
    }
    if let Some((kind, place)) = KINDS.iter().find(|(kind, _)| rest.strip_prefix("nach ").unwrap_or(&rest).starts_with(kind)) {
        let of = rest.strip_prefix("nach ").unwrap_or(&rest)[kind.len()..].to_string();
        // "Bilder von gestern", "Bilder von meinem Urlaub" are the user's own.
        if not_on_the_web(&of) || matches!(of.split(' ').next(), Some("gestern" | "heute" | "vorgestern" | "letzter" | "letztem" | "letzten")) {
            return None;
        }
        rest = of;
        site_named = site(place);
    }
    // "auf YouTube nach …", "bei Amazon Kopfhörer", "in Wikipedia nach …". Without the words yet:
    // "Such auf YouTube nach …".
    for prep in ["auf ", "bei ", "in ", "im "] {
        let Some(after) = rest.strip_prefix(prep) else { continue };
        if let Some((found, query)) = leading_site(after) {
            // "Auf eBay Kleinanzeigen nach …": another site than eBay.
            if query.starts_with("kleinanzeigen") {
                return None;
            }
            site_named = Some(found);
            rest = query.to_string();
        } else if after.contains(" nach ") || is_program(after) || after.split(' ').next().is_some_and(is_program) {
            // "Such auf Spotify nach Drake", "Such auf Spotify Drake": in a program NOVA has no search page for.
            return None;
        }
        break;
    }
    // "Such auf YouTube mal nach Lofi", "… nochmal nach Lofi."
    while let Some((small, after)) = rest.split_once(' ') {
        let little = small == "mal" || (matches!(small, "nochmal" | "jetzt" | "einfach" | "schnell" | "kurz" | "doch" | "auch" | "eben" | "dann" | "wieder") && ["nach ", "mal "].iter().any(|next| after.starts_with(next)));
        if !little {
            break;
        }
        rest = after.to_string();
    }
    // "Such auf YouTube noch Lofi": that was "nach".
    if site_named.is_some() {
        rest = rest.strip_prefix("noch ").map(|after| format!("nach {after}")).unwrap_or(rest);
    }
    let after_nach = rest.starts_with("nach ");
    if matches!(rest.as_str(), "auf" | "bei" | "in" | "im" | "mit") {
        return None;
    }
    let mut query = rest.strip_prefix("nach ").map(str::to_string).unwrap_or(rest);
    if query == "nach" {
        query.clear();
    }
    query = without_small_words(&query);
    // "… auf Pinterest" at the end, also of "Bilder von Katzen auf Pinterest".
    if site_named.is_none() || query.contains(" auf ") {
        for prep in [" auf ", " bei ", " in ", " im ", " on "] {
            if let Some((q, name)) = query.rsplit_once(prep) {
                if let Some(found) = place_to_search(name) {
                    site_named = Some(found);
                    query = q.to_string();
                    break;
                }
                if matches!(name, "spotify" | "discord" | "steam" | "explorer" | "outlook" | "whatsapp" | "teams") {
                    return None;
                }
            }
        }
    }
    query = without_small_words(&query);
    // "Such das auf YouTube", "Such ihn auf Instagram": what was talked about, and only the AI
    // knows that. "Such mir was Schönes" isn't looked for as it is said either.
    let talked_about = !after_nach && matches!(query.as_str(), "das" | "es" | "ihn" | "sie" | "den" | "die" | "das hier" | "den hier" | "die hier" | "oben" | "unten" | "drüben" | "drin");
    if talked_about || query.strip_prefix("was ").is_some_and(|what| !what.contains(' ') && what.ends_with("es")) {
        return None;
    }
    let finds = verb.starts_with("find") && ["den ", "die ", "das ", "alle "].iter().any(|the| query.starts_with(the));
    if !googles && (finds || not_on_the_web(&query)) || goes_on_with_more(&query) || matches!(query.as_str(), "neu" | "mehr" | "etwas" | "irgendwas" | "irgendetwas") {
        return None;
    }
    // "Such den Fehler", "Such das Bild": on the screen, or anywhere but in the web.
    let what = ["den ", "dem ", "die ", "der ", "das "].iter().find_map(|the| query.strip_prefix(the));
    if what.is_some_and(|what| THINGS.contains(&what) || matches!(what, "fernbedienung" | "schlüssel" | "handy") || what.split(' ').next().is_some_and(|w| matches!(w, "fehler" | "knopf" | "button" | "wort" | "wörtern" | "begriff" | "stelle" | "zeile" | "absatz"))) {
        return None;
    }
    // "Such die Katze", "Such den Ball": said to somebody in the room. The web is asked with "nach".
    if !googles && !after_nach && site_named.is_none() && what.is_some_and(|what| !what.contains(' ')) {
        return None;
    }
    let mut words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
    // "nach einem …": the article alone is not yet something to search for.
    while words.first().is_some_and(|w| ARTICLES.contains(w)) {
        words.remove(0);
    }
    let query = corrected(&words.join(" "));
    // "Google Pizza" is a wish for Google, whatever page or app is in front: with YouTube open it
    // went into YouTube's search. "Google" alone opens it; "Such" alone is still being said.
    let site_named = site_named.or_else(|| googles.then(|| site("google")).flatten());
    Some((site_named, Some(query).filter(|query| !query.is_empty())))
}

/// "youtube nach katzen" → YouTube and "nach katzen": the longest name, so that "google maps" isn't Google.
fn leading_site(text: &str) -> Option<(Site, &str)> {
    (1..=3).rev().find_map(|count| {
        let end = text.match_indices(' ').nth(count - 1).map(|(at, _)| at).or((text.split(' ').count() == count).then_some(text.len()))?;
        Some((place_to_search(&text[..end])?, text[end..].trim_start()))
    })
}

/// "Such Lofi nochmal auf YouTube", "Such nach Katzen doch mal", "Gib bei Google mal Katzen ein."
fn without_small_words(query: &str) -> String {
    let mut query = query.strip_prefix("mal ").unwrap_or(query);
    while let Some(before) = [" mal", " mal kurz", " mal schnell", " nochmal", " doch"].iter().find_map(|end| query.strip_suffix(end)) {
        query = before;
    }
    query.to_string()
}

/// "Gib bei Google Katzen ein", "Schreib Katzen in die Suche": the site if one is named, and the words.
fn entered(said: &str) -> Option<(Option<Site>, String)> {
    let words = ["gib ", "tippe ", "tipp ", "schreib ", "schreibe "].iter().find_map(|verb| said.strip_prefix(verb))?;
    let rest = words.strip_suffix(" ein").unwrap_or(words);
    for place in ["in die suche ", "in die suchleiste ", "ins suchfeld ", "in das suchfeld ", "in der suche ", "in der suchleiste "] {
        if let Some(query) = rest.strip_prefix(place).or_else(|| rest.strip_suffix(place.trim_end()).filter(|query| query.ends_with(' '))) {
            return Some((None, query.trim().to_string())).filter(|(_, query)| !query.is_empty());
        }
    }
    // "Schreib auf Google …" can be a message or a review.
    if rest == words || said.starts_with("schreib") {
        return None;
    }
    let (found, query) = ["bei ", "auf ", "in "].iter().find_map(|prep| {
        rest.strip_prefix(prep).and_then(leading_site).or_else(|| rest.rsplit_once(&format!(" {prep}")).and_then(|(query, name)| Some((site(name)?, query))))
    })?;
    (found.search.is_some() && !query.is_empty()).then(|| (Some(found), query.to_string()))
}

/// Games by name: "Spiel Minecraft" is no song. Whatever isn't in this list may be one.
const GAMES: &[&str] = &[
    "minecraft", "fortnite", "roblox", "valorant", "rocket league", "league of legends", "lol", "counter strike", "counter strike 2", "cs", "cs2", "cs 2", "gta", "gta 5", "gta v", "grand theft auto", "fifa", "ea fc", "among us", "overwatch", "overwatch 2", "apex", "apex legends", "call of duty", "warzone", "die sims", "sims", "sims 4", "die sims 4",
    "geometry dash", "terraria", "stardew valley", "fall guys", "rainbow six", "brawlhalla", "ark", "rust", "dota", "dota 2", "world of warcraft", "wow", "genshin impact", "hogwarts legacy", "satisfactory", "farming simulator", "landwirtschafts simulator", "euro truck simulator", "subnautica", "elden ring", "cyberpunk", "schach", "solitär", "solitaire", "minesweeper",
];

/// "Spiel Minecraft", "Ich will Fortnite spielen".
fn game(said: &str) -> Option<String> {
    let name = said.strip_prefix("spiel ").or_else(|| said.strip_suffix(" spielen"))?;
    let name = corrected(name.strip_prefix("mal ").unwrap_or(name));
    let name = name.strip_prefix("eine runde ").or_else(|| name.strip_prefix("ne runde ")).or_else(|| name.strip_prefix("das spiel ")).unwrap_or(&name);
    GAMES.contains(&name).then(|| name.to_string())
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
    ["seite", "webseite", "website", "homepage", "app", "programm"].iter().find_map(|end| name.strip_suffix(end)?.strip_suffix(' ')).filter(|name| is_program(name) || names::page(name).is_some()).unwrap_or(name)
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
    name = name.strip_suffix(" tab").filter(|name| site(name).is_some()).or_else(|| name.strip_suffix(" fenster").filter(|name| PROGRAMS.contains(name))).unwrap_or(name);
    // "Meine Downloads", "meinen Browser", "mein YouTube", "mein Spotify": NOVA knows which. "Mein
    // Projekt" the AI finds, and "meine Fotos" are pictures rather than the app.
    let own = ["meinen ", "meinem ", "meiner ", "meine ", "mein ", "unsere ", "unseren "].iter().find_map(|w| name.strip_prefix(w));
    if own.is_some() && places::place(name).is_some() {
        return Some(name.to_string());
    }
    if let Some(rest) = own {
        let program = (PROGRAMS.contains(&rest) || names::page(rest).is_some()) && !matches!(rest, "fotos" | "kalender" | "mail");
        return (program || places::place(rest).is_some() || site(page_name(rest)).is_some()).then(|| page_name(rest).to_string());
    }
    Some(page_name(name).to_string())
}

/// "Paint öffnen", "Discord starten": the verb at the end.
fn opened_last(said: &str) -> Option<String> {
    // "Discord auf"; "Pass auf" and "Fenster auf" say something else.
    if let Some(name) = said.strip_suffix(" auf") {
        return (site(name).is_some() || is_program(name)).then(|| name.to_string());
    }
    let name = [" öffnen", " starten", " aufmachen", " aufrufen"].iter().find_map(|verb| said.strip_suffix(verb))?.trim();
    let name = name_said(name)?;
    // "Datei öffnen" is about something in the app in front.
    let vague = matches!(name.as_str(), "datei" | "ordner" | "fenster" | "link" | "bild" | "projekt" | "das" | "es" | "das hier" | "neu");
    (!vague && is_a_name(&name) && (is_name(&name) || places::place(&name).is_some())).then_some(name)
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
            let on = || name.strip_suffix(" an").filter(|name| name_said(name).is_some_and(|n| is_program(&n) || names::page(&n).is_some()));
            name = name.strip_suffix(" auf").or_else(on)?.trim();
        }
        "ruf" | "rufe" => name = name.strip_suffix(" auf")?.trim(),
        "lass" | "lass uns" => return opened_last(name),
        _ => {}
    }
    let name = name.strip_suffix(" auf").unwrap_or(name).trim();
    // Sites open in a new tab anyway.
    let name = name.strip_prefix("einen neuen tab mit ").unwrap_or(name);
    let bare = name_said(name)?;
    if !is_a_name(&bare) {
        return None;
    }
    let known = site(&bare).is_some();
    // What stands on the screen or in the room, and who is somewhere else, is no app.
    let in_the_browser = bare.strip_suffix(" im browser").is_some_and(|name| site(name).is_some() || names::page(name).is_some());
    let found = known || in_the_browser || names::page(&bare).is_some() || places::place(&bare).is_some() || address(&bare).is_some() || is_file(&bare) || (is_program(&bare) && is_name(&bare));
    let goes = ["geh auf", "gehe auf", "geh zu", "gehe zu", "geh in", "gehe in", "geh ins", "gehe ins"].contains(verb);
    if !found && (goes || verb.starts_with("zeig") || !is_name(&bare)) {
        return None;
    }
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

const CLOSE_VERBS: &[&str] = &["schließ", "beende", "close"];

/// "Schließ Paint", "Mach Discord zu", "Beende Spotify", "Paint schließen"; the window in front
/// for "Schließ das Fenster" and "Mach das zu".
fn close(said: &str) -> Option<Command> {
    let name = if said == "mach zu" {
        ""
    } else if let Some(name) = said.strip_prefix("mach ").and_then(|rest| rest.strip_suffix(" zu")) {
        name
    } else if let Some(name) = said.strip_prefix("mach ").and_then(|rest| rest.strip_suffix(" aus")).filter(|name| is_program(name) && site(name).is_none() && !matches!(name.rsplit(' ').next(), Some("rechner" | "computer"))) {
        // "Mach Spotify aus." "Mach den Rechner aus" is the PC.
        name
    } else if let Some(verb) = CLOSE_VERBS.iter().find(|v| said.starts_with(&format!("{v} "))) {
        &said[verb.len()..]
    } else if let Some(name) = [" schließen", " zumachen", " beenden"].iter().find_map(|verb| said.strip_suffix(verb)) {
        name
    } else {
        // "Fenster zu", "Discord zu". "Laden zu" is talk, and would close the window of a download.
        said.strip_suffix(" zu").filter(|name| matches!(*name, "fenster" | "das fenster") || (is_program(name) && !in_front(name)))?
    };
    let name = name.trim();
    let name = ["die app ", "das programm ", "das spiel "].iter().find_map(|kind| name.strip_prefix(kind)).unwrap_or(name);
    // A page is a tab: the browser stays.
    if matches!(name, "die seite" | "seite" | "diese seite" | "die webseite" | "den tab" | "tab" | "den reiter" | "diesen tab" | "diesen reiter") {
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
    // Alone, Luffy is somebody people look for.
    ("luffy musik", "lofi musik"), ("luffy girl", "lofi girl"), ("luffy beats", "lofi beats"), ("luffy hip hop", "lofi hip hop"),
    ("fortnait", "fortnite"), ("fortneit", "fortnite"), ("fort nite", "fortnite"),
    ("robloks", "roblox"), ("roblocks", "roblox"),
    ("pinterist", "pinterest"), ("jutub", "youtube"), ("sputifi", "spotify"),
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
        for said in ["Stopp kurz", "Stopp das", "Warte mal kurz", "Warte einen Moment", "Stopp!", "Nein, stopp.", "Hey NOVA, stopp", "Halt", "Stopp, stopp!", "Hör auf damit", "Brich ab", "Lass gut sein", "Lass es mal gut sein"] {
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
        // With YouTube or Discord in front that is still a wish for Google, not for their search.
        for said in ["Google Wetter Berlin", "Google mal Wetter Berlin", "Kannst du mal Wetter Berlin googeln?"] {
            assert_eq!(fast(said), Command::Search { query: "wetter berlin".into(), site: site("google") }, "{said}");
        }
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
        for (said, typed) in [("such nach por", Some("por")), ("such rote sneaker", Some("rote sneaker")), ("such auf", None), ("such auf you", None), ("such auf youtube nach lo", None), ("such in dis", None), ("such bei", None), ("such", None), ("google mal wet", None)] {
            assert_eq!(to_type_along(said).as_deref(), typed, "{said}");
        }
        // In an app or a file: no words for Google.
        for said in ["Such in Discord nach Max", "Such in der Datei nach Preis", "Such bei Steam in der Bibliothek nach Portal"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn programs_everybody_knows_are_told_from_what_is_ones_own() {
        for name in ["spotify", "discord", "chrome", "firefox", "word", "paint", "whatsapp"] {
            assert_eq!(name_said(&format!("mein {name}")).as_deref(), Some(name));
        }
        for name in ["projekt", "code", "team", "konto", "haus", "studio", "player", "brief", "ordner", "fotos"] {
            assert_eq!(name_said(&format!("mein {name}")), None, "{name}");
        }
    }

    #[test]
    fn the_name_is_found_in_what_is_said_around_it() {
        for (said, name) in [
            ("Öffne die YouTube-Seite", "youtube"), ("Öffne die Webseite von YouTube", "youtube"), ("Geh auf die Seite von Amazon", "amazon"), ("Öffne nochmal YouTube", "youtube"), ("Öffne wieder Discord", "discord"), ("Öffne erstmal Paint", "paint"), ("Öffne auch noch Paint", "paint"), ("Öffne lieber YouTube", "youtube"), ("Öffne für mich Paint", "paint"), ("Öffne Discord gerade", "discord"), ("Öffne YouTube nochmal", "youtube"), ("Öffne Paint noch mal", "paint"), ("Öffne Paint Paint", "paint"), ("Öffne mein Spotify", "spotify"), ("Öffne einen YouTube-Tab", "youtube"), ("Öffne ein Chrome-Fenster", "chrome"), ("Mach mir YouTube auf", "youtube"), ("Ruf YouTube auf", "youtube"), ("Lass uns YouTube öffnen", "youtube"),
            ("Mach mal YouTube an", "youtube"), ("Öffne YouTube in einem neuen Tab", "youtube"), ("Öffne die Spotify App", "spotify"), ("Starte das Spiel Fortnite", "fortnite"), ("Öffne meine Downloads", "downloads"), ("Öffne den Ordner Downloads", "ordner downloads"), ("Zeig mir meine Bilder", "bilder"), ("Zeig mir den Papierkorb", "papierkorb"), ("Starte Red Dead Redemption 2", "red dead redemption 2"),
            ("Öffne die Einstellungen für die Maus", "einstellungen für die maus"), ("Öffne X", "x"), ("Öffne die Webseite heise.de", "heise.de"),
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
            ("Such mir ein Rezept für Pfannkuchen", on("rezept für pfannkuchen", None)), ("Such im Internet nach Kino Köln", on("kino köln", Some("google"))), ("Such online nach Schuhen", on("schuhen", Some("google"))), ("Such Schuhe im Internet", on("schuhe", Some("google"))), ("Such hier nach dem Preis", on("preis", None)),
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
    fn a_command_is_known_as_the_recognizer_hears_it() {
        for (heard, meant) in [
            ("Drückt Enter.", "Drück Enter"), ("Duck Enter.", "Drück Enter"), ("Track escape.", "Drück Escape"), ("Fügt das ein.", "Füg das ein"), ("Macht das Fenster zu.", "Mach das Fenster zu"), ("Macht lauter.", "Mach lauter"), ("Wechselt zu Chrome.", "Wechsel zu Chrome"), ("Kopiert das.", "Kopier das"),
            ("Click.", "Klick"), ("Click auf Weiter.", "Klick auf Weiter"), ("Scoll runter.", "Scroll runter"), ("Unter.", "Runter"), ("Leise.", "Leiser"), ("Dunkle.", "Dunkler"), ("Pausa.", "Pause"), ("Vorige Tab.", "Voriger Tab"), ("Musik on.", "Musik an"), ("Next Song.", "Nächster Song"), ("Zum Rein.", "Zoom rein"), ("Liebe Beenden.", "Live beenden"),
            ("Nach YouTube auf.", "Mach YouTube auf"), ("Startet Spotify.", "Starte Spotify"), ("Of my Instagram.", "Öffne Instagram"), ("Of a pint.", "Öffne Pint"),
            ("Point öffnen.", "Paint öffnen"), ("Öffne Point.", "Öffne Paint"), ("Starke Discord.", "Starte Discord"), ("Kick auf Weiter.", "Klick auf Weiter"), ("Verkleinere das Fenster.", "Mach das Fenster kleiner"), ("Vergrößere das Fenster.", "Mach das Fenster größer"),
        ] {
            assert!(matches!(parse(meant), Parsed::Fast(_)), "{meant}");
            assert_eq!(parse(heard), parse(meant), "{heard}");
        }
        // Talk that begins like that stays talk.
        for said in ["Macht nichts.", "Macht Spaß.", "Macht ihr das Licht aus?", "Drückt mir die Daumen.", "Startet gleich.", "Of course.", "Nach Hause.", "Leise rieselt der Schnee.", "Unter dem Tisch.", "Zeigt sich morgen.", "Kopiert der das?", "Starke Leistung.", "Verkleinere das Haus.", "Kick auf."] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn a_name_is_kept_as_it_is_called() {
        // "C++ Tutorial" was searched for as "c tutorial", and "Notepad++" was Windows' own Notepad.
        assert_eq!(fast("Such auf YouTube nach C++ Tutorial"), Command::Search { query: "c++ tutorial".into(), site: site("youtube") });
        assert_eq!(fast("Öffne Notepad++."), Command::Open("notepad++".into()));
        assert_eq!(normalize("Drück Strg+C"), "drück strg c");
        assert_eq!(normalize("Was ist 2 ++ 3"), "was ist 2 3");
        // Games are called "The …". "The" alone, or in the middle, is something else.
        assert_eq!(fast("Starte The Witcher 3"), Command::Open("the witcher 3".into()));
        assert_eq!(parse("Öffne the"), Parsed::Ai);
        // Luffy himself is looked for too.
        assert_eq!(fast("Such auf YouTube nach Luffy Musik"), fast("Such auf YouTube nach Lofi Musik"));
        assert_eq!(fast("Such auf YouTube nach Luffy"), Command::Search { query: "luffy".into(), site: site("youtube") });
    }

    #[test]
    fn a_name_that_only_begins_like_sending_is_opened() {
        assert_eq!(fast("Öffne Postman"), Command::Open("postman".into()));
        assert_eq!(fast("Postman öffnen"), Command::Open("postman".into()));
        assert_eq!(fast("Minimier Postman"), Command::Window { name: "postman".into(), how: WindowMove::Minimize });
        assert_eq!(fast("Wechsel zu Postman"), Command::SwitchTo("postman".into()));
        assert!(!careful_to_start("Postman öffnen"));
        // Whatever sends, deletes, buys, installs or takes commands stays with the AI, and so does every
        // button, also one of such a name.
        for said in [
            "Klick auf Sendung", "Klick auf Posteingang", "Sendung anklicken", "Doppelklick auf Postman", "Drück auf Sender", "Schließ Postman", "Postfach leeren", "Öffne das Postfach und lösch alles", "Öffne Postman und sende das ab", "Sende die Sendung", "Kauf ein Poster",
            "Öffne Setup", "Starte Gaming Setup", "Starte Postman Setup", "Spiel Setup und installier es", "Spiel Discord Installer", "Wechsel zu Setup", "Öffne Postman Terminal", "Starte PowerShell", "Spiel PowerShell", "Spiel das Video an Max senden",
        ] {
            assert!(parse_all(said).contains(&Parsed::Ai), "{said}: {:?}", parse_all(said));
        }
        for name in ["Postman Setup öffnen", "Windows PowerShell öffnen", "Terminal", "Eingabeaufforderung", "Postbank löschen", "Developer cmd"] {
            assert!(careful_to_start(name), "{name}");
        }
        for name in ["Postman", "Sendung", "Posteingang", "Kaufland"] {
            assert!(careful(name), "a button {name}");
        }
    }

    #[test]
    fn what_is_misheard_is_no_way_around_the_care() {
        for (heard, meant) in [
            ("Kick auf Kaufen", "Klick auf Kaufen"), ("Kick auf Senden", "Klick auf Senden"), ("Kick auf Löschen", "Klick auf Löschen"), ("Kick auf Installieren", "Klick auf Installieren"), ("Click auf Jetzt kaufen", "Klick auf Jetzt kaufen"),
            ("Öffne the PowerShell", "Öffne PowerShell"), ("Öffne the cmd", "Öffne cmd"), ("Öffne the Regedit", "Öffne Regedit"), ("Öffne the Terminal", "Öffne Terminal"), ("Starke PowerShell", "Starte PowerShell"), ("Startet Regedit", "Starte Regedit"), ("Nach PowerShell auf", "Mach PowerShell auf"),
        ] {
            // The name is said a little differently, so not the same command, but never one where there was none.
            assert!(parse(heard) == Parsed::Ai || matches!(parse(meant), Parsed::Fast(_)), "{heard}: {:?}, {meant}: {:?}", parse(heard), parse(meant));
        }
    }

    #[test]
    fn a_game_that_is_not_there_is_not_nova_live() {
        for name in ["half-life", "half life", "second life"] {
            assert!(!perhaps_live(name) && !is_live_start(&format!("Starte {name}")), "{name}");
        }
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
    fn a_drawing_in_a_paint_that_just_opened_needs_no_look() {
        for said in ["Öffne Paint und mal ein Haus", "Öffne Paint. Mal ein Haus mit einem Baum daneben.", "Kannst du Paint öffnen und dort ein Haus zeichnen?", "Mach bitte Paint auf und zeichne was", "Öffne Paint und dann mal mir eine Katze"] {
            assert!(draws_on_a_new_sheet(said), "{said}");
        }
        for said in ["Mal ein Haus", "Mal eine Sonne daneben", "Öffne Paint", "Öffne Paint und klick auf den Pinsel", "Öffne Paint und mach es mal größer", "Öffne Paint und such mal ein Bild", "Öffne Word und schreib einen Brief", "Öffne Discord und schreib Max, er soll mal anrufen"] {
            assert!(!draws_on_a_new_sheet(said), "{said}");
        }
    }

    #[test]
    fn knows_when_the_ai_needs_to_see_the_screen() {
        for said in ["Mal ein Haus", "Zeichne eine Sonne daneben", "Klick auf Anmelden", "Drück mal auf den Knopf", "Öffne Paint und mal mir ein Haus", "Was siehst du?"] {
            assert!(about_the_screen(said), "{said}");
        }
        // It would ask for the picture first, a round of two seconds.
        for said in ["Was steht da?", "Welcher Film ist das?", "Wer ist das?", "Lies mir das mal vor", "Lies den Text vor", "Fass die Seite zusammen", "Übersetz das ins Englische", "Antworte ihm, dass ich später komme", "Schick das ab", "Lösch das", "Speicher das als Rechnung", "Druck das aus", "Mach den Text fett", "Überspring die Werbung"] {
            assert!(about_the_screen(said), "{said}");
        }
        for said in ["Wie wird das Wetter morgen?", "Mach mal lauter", "Stell einen Timer auf fünf Minuten", "Erinner mich mal an Mathe", "Schreib Max auf WhatsApp, dass ich später komme", "Schreib Lena, dass sie kommen soll", "Lies mir die Mail von Max vor", "Übersetz Guten Morgen ins Spanische", "Schick Max das Bild", "Bestell mir eine Pizza", "Wie steht es bei Bayern?", "Ist das wahr", "Lösch die Datei Rechnung.pdf", "Antworte Lena, dass sie kommen soll"] {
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
        for said in ["Mach es größer und schieb es nach links", "Größer und heller", "Zweimal zurück"] {
            let all = all_fast(said);
            assert!(all.len() == 2 && all.iter().all(|command| fits_a_picture(said, command)), "{said}");
        }
        assert!(about_sound("Spiel Lofi auf YouTube") && about_sound("Play Drake") && !about_sound("Mal eine Katze") && !about_sound("Mach das Display heller"));
    }

    #[test]
    fn names_the_recognizer_mishears_are_set_right() {
        assert_eq!(fast("Suche nach Minikraft"), Command::Search { query: "minecraft".into(), site: None });
        assert_eq!(fast("Such im Store nach Minicraft"), Command::Search { query: "minecraft".into(), site: site("store") });
        assert_eq!(corrected("lufi musik"), "lofi musik");
        assert_eq!(corrected("sputifi"), "spotify");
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
        assert_eq!(fast("Mach den Browser aus"), Command::Close("browser".into()));
        assert_eq!(fast("Schließt Paint"), Command::Close("paint".into()));
        assert_eq!(fast("Mach's leiser"), fast("Mach es leiser"));
        assert_eq!(fast("Drück runter"), fast("Drück Pfeil runter"));
        assert_eq!(all_fast("Drück dreimal runter"), all_fast("Drück dreimal Pfeil runter"));
        assert_eq!(fast("Mach mal Enter"), fast("Drück Enter"));
        assert_eq!(fast("Zoome rein"), fast("Zoom rein"));
        assert_eq!(fast("Schalt die Musik ein"), fast("Schalt die Musik an"));
        assert_eq!(all_fast("Öffne Paint, sorry, Word"), [Command::Open("word".into())]);
        assert_eq!(fast("Klick noch einmal auf Weiter"), fast("Klick auf Weiter"));
        assert_eq!(fast("Drück Enter noch einmal"), fast("Drück Enter"));
        for said in ["Kannst du Weiter anklicken?", "Klick da auf Weiter", "Klick auf Weiter drauf"] {
            assert_eq!(fast(said), fast("Klick auf Weiter"), "{said}");
        }
        assert_eq!(fast("Schieb Discord rüber auf den anderen Monitor"), Command::Window { name: "discord".into(), how: WindowMove::OtherScreen });
        assert_eq!(fast("Schieb Discord ganz nach links"), Command::Window { name: "discord".into(), how: WindowMove::LeftHalf });
        assert_eq!(parse("Google Chrome im Vollbild"), Parsed::Ai);
        assert_eq!(fast("Klick nochmal"), Command::Again(None));
        assert_eq!(parse("Drück Tab, Tab, Enter"), Parsed::Ai);
        assert_eq!(all_fast("Minimier Discord und Spotify"), [Command::Window { name: "discord".into(), how: WindowMove::Minimize }, Command::Window { name: "spotify".into(), how: WindowMove::Minimize }]);
        assert_eq!(parse_all("Such auf YouTube nach Lofi und auf Google nach Wetter"), [Parsed::Ai]);
        for said in ["Suchen nach Katzen", "Such nach Katzen bidde"] {
            assert_eq!(fast(said), search_for("katzen", None), "{said}");
        }
        assert_eq!(fast("Such auf YouTube noch Lofi"), search_for("lofi", Some("youtube")));
        assert_eq!(fast("Drück ein Enter"), fast("Drück Enter"));
        assert_eq!(parse("Schließ die Fenster"), Parsed::Ai);
        assert_eq!(fast("Google öffnen"), Command::Open("google".into()));
        assert_eq!(fast("Google Chrome öffnen"), Command::Open("google chrome".into()));
        assert_eq!(fast("Google Drive bitte öffnen"), Command::Open("google drive".into()));
        assert_eq!(fast("Google Dosen öffnen"), search_for("dosen öffnen", Some("google")));
        assert_eq!(all_fast("Geh auf YouTube und such da nach roten Schuhen"), [search_for("roten schuhen", Some("youtube"))]);
        assert_eq!(parse("Öffne eine leere Seite"), Parsed::Ai);
        assert_eq!(fast("Halt den Film an"), fast("Halt das Video an"));
        assert_eq!(fast("Mach mir mal ein bisschen Musik an"), Command::Media("play"));
        assert_eq!(parse_all("Klick auf Weiter und Fertig"), [Parsed::Ai]);
        assert_ne!(parse("Vielleicht hol Discord nach vorne"), Parsed::Fast(Command::SwitchTo("vielleicht hol discord".into())));
        assert_eq!(all_fast("Öffne Paint und google Katzen"), [Command::Open("paint".into()), search_for("katzen", Some("google"))]);
        assert_eq!(all_fast("Geh auf YouTube und google Lofi"), all_fast("Such auf YouTube nach Lofi"));
        for said in ["Könntest du vielleicht mal Paint öffnen?", "Kannst du Paint vielleicht öffnen?", "Sei so lieb und öffne Paint", "Wärst du so nett und öffnest Paint?", "Öffne Paint Paint", "Öffne mein Paint", "Öffne Paint, los!", "Öffne Paint, aber schnell!"] {
            assert_eq!(fast(said), Command::Open("paint".into()), "{said}");
        }
        assert_eq!(fast("Nochmal lauter"), fast("Noch lauter"));
        assert_eq!(fast("Kannst du die Helligkeit runterdrehen?"), fast("Dreh die Helligkeit runter"));
        assert_eq!(fast("Dreh mal die Mucke auf"), Command::Volume(Level::By(10)));
        assert_eq!(fast("Mach det Fenster zu"), Command::Close(String::new()));
        assert_eq!(fast("Mach das ganze Fenster zu"), Command::Close(String::new()));
        assert_eq!(parse("Schließ das blaue Fenster"), Parsed::Ai);
        assert_eq!(fast("Bring das Fenster auf den anderen Monitor"), Command::Window { name: String::new(), how: WindowMove::OtherScreen });
        assert_eq!(fast("Verschieb Chrome auf Monitor 2"), Command::Window { name: "chrome".into(), how: WindowMove::OtherScreen });
        assert_eq!(fast("Schließ das Chrome-Fenster"), Command::Close("chrome".into()));
        assert_eq!(fast("Geh zu Discord zurück"), Command::SwitchTo("discord".into()));
        assert_eq!(fast("Zurück zum Browser"), Command::SwitchTo("browser".into()));
        assert_eq!(parse("Zurück zum Thema"), Parsed::Ai);
        assert_eq!(fast("Hol Discord zurück"), Command::SwitchTo("discord".into()));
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
        assert_eq!(all_fast("Word und Excel öffnen"), [Command::Open("word".into()), Command::Open("excel".into())]);
        assert_eq!(all_fast("Mach Paint und Discord zu"), [Command::Close("paint".into()), Command::Close("discord".into())]);
        assert_eq!(fast("Öffne einen YouTube-Tab"), Command::Open("youtube".into()));
        for said in ["Mach Paint und die Tür zu", "Schließ zwei Tabs", "Öffne einen privaten Tab"] {
            assert_eq!(parse_all(said), [Parsed::Ai], "{said}");
        }
        for said in ["Öffne Paint und danach Word", "Öffne Paint, danach Word", "Öffne Paint und auch noch Word", "Öffne Paint sowie Word", "Öffne Paint & Word"] {
            assert_eq!(all_fast(said), all_fast("Öffne Paint und Word"), "{said}");
        }
        for said in ["Öffne Paint öffne Paint", "Öffne, öffne Paint", "Öffne Paint."] {
            assert_eq!(all_fast(said), [Command::Open("paint".into())], "{said}");
        }
        assert_eq!(all_fast("Öffne Paint mach groß"), all_fast("Öffne Paint und mach das Fenster groß"));
        assert_eq!(parse_all("Ich mach das Fenster zu"), [Parsed::Ai]);
        assert_eq!(all_fast("Geh auf YouTube such nach Lofi"), all_fast("Such auf YouTube nach Lofi"));
        assert_eq!(parse_all("Öffne Pinterest und such nach einem Porsche"), vec![Parsed::Fast(Command::Search { query: "porsche".into(), site: site("pinterest") })]);
        let spotify = |query: &str| vec![Parsed::Fast(Command::Search { query: query.into(), site: place_to_search("spotify") })];
        assert_eq!(parse_all("Öffne Spotify und such nach Daft Punk"), spotify("daft punk"));
        assert_eq!(parse_all("Starte die App Spotify und such nach Daft Punk"), spotify("daft punk"));
        // The play button would start whatever was on before.
        for said in ["Öffne Spotify und spiel Musik ab", "Mach Spotify an und mach Musik an"] {
            assert_eq!((parse_all(said), lead(said)), (vec![Parsed::Ai], Some(Command::Open("spotify".into()))), "{said}");
        }
        assert_eq!(all_fast("Mach Musik an und öffne Spotify"), [Command::Media("play"), Command::Open("spotify".into())]);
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
        for said in ["Tab wieder aufmachen", "Den Tab wieder aufmachen", "Letzten Tab wieder aufmachen", "Mach den geschlossenen Tab wieder auf"] {
            assert_eq!(fast(said), Command::Browser(BrowserMove::ReopenTab), "{said}");
        }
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
            ("Vollbild aus", WindowMove::NoFullScreen), ("Raus aus dem Vollbild", WindowMove::NoFullScreen), ("Beende den Vollbildmodus", WindowMove::NoFullScreen), ("Geh in den Vollbildmodus", WindowMove::FullScreen),
            ("Schieb das Fenster nach rechts", WindowMove::RightHalf), ("Schieb das Fenster auf den anderen Bildschirm", WindowMove::OtherScreen), ("Nächstes Fenster", WindowMove::Previous), ("Zeig den Desktop", WindowMove::Desktop), ("Alles minimieren", WindowMove::Desktop),
        ] {
            assert_eq!(fast(said), here(how), "{said}");
        }
        assert_eq!(fast("Minimiere Discord"), Command::Window { name: "discord".into(), how: WindowMove::Minimize });
        assert_eq!(fast("Wechsel zu Discord"), Command::SwitchTo("discord".into()));
        assert_eq!(fast("Hol Spotify nach vorne"), Command::SwitchTo("spotify".into()));
        // Word that is open, not another one with nothing in it. A site isn't a window.
        assert_eq!(fast("Zeig mir Word"), Command::SwitchTo("word".into()));
        assert_eq!(fast("Zeig mir YouTube"), Command::Open("youtube".into()));
        assert_eq!(parse("Zeig mir die Fotos"), Parsed::Ai);
        assert_eq!(parse_all("Wechsel zu Discord und such nach Max"), [Parsed::Ai], "in Discord, not at Google");
        assert_eq!(all_fast("Zeig mir Discord und Spotify"), [Command::SwitchTo("discord".into()), Command::SwitchTo("spotify".into())]);
        // "Das" is the window in front, never one with "das" in its title.
        for said in ["Mach das zu", "Schließ das", "Mach zu", "Fenster zu", "Mach das Fenster zu"] {
            assert_eq!(fast(said), Command::Close(String::new()), "{said}");
            assert_eq!(closes_only_that(said), !said.contains("Fenster"), "in a browser: {said}");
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
        assert_eq!(fast("Helligkeit ganz hoch"), Command::Brightness(Level::To(100)));
        assert_eq!(fast("Lautstärke ganz runter"), Command::Volume(Level::To(5)));
        assert_eq!(fast("Lautstärke minus 20"), Command::Volume(Level::By(-20)));
        assert_eq!(parse("Mach voll auf"), Parsed::Ai);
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
        assert_eq!(all_fast("Geh auf amazon.de und such nach Kopfhörern"), all_fast("Such auf Amazon nach Kopfhörern"));
        // The picture goes on, not to the next song.
        assert_eq!(parse("Mal weiter"), Parsed::Ai);
        for said in ["Ich habe drei Tabs offen", "Ich komme in fünf Minuten", "Oben links ist ein Fehler"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn clicks_by_name_and_by_number() {
        let click = |name: &str, how| Command::Click { name: name.into(), how };
        assert_eq!(fast("Klick auf Anmelden"), click("anmelden", Hand::Left));
        assert_eq!(fast("Doppelklick hier drauf"), click("", Hand::Double));
        assert_eq!(fast("Rechtsklick da"), click("", Hand::Right));
        assert_eq!(fast("Klick mal auf den Knopf Weiter"), click("weiter", Hand::Left));
        assert_eq!(fast("Doppelklick auf Papierkorb"), click("papierkorb", Hand::Double));
        assert_eq!(fast("Rechtsklick"), click("", Hand::Right));
        assert_eq!(fast("Klick mit der rechten Maustaste auf Bilder"), click("bilder", Hand::Right));
        assert_eq!(fast("Klick nochmal auf Weiter"), click("weiter", Hand::Left));
        assert_eq!(fast("Zeig Nummern"), Command::Numbers(true));
        assert_eq!(fast("Nummern weg"), Command::Numbers(false));
        assert_eq!(fast("Klick auf Aus"), click("aus", Hand::Left));
        // What only the eye finds, and what sends or deletes, is the AI's.
        for said in ["Drück ab!", "Drück zu!", "Drück durch.", "Klick du mal.", "Klick auf das erste Ergebnis", "Klick oben rechts", "Klick auf Senden", "Klick auf Löschen", "Klick auf das Video mit der Katze", "Klick auf Jetzt kaufen"] {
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
        // "Schreib hier rein" went to the AI after a breath, without the words.
        for said in ["Schreib hier rein.", "Schreib ins Textfeld", "Gib ein", "Schreibt hier rein"] {
            assert!(unfinished(said), "{said}");
            assert_eq!(asks_back(said), Some("Was soll ich schreiben?"), "{said}");
            assert!(matches!(fast(&joined(said, "Ein Bier bitte.")), Command::Type(typed) if typed.text == "Ein Bier bitte"), "{said}");
        }
        for said in ["Gib Berlin ein", "Schreib mit.", "Tippe Hallo Welt ein", "Diktat beenden", "Schreib nicht mehr mit", "Schreib bis dann", "Schreib ich bringe Kuchen mit.", "Öffne Word und schreib mit"] {
            assert!(!unfinished(said), "{said}");
        }
        assert_eq!(parse("Diktat beenden"), Parsed::Nothing);
        assert!(unfinished("Schreib Hallo und dann"));
        assert_eq!(parse_all("Öffne den Editor. Schreib Hallo Welt."), [Parsed::Ai]);
        assert_eq!(parse_all("Hey NOVA, schreib mit!"), [Parsed::Fast(Command::Dictation)]);
        assert_eq!(lead("Öffne den Editor. Schreib Hallo Welt."), Some(Command::Open("editor".into())));
        assert_eq!(fast(without_dangling("Öffne Paint und.")), Command::Open("paint".into()));
        assert_eq!(fast(without_dangling("Öffne Paint und mal …")), Command::Open("paint".into()));
        assert!(!unfinished(&joined("Öffne Paint und mal", "ein Haus.")) && !unfinished("Mal ein Haus") && !unfinished("Schau mal"));
        assert_eq!(asks_back("Öffne"), Some("Was soll ich öffnen?"));
        // The AI could only ask as well, and would be busy with it when the rest comes.
        assert_eq!(asks_back("Kannst du"), Some("Was soll ich machen?"));
        assert_eq!(asks_back("Zeichne"), Some("Was soll ich zeichnen?"));
        assert_eq!(asks_back("Wie wird das Wetter?"), None);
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
    fn what_is_called_into_a_loud_video_counts() {
        for said in ["Stopp!", "Pause.", "Leiser!", "Mach mal leiser.", "Mach das ein bisschen leiser.", "Lauter.", "Ton aus."] {
            assert!(said_to_a_video(said, false), "{said}");
        }
        // Volle Lautstärke only from the user, and everything else a video may say too.
        for said in ["Volle Lautstärke.", "Öffne Paint.", "Weiter.", "Nächstes Video.", "Schließ das.", "Die Musik wurde immer leiser.", "Wir machen eine Pause."] {
            assert!(!said_to_a_video(said, false), "{said}");
        }
        assert!(said_to_a_video("Stopp", true) && !said_to_a_video("Leiser", true), "in a dictation that is a word");
    }

    fn search_for(query: &str, place: Option<&str>) -> Command {
        Command::Search { query: query.into(), site: place.map(|name| site(name).expect("a site")) }
    }

    fn all_fast(text: &str) -> Vec<Command> {
        parse_all(text).into_iter().map(|p| if let Parsed::Fast(command) = p { command } else { panic!("{text}: {p:?}") }).collect()
    }

    #[test]
    fn a_search_needs_no_nach_and_the_internet_is_google() {
        for said in ["Such auf YouTube mal nach Lofi", "Such auf YouTube nochmal nach Lofi", "Such wieder auf YouTube nach Lofi", "Such nach Lofi nochmal auf YouTube", "Such Lofi auf YouTube mal kurz", "Gib bei YouTube mal Lofi ein", "Such bei YouTube mal Lofi"] {
            assert_eq!(fast(said), fast("Such auf YouTube nach Lofi"), "{said}");
        }
        for (said, query, place) in [
            ("Such auf YouTube Katzenvideos", "katzenvideos", Some("youtube")), ("Such bei Google Maps Pizza", "pizza", Some("google maps")), ("Such mir auf YouTube Katzenvideos raus", "katzenvideos", Some("youtube")), ("Such im Internet nach Schuhen", "schuhen", Some("google")), ("Such online nach Schuhen", "schuhen", Some("google")),
            ("Such mir ein Rezept für Lasagne raus", "rezept für lasagne", None), ("Such ein Bild von einer Katze", "katze", Some("google bilder")), ("Zeig mir ein Video über Minecraft", "minecraft", Some("youtube")), ("Zeig mir Katzenvideos auf YouTube", "katzenvideos", Some("youtube")), ("Auf YouTube nach Katzen suchen", "katzen", Some("youtube")),
            ("Katzen auf YouTube suchen", "katzen", Some("youtube")), ("Schau mal auf Amazon nach Kopfhörern", "kopfhörern", Some("amazon")), ("YouTube, such Katzen", "katzen", Some("youtube")), ("Such YouTube nach Katzen", "katzen", Some("youtube")), ("Google Maps Berlin", "berlin", Some("google maps")), ("Gib bei Google Katzen ein", "katzen", Some("google")),
            ("Gib in die Suche Katzen ein", "katzen", None), ("Such nochmal nach Hunden", "hunden", None), ("Such mit Google nach Katzen", "katzen", Some("google")), ("Such nach Tom und Jerry", "tom und jerry", None), ("Such nach Rock, Pop und Jazz", "rock pop und jazz", None), ("Such auf Google nach Flügen nach Mallorca", "flügen nach mallorca", Some("google")),
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Fast(search_for(query, place))], "{said}");
        }
    }

    #[test]
    fn a_search_that_goes_on_with_something_else_is_for_the_ai() {
        // Another site than eBay, and no word to look for there.
        assert!(!matches!(search("such auf ebay kleinanzeigen nach einem fahrrad"), Some((_, Some(query))) if query.contains("kleinanzeigen")));
        for said in ["Such nach Katzen und klick auf das erste Ergebnis", "Such nach Katzen und spiel das erste Video ab", "Such auf YouTube nach Lofi und spiel es ab", "Such ein Video über Vulkane und mach es groß", "Such mir einen Flug nach Rom und buch ihn", "Such Kopfhörer auf Amazon und sortier nach Preis", "Such nach Salz und dann nach Pfeffer"] {
            assert_eq!(parse_all(said), vec![Parsed::Ai], "{said}");
        }
    }

    #[test]
    fn what_is_on_the_pc_or_on_the_screen_is_not_searched_on_the_web() {
        for said in [
            "Such meine Rechnung vom Mai", "Such nach meiner Datei", "Such die Datei Rechnung", "Such nach der Datei Rechnung.pdf", "Such auf meinem PC nach Rechnung", "Such in den Downloads nach Setup", "Such auf dieser Seite nach dem Preis", "Finde Preis auf der Seite", "Such Rechnung auf meinem PC", "Such den Fehler", "Such den Button Speichern", "Such das Wort Haus", "Such auf Discord nach Max",
            "Finde die Datei", "Finde alle PDFs", "Zeig mir Bilder von gestern", "Such Bilder von meinem Urlaub", "Such ein Foto von mir", "Zeig mir das Video auf YouTube", "Suche beenden", "Such was anderes", "Such danach", "Such neu", "Such irgendwas", "Such mir einen Film aus",
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Ai], "{said}");
        }
    }

    #[test]
    fn talk_about_finding_and_google_searches_nothing() {
        for said in ["Such die Katze", "Such den Ball", "Such, such!", "Finde ich gut", "Such ich gleich", "Such doch mal.", "Google ich nachher.", "Google ich mal schnell.", "Google doch mal.", "Google das doch einfach.", "Google du mal.", "Finde heraus, wie alt Obama ist", "Google ist doof", "Google hat das gesagt", "Google das mal", "Such dir was aus", "Ich muss das mal googeln", "Das kann man googeln", "Ich muss den Schlüssel suchen"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn what_nova_is_told_not_to_do_is_not_done() {
        for said in ["Klick nicht auf Senden", "Klick bloß nicht auf Senden", "Drück nicht Enter", "Drück bloß nicht auf Enter", "Such nicht nach Katzen", "Schließ nie Discord", "Öffne kein Paint", "Google das nicht", "Mach ihn zu", "Öffne Paint um 5 Uhr", "Öffne später Paint", "Schließ Discord nachher", "Klick auf Weiter in 10 Minuten", "Such später nach Katzen", "Klick auf Weiter geht nicht", "Klick nicht", "Such nicht", "Such da oben", "Lass uns gleich eine Runde Fortnite spielen", "Lass mal Fortnite spielen", "Lass uns Minecraft spielen", "Öffne YouTube und such nach Katzen, nein, nach Hunden", "Klick jetzt nicht", "Klick auf Weiter hat nichts gebracht", "Such das auf YouTube", "Such ihn auf Instagram", "Öffne Spotify und such Drake", "Such mir was Schönes", "Öffne Paint statt Word", "Öffne Paint als Administrator", "Drück die ganze Zeit E", "Öffne das oberste", "Mach den Rechner aus", "Rechner aus"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        assert_eq!(lead("Öffne Paint, sobald Word zu ist"), None);
        assert_eq!(fast("Klick auf Später"), Command::Click { name: "später".into(), how: Hand::Left });
        assert_eq!(fast("Such nach Wetter morgen"), Command::Search { query: "wetter morgen".into(), site: None });
        for said in ["Klick auf Nicht speichern", "Klick nicht speichern", "Drück Nicht speichern"] {
            assert_eq!(fast(said), Command::Click { name: "nicht speichern".into(), how: Hand::Left }, "{said}");
        }
    }

    #[test]
    fn what_is_on_the_page_or_in_the_room_is_no_app() {
        // `open_app` takes a part of a name too: the Bildschirmlupe came up for "das Bild".
        for said in [
            "Öffne das Bild", "Öffne den Link", "Öffne den Chat", "Öffne das erste Video", "Öffne den ersten Link", "Öffne es", "Öffne das hier", "Öffne das Menü", "Öffne ein Programm", "Öffne die Tür", "Mach die Tür auf", "Mach die Augen auf", "Starte durch", "Starte das Auto", "Geh auf Anmelden", "Geh auf das erste Video", "Geh auf Nummer sicher", "Zeig mir Katzen",
            "Zeig mir, wie das geht", "Starte die Aufnahme", "Starte den Stream", "Starte Discord neu", "PC neu starten", "Öffne Paint nicht", "Öffne nicht Paint", "Öffne zweimal Paint", "Öffne YouTube in Chrome", "Mach das Licht an", "Öffnen Sie die App", "Öffne Paint, nein, doch nicht",
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Ai], "{said}");
        }
    }

    #[test]
    fn an_app_opens_however_it_is_asked_for() {
        for said in [
            "Mach mir mal Paint auf", "Mach Paint mal auf", "Öffne Paint nochmal", "Öffne nochmal Paint", "Öffne einmal Paint", "Öffne auch noch Paint", "Paint auf", "Tu mal Paint aufmachen", "Lass uns Paint öffnen", "Du kannst Paint öffnen", "Kannst du für mich Paint öffnen", "So, dann öffne Paint", "Ja, öffne Paint", "Ähm, öffne äh Paint", "Öffnest du mir mal Paint?", "Öffne Paint, okay?", "Öffne jetzt endlich Paint", "Öffne als nächstes Paint", "Bitte einmal Paint öffnen", "Noah, öffne Paint", "Digga, öffne Paint", "Na los, öffne Paint", "Öffne das Paint Programm", "Kannst mal Paint aufmachen", "Paint an", "Öffne Word, nein, Paint", "Öffne Word, nein, öffne Paint",
            "Öffne Paint! Öffne Paint!", "Öffne Paint und warte",
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Fast(Command::Open("paint".into()))], "{said}");
        }
        // What was taken back isn't opened ahead of the AI either.
        assert_eq!(lead("Öffne Paint, nein, die Datei von gestern"), None);
        assert_eq!(fast("Klick auf Okay"), Command::Click { name: "okay".into(), how: Hand::Left });
        assert_eq!(fast("Öffne den Datei-Explorer"), Command::Open("datei explorer".into()));
        for said in ["YouTube auf", "Ich will auf YouTube", "Ich möchte auf YouTube gehen", "Mach YouTube an", "Öffne YouTube in einem neuen Tab", "Öffne einen neuen Tab mit YouTube"] {
            assert_eq!(fast(said), Command::Open("youtube".into()), "{said}");
        }
        // A game is started, not looked for on Spotify.
        for said in ["Spiel Minecraft", "Ich will Minecraft spielen", "Starte das Spiel Minecraft"] {
            assert_eq!(fast(said), Command::Open("minecraft".into()), "{said}");
        }
    }

    #[test]
    fn several_apps_and_where_they_go() {
        let open = |name: &str| Command::Open(name.into());
        let front = |how| Command::Window { name: String::new(), how };
        assert_eq!(all_fast("Öffne Paint und Word"), [open("paint"), open("word")]);
        assert_eq!(all_fast("Öffne YouTube, Spotify und Discord"), [open("youtube"), open("spotify"), open("discord")]);
        assert_eq!(all_fast("Kannst du Paint und Word öffnen?"), [open("paint"), open("word")]);
        assert_eq!(all_fast("Geh auf YouTube und gib Lofi ein"), [search_for("lofi", Some("youtube"))]);
        assert_eq!(all_fast("Geh in den Store und such nach Spotify"), [search_for("spotify", Some("store"))]);
        assert_eq!(all_fast("Öffne YouTube. Mach Vollbild."), [open("youtube"), front(WindowMove::FullScreen)]);
        assert_eq!(all_fast("Öffne Paint auf dem anderen Bildschirm"), [open("paint"), front(WindowMove::OtherScreen)]);
        assert_eq!(all_fast("Öffne Paint groß"), [open("paint"), front(WindowMove::Maximize)]);
        assert_eq!(all_fast("Öffne erst Paint und dann Word"), [open("paint"), open("word")]);
        assert_eq!(all_fast("Öffne drei neue Tabs"), vec![Command::Browser(BrowserMove::NewTab); 3]);
        assert_eq!(all_fast("Schließ Paint und Word"), [Command::Close("paint".into()), Command::Close("word".into())]);
        // The window meant is the one that opens, not the one in front until then.
        assert!(about_the_front(&front(WindowMove::Maximize)) && about_the_front(&search_for("katzen", None)));
        assert!(!about_the_front(&open("word")) && !about_the_front(&Command::Media("play")) && !about_the_front(&Command::Window { name: "discord".into(), how: WindowMove::Minimize }));
    }

    #[test]
    fn what_needs_a_yes_needs_it_in_every_wording() {
        for said in [
            "Öffne Paint und Terminal App", "Kannst du Paint und PowerShell Studio öffnen?", "Gib bei Google PowerShell ein", "Terminal öffnen", "Mach Terminal an", "Tu das löschen", "Ja, lösch das", "Zweimal löschen", "Mach das Bild weg und schick es ab", "Drück Entf", "Auf Senden klicken", "Senden klicken", "Klick zweimal auf Kaufen", "Kannst du das kaufen",
            "Neustart", "Fahr den PC runter", "Spotify installieren", "So, dann schick das ab",
        ] {
            assert_eq!(parse_all(said), vec![Parsed::Ai], "{said}");
        }
    }

    #[test]
    fn so_many_times_is_so_many_times() {
        assert_eq!(all_fast("Zweimal zurück"), vec![Command::Browser(BrowserMove::Back); 2]);
        assert_eq!(all_fast("Zurück, zurück!"), vec![Command::Browser(BrowserMove::Back); 2]);
        for said in ["Drück nochmal Enter", "Drück Enter nochmal"] {
            assert_eq!(fast(said), fast("Drück Enter"), "{said}");
        }
        assert_eq!(fast("Lad die Seite nochmal neu"), Command::Browser(BrowserMove::Reload));
        assert_eq!(all_fast("Scroll dann runter"), [Command::Scroll(Scroll::Down)]);
        for said in ["Drück dreimal Tab", "Drück drei mal Tab", "Drück 3 mal Tab", "Drück 3x Tab"] {
            assert_eq!(all_fast(said).len(), 3, "{said}");
        }
        assert_eq!(all_fast("Zwei Lieder weiter"), vec![Command::Media("next"); 2]);
        assert_eq!(all_fast("Zwei Seiten runter"), vec![Command::Scroll(Scroll::Down); 2]);
        assert_eq!(fast("Einmal zurück"), Command::Browser(BrowserMove::Back));
        assert_eq!(all_fast("Klick zweimal auf Papierkorb"), [Command::Click { name: "papierkorb".into(), how: Hand::Double }]);
    }

    #[test]
    fn a_comma_in_a_number_is_no_pause() {
        assert_eq!(fast("Stell einen Timer auf 1,5 Stunden"), Command::Timer(Some(5400)));
        assert_eq!(parse_all("Stell einen Timer auf 5 Minuten und einen auf 10 Minuten"), [Parsed::Ai]);
        assert_eq!(fast("Timer auf eine dreiviertel Stunde"), Command::Timer(Some(2700)));
        assert_eq!(fast("Timer dreieinhalb Minuten"), Command::Timer(Some(210)));
        assert_eq!(fast("Timer 2 Minuten 30"), Command::Timer(Some(150)));
        assert_eq!(fast("Mach mal nen Timer auf 10 Min"), Command::Timer(Some(600)));
        // "Eins Komma fünf": not understood is better than five hours.
        assert_eq!(parse("Timer auf 1 5 Stunden"), Parsed::Ai);
        for said in ["Mach das hier leiser", "Mach alles leiser", "Mach den PC leiser"] {
            assert_eq!(fast(said), Command::Volume(Level::By(-10)), "{said}");
        }
        assert_eq!(fast("Lautstärke auf 50%"), Command::Volume(Level::To(50)));
        assert_eq!(fast("Bildschirm auf 50 Prozent"), Command::Brightness(Level::To(50)));
    }

    #[test]
    fn a_house_in_a_picture_is_no_window() {
        for said in ["Mach das Haus größer", "Mach den Kreis kleiner", "Mach das Bild größer", "Schieb das Haus nach links", "Schließ das Bild", "Schließ alle Tabs", "Mach alles weg", "Schließ die Datei", "Mach die Klappe zu", "Mach das Video zu", "Vertrag schließen", "Geh zu Mama", "Schließ NOVA", "Wechsel auf Kopfhörer", "Schließ das obere Fenster", "Laden zu", "Deckel zu", "Jetzt machst du das Fenster zu"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
        assert_eq!(fast("Mach es größer"), fast("Mach das größer"));
        assert_eq!(fast("Mach das Video größer"), fast("Vollbild"));
        assert_eq!(fast("Schließ das Menü"), press("esc", "Esc"));
        assert_eq!(fast("Discord nach links"), Command::Window { name: "discord".into(), how: WindowMove::LeftHalf });
        assert_eq!(fast("Verschiebe das Fenster nach rechts"), Command::Window { name: String::new(), how: WindowMove::RightHalf });
        assert_eq!(fast("Schließ des"), Command::Close(String::new()));
        assert_eq!(fast("Mach amoi des Fenster zua"), Command::Close(String::new()));
        assert_eq!(fast("Mach des zu"), Command::Close(String::new()));
    }

    #[test]
    fn a_click_on_schliessen_closes_nothing_by_that_name() {
        for (said, name) in [("Klick auf Schließen", "schließen"), ("Auf Anmelden klicken", "anmelden"), ("Klick auf Datei", "datei"), ("Klick auf Speichern unter", "speichern unter"), ("Klick ins Suchfeld", "suchfeld"), ("Klick auf die Farbe Rot", "rot"), ("Klick da drauf", "")] {
            assert_eq!(fast(said), Command::Click { name: name.into(), how: Hand::Left }, "{said}");
        }
    }

    #[test]
    fn small_words_and_things_are_written_on_buttons_too() {
        for (said, name) in [
            // This one clicked "Zustimmen" and went on to the next song.
            ("Klick auf Zustimmen und weiter", "zustimmen und weiter"), ("Klick auf Speichern und beenden", "speichern und beenden"), ("Klick auf Alle akzeptieren und schließen", "alle akzeptieren und schließen"),
            ("Klick auf Netzwerk und Internet", "netzwerk und internet"), ("Klick auf Datenschutz & Sicherheit", "datenschutz und sicherheit"), ("Klick auf Über uns", "über uns"),
            ("Klick auf Bild einfügen", "bild einfügen"), ("Klick auf Öffnen mit", "öffnen mit"), ("Klick auf Nicht jetzt", "nicht jetzt"), ("Klick auf Alles auswählen", "alles auswählen"),
            // What a thing is can be a part of its name, unless it is said so.
            ("Klick auf Link kopieren", "link kopieren"), ("Klick auf Neuer Ordner", "neuer ordner"), ("Klick auf den Link Impressum", "impressum"), ("Klick auf den YouTube Tab", "youtube"), ("Klick auf das Lautsprecher Symbol", "lautsprecher"),
            ("Klick ins Textfeld", "textfeld"), ("Klick in das Feld", "feld"), ("Click auf Weiter", "weiter"),
            ("Klick auf den Chat mit Mama", "chat mit mama"), ("Klick auf den Kanal Allgemein", "kanal allgemein"), ("Klick auf das Menü", "menü"),
        ] {
            assert_eq!(all_fast(said), [Command::Click { name: name.into(), how: Hand::Left }], "{said}");
            assert!(!unfinished(said), "{said}");
        }
        assert_eq!((without_kind("ordner bilder"), without_kind("youtube tab"), without_kind("speichern"), without_kind("tab")), (Some("bilder"), Some("youtube"), None, None));
        // Two wishes, and what only the eye finds.
        assert_eq!(all_fast("Klick auf Weiter und scroll runter").len(), 2);
        for said in ["Klick auf Weiter und schreib Hallo", "Klick auf das Bild", "Klick auf das Video", "Klick auf das Bild mit dem Hund", "Klick auf die Nachricht von Max", "Klick auf Datei und dann auf Drucken", "Klick auf Zustimmen und zahlen", "Klick auf Weiter mit Google", "Klick auf Weiter mit PayPal"] {
            assert_eq!(parse_all(said), [Parsed::Ai], "{said}");
        }
    }

    #[test]
    fn a_word_written_into_the_search_is_looked_for() {
        for said in ["Gib Katzen in die Suche ein", "Schreib Katzen in die Suche", "Schreib in das Suchfeld Katzen", "Tippe Katzen ins Suchfeld"] {
            assert_eq!(fast(said), Command::Search { query: "katzen".into(), site: None }, "{said}");
        }
        for said in ["Schreib auf Google eine Bewertung", "Schreib Max auf Discord Hallo", "Schreib in die Suche PowerShell"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn a_thank_you_is_something_to_write() {
        for said in ["Schreib danke", "Schreib Danke!", "Tippe danke"] {
            assert!(matches!(fast(said), Command::Type(_)) && !unfinished(said), "{said}");
        }
        for said in ["Schreib", "Schreib bitte", "Schreib mal"] {
            assert!(unfinished(said), "{said}");
        }
        assert_eq!(fast("Drück Bild auf"), fast("Drück Bild hoch"));
        for said in ["Drück die Windows-Taste", "Drück auf die Windowstaste", "Drück Windows"] {
            assert_eq!(all_fast(said), [Command::Open("startmenü".into())], "{said}");
        }
        for said in ["Drück Windows D", "Drück Windows und D", "Drück Windows plus D"] {
            assert_eq!(all_fast(said), all_fast("Zeig den Desktop"), "{said}");
        }
        assert_eq!(all_fast("Drück Strg C und dann Strg V").len(), 2);
    }

    #[test]
    fn what_comes_in_front_of_a_command_changes_nothing() {
        for said in ["Ja, mach lauter", "Nein, mach lauter", "So, jetzt mach mal lauter", "Mach mal lauter", "Mach lauter, ich verstehe nichts", "Ich verstehe nichts, mach lauter", "Mach lauter, okay?"] {
            assert_eq!(all_fast(said), all_fast("Mach lauter"), "{said}");
        }
        // But it is an answer where nothing follows, and other words stay as they are.
        for said in ["Ja", "Nein", "Ja, genau", "So weiter und so fort", "Gut gemacht hat er das nicht"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn playing_and_pausing_in_other_words() {
        for said in ["Spiel das Video ab", "Spiel ab", "Musik anmachen", "Drück auf Play", "Starte das Video", "Video fortsetzen", "Mach die Musik wieder an", "Setz das Video fort", "Weiter abspielen"] {
            assert_eq!(fast(said), Command::Media("play"), "{said}");
        }
        for said in ["Mach das Video auf Pause", "Schalt die Musik ab", "Dreh die Musik ab", "Mach die Mucke aus", "Stell das Video ab", "Stoppe die Musik", "Kannst du die Musik ausmachen?", "Drück Pause", "Beende die Musik"] {
            assert_eq!(fast(said), Command::Media("pause"), "{said}");
        }
        for said in ["Spiel das nächste Lied ab", "Mach das nächste Lied an", "Überspringe das Lied", "Skip das Lied"] {
            assert_eq!(fast(said), Command::Media("next"), "{said}");
        }
    }

    #[test]
    fn live_and_the_microphone_end_however_they_are_written() {
        for said in ["Life aus", "Leif beenden", "Beende Leif", "Schalte Live aus", "Mach NOVA Live aus", "Schalte das Mikrofon aus", "Mikrofon aus", "Mach dich aus"] {
            assert_eq!(fast(said), Command::Stop, "{said}");
        }
        for said in ["Live ist aus", "Ist Live aus?", "Das Licht ist aus", "Mikrofon stumm", "Mach alles aus"] {
            assert_eq!(parse(said), Parsed::Ai, "{said}");
        }
    }

    #[test]
    fn a_sound_or_praise_keeps_nobody_busy() {
        for said in ["Hm", "Mhm.", "Äh", "Aha", "Ach so", "Puh", "Super!", "Perfekt", "Danke dir", "Gut gemacht", "Auf"] {
            assert_eq!(parse_all(said), vec![Parsed::Nothing], "{said}");
        }
    }

    #[test]
    fn an_opening_that_goes_on_is_not_forgotten() {
        // "Öffne YouTube und …" – "such nach Katzen": it used to be the search alone.
        assert!(!starts_anew("Öffne YouTube und", "such nach Katzen"));
        assert_eq!(all_fast(&joined("Öffne YouTube und", "such nach Katzen")), [search_for("katzen", Some("youtube"))]);
        assert!(starts_anew("Such nach", "Öffne YouTube"));
        // Whole as they are: no waiting for more.
        for said in ["Schreib mit", "Gib Berlin ein", "Blend die Nummern ein", "Füg den Text ein"] {
            assert!(!unfinished(said), "{said}");
        }
        for said in ["Gib ein", "Öffne einen", "Öffne die", "Such auf", "Such auf YouTube", "Google", "Mach die Musik", "Mach das Fenster", "Mach Paint", "Öffne YouTube und such", "Schieb das Fenster", "Mach einen Timer auf", "Wechsel zu", "Nächster", "Neuer", "Timer", "Zeig mir Bilder"] {
            assert!(unfinished(said), "{said}");
        }
        assert_eq!(all_fast(&joined("Such auf YouTube.", "Nach Lofi.")), [search_for("lofi", Some("youtube"))]);
        assert_eq!(asks_back("Starte einen Timer"), Some("Wie lange soll der Timer laufen?"));
        assert_eq!(parse("Such bei"), Parsed::Ai);
        assert_ne!(parse("Wechsel zu"), Parsed::Fast(Command::Close("wechsel".into())));
        assert_eq!(all_fast(&joined("Öffne YouTube und such", "nach Katzen")), [search_for("katzen", Some("youtube"))]);
        assert_eq!(all_fast(&joined("Mach die Musik", "lauter")), all_fast("Mach die Musik lauter"));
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
        for said in ["Schick das an Max", "Lösch die Datei", "Kauf das", "Bestell mir eine Pizza", "Öffne das Terminal", "Starte PowerShell", "Such im Terminal nach Fehlern", "Sende die Mail", "Entferne den Tab", "Klick auf Absenden", "Klick auf Einreichen", "Klick auf Zur Kasse", "Klick auf Neu starten", "Klick auf Leeren"] {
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
        // Said as it was said: names keep their capitals, addresses their dots.
        assert_eq!(meanwhile("Nein, mal lieber eine Katze!"), Meanwhile::Instead("mal lieber eine Katze!".into()));
        assert_eq!(meanwhile("Stopp, mach das Dach blau."), Meanwhile::Instead("mach das Dach blau.".into()));
        assert_eq!(meanwhile("Nein, öffne example.com"), Meanwhile::Instead("öffne example.com".into()));
        for said in ["Mach Nova Live aus.", "Novalive beenden", "Schalt das Mikrofon aus"] {
            assert_eq!(meanwhile(said), Meanwhile::End, "{said}");
        }
        assert_eq!(meanwhile("Live beenden"), Meanwhile::End);
        assert_eq!(meanwhile("Mikrofon aus"), Meanwhile::End);
        assert_eq!(meanwhile("Tschüss!"), Meanwhile::Nothing, "to somebody else, perhaps");
    }

    #[test]
    fn stopp_is_for_the_video_when_nova_only_has_a_sentence_of_it() {
        for said in ["Und jetzt zum Wetter.", "Das ist ja unglaublich.", "Willkommen zurück auf meinem Kanal.", "Er ist gestern nach Hause gegangen."] {
            assert!(may_be_talk(said), "{said}");
        }
        for said in ["Mal ein Haus", "Mach das Dach blau.", "Wie hoch ist der Eiffelturm?", "Erklär mir Quantenphysik.", "Fass die Seite zusammen", "Kannst du das übersetzen", "Und daneben noch ein Baum."] {
            assert!(!may_be_talk(said), "{said}");
        }
    }

    #[test]
    fn what_goes_on_with_the_work_is_a_wish_too() {
        for said in ["Und daneben noch ein Baum.", "Und eine Sonne.", "Noch einen Baum dazu", "Das Dach soll rot sein.", "Nächster Tab", "YouTube öffnen", "Zeig Nummern"] {
            assert_eq!(meanwhile(said), Meanwhile::After, "{said}");
        }
        for said in ["Stellt euch vor, das war gestern.", "Spielt er heute?", "Liest du das?", "Nee, mach ich nicht.", "Nein, sag ich doch.", "Nee, geh du schon mal vor.", "Ja, mach ich gleich.", "Schreib ich dir nachher.", "Und ein weiterer Punkt ist die Kälte.", "Das sieht aber toll aus.", "Ganz oben", "Noch mehr", "Und eine Frage habe ich noch an euch da draußen vor den Bildschirmen."] {
            assert_eq!(meanwhile(said), Meanwhile::Nothing, "{said}");
        }
        assert_eq!(meanwhile("Nein, nächster Tab"), Meanwhile::Instead("nächster Tab".into()));
        assert_eq!(afterwards("Danach öffne YouTube."), "öffne YouTube.");
        assert_eq!(afterwards("Und mal noch einen Baum daneben."), "Und mal noch einen Baum daneben.");
        assert_eq!(afterwards("Öffne YouTube"), "Öffne YouTube");
    }

    #[test]
    fn stopp_stops_the_work_whatever_else_is_said_with_it() {
        for said in ["Stopp, das ist falsch!", "Nein, stopp, nicht so!", "Hör auf zu malen", "Hör bitte auf damit", "Halt, stopp!", "NOVA, stopp jetzt mal"] {
            assert!(says_stop(said), "{said}");
        }
        for said in ["Halt die Tür auf", "Das hört ja nie auf", "Und dann hat er gesagt, stopp, so geht das nicht weiter", "Mach das Dach rot", ""] {
            assert!(!says_stop(said), "{said}");
        }
    }

    #[test]
    fn what_may_go_on_waits_a_moment_and_a_command_doesnt() {
        for said in ["Mal ein Haus", "Wie wird das Wetter?", "Öffne Paint und mal ein Haus", "Schreib Hallo Max", "Fass die Seite zusammen"] {
            assert!(may_have_more(said), "{said}");
        }
        for said in ["Öffne YouTube", "Lauter", "Scroll runter", "Such nach Lofi", "Schreib Hallo und drück Enter", "Live beenden", "Stopp"] {
            assert!(!may_have_more(said), "{said}");
        }
        // More of the same wish, or something of its own.
        for said in ["mit einem roten Dach", "und daneben ein Baum", "an der Ostsee am Wochenende", "Mal noch eine Sonne dazu"] {
            assert!(!stands_alone(said), "{said}");
        }
        for said in ["Öffne YouTube", "Lauter", "Nächster Tab", "Live beenden", "Drück Enter"] {
            assert!(stands_alone(said), "{said}");
        }
        assert!(is_writing("Schreib Hallo Max") && !is_writing("Mal ein Haus"));
    }

    #[test]
    fn a_search_goes_on_with_what_belongs_to_it() {
        for said in ["Schuhen in Größe 40", "Turnschuhen", "für Damen", "aus Leder"] {
            assert!(more_to_look_for(said), "{said}");
        }
        for said in ["Wie wird das Wetter?", "Ja genau", "Öffne YouTube", "Runter", "Mal ein Haus", "Ich glaube, das passt so ganz gut", "Stopp"] {
            assert!(!more_to_look_for(said), "{said}");
        }
    }

    #[test]
    fn said_twice_in_a_hurry_is_meant_once_but_scrolling_twice_is_twice() {
        let once = |said: &str| parse_all(said).iter().all(once_is_enough);
        for said in ["Öffne YouTube", "Such nach Lofi", "Screenshot", "Klick auf Anmelden", "Mal ein Haus", "Zeig Nummern"] {
            assert!(once(said), "{said}");
        }
        for said in ["Runter", "Lauter", "Nächster Tab", "Klick", "Zurück", "Nächstes Lied", "Drück Enter"] {
            assert!(!once(said), "{said}");
        }
    }

    #[test]
    fn sei_still_is_for_the_voice() {
        assert!(hushes("Sei still!") && hushes("NOVA, sei bitte ruhig.") && hushes("Hör auf zu reden"));
        assert!(!hushes("Leiser") && !hushes("Stopp") && !hushes("Spiel Ruhe vor dem Sturm"));
    }

    #[test]
    fn what_may_be_about_the_question_takes_nothing_back() {
        for said in ["Ja, und danach mal einen Baum", "Schick Max die Mail", "Klick auf Erlauben", "Klick auf Ja", "Erlaube das"] {
            assert!(about_the_question(said), "{said}");
        }
        for said in ["Mal eine Blume", "Öffne YouTube", "Mach das Dach rot", "Nein, mal lieber eine Katze"] {
            assert!(!about_the_question(said), "{said}");
        }
    }

    #[test]
    fn a_site_is_where() {
        assert!(elsewhere("Auf YouTube.") && elsewhere("bei Amazon") && !elsewhere("auf dem Tisch") && !elsewhere("YouTube"));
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
        for name in ["Nachricht senden", "Endgültig löschen", "Jetzt kaufen", "Installieren", "PowerShell öffnen", "Vorbestellen", "Purchase for myself", "Gebot bestätigen", "Film leihen", "In den Papierkorb verschieben", "Jetzt neu starten", "Setup", "DiscordSetup.exe", "Reinstall"] {
            assert!(careful(name), "{name}");
        }
        for said in ["Doppelklick auf Setup", "Öffne Setup", "Starte das Setup", "Klick auf Discord Setup", "Doppelklick auf Setup.exe"] {
            assert_eq!(parse_all(said), [Parsed::Ai], "{said}");
        }
        assert!(matches!(parse("Such nach einem Gaming Setup"), Parsed::Fast(Command::Search { .. })), "nothing is installed there");
        for name in ["Speichern", "Weiter", "Einstellungen", "Datei", "", "Papierkorb", "Angebote", "Vermieten und verpachten"] {
            assert!(!careful(name), "{name}");
        }
    }
}
