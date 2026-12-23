//! What NOVA AI understands without an AI provider: finding files, opening
//! results and apps. Everything else explains how to connect a provider.


#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    Search(String),
    /// "open the third one" — 1-based index into the last results.
    OpenResult(usize),
    /// "show the folder of the second one".
    RevealResult(usize),
    /// "open Spotify" — an app, or else a file by that name.
    Open(String),
    LookAtScreen,
    /// "lauter" — an action of the media_control tool.
    Media(&'static str),
    /// "spiele Entspannungsmusik".
    Spotify(String),
    /// "spiel lofi hip hop auf youtube".
    YouTube(String),
    /// "suche im Internet nach Kinoprogramm".
    WebSearch(String),
    /// "neue Aufgabe Müll rausbringen".
    AddTask(String),
    /// "wie spät ist es".
    Clock,
    /// "welcher Tag ist heute".
    Today,
    Greeting,
    Help,
    Unknown,
}

/// Whole requests about what's playing.
const MEDIA: &[(&str, &str)] = &[
    ("pause", "pause"), ("pausiere", "pause"), ("musik aus", "pause"), ("musik stoppen", "pause"), ("stopp die musik", "pause"), ("stop the music", "pause"),
    ("play", "play"), ("weiterspielen", "play"), ("spiel weiter", "play"), ("spiele weiter", "play"), ("musik an", "play"), ("resume", "play"),
    ("nächster titel", "next"), ("nächstes lied", "next"), ("nächster song", "next"), ("überspringen", "next"), ("next song", "next"), ("next track", "next"), ("skip", "next"),
    ("vorheriger titel", "previous"), ("voriges lied", "previous"), ("previous song", "previous"), ("previous track", "previous"),
    ("lauter", "volume_up"), ("louder", "volume_up"), ("leiser", "volume_down"), ("quieter", "volume_down"),
    ("stumm", "mute"), ("mute", "mute"), ("ton aus", "mute"), ("ton an", "unmute"), ("unmute", "unmute"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

const GERMAN_HINTS: &[&str] = &[
    "finde", "such", "öffne", "oeffne", "starte", "zeig", "meine", "mein", "bitte", "kannst", "du", "ich", "der", "die", "das", "wo ", "ist", "hallo",
    "bildschirm", "ordner", "datei", "erste", "zweite", "dritte", "schau", "hilfe", "danke",
];

pub fn language(text: &str) -> Lang {
    // NOVA talks German. English only when the words clearly are: a short or
    // badly heard request ("Hello", "Nova") stays German.
    let lower = format!(" {} ", text.to_lowercase());
    let has = |h: &str| lower.contains(&format!(" {h}")) || lower.contains(&format!("{h} "));
    let german = text.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü']) || GERMAN_HINTS.iter().any(|h| has(h));
    let english = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| ENGLISH_HINTS.contains(w))
        .count();
    if !german && english >= 2 {
        Lang::En
    } else {
        Lang::De
    }
}

const ENGLISH_HINTS: &[&str] = &[
    "the", "my", "what", "what's", "how", "please", "can", "could", "you", "find", "open", "show", "where", "is", "it", "me", "time", "today", "help",
    "thanks", "file", "folder", "screen", "play", "search", "for",
];

const ORDINALS: &[(&str, usize)] = &[
    ("first", 1), ("second", 2), ("third", 3), ("fourth", 4), ("fifth", 5), ("sixth", 6), ("seventh", 7), ("eighth", 8), ("ninth", 9), ("tenth", 10),
    ("last", usize::MAX), ("erste", 1), ("ersten", 1), ("zweite", 2), ("zweiten", 2), ("dritte", 3), ("dritten", 3), ("vierte", 4), ("vierten", 4),
    ("fünfte", 5), ("fünften", 5), ("sechste", 6), ("siebte", 7), ("achte", 8), ("neunte", 9), ("zehnte", 10), ("letzte", usize::MAX),
    ("letzten", usize::MAX),
];

fn ordinal(words: &[&str]) -> Option<usize> {
    for (i, w) in words.iter().enumerate() {
        if let Some((_, n)) = ORDINALS.iter().find(|(o, _)| o == w) {
            return Some(*n);
        }
        // "number 3", "nummer 3", "#3", "3."
        let digits = w.trim_start_matches('#').trim_end_matches('.');
        if let Ok(n) = digits.parse::<usize>() {
            let previous = i.checked_sub(1).map(|p| words[p]);
            if (1..=50).contains(&n) && (words.len() <= 3 || matches!(previous, Some("number" | "nummer" | "nr" | "nr." | "result" | "ergebnis" | "open" | "öffne"))) {
                return Some(n);
            }
        }
    }
    None
}

/// "Hey NOVA, find my LEGO project" → Search("LEGO project").
pub fn parse(text: &str) -> Intent {
    let mut cleaned = text.trim().trim_end_matches(['.', '!', '?']).to_string();
    for prefix in ["hey nova", "hallo nova", "hi nova", "ok nova", "nova"] {
        if cleaned.to_lowercase().starts_with(prefix) {
            cleaned = cleaned[prefix.len()..].trim_start_matches([',', ' ', ':']).to_string();
            break;
        }
    }
    let lower = cleaned.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() || ["hi", "hello", "hallo", "hey", "servus", "moin", "guten tag"].contains(&lower.as_str()) {
        return Intent::Greeting;
    }
    if ["help", "hilfe", "what can you do", "was kannst du"].iter().any(|h| lower.starts_with(h)) {
        return Intent::Help;
    }
    // Whole questions only: "wie spät ist es in Tokio" needs an AI.
    const CLOCK: &[&str] = &["wie spät ist es", "wie spät ist es gerade", "wie spät ist es jetzt", "wie spät", "wie spät haben wir", "wie viel uhr ist es", "wieviel uhr ist es", "uhrzeit", "what time is it", "what's the time", "what is the time"];
    const TODAY: &[&str] = &["welcher tag ist heute", "welchen tag haben wir heute", "welches datum ist heute", "welches datum haben wir heute", "der wievielte ist heute", "den wievielten haben wir heute", "what day is it", "what day is it today", "what's the date", "what is the date today"];
    let plain = lower.strip_prefix("bitte ").or_else(|| lower.strip_prefix("sag mir bitte ")).or_else(|| lower.strip_prefix("sag mal ")).or_else(|| lower.strip_prefix("sag mal, ")).unwrap_or(&lower);
    if CLOCK.contains(&plain) {
        return Intent::Clock;
    }
    if TODAY.contains(&plain) {
        return Intent::Today;
    }
    if ["screen", "bildschirm", "screenshot"].iter().any(|k| lower.contains(k)) && ["look", "schau", "see", "sieh", "analy", "take", "mach"].iter().any(|k| lower.contains(k)) {
        return Intent::LookAtScreen;
    }
    let polite = lower.strip_prefix("bitte ").unwrap_or(&lower);
    if let Some((_, action)) = MEDIA.iter().find(|(phrase, _)| *phrase == polite) {
        return Intent::Media(*action);
    }
    // Only at the start: "das spiel" further along is about something else.
    let original = cleaned.get(lower.len() - polite.len()..).unwrap_or(&cleaned);
    for verb in ["spiele ", "spiel ", "play "] {
        if polite.starts_with(verb) {
            if let Some(found) = find_after(original, verb).and_then(|query| to_play(&query)) {
                return found;
            }
        }
    }
    for verb in ["google ", "googel "] {
        if polite.starts_with(verb) {
            if let Some(query) = original.get(verb.len()..).map(str::trim).filter(|q| !q.is_empty()) {
                return Intent::WebSearch(query.to_string());
            }
        }
    }
    const WEB: &[&str] = &["suche im internet nach ", "such im internet nach ", "suche im web nach ", "suche online nach ", "search the web for ", "search the internet for ", "search online for "];
    for verb in WEB {
        if let Some(rest) = find_after(&cleaned, verb) {
            return Intent::WebSearch(rest);
        }
    }
    const NEW_TASK: &[&str] = &["neue aufgabe: ", "neue aufgabe ", "aufgabe hinzufügen: ", "aufgabe hinzufügen ", "new task: ", "new task ", "add a task: ", "add a task ", "add task: ", "add task "];
    for verb in NEW_TASK {
        if let Some(rest) = find_after(&cleaned, verb) {
            return Intent::AddTask(rest);
        }
    }
    let refers_to_result = words.iter().any(|w| ["one", "result", "file", "eine", "ergebnis", "datei", "das", "die", "den"].contains(w)) || words.len() <= 3;
    if let Some(n) = ordinal(&words).filter(|_| refers_to_result) {
        if ["folder", "ordner", "explorer", "location", "speicherort"].iter().any(|k| lower.contains(k)) {
            return Intent::RevealResult(n);
        }
        if ["open", "öffne", "oeffne", "show", "zeig", "nimm", "take"].iter().any(|k| lower.contains(k)) || words.len() <= 3 {
            return Intent::OpenResult(n);
        }
    }
    const SEARCH: &[&str] = &[
        "where is ", "where are ", "search for ", "look for ", "find ", "search ", "wo ist ", "wo sind ", "suche nach ", "such nach ", "suche ", "such ",
        "finde ", "find mir ", "zeig mir ", "zeige mir ",
    ];
    for verb in SEARCH {
        if let Some(rest) = find_after(&cleaned, verb) {
            return Intent::Search(rest);
        }
    }
    const OPEN: &[&str] = &["open ", "start ", "launch ", "run ", "öffne ", "oeffne ", "starte ", "mach ", "öffnen ", "starten "];
    for verb in OPEN {
        if let Some(rest) = find_after(&cleaned, verb) {
            let rest = rest.trim_end_matches(" auf").trim_end_matches(" for me").trim_end_matches(" für mich").to_string();
            return Intent::Open(rest);
        }
    }
    Intent::Unknown
}

/// What to play, and where. None: nothing to look for by name ("das erste Video", "was anderes").
fn to_play(query: &str) -> Option<Intent> {
    // Lower case for the letters all these words are made of, so every place stays where it is.
    let ends = |text: &str, tails: &[&str]| tails.iter().find(|tail| text.to_ascii_lowercase().ends_with(**tail)).map(|tail| text[..text.len() - tail.len()].trim().to_string());
    let begins = |text: &str, heads: &[&str]| heads.iter().find(|head| text.to_ascii_lowercase().starts_with(**head)).map(|head| text[head.len()..].trim().to_string());
    let mut query = ends(query, &[" ab"]).unwrap_or_else(|| query.to_string());
    let mut youtube = false;
    // "Spiel endlich Drake", "Spiel doch einfach Lofi."
    while let Some(rest) = begins(&query, &["endlich ", "jetzt ", "doch ", "einfach "]) {
        query = rest;
    }
    // "Lofi auf YouTube", "auf YouTube Lofi".
    if let Some(rest) = ends(&query, &[" auf youtube", " bei youtube", " on youtube"]).or_else(|| begins(&query, &["auf youtube ", "bei youtube "])) {
        (query, youtube) = (rest, true);
    } else if let Some(rest) = ends(&query, &[" auf spotify", " bei spotify", " in spotify", " on spotify"]).or_else(|| begins(&query, &["auf spotify ", "bei spotify ", "in spotify "])) {
        query = rest;
    }
    // "Was von Drake" is Drake.
    if let Some(rest) = begins(&query, &["was von ", "etwas von ", "irgendwas von ", "ein lied von ", "einen song von ", "musik von ", "lieder von ", "songs von ", "das lied ", "den song ", "den titel "]) {
        query = rest;
    }
    let lower = query.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    // "Spiel Drake und mach lauter": more than a title.
    if words.windows(2).any(|pair| pair[0].trim_end_matches(',') == "aber" || (pair[0] == "und" && matches!(pair[1], "mach" | "stell" | "öffne" | "such" | "dann" | "geh" | "zeig" | "klick" | "schließ" | "scroll" | "minimier" | "dreh"))) {
        return None;
    }
    // "Spiel später Drake", "Spiel Drake um 5 Uhr": not now.
    if matches!(words.as_slice(), ["später" | "nachher" | "morgen", _, ..] | [.., _, "später" | "nachher"]) || words.windows(3).any(|w| (w[0] == "um" && w[2] == "uhr") || (w[0] == "in" && matches!(w[2], "minuten" | "stunden"))) {
        return None;
    }
    // "Spiel Stranger Things auf Netflix", "Spiel Lofi auf dem Handy": somewhere else.
    const ELSEWHERE: &[&str] = &["netflix", "disney", "prime", "amazon", "twitch", "soundcloud", "deezer", "tidal", "handy", "tablet", "fernseher", "browser"];
    if words.windows(3).any(|w| matches!(w[0], "auf" | "bei" | "im" | "am") && (ELSEWHERE.contains(&w[1]) || ELSEWHERE.contains(&w[2]))) || matches!(words.as_slice(), [.., "auf" | "bei" | "im" | "am", place] if ELSEWHERE.contains(place)) {
        return None;
    }
    // A film or a clip isn't on Spotify.
    if let Some(rest) = begins(&query, &["ein video von ", "videos von ", "ein video über ", "videos über ", "ein youtube video von "]) {
        return Some(Intent::YouTube(rest));
    }
    if words.is_empty() || matches!(lower.as_str(), "endlich" | "los" | "musik" | "irgendwas" | "irgendeine musik" | "ein lied" | "einen song" | "lieder" | "was" | "etwas" | "was vor" | "etwas vor" | "ein lied vor" | "musik vor" | "ab" | "es" | "das" | "das lied" | "den song" | "den titel" | "die musik" | "etwas musik" | "bisschen musik" | "ein bisschen musik" | "music" | "some music" | "the music" | "the song") {
        return Some(Intent::Media("play")).filter(|_| !youtube);
    }
    // What stands on the screen, was on just now, or is the user's own: a search finds something else.
    let refers = match words.as_slice() {
        ["dieses" | "diesen" | "diese" | "mit" | "beenden" | "weiter" | "nochmal" | "wieder" | "nicht" | "nichts" | "und" | "des", ..] | ["keine" | "kein", "musik" | "lieder" | "lied" | "song" | "video" | "videos", ..] | ["was" | "etwas", "anderes" | "neues" | "ruhiges" | "schnelles" | "lustiges", ..] | [.., "nochmal" | "nochmals" | "vorne" | "vorn" | "mit"] | ["vorbei" | "aus" | "fertig" | "leiser" | "lauter"] | ["zu", "ende"] | ["eine", "runde", ..] | ["ein", "youtube", "video"] => true,
        ["das" | "den" | "die", which, ..] => matches!(*which, "video" | "spiel" | "film" | "nächste" | "vorherige" | "andere" | "gleiche") || ORDINALS.iter().any(|(ordinal, _)| ordinal == which),
        ["mein" | "meine" | "meinen", what, ..] => ["playlist", "musik", "lieder", "lieblings"].iter().any(|own| what.starts_with(own)),
        _ => false,
    };
    (!refers).then(|| if youtube { Intent::YouTube(query) } else { Intent::Spotify(query) })
}

/// Text after `verb` (case-insensitive), without filler like "my" or "bitte".
fn find_after(text: &str, verb: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let at = if lower.starts_with(verb) { 0 } else { lower.find(&format!(" {verb}")).map(|i| i + 1)? };
    // Lower case can change a text's length ("İ"): the position then only fits the lower-case text.
    let rest = if lower.len() == text.len() { text.get(at + verb.len()..)? } else { &lower[at + verb.len()..] };
    let fillers = ["bitte", "please", "mal", "kurz", "for me", "mir"];
    let rest: Vec<&str> = rest.split_whitespace().filter(|w| !fillers.contains(&w.to_lowercase().as_str())).collect();
    let rest = rest.join(" ");
    (!rest.trim().is_empty()).then(|| rest.trim().to_string())
}

/// `hour` and `minute` as the PC's clock shows them.
pub fn clock(lang: Lang, hour: u16, minute: u16) -> String {
    match lang {
        Lang::De => format!("Es ist {hour}:{minute:02} Uhr."),
        Lang::En => format!("It's {hour}:{minute:02}."),
    }
}

/// `weekday` counts from Sunday = 0, `month` from January = 1, like Windows does.
pub fn today(lang: Lang, weekday: u16, day: u16, month: u16, year: u16) -> String {
    const DAYS: [(&str, &str); 7] = [("Sonntag", "Sunday"), ("Montag", "Monday"), ("Dienstag", "Tuesday"), ("Mittwoch", "Wednesday"), ("Donnerstag", "Thursday"), ("Freitag", "Friday"), ("Samstag", "Saturday")];
    const MONTHS: [(&str, &str); 12] = [
        ("Januar", "January"), ("Februar", "February"), ("März", "March"), ("April", "April"), ("Mai", "May"), ("Juni", "June"),
        ("Juli", "July"), ("August", "August"), ("September", "September"), ("Oktober", "October"), ("November", "November"), ("Dezember", "December"),
    ];
    let (day_de, day_en) = DAYS[usize::from(weekday) % 7];
    let (month_de, month_en) = MONTHS[usize::from(month.clamp(1, 12)) - 1];
    match lang {
        Lang::De => format!("Heute ist {day_de}, der {day}. {month_de} {year}."),
        Lang::En => format!("Today is {day_en}, {day} {month_en} {year}."),
    }
}

pub fn no_provider(lang: Lang) -> &'static str {
    match lang {
        Lang::De => "Dafür brauche ich ein KI-Modell. Verbinde einen Anbieter unter Einstellungen → KI-Anbieter (Anthropic, OpenAI oder Gemini). Ohne KI kann ich Dateien finden und Apps öffnen – zum Beispiel: „Finde meine LEGO-Berechnung“ oder „Öffne Spotify“.",
        Lang::En => "I need an AI model for that. Connect a provider in Settings → AI providers (Anthropic, OpenAI or Gemini). Without one I can still find files and open apps — try “Find my LEGO calculation” or “Open Spotify”.",
    }
}

pub fn greeting(lang: Lang) -> &'static str {
    match lang {
        Lang::De => "Hallo! Ich bin NOVA. Ich kann Dateien finden, Apps öffnen, Dokumente erstellen und – mit Erlaubnis – auf deinen Bildschirm schauen. Was kann ich tun?",
        Lang::En => "Hi! I'm NOVA. I can find files, open apps, create documents and — with your permission — look at your screen. What can I do for you?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_that_change_length_in_lower_case_dont_crash_it() {
        assert_eq!(find_after("İ find ü", "find "), Some("ü".into()));
        assert_eq!(find_after("ẞ öffne Spotify", "öffne "), Some("spotify".into()));
    }

    #[test]
    fn tells_the_time_and_the_day() {
        assert_eq!(parse("Hey NOVA, wie spät ist es?"), Intent::Clock);
        assert_eq!(parse("Sag mir bitte wie spät ist es"), Intent::Clock);
        assert_eq!(parse("What time is it?"), Intent::Clock);
        assert_eq!(parse("Welcher Tag ist heute?"), Intent::Today);
        // Somewhere else is a question for an AI, not for this PC's clock.
        assert_eq!(parse("Wie spät ist es in Tokio?"), Intent::Unknown);
        assert_eq!(language("Wie spät ist es?"), Lang::De);
        assert_eq!(clock(Lang::De, 9, 5), "Es ist 9:05 Uhr.");
        assert_eq!(today(Lang::De, 3, 16, 12, 2026), "Heute ist Mittwoch, der 16. Dezember 2026.");
        assert_eq!(today(Lang::En, 0, 1, 3, 2026), "Today is Sunday, 1 March 2026.");
    }

    #[test]
    fn recognizes_searches_in_both_languages() {
        assert_eq!(parse("Hey NOVA, find my LEGO calculation"), Intent::Search("my LEGO calculation".into()));
        assert_eq!(parse("Finde bitte meine LEGO-Berechnung"), Intent::Search("meine LEGO-Berechnung".into()));
        assert_eq!(parse("Wo ist das Bild von meinem Hogwarts-Schloss?"), Intent::Search("das Bild von meinem Hogwarts-Schloss".into()));
        assert_eq!(parse("search for the PDF about my 3D printer"), Intent::Search("the PDF about my 3D printer".into()));
    }

    #[test]
    fn recognizes_follow_ups_on_results() {
        assert_eq!(parse("Open the third one"), Intent::OpenResult(3));
        assert_eq!(parse("Öffne die zweite"), Intent::OpenResult(2));
        assert_eq!(parse("öffne nummer 4"), Intent::OpenResult(4));
        assert_eq!(parse("zeig mir den Ordner der ersten Datei"), Intent::RevealResult(1));
        assert_eq!(parse("die letzte"), Intent::OpenResult(usize::MAX));
    }

    #[test]
    fn recognizes_music_web_and_tasks() {
        assert_eq!(parse("Lauter"), Intent::Media("volume_up"));
        assert_eq!(parse("Hey NOVA, nächster Titel"), Intent::Media("next"));
        assert_eq!(parse("bitte pause!"), Intent::Media("pause"));
        assert_eq!(parse("Spiele Entspannungsmusik"), Intent::Spotify("Entspannungsmusik".into()));
        assert_eq!(parse("Nova, spiel bitte Daft Punk auf Spotify ab"), Intent::Spotify("Daft Punk".into()));
        assert_eq!(parse("play Daft Punk on Spotify"), Intent::Spotify("Daft Punk".into()));
        assert_eq!(parse("Suche im Internet nach Kino Köln"), Intent::WebSearch("Kino Köln".into()));
        assert_eq!(parse("google Wetter Köln"), Intent::WebSearch("Wetter Köln".into()));
        assert_eq!(parse("Neue Aufgabe: Müll rausbringen"), Intent::AddTask("Müll rausbringen".into()));
        assert_eq!(parse("add task call Sam"), Intent::AddTask("call Sam".into()));
        for said in ["Spiel auf YouTube Lofi", "Spiel Lofi bei YouTube", "Spiel Lofi auf YouTube ab"] {
            assert_eq!(parse(said), Intent::YouTube("Lofi".into()), "{said}");
        }
        assert_eq!(parse("Spiel ein Video von MrBeast"), Intent::YouTube("MrBeast".into()));
        assert_eq!(parse("Spiel mir was von Drake"), Intent::Spotify("Drake".into()));
        assert_eq!(parse("Spiel das Lied Bohemian Rhapsody"), Intent::Spotify("Bohemian Rhapsody".into()));
        assert_eq!(parse("Spiel Musik"), Intent::Media("play"));
        assert_eq!(parse("Spiel mir was vor"), Intent::Media("play"));
        assert_eq!(parse("Spiel den Song ab"), Intent::Media("play"));
        assert_eq!(parse("Spiel ein bisschen Musik"), Intent::Media("play"));
        assert_eq!(parse("Spiel endlich"), Intent::Media("play"));
        assert_eq!(parse("Spiel doch einfach Drake"), Intent::Spotify("Drake".into()));
        // No titles to look for.
        for said in ["Spiel das erste Video", "Spiel dieses Video ab", "Spiel das letzte Lied nochmal", "Spiel was anderes", "Spiel mit mir", "Spiel später Drake", "Spiel Drake um 5 Uhr", "Spiel Stranger Things auf Netflix", "Spiel auf Netflix Stranger Things", "Spiel Lofi auf dem Handy", "Spiel keine Musik", "Spiel Drake und mach lauter", "Spiel meine Playlist", "Spiel vorbei", "Spiel leiser"] {
            assert!(!matches!(parse(said), Intent::Spotify(_) | Intent::YouTube(_)), "{said}");
        }
        // Not taken for music or the web.
        assert_eq!(parse("Wo ist das Spiel Hogwarts"), Intent::Search("das Spiel Hogwarts".into()));
        assert_eq!(parse("Öffne Google Chrome"), Intent::Open("Google Chrome".into()));
    }

    #[test]
    fn recognizes_apps_screen_and_small_talk() {
        assert_eq!(parse("Öffne Spotify"), Intent::Open("Spotify".into()));
        assert_eq!(parse("starte bitte Word"), Intent::Open("Word".into()));
        assert_eq!(parse("Hey NOVA, look at my screen"), Intent::LookAtScreen);
        assert_eq!(parse("Schau mal auf meinen Bildschirm"), Intent::LookAtScreen);
        assert_eq!(parse("Hallo"), Intent::Greeting);
        assert_eq!(parse("Write a poem about autumn"), Intent::Unknown);
    }

    #[test]
    fn detects_the_language() {
        assert_eq!(language("Finde meine Datei"), Lang::De);
        assert_eq!(language("Größe"), Lang::De);
        assert_eq!(language("Find my file"), Lang::En);
        // A word the recognition got wrong, or nothing telling: German.
        assert_eq!(language("Hello"), Lang::De);
        assert_eq!(language("Nova"), Lang::De);
        assert_eq!(language("open Spotify"), Lang::De);
        assert_eq!(language("What time is it?"), Lang::En);
    }
}
