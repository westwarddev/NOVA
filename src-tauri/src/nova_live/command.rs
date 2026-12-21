//! What NOVA Live does at once, without asking the AI: a fixed set of plain
//! commands. Everything else, and anything that sends, deletes, buys or types
//! into a terminal, goes to the AI, which asks as always.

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
    (&["instagram", "insta"], Site { name: "Instagram", home: "https://www.instagram.com/", search: None }),
    (&["github", "git hub"], Site { name: "GitHub", home: "https://github.com/", search: Some("https://github.com/search?q={}") }),
    (&["twitter", "x com"], Site { name: "X", home: "https://x.com/", search: Some("https://x.com/search?q={}") }),
    (&["gmail", "google mail"], Site { name: "Gmail", home: "https://mail.google.com/", search: None }),
    (&["chatgpt", "chat gpt"], Site { name: "ChatGPT", home: "https://chatgpt.com/", search: None }),
    (&["store", "microsoft store", "windows store", "app store", "ms store"], Site { name: "Microsoft Store", home: "ms-windows-store://home", search: Some("ms-windows-store://search/?query={}") }),
    (&["spotify web", "open spotify"], Site { name: "Spotify", home: "https://open.spotify.com/", search: Some("https://open.spotify.com/search/{}") }),
];

pub fn site(name: &str) -> Option<Site> {
    let name = name.trim();
    SITES.iter().find(|(names, _)| names.contains(&name)).map(|(_, site)| *site)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Ends NOVA Live.
    Stop,
    /// A known site, a web address or an app.
    Open(String),
    /// On a named site, or else where the user is.
    Search { query: String, site: Option<Site> },
    Scroll(Scroll),
    /// Browser tabs and pages: keys go to the browser in front only.
    Browser(BrowserMove),
    /// `media_control` actions: volume and what plays.
    Media(&'static str),
    /// A window by its app or title; empty: the one in front.
    Close(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    Down,
    Up,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserMove {
    NewTab,
    NextTab,
    PreviousTab,
    CloseTab,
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

/// Said between a command's verb and what it is about.
const SOFT_WORDS: &[&str] = &["mal", "doch", "kurz", "schnell", "einfach", "eben", "gleich", "jetzt"];

/// Asked rather than told: "Kannst du YouTube öffnen?", "Ich will nach Minecraft suchen".
const ASKING: &[&str] = &["kannst du ", "könntest du ", "kannste ", "würdest du ", "magst du ", "ich will ", "ich möchte ", "ich würde gern ", "ich würde gerne "];
/// The verb at the end of such a question, and the command it makes: before and after the rest.
const AS_COMMAND: &[(&str, &str, &str)] = &[
    ("öffnen", "öffne", ""), ("starten", "starte", ""), ("aufmachen", "mach", " auf"), ("suchen", "such", ""), ("googeln", "google", ""),
    ("zeigen", "zeig mir", ""), ("schließen", "schließ", ""), ("zumachen", "mach", " zu"), ("beenden", "beende", ""),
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
    if fixed(&words.join(" ")).is_some() {
        return words.join(" ");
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
    let said = normalize(text);
    let mut parts: Vec<Parsed> = said.split(" und dann ").flat_map(|p| p.split(" dann ")).flat_map(|p| p.split(" und ")).map(parse).collect();
    if parts.len() < 2 || !parts.iter().all(|p| matches!(p, Parsed::Fast(_))) {
        return vec![parse(text)];
    }
    // "Öffne Pinterest und such nach …": straight to Pinterest's search.
    let mut merged: Vec<Parsed> = Vec::new();
    for part in parts.drain(..) {
        if let (Some(Parsed::Fast(Command::Open(name))), Parsed::Fast(Command::Search { query, site: None })) = (merged.last(), &part) {
            if let Some(site) = site(name).filter(|s| s.search.is_some()) {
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

/// The site a browser window shows, by its title ("Porsche – Pinterest – Opera").
pub fn site_in_title(title: &str) -> Option<Site> {
    let title = title.to_lowercase();
    SITES.iter().map(|(_, site)| *site).find(|site| title.contains(&site.name.to_lowercase()) && site.name.len() > 2)
}

pub fn parse(text: &str) -> Parsed {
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
    let words: Vec<&str> = said.split(' ').collect();
    if words.iter().any(|w| CAREFUL.iter().any(|c| w.starts_with(c))) {
        return Parsed::Ai;
    }
    if let Some(command) = fixed(&said) {
        return Parsed::Fast(command);
    }
    if let Some(name) = close(&said) {
        return Parsed::Fast(Command::Close(name));
    }
    if let Some((site, query)) = search(&said) {
        return match query {
            Some(query) => Parsed::Fast(Command::Search { query, site }),
            // "Such auf YouTube" without words: just the site.
            None => site.map_or(Parsed::Ai, |s| Parsed::Fast(Command::Open(s.name.to_lowercase()))),
        };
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
    "hey", "hallo", "hi", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "jetzt", "doch", "du", "ich", "will", "möchte", "würde", "gern", "gerne", "kannst", "könntest", "den", "die", "das", "dem", "der", "einen", "in", "im", "zum", "zur", "modus", "mode", "an", "ein", "starte", "start", "starten", "aktiviere", "aktivieren", "mach", "mache", "machen", "schalte", "schalten", "einschalten", "geh", "gehe", "gehen", "go", "wechsel", "wechsle", "wechseln", "geht", "los", "lass", "uns", "nach", "auf", "äh", "ähm", "also", "und",
    "öffne", "öffnen", "oeffne", "anmachen", "anschalten", "beginne", "beginnen",
];

/// "Live", "Hey NOVA, live", "Starte bitte den Live-Modus", "Kannst du in den Live-Modus gehen":
/// a short request with "live" in it and nothing else that means something. "Spiel Live-Musik"
/// or "Zeig mir Live-Videos" are something else and go on as usual.
pub fn is_live_start(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 8 {
        return false;
    }
    // A single letter is the recognizer's noise ("D life").
    let plain = words.iter().any(|w| LIVE_WORDS.contains(w)) && words.iter().all(|w| LIVE_WORDS.contains(w) || LIVE_FILLERS.contains(w) || w.chars().count() == 1);
    plain || live_misheard(&words)
}

/// What "NOVA" becomes in front of "Live" (measured 2026-12-21 with NOVA's own voice: "Öffne nur
/// live", "Öffnen nur bei live", "Öffne Manova Live"; Luca heard "kann ich nicht öffnen" then).
const NAME_MISHEARD: &[&str] = &["nur", "nora", "noah", "noa", "nover", "nower", "nowa", "nofa", "nuva", "nova", "novar", "nowar", "norwa", "nava", "manova", "innova", "inova", "genova"];
const OPENS: &[&str] = &["öffne", "öffnen", "öffnet", "offne", "offen", "oeffne", "starte", "start", "starten", "aktiviere", "mach"];
/// About NOVA Live, or to end it: not to start it.
const NOT_NOW: &[&str] = &["nicht", "nie", "kein", "keine", "ohne", "aus", "zu", "beende", "beenden", "stopp", "stop", "schließ", "schließe", "schließen", "was", "wie", "wann", "wo", "wer", "warum", "wieso", "ist", "war", "hat", "über", "von", "erzähl", "erklär", "what", "how", "about", "is"];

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

/// "Stopp", "Halt", "Hör auf": what NOVA is doing right now, not Live itself.
pub fn is_halt(text: &str) -> bool {
    let said = normalize(text);
    let mut words: Vec<&str> = said.split(' ').filter(|w| !matches!(*w, "nova" | "hey" | "nein" | "bitte" | "ok" | "okay" | "sofort" | "mal" | "jetzt" | "und")).collect();
    words.dedup();
    matches!(words.join(" ").as_str(), "stopp" | "stop" | "stoppen" | "halt" | "halt stopp" | "halt stop" | "halt an" | "anhalten" | "warte" | "abbrechen" | "abbruch" | "brich ab" | "brich das ab" | "hör auf" | "hör auf damit" | "aufhören" | "lass das" | "lass es" | "schluss" | "aus")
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
    let is_live = words.iter().any(|w| LIVE_WORDS.contains(w));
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

fn is_stop(said: &str) -> bool {
    matches!(
        said,
        "stopp" | "stop" | "stoppen" | "live aus" | "live beenden" | "live stopp" | "live stop" | "beende live" | "beenden" | "ende" | "schluss" | "aus" | "tschüss" | "tschüs" | "das wars" | "das war s" | "das war es" | "live modus aus" | "fertig"
    )
}

fn fixed(said: &str) -> Option<Command> {
    use BrowserMove::*;
    Some(match said {
        "runter" | "nach unten" | "scroll runter" | "scroll nach unten" | "weiter runter" | "noch weiter runter" | "noch mehr" | "mehr" | "scrollen" | "runter scrollen" | "nach unten scrollen" | "down" | "scroll down" => Command::Scroll(Scroll::Down),
        "hoch" | "rauf" | "nach oben" | "scroll hoch" | "scroll nach oben" | "weiter hoch" | "hoch scrollen" | "nach oben scrollen" | "up" | "scroll up" => Command::Scroll(Scroll::Up),
        "ganz nach oben" | "ganz oben" | "zum anfang" | "an den anfang" | "nach ganz oben" => Command::Scroll(Scroll::Top),
        "ganz nach unten" | "ganz unten" | "zum ende" | "ans ende" | "nach ganz unten" => Command::Scroll(Scroll::Bottom),
        "neuer tab" | "neuen tab" | "neues tab" | "tab auf" | "neuer tab auf" | "mach einen neuen tab auf" | "new tab" => Command::Browser(NewTab),
        "nächster tab" | "nächsten tab" | "tab weiter" | "nächstes tab" | "next tab" => Command::Browser(NextTab),
        "vorheriger tab" | "voriger tab" | "letzter tab" | "tab zurück" | "vorheriges tab" | "previous tab" => Command::Browser(PreviousTab),
        "tab zu" | "tab schließen" | "schließ den tab" | "schließe den tab" | "mach den tab zu" | "close tab" => Command::Browser(CloseTab),
        "zurück" | "geh zurück" | "gehe zurück" | "eine seite zurück" | "back" | "go back" => Command::Browser(Back),
        "vor" | "vorwärts" | "geh vor" | "eine seite vor" | "forward" => Command::Browser(Forward),
        "neu laden" | "aktualisieren" | "lade neu" | "seite neu laden" | "reload" => Command::Browser(Reload),
        "lauter" | "mach lauter" | "lauter machen" | "louder" => Command::Media("volume_up"),
        "leiser" | "mach leiser" | "leiser machen" | "quieter" => Command::Media("volume_down"),
        "stumm" | "ton aus" | "mute" | "stummschalten" => Command::Media("mute"),
        "ton an" | "unmute" | "ton wieder an" => Command::Media("unmute"),
        "pause" | "pausiere" | "pausieren" | "musik aus" | "musik stoppen" | "stopp die musik" | "halt an" | "anhalten" => Command::Media("pause"),
        "weiterspielen" | "spiel weiter" | "spiele weiter" | "musik an" | "play" | "abspielen" | "fortsetzen" => Command::Media("play"),
        "nächstes lied" | "nächster song" | "nächster titel" | "nächstes video" | "überspringen" | "skip" | "next" | "weiter" => Command::Media("next"),
        "vorheriges lied" | "voriges lied" | "vorheriger song" | "letztes lied" | "vorheriger titel" => Command::Media("previous"),
        _ => return None,
    })
}

const SEARCH_VERBS: &[&str] = &["such mal", "suche mal", "such", "suche", "sucht", "google mal", "google", "googel", "finde", "find", "search for", "search", "zeig mir bilder von", "zeig mir videos von", "zeig mir videos über"];
const ARTICLES: &[&str] = &["einem", "einen", "einer", "eine", "ein", "dem", "den", "der", "die", "das", "des"];

/// "such nach X", "such auf YouTube nach X", "such X auf Pinterest", "google X":
/// the site if one is named, and the words (none yet: still being said).
pub fn search(said: &str) -> Option<(Option<Site>, Option<String>)> {
    let verb = SEARCH_VERBS.iter().find(|v| said == **v || said.starts_with(&format!("{v} ")))?;
    let mut rest = said[verb.len()..].trim().to_string();
    let mut site_named = None;
    // "auf YouTube nach …", "bei Amazon nach …", "in Wikipedia nach …"
    for prep in ["auf ", "bei ", "in ", "im "] {
        if let Some(after) = rest.strip_prefix(prep) {
            if let Some((name, query)) = after.split_once(" nach ").map(|(n, q)| (n.to_string(), q.to_string())).or_else(|| (!after.contains(' ') || site(after).is_some()).then(|| (after.to_string(), String::new()))) {
                if let Some(found) = site(&name) {
                    site_named = Some(found);
                    rest = query;
                    break;
                }
            }
        }
    }
    let mut query = rest.strip_prefix("nach ").map(str::to_string).unwrap_or(rest);
    if query == "nach" {
        query.clear();
    }
    // "… auf Pinterest" at the end.
    if site_named.is_none() {
        for prep in [" auf ", " bei ", " in ", " im "] {
            if let Some((q, name)) = query.rsplit_once(prep) {
                if let Some(found) = site(name) {
                    site_named = Some(found);
                    query = q.to_string();
                    break;
                }
            }
        }
    }
    let mut words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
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

const OPEN_VERBS: &[&str] = &["öffne mir", "öffne", "öffnen", "oeffne", "offne", "starte", "start", "geh auf", "gehe auf", "geh zu", "gehe zu", "zeig mir", "zeige mir", "open", "go to", "mach"];

/// "Paint öffnen", "Discord starten": the verb at the end.
fn opened_last(said: &str) -> Option<String> {
    let name = [" öffnen", " starten", " aufmachen"].iter().find_map(|verb| said.strip_suffix(verb))?.trim();
    let name = ARTICLES.iter().find_map(|a| name.strip_prefix(&format!("{a} "))).unwrap_or(name);
    // "Datei öffnen" is about something in the app in front.
    let vague = matches!(name, "datei" | "ordner" | "fenster" | "link" | "bild" | "projekt" | "das" | "es" | "das hier" | "neu");
    (!vague && !name.is_empty() && name.split(' ').count() <= 3).then(|| name.to_string())
}

/// "öffne Pinterest", "geh auf YouTube", "mach Spotify auf", "starte Discord".
fn open(said: &str) -> Option<String> {
    let Some(verb) = OPEN_VERBS.iter().find(|v| said.starts_with(&format!("{v} "))) else { return opened_last(said) };
    let mut name = said[verb.len()..].trim();
    if *verb == "mach" {
        name = name.strip_suffix(" auf")?.trim();
    }
    let name = name.strip_suffix(" auf").unwrap_or(name).trim();
    let name = name.strip_prefix("die seite ").or_else(|| name.strip_prefix("die app ")).or_else(|| name.strip_prefix("das programm ")).unwrap_or(name).trim();
    // "Öffne den Microsoft Store", "Starte die Wallpaper Engine": the article goes. Not after
    // "zeig mir": "zeig mir die Datei von gestern" is not an app.
    let name = ARTICLES.iter().find_map(|a| name.strip_prefix(&format!("{a} ")).filter(|rest| site(rest).is_some() || !verb.starts_with("zeig"))).unwrap_or(name);
    // "zeig mir die Datei von gestern" is not a name.
    if name.is_empty() || name.split(' ').count() > 3 || ARTICLES.contains(&name.split(' ').next().unwrap_or_default()) {
        return None;
    }
    Some(name.to_string())
}

const CLOSE_VERBS: &[&str] = &["schließ", "schließe", "schliess", "schliesse", "beende", "close"];

/// "Schließ Paint", "Mach Discord zu", "Beende Spotify"; empty: the window in front
/// ("Schließ das Fenster").
fn close(said: &str) -> Option<String> {
    let name = match said.strip_prefix("mach ") {
        Some(rest) => rest.strip_suffix(" zu")?,
        None => {
            let verb = CLOSE_VERBS.iter().find(|v| said.starts_with(&format!("{v} ")))?;
            &said[verb.len()..]
        }
    }
    .trim();
    let name = ARTICLES.iter().find_map(|a| name.strip_prefix(&format!("{a} "))).unwrap_or(name);
    if matches!(name, "fenster" | "es" | "app" | "programm" | "das hier") {
        return Some(String::new());
    }
    (!name.is_empty() && name.split(' ').count() <= 3).then(|| name.to_string())
}

/// A spoken web address: "heise.de", "heise punkt de".
pub fn address(name: &str) -> Option<String> {
    let joined = name.replace(" punkt ", ".").replace(' ', "");
    let (host, tld) = joined.rsplit_once('.')?;
    let fine = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && (2..=6).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic());
    fine.then(|| format!("https://{joined}/"))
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
    template.replace("{}", &encoded)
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
        assert_eq!(fast("Stopp."), Command::Stop);
        assert_eq!(fast("Nova, live aus"), Command::Stop);
        // "Stopp die Musik" is about the music, not about NOVA Live.
        assert_eq!(fast("Stopp die Musik"), Command::Media("pause"));
    }

    #[test]
    fn sending_deleting_buying_and_terminals_never_take_the_fast_path() {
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
        assert_eq!(meanwhile("Live beenden"), Meanwhile::End);
    }
}
