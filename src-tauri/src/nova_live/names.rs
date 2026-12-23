//! Names of apps as people say them and as the speech recognition writes them. `installed` finds
//! the app a name stands for ("Taschenrechner", "Microsoft Word", "GTA 5"); `closest` the one that
//! only sounds like it: "Öffne Peint" means Paint. Found by how they sound (Kölner Phonetik, made
//! for German) and by how many letters differ, so that NOVA Live opens them at once instead of
//! asking the AI what was meant (about a second).

use super::command::Site;
use super::count;

/// How well a name fits what was said, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// The same words.
    Exact,
    /// Another name for it ("Taschenrechner"), by its place in the list of `KNOWN`.
    Known(usize),
    /// "Paint" and "Paint 3D".
    Begins,
    /// "Edge" and "Microsoft Edge".
    Inside,
    /// "VLC Player" and "VLC media player".
    Words,
    /// "GTA 5" and "Grand Theft Auto V".
    Initials,
    /// "Team" and "Microsoft Teams".
    Starts,
    /// Without what is said around it: "Spotify App", and "Microsoft Word" is called "Word". With how
    /// well the rest fits (0 the best).
    Bare(usize),
    /// Somewhere in a word: "Craft" and "Minecraft".
    Within,
}

/// What people call the programs Windows brings along and a few others, and what those are called
/// in the Start menu: in German or English, and on a German Windows too some have English names
/// there ("Notepad", "Control Panel"). In the order they are tried.
const KNOWN: &[(&[&str], &[&str])] = &[
    (&["rechner", "taschenrechner", "calculator", "calc"], &["rechner", "calculator"]),
    (&["editor", "text editor", "windows editor", "notizblock"], &["editor", "notepad"]),
    (&["notepad"], &["notepad", "notepad plus plus", "editor"]),
    (&["explorer", "datei explorer", "dateiexplorer", "dateien", "dateimanager", "datei manager", "windows explorer", "file explorer"], &["datei explorer", "file explorer", "explorer"]),
    (&["systemsteuerung", "control panel"], &["systemsteuerung", "control panel"]),
    (&["einstellungen", "windows einstellungen", "pc einstellungen", "systemeinstellungen", "system einstellungen", "settings"], &["einstellungen", "settings"]),
    (&["task manager", "aufgabenmanager", "taskmgr"], &["task manager"]),
    (&["fotos", "photos", "foto app", "fotos app"], &["fotos", "photos"]),
    (&["kamera", "webcam", "camera"], &["kamera", "camera"]),
    (&["uhr", "wecker", "stoppuhr", "alarm", "clock"], &["uhr", "clock", "alarme uhr", "alarms clock"]),
    (&["kalender", "calendar"], &["kalender", "calendar"]),
    (&["wetter", "wetter app", "weather"], &["wetter", "msn wetter", "weather", "msn weather"]),
    (&["paint", "mspaint", "malprogramm", "zeichenprogramm"], &["paint"]),
    (&["snipping tool", "ausschneiden", "snip"], &["snipping tool", "ausschneiden und skizzieren", "snip sketch"]),
    (&["bildschirmtastatur"], &["bildschirmtastatur", "on screen keyboard"]),
    (&["lupe", "bildschirmlupe"], &["lupe", "bildschirmlupe", "magnify", "magnifier"]),
    (&["kurznotizen", "haftnotizen", "notizzettel", "sticky notes"], &["kurznotizen", "haftnotizen", "sticky notes"]),
    (&["sprachrekorder", "audiorekorder", "diktiergerät", "sound recorder"], &["audiorekorder", "sprachrekorder", "sound recorder", "voice recorder"]),
    (&["medienwiedergabe", "media player", "windows media player"], &["windows media player", "medienwiedergabe", "media player"]),
    (&["windows sicherheit", "virenschutz", "defender", "windows defender"], &["windows sicherheit", "windows security"]),
    (&["remotedesktop", "remote desktop", "remotedesktopverbindung"], &["remotedesktopverbindung", "remote desktop connection"]),
    (&["smartphone link", "handy link", "phone link", "link zu windows"], &["smartphone link", "phone link", "ihr smartphone"]),
    (&["vs code", "vscode", "visual code"], &["visual studio code"]),
    (&["winword"], &["word"]),
    (&["adobe reader", "acrobat reader", "adobe acrobat reader", "acrobat"], &["adobe acrobat reader", "acrobat reader", "adobe acrobat", "adobe acrobat dc", "adobe acrobat reader dc"]),
    (&["cs", "cs go", "counter strike", "counter strike go"], &["counter strike 2", "counter strike global offensive"]),
    (&["blizzard", "battle net launcher"], &["battle net"]),
    // The files of these are called so in every language; Explorer only shows them in German.
    (&["zeichentabelle"], &["character map"]),
    (&["datenträgerbereinigung"], &["disk cleanup"]),
    (&["defragmentierung", "laufwerke optimieren", "laufwerksoptimierung"], &["dfrgui"]),
    (&["aufgabenplanung"], &["task scheduler"]),
    (&["ereignisanzeige"], &["event viewer"]),
    (&["dienste"], &["services"]),
    (&["computerverwaltung"], &["computer management"]),
    (&["systeminformationen"], &["system information"]),
    (&["systemkonfiguration", "msconfig"], &["system configuration"]),
    (&["ressourcenmonitor"], &["resource monitor"]),
    (&["leistungsüberwachung"], &["performance monitor"]),
    (&["sprachausgabe"], &["narrator"]),
    (&["solitär", "solitaire", "spider solitär"], &["solitaire casual games", "microsoft solitaire collection"]),
];

/// Said with a name and no part of it.
const WHAT_IT_IS: &[&str] = &["app", "programm", "software", "anwendung", "browser", "spiel", "game"];
/// Whose it is. "Google" stays: "Google Kalender" is not Windows' calendar.
const MAKERS: &[&str] = &["microsoft", "ms", "windows", "mozilla", "adobe"];

/// A name's words as they are compared: lower case, "V" and "fünf" as "5", "+" as "plus".
fn words(name: &str) -> Vec<String> {
    let name = name.to_lowercase().replace(".exe", "").replace('+', " plus ");
    let word = |word: &str| match word {
        "ii" => "2".into(),
        "iii" => "3".into(),
        "iv" => "4".into(),
        "v" => "5".into(),
        "vi" => "6".into(),
        "vii" => "7".into(),
        "viii" => "8".into(),
        // "Ein" and "eine" are no numbers in a name.
        word if word.starts_with("ein") => word.to_string(),
        word => count::number(word).map_or_else(|| word.to_string(), |n| n.to_string()),
    };
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(word).collect()
}

/// The words of a name that was said: "O B S" and "G T A 5" are "OBS" and "GTA 5".
fn said_words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut spelled = false;
    // Before "V" becomes a 5: "V L C".
    for word in name.split_whitespace() {
        let letter = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
        match out.last_mut() {
            Some(last) if letter && spelled => last.push_str(word),
            _ => out.push(word.to_string()),
        }
        spelled = letter;
    }
    words(&out.join(" "))
}

fn fit(wanted: &[String], name: &str) -> Option<Fit> {
    let name = words(name);
    if wanted.is_empty() || name.is_empty() {
        return None;
    }
    let together = wanted.concat();
    let length = together.chars().count();
    // "Power Point" and "PowerPoint".
    if name == wanted || name.concat() == together {
        return Some(Fit::Exact);
    }
    let said = wanted.join(" ");
    let full = name.join(" ");
    if let Some(at) = KNOWN.iter().filter(|(names, _)| names.contains(&said.as_str())).find_map(|(_, called)| called.iter().position(|c| *c == full)) {
        return Some(Fit::Known(at));
    }
    if name.starts_with(wanted) {
        return Some(Fit::Begins);
    }
    // "FC25" and "EA SPORTS FC 25", "GHub" and "Logitech G HUB".
    let as_one = || length >= 4 && (2..name.len()).any(|count| name.windows(count).any(|part| part.concat() == together));
    if name.windows(wanted.len()).any(|part| part == wanted) || as_one() {
        return Some(Fit::Inside);
    }
    let mut rest = name.iter();
    if wanted.len() > 1 && wanted.iter().all(|w| rest.any(|n| n == w)) {
        return Some(Fit::Words);
    }
    // A number counts whole: "Final Fantasy 16" is "FF16".
    let initials: String = name.iter().map(|w| if w.starts_with(|c: char| c.is_ascii_digit()) { w.as_str() } else { w.char_indices().nth(1).map_or(w.as_str(), |(end, _)| &w[..end]) }).collect();
    if name.len() >= 3 && length >= 3 && wanted.len() <= 2 && initials.starts_with(&together) {
        return Some(Fit::Initials);
    }
    // Shorter ones begin too many names ("Ein" and "Einstellungen", "Wind" and "Windows"); "Team" is nearly all of "Teams".
    if (length == 4 && name.iter().any(|word| word.starts_with(&together) && word.chars().count() <= 5)) || length >= 5 && (0..name.len()).any(|at| name[at..].join(" ").starts_with(&said) || name[at..].concat().starts_with(&together)) {
        return Some(Fit::Starts);
    }
    for around in [WHAT_IT_IS, MAKERS] {
        let bare: Vec<String> = wanted.iter().filter(|w| !around.contains(&w.as_str())).cloned().collect();
        if bare.is_empty() || bare.len() == wanted.len() {
            continue;
        }
        match fit(&bare, &full) {
            Some(Fit::Exact) => return Some(Fit::Bare(0)),
            Some(Fit::Known(_)) => return Some(Fit::Bare(1)),
            Some(Fit::Begins) => return Some(Fit::Bare(2)),
            // "Windows Mail" isn't "Proton Mail".
            Some(Fit::Inside) if around == WHAT_IT_IS => return Some(Fit::Bare(3)),
            Some(Fit::Bare(how)) => return Some(Fit::Bare(4 + how)),
            _ => {}
        }
    }
    (length >= 5 && full.contains(&said)).then_some(Fit::Within)
}

/// Which of the names is meant by `wanted`, and how sure that is. Of two that fit as well, the
/// shorter: "Paint" before "Paint 3D".
pub fn installed<'a>(wanted: &str, names: impl Iterator<Item = &'a str>) -> Option<(Fit, usize)> {
    let wanted = said_words(wanted);
    names.enumerate().filter_map(|(at, name)| Some((fit(&wanted, name)?, name.chars().count(), at))).min().map(|(fit, _, at)| (fit, at))
}

/// Programs whose process is called something else.
const RUNS_AS: &[(&str, &str)] = &[
    ("mspaint", "Paint"), ("winword", "Word"), ("powerpnt", "PowerPoint"), ("msedge", "Microsoft Edge"), ("chrome", "Google Chrome"), ("firefox", "Mozilla Firefox"), ("opera", "Opera GX"), ("calculatorapp", "Rechner"), ("notepad", "Editor"), ("systemsettings", "Einstellungen"), ("winstore.app", "Microsoft Store"), ("taskmgr", "Task Manager"), ("explorer", "Datei Explorer"),
    ("code", "Visual Studio Code"), ("devenv", "Visual Studio"), ("ms-teams", "Microsoft Teams"), ("olk", "Outlook"), ("photos", "Fotos"), ("windowscamera", "Kamera"), ("obs64", "OBS Studio"), ("snippingtool", "Snipping Tool"), ("leagueclientux", "League of Legends"), ("epicgameslauncher", "Epic Games Launcher"), ("soffice.bin", "LibreOffice"), ("wmplayer", "Windows Media Player"), ("steamwebhelper", "Steam"),
    ("microsoft.media.player", "Medienwiedergabe"), ("acrobat", "Adobe Acrobat Reader"), ("acrord32", "Adobe Acrobat Reader"),
];

/// Whether a program goes by that name, also with its maker's or in full: "Microsoft Word" and
/// "Word" are winword, "VS Code" is code, "Datei-Explorer" explorer. Surely only: "Visual Studio" isn't "Visual Studio Code".
pub fn runs_as(wanted: &str, process: &str) -> bool {
    let wanted = said_words(wanted);
    let known = RUNS_AS.iter().filter(|(runs, _)| *runs == process).map(|(_, name)| *name);
    known.chain([process]).any(|name| matches!(fit(&wanted, name), Some(Fit::Exact | Fit::Known(_) | Fit::Bare(0 | 1))))
}

/// How a window answers to a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Called {
    /// It is that program's.
    Program,
    /// A browser that shows a page of that name.
    Page,
}

/// By the program, or by what the title says it is ("Dokument1 - Word", "Lofi - YouTube – Opera"):
/// whole words only, so that "Schließ ab" closes no "Labor".
pub fn called(wanted: &str, title: &str, process: &str, browser: bool) -> Option<Called> {
    // The desktop itself: closing it asks whether to shut the PC down.
    if process == "explorer" && title == "Program Manager" {
        return None;
    }
    let wanted = said_words(wanted);
    let sure = |name: &str| fit(&wanted, name).is_some_and(|fit| !matches!(fit, Fit::Within | Fit::Initials));
    let known = RUNS_AS.iter().find(|(runs, _)| *runs == process).map(|(_, name)| *name);
    // "Schließ Google" is about a page, not about all of Google Chrome.
    let only_a_page = browser && super::command::site(&wanted.join(" ")).is_some();
    if !only_a_page && (sure(known.unwrap_or(process)) || (known.is_some() && wanted.concat() == process)) {
        return Some(Called::Program);
    }
    if is_a_thing(&wanted.join(" ")) {
        return None;
    }
    // "(3) WhatsApp" has three unread messages.
    let unread = title.strip_prefix('(').and_then(|rest| rest.split_once(") ")).filter(|(count, _)| count.starts_with(|c: char| c.is_ascii_digit()));
    let title = unread.map_or(title, |(_, title)| title).replace(['–', '—', '|', '·'], " - ");
    let mut parts = title.split(" - ").map(str::trim).filter(|part| !part.is_empty());
    // A game's title is its name and nothing else: "GTA 5" is "Grand Theft Auto V".
    if !browser && !title.contains(" - ") && fit(&wanted, &title) == Some(Fit::Initials) {
        return Some(Called::Program);
    }
    if browser {
        let site = super::command::site_in_title(&format!("{title} ({process})"));
        let page = super::command::site(&wanted.join(" ")).or_else(|| page(&wanted.join(" ")));
        return (site.is_some() && site == page || parts.any(|part| fit(&wanted, part) == Some(Fit::Exact))).then_some(Called::Page);
    }
    parts.any(|part| matches!(fit(&wanted, part), Some(Fit::Exact | Fit::Known(_) | Fit::Begins | Fit::Bare(_)))).then_some(Called::Program)
}

/// Which of the windows (title, program, whether that is a browser; the topmost first) goes by this
/// name, and how. The one whose program is called just that, before one that only starts with it:
/// "Paint" is Windows' own, with Paint.NET above it.
pub fn window_called<'a>(wanted: &str, windows: impl Iterator<Item = (&'a str, &'a str, bool)>) -> Option<(usize, Called)> {
    let words = said_words(wanted);
    let rank = |(at, (title, process, browser)): (usize, (&str, &str, bool))| {
        let how = called(wanted, title, process, browser)?;
        let name = RUNS_AS.iter().find(|(runs, _)| *runs == process).map_or(process, |(_, name)| *name);
        let just_that = how == Called::Program && matches!(fit(&words, name), Some(Fit::Exact | Fit::Known(_)));
        Some((how == Called::Page, !just_that, at, how))
    };
    windows.enumerate().filter_map(rank).min_by_key(|(page, other, at, _)| (*page, *other, *at)).map(|(.., at, how)| (at, how))
}

/// Something in the app in front rather than an app: "Öffne den Link" was no wish for
/// "Smartphone-Link", and "Öffne das Video" none for the "Video-Editor".
pub fn is_a_thing(name: &str) -> bool {
    const THINGS: &[&str] = &[
        "link", "links", "datei", "ordner", "bild", "foto", "video", "clip", "projekt", "dokument", "tabelle", "präsentation", "seite", "fenster", "menü", "chat", "nachricht", "tab", "reiter", "anhang", "spiel", "lied", "song", "musik", "wiedergabe", "download", "player", "launcher", "album", "playlist", "liste", "ding", "app", "programm", "anwendung", "artikel", "beitrag", "kommentar",
        "kommentare", "ergebnis", "termin", "post", "film", "notiz", "eintrag", "profil", "kanal", "gruppe", "tür", "auto", "hilfe", "es", "sie", "ihn", "ihr", "er", "das", "dies", "dieses", "hier", "da", "dort", "was", "etwas", "alles", "beide", "eins", "neu", "neues", "mal", "wieder", "ab", "an", "auf", "zu", "nicht",
    ];
    let words = words(name);
    // "Das erste Video", "nächste Seite", "Link oben", "die Drei".
    let which = |w: &str| count::place(w).is_some() || w.bytes().all(|b| b.is_ascii_digit()) || matches!(w, "nächste" | "nächsten" | "nächstes" | "letzte" | "letzten" | "letztes" | "andere" | "anderen" | "anderes" | "neue" | "neuen" | "oben" | "unten" | "links" | "rechts");
    let said: Vec<&str> = words.iter().map(String::as_str).filter(|w| !which(w)).collect();
    said.iter().all(|w| THINGS.contains(w))
}

/// Pages that are asked for like an app: opened if no app of that name is installed.
const PAGES: &[(&[&str], Site)] = &[
    (&["spotify"], Site { name: "Spotify", home: "https://open.spotify.com/", search: Some("spotify:search:{}") }),
    (&["discord"], Site { name: "Discord", home: "https://discord.com/app", search: None }),
    (&["whatsapp", "whatsapp web", "whats app"], Site { name: "WhatsApp", home: "https://web.whatsapp.com/", search: None }),
    (&["telegram"], Site { name: "Telegram", home: "https://web.telegram.org/", search: None }),
    (&["facebook"], Site { name: "Facebook", home: "https://www.facebook.com/", search: Some("https://www.facebook.com/search/top?q={}") }),
    (&["messenger", "facebook messenger"], Site { name: "Messenger", home: "https://www.messenger.com/", search: None }),
    (&["snapchat"], Site { name: "Snapchat", home: "https://web.snapchat.com/", search: None }),
    (&["linkedin", "linked in"], Site { name: "LinkedIn", home: "https://www.linkedin.com/", search: Some("https://www.linkedin.com/search/results/all/?keywords={}") }),
    (&["threads"], Site { name: "Threads", home: "https://www.threads.com/", search: None }),
    (&["outlook", "hotmail"], Site { name: "Outlook", home: "https://outlook.live.com/mail/", search: None }),
    (&["teams", "microsoft teams"], Site { name: "Teams", home: "https://teams.microsoft.com/", search: None }),
    (&["onedrive", "one drive"], Site { name: "OneDrive", home: "https://onedrive.live.com/", search: None }),
    (&["google drive"], Site { name: "Google Drive", home: "https://drive.google.com/", search: Some("https://drive.google.com/drive/search?q={}") }),
    (&["google docs", "google dokumente"], Site { name: "Google Docs", home: "https://docs.google.com/document/", search: None }),
    (&["google tabellen", "google sheets"], Site { name: "Google Tabellen", home: "https://docs.google.com/spreadsheets/", search: None }),
    (&["google präsentationen", "google slides"], Site { name: "Google Präsentationen", home: "https://docs.google.com/presentation/", search: None }),
    (&["google kalender", "google calendar"], Site { name: "Google Kalender", home: "https://calendar.google.com/", search: None }),
    (&["google fotos", "google photos"], Site { name: "Google Fotos", home: "https://photos.google.com/", search: None }),
    (&["google übersetzer", "übersetzer", "google translate"], Site { name: "Google Übersetzer", home: "https://translate.google.com/", search: None }),
    (&["google news"], Site { name: "Google News", home: "https://news.google.com/", search: Some("https://news.google.com/search?q={}") }),
    (&["google earth"], Site { name: "Google Earth", home: "https://earth.google.com/web/", search: None }),
    (&["gemini", "google gemini"], Site { name: "Gemini", home: "https://gemini.google.com/", search: None }),
    (&["perplexity"], Site { name: "Perplexity", home: "https://www.perplexity.ai/", search: None }),
    (&["copilot", "microsoft copilot"], Site { name: "Copilot", home: "https://copilot.microsoft.com/", search: None }),
    (&["deepl", "deep l"], Site { name: "DeepL", home: "https://www.deepl.com/translator", search: None }),
    (&["youtube music"], Site { name: "YouTube Music", home: "https://music.youtube.com/", search: Some("https://music.youtube.com/search?q={}") }),
    (&["youtube studio"], Site { name: "YouTube Studio", home: "https://studio.youtube.com/", search: None }),
    (&["soundcloud", "sound cloud"], Site { name: "SoundCloud", home: "https://soundcloud.com/", search: Some("https://soundcloud.com/search?q={}") }),
    (&["amazon music"], Site { name: "Amazon Music", home: "https://music.amazon.de/", search: None }),
    (&["prime video", "amazon prime", "amazon prime video", "prime"], Site { name: "Prime Video", home: "https://www.primevideo.com/", search: None }),
    (&["disney", "disney plus"], Site { name: "Disney+", home: "https://www.disneyplus.com/", search: None }),
    (&["crunchyroll"], Site { name: "Crunchyroll", home: "https://www.crunchyroll.com/", search: Some("https://www.crunchyroll.com/de/search?q={}") }),
    (&["ard mediathek"], Site { name: "ARD Mediathek", home: "https://www.ardmediathek.de/", search: None }),
    (&["zdf mediathek", "zdf"], Site { name: "ZDF", home: "https://www.zdf.de/", search: None }),
    (&["joyn"], Site { name: "Joyn", home: "https://www.joyn.de/", search: None }),
    (&["gmx"], Site { name: "GMX", home: "https://www.gmx.net/", search: None }),
    (&["t online"], Site { name: "t-online", home: "https://www.t-online.de/", search: None }),
    (&["kahoot"], Site { name: "Kahoot", home: "https://kahoot.it/", search: None }),
    (&["tagesschau"], Site { name: "tagesschau", home: "https://www.tagesschau.de/", search: None }),
    (&["spiegel", "spiegel online"], Site { name: "SPIEGEL", home: "https://www.spiegel.de/", search: None }),
    (&["kicker"], Site { name: "kicker", home: "https://www.kicker.de/", search: None }),
    (&["kleinanzeigen", "ebay kleinanzeigen"], Site { name: "Kleinanzeigen", home: "https://www.kleinanzeigen.de/", search: Some("https://www.kleinanzeigen.de/s-suchanfrage.html?keywords={}") }),
    (&["paypal", "pay pal"], Site { name: "PayPal", home: "https://www.paypal.com/", search: None }),
    (&["zalando"], Site { name: "Zalando", home: "https://www.zalando.de/", search: Some("https://www.zalando.de/catalog/?q={}") }),
    (&["vinted"], Site { name: "Vinted", home: "https://www.vinted.de/", search: Some("https://www.vinted.de/catalog?search_text={}") }),
    (&["ikea"], Site { name: "IKEA", home: "https://www.ikea.com/de/de/", search: Some("https://www.ikea.com/de/de/search/?q={}") }),
    (&["idealo"], Site { name: "idealo", home: "https://www.idealo.de/", search: Some("https://www.idealo.de/preisvergleich/MainSearchProductCategory.html?q={}") }),
    (&["media markt", "mediamarkt"], Site { name: "MediaMarkt", home: "https://www.mediamarkt.de/", search: Some("https://www.mediamarkt.de/de/search.html?query={}") }),
    (&["roblox"], Site { name: "Roblox", home: "https://www.roblox.com/", search: None }),
    (&["canva"], Site { name: "Canva", home: "https://www.canva.com/", search: None }),
    (&["figma"], Site { name: "Figma", home: "https://www.figma.com/", search: None }),
    (&["notion"], Site { name: "Notion", home: "https://www.notion.so/", search: None }),
    (&["trello"], Site { name: "Trello", home: "https://trello.com/", search: None }),
    (&["duolingo"], Site { name: "Duolingo", home: "https://www.duolingo.com/", search: None }),
    (&["steam shop", "steam store"], Site { name: "Steam", home: "https://store.steampowered.com/", search: Some("https://store.steampowered.com/search/?term={}") }),
    (&["play store", "google play", "google play store"], Site { name: "Google Play", home: "https://play.google.com/store", search: Some("https://play.google.com/store/search?q={}") }),
    (&["otto"], Site { name: "OTTO", home: "https://www.otto.de/", search: Some("https://www.otto.de/suche/{}/") }),
    (&["chefkoch"], Site { name: "Chefkoch", home: "https://www.chefkoch.de/", search: Some("https://www.chefkoch.de/rs/s0/{}/Rezepte.html") }),
    (&["bing"], Site { name: "Bing", home: "https://www.bing.com/", search: Some("https://www.bing.com/search?q={}") }),
];

/// The page that goes by that name.
pub fn page(name: &str) -> Option<Site> {
    PAGES.iter().find(|(names, ..)| names.contains(&name)).map(|(_, site)| *site)
}

/// The browser an app is, by its name, and what Windows starts it by.
pub fn browser(app: &str) -> Option<&'static str> {
    let words = words(app);
    if !words.iter().all(|w| matches!(w.as_str(), "google" | "microsoft" | "mozilla" | "gx" | "browser" | "chrome" | "edge" | "firefox" | "opera" | "brave" | "vivaldi")) {
        return None;
    }
    [("chrome", "chrome.exe"), ("edge", "msedge.exe"), ("firefox", "firefox.exe"), ("opera", "opera.exe"), ("brave", "brave.exe"), ("vivaldi", "vivaldi.exe")].iter().find(|(name, _)| words.iter().any(|w| w == name)).map(|(_, program)| *program)
}

/// Whether an app called just like this site is installed. "Google" is the search, whatever else
/// goes by that name, and the Store is one anyway.
pub fn has_its_app<'a>(site: Site, mut apps: impl Iterator<Item = &'a str>) -> bool {
    let wanted = words(site.name);
    !matches!(site.name, "Google" | "Microsoft Store") && apps.any(|app| fit(&wanted, app) == Some(Fit::Exact))
}

/// The pages NOVA can search on.
pub fn pages() -> impl Iterator<Item = Site> {
    PAGES.iter().map(|(_, site)| *site).filter(|site| site.search.is_some())
}

/// Lower case, letters and digits only; "-er" at the end is said and written like "-a".
fn letters(text: &str) -> String {
    let word: String = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    match word.strip_suffix("er") {
        Some(front) if front.chars().count() >= 3 => format!("{front}a"),
        _ => word,
    }
}

/// Letters a German ear writes for one another are one: "Diskort" and "Discord" are the same.
fn plain(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'c' | 'q' | 'g' => 'k',
            'd' => 't',
            'b' => 'p',
            'v' | 'w' => 'f',
            'z' | 'ß' => 's',
            'y' | 'j' | 'ü' => 'i',
            'ä' => 'e',
            'ö' => 'o',
            other => other,
        })
        .collect()
}

/// How a word sounds in German: "paint", "peint" and "pehnt" are all "162".
fn sound(word: &str) -> String {
    let word: Vec<char> = letters(word).chars().map(|c| match c { 'ä' => 'a', 'ö' => 'o', 'ü' => 'u', 'ß' => 's', other => other }).collect();
    let mut codes = String::new();
    for (i, &c) in word.iter().enumerate() {
        let before = i.checked_sub(1).map(|at| word[at]);
        let after = word.get(i + 1).copied();
        let next_is = |set: &str| after.is_some_and(|c| set.contains(c));
        let last_was = |set: &str| before.is_some_and(|c| set.contains(c));
        codes.push_str(match c {
            'a' | 'e' | 'i' | 'j' | 'o' | 'u' | 'y' => "0",
            'h' => "",
            'b' => "1",
            'p' if next_is("h") => "3",
            'p' => "1",
            'd' | 't' if next_is("csz") => "8",
            'd' | 't' => "2",
            'f' | 'v' | 'w' => "3",
            'g' | 'k' | 'q' => "4",
            'c' if i == 0 && next_is("ahkloqrux") => "4",
            'c' if i > 0 && next_is("ahkoqux") && !last_was("sz") => "4",
            'c' => "8",
            'x' if last_was("ckq") => "8",
            'x' => "48",
            'l' => "5",
            'm' | 'n' => "6",
            'r' => "7",
            's' | 'z' => "8",
            digit => return_digit(digit),
        });
    }
    // The same sound twice is one; vowels only count at the start.
    let mut out = String::new();
    let mut last = None;
    for code in codes.chars() {
        if last != Some(code) && (code != '0' || out.is_empty()) {
            out.push(code);
        }
        last = Some(code);
    }
    out
}

/// "7-Zip" and "Paint 3D": digits stand for themselves, away from the sounds.
fn return_digit(c: char) -> &'static str {
    const SIGNS: [&str; 10] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
    c.to_digit(10).map_or("", |d| SIGNS[d as usize])
}

/// The app or game of that list that was meant by `heard`. Starting the wrong one is worse than
/// asking the AI: by the word it is called by, and by the others only if they are long and sound
/// the same. "Starte FIFA" opened the "Event Viewer", and "Öffne die Karte" "Baldur's Gate 3".
pub fn closest_app<'a>(heard: &str, apps: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let called_by = |name: &str, word: &str| {
        let mut words = name.split(|c: char| !c.is_alphanumeric()).map(letters).filter(|w| !w.is_empty() && !matches!(w.as_str(), "the" | "google") && !MAKERS.contains(&w.as_str()));
        // The Store is a page (`SITES`), and "Story" is none.
        words.next().is_some_and(|first| first == word && first != "store") || (word.chars().count().min(letters(heard).chars().count()) >= 6 && sound(word) == sound(heard))
    };
    nearest(heard, apps, &called_by)
}

/// The one of `names` that was meant by `heard`; none if it is no clear case.
pub fn closest<'a>(heard: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    nearest(heard, names, &|_, _| true)
}

/// `counts`: whether this word of a name with several may stand for all of it.
fn nearest<'a>(heard: &str, names: impl Iterator<Item = &'a str>, counts: &dyn Fn(&str, &str) -> bool) -> Option<&'a str> {
    let heard = letters(heard);
    let length = heard.chars().count();
    // Short words sound like too many others.
    if length < 4 {
        return None;
    }
    let its_sound = sound(&heard);
    let by_letters = nearly(length);
    // (letters that differ, the word that matched, the name)
    let mut found: Vec<(usize, String, &'a str)> = Vec::new();
    for name in names {
        let words = name.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(|word| (letters(word), false)).filter(|(word, _)| counts(name, word));
        let best = std::iter::once((letters(name), true))
            .chain(words)
            .filter_map(|(word, whole)| {
                let differ = crate::closing::edit_distance(&plain(&heard), &plain(&word));
                // One word of a longer name has to be nearly the same: "Öffne mein Konto" started
                // "Counter-Strike", and "Öffne Tennis" opened "Microsoft Teams".
                let allowed = match sound(&word) == its_sound {
                    true if whole && length > 4 => length / 2,
                    true => by_letters.max(1),
                    false => by_letters,
                };
                (differ <= allowed).then_some((differ, word))
            })
            .min();
        if let Some((differ, word)) = best {
            found.push((differ, word, name));
        }
    }
    let nearest = found.iter().map(|(differ, ..)| *differ).min()?;
    found.retain(|(differ, ..)| *differ == nearest);
    // "Paint" and "Paint 3D" both answer to "Paint": the plain one. Two different words are no clear case.
    let word = found[0].1.clone();
    found.iter().all(|(_, other, _)| *other == word).then(|| found.iter().map(|(.., name)| *name).min_by_key(|name| name.len())).flatten()
}

/// How many letters of a word that long may be wrong.
fn nearly(length: usize) -> usize {
    [0, 1, 2][usize::from(length >= 5) + usize::from(length >= 8)]
}

/// The page whose name was nearly said. By its letters only: "Öffne die Bibel" sounds like "PayPal"
/// and "Öffne die Bank" like "Bing", and there are too many pages for that.
pub fn closest_page(heard: &str) -> Option<Site> {
    let heard = letters(heard);
    // One letter from "Gmail", and most people's mail is somewhere else.
    if heard == "email" {
        return None;
    }
    let heard = plain(&heard);
    // "Öffne die Story" is no wish for the Store.
    let names = super::command::site_names().filter(|name| *name != "store").chain(PAGES.iter().map(|(names, _)| names[0]));
    let differ = |name: &str| {
        let name = plain(&letters(name));
        let differ = crate::closing::edit_distance(&heard, &name);
        // By the shorter of the two: "Lotto" isn't "Otto".
        (differ <= nearly(heard.chars().count().min(name.chars().count()))).then_some(differ)
    };
    let (_, name) = names.filter_map(|name| Some((differ(name)?, name))).min_by_key(|(differ, _)| *differ)?;
    super::command::site(name).or_else(|| page(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: &[&str] = &["Paint", "Paint 3D", "Spotify", "Discord", "Blender 4.2", "Visual Studio Code", "Wallpaper Engine", "Rechner", "Editor", "Notepad++", "OBS Studio", "Steam", "Opera GX Browser", "7-Zip File Manager", "Excel", "Word"];

    fn meant(heard: &str) -> Option<&'static str> {
        closest_app(heard, APPS.iter().copied())
    }

    /// A Start menu as Windows and its programs fill it, in the order NOVA lists it.
    const GERMAN_11: &[&str] = &[
        "7-Zip File Manager", "Adobe Acrobat", "Adobe Photoshop 2024", "Audacity", "Audiorekorder", "Battle.net", "Blender 4.2", "Copilot", "Discord", "EA", "Editor", "Einstellungen", "Epic Games Launcher", "Excel", "Feedback-Hub", "File Explorer", "Filme & TV", "Fotos", "GeForce NOW", "GitHub Desktop", "Google Chrome", "Internet Explorer", "Kalender", "Kamera", "Kurznotizen", "LibreOffice",
        "Medienwiedergabe", "Microsoft Clipchamp", "Microsoft Edge", "Microsoft Store", "Microsoft Teams", "Microsoft To Do", "Minecraft Launcher", "Nachrichten", "Notepad++", "OBS Studio (64bit)", "OneDrive", "OneNote", "Opera GX Browser", "Outlook", "Outlook (classic)", "Paint", "Paint 3D", "paint.net", "PowerPoint", "Python 3.12 (64-bit)", "Rechner", "Registry Editor",
        "Remote Desktop Connection", "Roblox Player", "Roblox Studio", "Smartphone-Link", "Snipping Tool", "Spotify", "Steam", "Task Manager", "Uhr", "Visual Studio 2022", "Visual Studio Code", "Visual Studio Installer", "VLC media player", "Wallpaper Engine", "Wetter", "WhatsApp", "Windows Media Player Legacy", "Windows-Sicherheit", "Word", "Xbox", "Xbox Game Bar", "Control Panel",
    ];

    fn opens(said: &str, names: &[&'static str]) -> Option<(&'static str, Fit)> {
        installed(said, names.iter().copied()).map(|(fit, at)| (names[at], fit))
    }

    #[test]
    fn an_app_is_found_by_what_people_call_it() {
        for (said, name) in [
            ("rechner", "Rechner"), ("taschenrechner", "Rechner"), ("microsoft word", "Word"), ("microsoft excel", "Excel"), ("power point", "PowerPoint"), ("spotify app", "Spotify"), ("google chrome browser", "Google Chrome"), ("chrome", "Google Chrome"), ("microsoft edge browser", "Microsoft Edge"), ("edge browser", "Microsoft Edge"),
            ("editor", "Editor"), ("notepad plus plus", "Notepad++"), ("notepad", "Notepad++"), ("notepad++", "Notepad++"), ("datei explorer", "File Explorer"), ("explorer", "File Explorer"), ("windows explorer", "File Explorer"), ("dateien", "File Explorer"), ("systemsteuerung", "Control Panel"), ("taskmanager", "Task Manager"), ("vs code", "Visual Studio Code"), ("visual studio", "Visual Studio 2022"),
            ("vlc player", "VLC media player"), ("vlc", "VLC media player"), ("v l c", "VLC media player"), ("o b s", "OBS Studio (64bit)"), ("obs", "OBS Studio (64bit)"), ("teams", "Microsoft Teams"), ("team", "Microsoft Teams"), ("whats app", "WhatsApp"), ("battle.net", "Battle.net"), ("battlenet", "Battle.net"), ("paint", "Paint"), ("paint 3d", "Paint 3D"), ("paint.net", "paint.net"), ("windows paint", "Paint"), ("ea app", "EA"), ("epic games", "Epic Games Launcher"),
            ("minecraft", "Minecraft Launcher"), ("photoshop", "Adobe Photoshop 2024"), ("windows sicherheit", "Windows-Sicherheit"), ("smartphone link", "Smartphone-Link"), ("blender", "Blender 4.2"), ("roblox", "Roblox Player"), ("windows media player", "Medienwiedergabe"), ("wecker", "Uhr"), ("office", "LibreOffice"), ("acrobat", "Adobe Acrobat"), ("sieben zip", "7-Zip File Manager"), ("mspaint.exe", "Paint"),
        ] {
            assert_eq!(opens(said, GERMAN_11).map(|(name, _)| name), Some(name), "{said}");
        }
        // Windows 10 in German: English names, and an "Editor" that would be the wrong one.
        let ten = &["Notepad", "Registry Editor", "Video-Editor", "Snip & Sketch", "Alarme & Uhr", "Paint", "Windows Media Player"];
        assert_eq!(opens("editor", ten).map(|(name, _)| name), Some("Notepad"));
        assert_eq!(opens("uhr", ten).map(|(name, _)| name), Some("Alarme & Uhr"));
        assert_eq!(opens("windows media player", ten).map(|(name, _)| name), Some("Windows Media Player"));
        assert_eq!(opens("rechner", &["Calculator", "Calculator Plus"]).map(|(name, _)| name), Some("Calculator"));
    }

    #[test]
    fn a_game_is_found_by_its_short_name() {
        const GAMES: &[&str] = &["Counter-Strike 2", "Euro Truck Simulator 2", "Fortnite", "Grand Theft Auto V Legacy", "Red Dead Redemption 2", "Factorio", "Portal", "Rust", "Swords of Legends Online", "Tom Clancy's Rainbow Six Siege", "The Witcher 3: Wild Hunt", "EA SPORTS FC™ 25"];
        for (said, name) in [
            ("gta 5", "Grand Theft Auto V Legacy"), ("gta fünf", "Grand Theft Auto V Legacy"), ("gta", "Grand Theft Auto V Legacy"), ("grand theft auto 5", "Grand Theft Auto V Legacy"), ("cs 2", "Counter-Strike 2"), ("cs2", "Counter-Strike 2"), ("counter strike", "Counter-Strike 2"), ("counter strike zwei", "Counter-Strike 2"), ("red dead redemption zwei", "Red Dead Redemption 2"),
            ("ets 2", "Euro Truck Simulator 2"), ("rainbow six", "Tom Clancy's Rainbow Six Siege"), ("witcher", "The Witcher 3: Wild Hunt"), ("witcher 3", "The Witcher 3: Wild Hunt"), ("the witcher 3", "The Witcher 3: Wild Hunt"), ("fort nite", "Fortnite"), ("fc25", "EA SPORTS FC™ 25"), ("fc 25", "EA SPORTS FC™ 25"),
        ] {
            assert_eq!(opens(said, GAMES).map(|(name, _)| name), Some(name), "{said}");
        }
        // "Tor" stands in "Factorio", "Word" in "Swords", and "Kundenportal" ends in "Portal".
        for said in ["tor", "word", "kundenportal", "trust wallet", "es", "die"] {
            assert_eq!(opens(said, GAMES), None, "{said}");
        }
    }

    #[test]
    fn a_part_of_a_word_is_no_name() {
        // "Es" stands in "Epic Games", "Team" in "Steam", "Shop" in "Photoshop", "Tor" in "Editor".
        for said in ["es", "tor", "shop", "pad", "ein", "google kalender", "windows mail", "pinterest", "haus", "", "c"] {
            assert_eq!(opens(said, GERMAN_11), None, "{said}");
        }
        assert_eq!(opens("team", &["Steam"]), None);
    }

    #[test]
    fn what_is_in_front_is_no_app() {
        for said in ["link", "video", "ersten link", "zweite video", "es", "bild", "datei", "menü", "3", "nächste seite", "neue fenster"] {
            assert!(is_a_thing(said), "{said}");
        }
        for said in ["paint", "video editor", "uhr", "fotos", "spiel minecraft", "7 zip"] {
            assert!(!is_a_thing(said), "{said}");
        }
    }

    #[test]
    fn a_window_is_found_by_its_program_or_by_its_page() {
        use Called::*;
        for (said, title, process, browser, meant) in [
            ("paint", "Unbenannt – Paint", "mspaint", false, Some(Program)), ("word", "Dokument1 - Word", "winword", false, Some(Program)), ("rechner", "Rechner", "calculatorapp", false, Some(Program)), ("editor", "Notizen.txt – Editor", "notepad", false, Some(Program)), ("notepad", "Notizen.txt – Editor", "notepad", false, Some(Program)),
            ("discord", "Freunde - Discord", "discord", false, Some(Program)), ("chrome", "Lofi - YouTube - Google Chrome", "chrome", true, Some(Program)), ("teams", "Chat | Microsoft Teams", "ms-teams", false, Some(Program)), ("vs code", "main.rs - Visual Studio Code", "code", false, Some(Program)), ("obs", "OBS 30.1", "obs64", false, Some(Program)), ("downloads", "Downloads - Datei-Explorer", "explorer", false, Some(Program)),
            ("minecraft", "Minecraft 1.21.4", "javaw", false, Some(Program)), ("task manager", "Task-Manager", "taskmgr", false, Some(Program)), ("einstellungen", "Einstellungen", "systemsettings", false, Some(Program)), ("edge", "Neuer Tab - Persönlich – Microsoft Edge", "msedge", true, Some(Program)),
            // One page among others: its browser stays.
            ("youtube", "Lofi - YouTube - Google Chrome", "chrome", true, Some(Page)), ("amazon", "Amazon.de: sneaker - Google Chrome", "chrome", true, Some(Page)), ("whatsapp", "WhatsApp - Google Chrome", "chrome", true, Some(Page)), ("whatsapp", "(3) WhatsApp - Google Chrome", "chrome", true, Some(Page)),
            // Only letters or a word in it.
            ("ab", "Labor", "winword", false, None), ("mund", "Rotmund.docx - Word", "winword", false, None), ("team", "Steam", "steam", false, None), ("word", "WordPress installieren - Google Chrome", "chrome", true, None), ("discord", "Discord herunterladen - Google Suche - Google Chrome", "chrome", true, None),
            ("gta", "Grand Theft Auto V", "gta5", false, Some(Program)), ("g t a 5", "Grand Theft Auto V", "gta5", false, Some(Program)), ("o b s", "OBS 30.1", "obs64", false, Some(Program)), ("sie", "Super Idle Empire", "game", false, None),
            ("google", "Katzen - Google Suche - Google Chrome", "chrome", true, Some(Page)), ("google", "Lofi - YouTube - Google Chrome", "chrome", true, None), ("google chrome", "Lofi - YouTube - Google Chrome", "chrome", true, Some(Program)),
            ("explorer", "Program Manager", "explorer", false, None), ("explorer", "Downloads - Datei-Explorer", "explorer", false, Some(Program)),
            ("sie", "Sie haben Post - Word", "winword", false, None), ("video", "Video.mp4 - VLC media player", "vlc", false, None), ("spotify", "Freunde - Discord", "discord", false, None),
        ] {
            assert_eq!(called(said, title, process, browser), meant, "{said}: {title}");
        }
    }

    #[test]
    fn of_several_windows_the_one_called_just_that_is_meant() {
        use Called::*;
        let windows = [
            ("Unbenannt - paint.net v5.1", "paintdotnet", false), ("Discord Bot bauen - YouTube - Google Chrome", "chrome", true), ("Notizen.txt – Editor", "notepad", false), ("Schnitt – Video-Editor", "videoeditor", false), ("Rechner", "calculatorapp", false), ("main.rs - NOVA - Visual Studio Code", "code", false), ("Task-Manager", "taskmgr", false), ("Unbenannt - Paint", "mspaint", false), ("Minecraft 1.21.4", "javaw", false), ("Minecraft Launcher", "minecraftlauncher", false), ("Rechnung.pdf - Adobe Acrobat Reader (64-bit)", "acrobat", false),
        ];
        for (said, meant) in [
            ("paint", Some((7, Program))), ("paint.net", Some((0, Program))), ("editor", Some((2, Program))), ("taschenrechner", Some((4, Program))), ("vs code", Some((5, Program))), ("task manager", Some((6, Program))), ("minecraft", Some((8, Program))), ("adobe reader", Some((10, Program))), ("chrome", Some((1, Program))), ("youtube", Some((1, Page))),
            // A page about it isn't the program, which may have no window.
            ("discord", None), ("spotify", None),
        ] {
            assert_eq!(window_called(said, windows.iter().copied()), meant, "{said}");
        }
    }

    #[test]
    fn pages_are_found_by_name() {
        assert_eq!(page("facebook").map(|page| page.name), Some("Facebook"));
        assert_eq!(page("paint"), None);
        assert!(PAGES.iter().all(|(_, page)| page.home.starts_with("https://") && url::Url::parse(page.home).is_ok() && page.search.is_none_or(|search| search.contains("{}"))));
    }

    #[test]
    fn sounds_as_in_german() {
        assert_eq!(sound("Paint"), "162");
        assert_eq!(sound("Peint"), sound("Paint"));
        assert_eq!(sound("Müller-Lüdenscheidt"), "65752682");
        assert_eq!(sound("Wikipedia"), "3412");
    }

    #[test]
    fn finds_what_was_meant() {
        for (heard, name) in [("Peint", "Paint"), ("Pehnt", "Paint"), ("Pint", "Paint"), ("Bludenz", ""), ("Spotifei", "Spotify"), ("Diskord", "Discord"), ("Diskort", "Discord"), ("Blända", "Blender 4.2"), ("Blenda", "Blender 4.2"), ("Wallpaper Enschin", ""), ("Wallpaper Enginge", "Wallpaper Engine"), ("Stiem", "Steam"), ("Exel", "Excel"), ("Wort", "Word"), ("Opra", "Opera GX Browser")] {
            assert_eq!(meant(heard), (!name.is_empty()).then_some(name), "{heard}");
        }
    }

    #[test]
    fn a_page_goes_to_the_browser_that_was_just_opened() {
        for (app, program) in [("Google Chrome", Some("chrome.exe")), ("Microsoft Edge", Some("msedge.exe")), ("Firefox", Some("firefox.exe")), ("Opera GX Browser", Some("opera.exe")), ("Chrome Remote Desktop", None), ("Paint", None), ("Microsoft Store", None), ("", None)] {
            assert_eq!(browser(app), program, "{app}");
        }
    }

    #[test]
    fn the_app_of_a_site_is_meant_if_it_is_installed() {
        let site = |name: &str| super::super::command::site(name).unwrap();
        let apps = ["ChatGPT", "Netflix", "GitHub Desktop", "Google", "Google Chrome", "Microsoft Store", "Karten", "Twitch Studio"];
        for (name, has) in [("chat gpt", true), ("netflix", true), ("github", false), ("google", false), ("store", false), ("karten", false), ("twitch", false), ("youtube", false)] {
            assert_eq!(has_its_app(site(name), apps.iter().copied()), has, "{name}");
        }
    }

    #[test]
    fn everyday_words_that_sound_like_a_part_of_a_name_open_nothing() {
        let names = ["Counter-Strike 2", "Microsoft Teams", "Epic Games Launcher", "Zoom Workplace", "Docker Desktop", "Sticky Notes", "Windows Fax and Scan", "Xbox Game Bar", "Uhr", "Red Dead Redemption 2"];
        for heard in ["Konto", "Tennis", "Gemüse", "Sommer", "Decke", "Stecker", "Schnee", "Chemie", "Jahr", "Theater"] {
            assert_eq!(closest(heard, names.iter().copied()), None, "{heard}");
            assert_eq!(closest_app(heard, names.iter().copied()), None, "{heard}");
        }
        for heard in ["Bibel", "Bank", "Küche", "Terrasse", "Konto", "Schule"] {
            assert_eq!(closest_page(heard), None, "{heard}");
        }
        for (heard, page) in [("Pinterist", "Pinterest"), ("Redit", "Reddit"), ("Instagramm", "Instagram"), ("Wikipedija", "Wikipedia")] {
            assert_eq!(closest_page(heard).map(|page| page.name), Some(page), "{heard}");
        }
    }

    #[test]
    fn a_word_that_sounds_like_the_second_of_a_name_starts_no_app() {
        let apps = [
            "Baldur's Gate 3", "Euro Truck Simulator 2", "Event Viewer", "Google Chrome", "HP Smart", "Microsoft Edge", "Microsoft Store", "MSI Afterburner", "MSI Center", "ODBC Data Sources (64-bit)", "Opera GX Browser", "Razer Synapse", "Steps Recorder", "System Information", "The Witcher 3: Wild Hunt", "Windows Media Player Legacy", "Blender 4.2",
        ];
        for heard in ["FIFA", "Karte", "Druck", "Start", "Story", "Kinder", "Dota", "Hund", "Reporter", "Informationen", "Planer"] {
            assert_eq!(closest_app(heard, apps.iter().copied()), None, "{heard}");
        }
        for (heard, name) in [("Blända", "Blender 4.2"), ("Opra", "Opera GX Browser"), ("Afterbörner", "MSI Afterburner"), ("Synaps", "Razer Synapse"), ("Witscher", "The Witcher 3: Wild Hunt")] {
            assert_eq!(closest_app(heard, apps.iter().copied()), Some(name), "{heard}");
        }
        assert_eq!((closest_page("Lotto"), closest_page("Story"), closest_page("E-Mail")), (None, None, None));
    }

    #[test]
    fn windows_own_tools_are_found_by_their_german_names() {
        let files = ["Character Map", "Control Panel", "Disk Cleanup", "Event Viewer", "Narrator", "On-Screen Keyboard", "Resource Monitor", "services", "Solitaire & Casual Games", "Task Scheduler", "Remotehilfe"];
        for (said, name) in [("zeichentabelle", "Character Map"), ("datenträgerbereinigung", "Disk Cleanup"), ("ereignisanzeige", "Event Viewer"), ("aufgabenplanung", "Task Scheduler"), ("dienste", "services"), ("bildschirmtastatur", "On-Screen Keyboard"), ("solitär", "Solitaire & Casual Games"), ("remotehilfe", "Remotehilfe")] {
            assert_eq!(opens(said, &files).map(|(name, _)| name), Some(name), "{said}");
        }
        // "Öffne die Hilfe" is the one of the program in front.
        assert!(is_a_thing("hilfe") && !is_a_thing("remotehilfe"));
    }

    #[test]
    fn other_words_open_nothing() {
        for heard in ["Musik", "Haus", "Pinterest", "das", "Tor", "Fenster", "Bild", "Minecraft", ""] {
            assert_eq!(meant(heard), None, "{heard}");
        }
    }

    #[test]
    fn a_program_is_known_by_its_full_name() {
        for (wanted, process) in [("microsoft word", "winword"), ("Word", "winword"), ("VS Code", "code"), ("Datei-Explorer", "explorer"), ("Windows Explorer", "explorer"), ("Windows Terminal", "windowsterminal"), ("Microsoft Excel", "excel"), ("Opera GX", "opera"), ("Rechner", "calculatorapp")] {
            assert!(runs_as(wanted, process), "{wanted}");
        }
        for (wanted, process) in [("Word", "wordpad"), ("Visual Studio", "code"), ("Microsoft", "winword"), ("paint.net", "mspaint"), ("EA", "steam"), ("Post", "olk")] {
            assert!(!runs_as(wanted, process), "{wanted}");
        }
    }
}
