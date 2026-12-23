//! Words that are to be written, not done: "Schreib Hallo Max, wie geht's?", "Tippe …" for one
//! sentence, "Diktat" for everything said until "Diktat beenden". Unlike the commands these keep
//! the recognizer's own spelling, capitals and punctuation.

/// One phrase to type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub text: String,
    /// Press Enter afterwards ("… und drück Enter").
    pub enter: bool,
    /// Said so plainly ("Tippe …", "Schreib hier rein …") that it can only mean typing. A bare
    /// "Schreib …" can also be a message or a poem: that only counts with a text field in front.
    pub sure: bool,
}

/// What a phrase means while NOVA takes dictation, or one part of it after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dictated {
    Text(String),
    NewLine,
    NewParagraph,
    /// "Lösch das": the last piece goes again.
    TakeBack,
    /// "Lösch das letzte Wort".
    TakeBackWord,
    /// "Alles löschen": what was dictated here, and nothing else.
    TakeBackAll,
    Enter,
    End,
    /// "Abschicken": NOVA only does that when it's told which key.
    Send,
}

/// A word of the original with its place in it, and as it is compared (lower case, letters only).
type Word = (usize, usize, String);

fn words(text: &str) -> Vec<Word> {
    let mut found: Vec<Word> = Vec::new();
    let mut from = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), from) {
            (false, None) => from = Some(at),
            (true, Some(start)) => {
                let plain = bare(&text[start..at]);
                if !plain.is_empty() {
                    found.push((start, at, plain));
                } else if let Some((_, end, _)) = found.last_mut() {
                    // "5 €", "20 %": belongs to what stands before it.
                    *end = at;
                }
                from = None;
            }
            _ => {}
        }
    }
    found
}

fn bare(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether these words stand at the beginning of `said`.
fn begins_with(said: &[Word], wanted: &[&str]) -> bool {
    said.len() >= wanted.len() && said.iter().zip(wanted).all(|((.., said), wanted)| said == wanted)
}

fn ends_with(said: &[Word], wanted: &[&str]) -> bool {
    said.len() >= wanted.len() && begins_with(&said[said.len() - wanted.len()..], wanted)
}

/// Said before the command and not part of it.
const BEFORE: &[&str] = &["hey", "hallo", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "äh", "ähm", "also", "und", "dann", "jetzt", "ja", "nein", "nee", "so", "gut"];
const SOFT: &[&str] = &["bitte", "mal", "doch", "einfach", "kurz", "schnell", "jetzt", "nur", "einmal", "da", "dort", "hier"];
/// "Schreib hier rein …": where, not what.
const PLACES: &[&[&str]] = &[
    &["rein"], &["hinein"], &["hin"], &["ins", "feld"], &["in", "das", "feld"], &["in", "dieses", "feld"], &["in", "das", "textfeld"], &["in", "dieses", "textfeld"], &["ins", "textfeld"], &["ins", "eingabefeld"], &["in", "das", "eingabefeld"], &["darein"], &["hierrein"], &["hierhin"], &["dahin"], &["folgendes"], &["folgenden", "text"],
];
/// The same behind the words: "Schreib Hallo Max in das Textfeld".
const PLACES_BEHIND: &[&[&str]] = &[
    &["hierhin"], &["dahin"], &["dorthin"], &["hierrein"], &["hier", "rein"], &["da", "rein"], &["dort", "rein"], &["hier", "hinein"], &["da", "hinein"], &["hier", "hin"], &["da", "hin"], &["dort", "hin"], &["rein"], &["hinein"], &["ins", "feld"], &["in", "das", "feld"], &["in", "dieses", "feld"], &["ins", "textfeld"], &["in", "das", "textfeld"], &["in", "dieses", "textfeld"], &["ins", "eingabefeld"], &["in", "das", "eingabefeld"],
];
/// "Schreib den Satz Ich bin da": said of the words, and none of them.
const QUOTES: &[&[&str]] = &[
    &["das", "wort"], &["den", "satz"], &["den", "text"], &["folgenden", "satz"], &["den", "folgenden", "satz"], &["den", "folgenden", "text"], &["das", "folgende"], &["diesen", "text"], &["diesen", "satz"], &["dieses", "wort"], &["die", "worte"], &["die", "zahl"], &["die", "nummer"], &["den", "code"], &["den", "buchstaben"],
];
/// "Komm rein", "Ich schaue mal rein": there the word belongs to the text.
const GOES_IN: &[&str] = &["komm", "kam", "geh", "ging", "schau", "guck", "pass", "lass", "fall", "regn", "darf", "kann", "will", "muss", "leg", "steck", "bring", "mach"];
/// How it is written, said on its own: "Schreib langsamer", "Schreib nicht so schnell".
const MANNERS: &[&str] = &["langsam", "langsamer", "schnell", "schneller", "laut", "lauter", "leise", "leiser", "leserlich", "leserlicher", "kürzer", "länger", "ordentlich", "ordentlicher", "richtig", "deutlich", "deutlicher", "klein", "kleiner", "groß", "größer", "schöner", "besser", "genauer", "sauber", "sauberer", "freundlicher", "höflicher", "förmlicher"];
/// What follows "Schreib" when something is to be made up, sent or drawn: the AI's work.
const NOT_WORDS: &[&str] = &[
    "ein", "eine", "einen", "einem", "einer", "mir", "uns", "ihm", "ihr", "ihnen", "an", "dem", "was", "etwas", "irgendwas", "weiter", "noch", "darunter", "drunter", "darüber", "drüber", "daneben", "unten", "oben", "links", "rechts", "auf", "in", "ins", "im", "unter", "über", "dazu", "dahinter",
    "zurück", "mit", "bei", "alles", "das", "es", "bitte", "meinen", "meine", "meinem", "meiner", "mehr", "eins", "zwei", "drei", "code", "text",
    "nicht", "nichts", "kein", "keine", "keinen", "nochmal", "nochmals", "neu", "um", "fertig", "größer", "kleiner", "schöner", "ordentlicher", "deutlicher", "dir", "euch", "allen", "jemandem", "deinem", "deiner", "seinem", "seiner", "ihrem", "ihrer", "unserem", "unserer", "mama", "papa", "mutti", "vati", "oma", "opa",
];
/// Fields and programs with a name, and a look or a language: whether the keyboard is there, or
/// how that is done, the AI finds out.
const ELSEWHERE: &[&str] = &[
    "chat", "suchfeld", "suchleiste", "suche", "suchzeile", "adressleiste", "adresszeile", "browser", "editor", "notepad", "word", "excel", "powerpoint", "paint", "discord", "whatsapp", "teams", "slack", "telegram", "outlook", "steam", "spotify", "instagram", "google", "youtube", "betreff", "betreffzeile", "dokument", "tabelle", "zelle", "terminal", "konsole", "gruppe", "gruppenchat", "kommentare", "kommentarfeld", "nachrichtenfeld", "status",
    "englisch", "deutsch", "französisch", "spanisch", "italienisch", "türkisch", "russisch", "großbuchstaben", "kleinbuchstaben", "groß", "klein", "anführungszeichen", "anführungsstrichen", "klammern", "fett", "kursiv", "rot", "blau", "grün", "gelb", "schwarz", "weiß",
];
/// Where people are written to: "Schreib Max auf Discord Hallo".
const PROGRAMS: &[&str] = &["discord", "whatsapp", "teams", "slack", "telegram", "instagram", "signal", "skype", "steam"];
/// "Schreib Hallo dazu", "… drüber", "Schreib Milch auf": where to, seen on the screen only.
const WHERE_TO: &[&str] = &["dazu", "daneben", "darunter", "darüber", "drunter", "drüber", "drauf", "darauf", "dahinter", "davor", "hinterher", "hin", "auf", "oben", "unten", "links", "rechts", "nochmal", "nochmals"];
/// The same for questions: "Schreib Können wir das morgen machen?"
const ASKS: &[&str] = &[
    "kann", "kannst", "können", "könnte", "könntest", "könnten", "hast", "habe", "haben", "hab", "bist", "bin", "sind", "willst", "wollen", "soll", "sollen", "sollte", "sollten", "darf", "dürfen", "muss", "musst", "müssen", "kommst", "kommen", "gehst", "gehen", "gehe", "machst", "machen", "treffen", "weißt", "magst", "möchtest", "brauchst", "spielst", "spielen",
    "bringst", "holst", "schaffst", "schaffen", "würdest", "sehen", "hattest", "warst", "wirst", "werden",
];
/// First words of a text that are no name: "Schreib Hallo, ich bin da".
const NO_NAMES: &[&str] = &[
    "hallo", "hi", "hey", "na", "danke", "ja", "nein", "nee", "klar", "okay", "ok", "super", "sorry", "gut", "moin", "servus", "schade", "cool", "perfekt", "oh", "ach", "tja", "stimmt", "genau", "leider", "entschuldigung", "heute", "morgen", "gestern", "später", "gleich", "jetzt", "dann", "da", "hier", "vielleicht", "natürlich", "alles", "prima", "toll", "wow", "was", "wie", "wo", "wann", "wenn", "ob", "dass", "weil", "und", "ich", "wir", "du", "es", "das",
];

/// The beginning of a request to write: the verb, where the words start, whether a place was
/// named, and whether it was said so plainly that only typing can be meant.
struct Opening {
    verb: Verb,
    /// Right behind the verb: "bitte", "mal" may stand there.
    behind: usize,
    from: usize,
    place: bool,
    sure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verb {
    /// "Type" and "Tipper" are what the recognizer makes of "Tippe".
    Type,
    Dictate,
    Write,
    Give,
}

fn opening(said: &[Word]) -> Option<Opening> {
    let mut at = said.iter().take_while(|(.., w)| BEFORE.contains(&w.as_str())).count();
    let heard = said.get(at)?.2.as_str();
    let verb = match heard {
        "tippe" | "tipp" | "type" | "tipper" => Verb::Type,
        "diktiere" | "diktier" => Verb::Dictate,
        // The other forms, as they are heard now and then, count with a place ("Schreibt hier rein").
        "schreib" | "schreibe" | "schreibt" | "schreit" | "schreiben" => Verb::Write,
        "gib" | "geb" => Verb::Give,
        _ => return None,
    };
    let mut sure = matches!(verb, Verb::Type | Verb::Dictate);
    at += 1;
    let behind = at;
    while said.get(at).is_some_and(|(.., w)| SOFT.contains(&w.as_str())) {
        // "Schreib hier …", "Schreib da …"
        sure |= matches!(said[at].2.as_str(), "hier" | "da" | "dort");
        at += 1;
    }
    let place = PLACES.iter().find(|place| begins_with(&said[at..], place));
    // "Schreib in dieses Feld hier Hallo"
    let here = usize::from(place.is_some_and(|place| place[place.len() - 1].ends_with("feld") && said.get(at + place.len()).is_some_and(|(.., w)| matches!(w.as_str(), "hier" | "da" | "dort"))));
    if verb == Verb::Write && !matches!(heard, "schreib" | "schreibe") && place.is_none() && !PLACES_BEHIND.iter().any(|place| ends_with(said, place)) {
        return None;
    }
    Some(Opening { verb, behind, from: at + here + place.map_or(0, |place| place.len()), place: place.is_some(), sure: sure || place.is_some() })
}

/// "Tippe Hallo Welt", "Schreib hier rein: Bin gleich da", "Gib Berlin ein".
pub fn typed(text: &str) -> Option<Typed> {
    let said = words(text);
    let Opening { verb, behind, from: mut at, place, mut sure } = opening(&said)?;
    // "Schreib Bitte melde dich": with a capital it is the first word of the text.
    let capital = (behind..at).find(|i| !place && text[said[*i].0..].starts_with(char::is_uppercase));
    if let Some(capital) = capital {
        at = capital;
        sure = matches!(verb, Verb::Type | Verb::Dictate);
    }
    if let Some(quote) = QUOTES.iter().find(|quote| begins_with(&said[at..], quote)) {
        // "Schreib den Satz: Ich bin da". But "Schreib den Text neu", "Schreib das Wort nochmal".
        at += quote.len();
        let numbered = matches!(quote[quote.len() - 1], "zahl" | "nummer" | "code");
        let words_begin = said.get(at).is_some_and(|(from, _, w)| !numbered && text[*from..].starts_with(char::is_uppercase) || numbered && (w.starts_with(|c: char| c.is_ascii_digit()) || super::count::number(w).is_some()) || text[..said[at - 1].1].ends_with([':', ',']) || matches!(w.as_str(), "ich" | "wir" | "du"));
        // "Gib den Code 1234 ein": into the field of that name.
        if !words_begin || numbered && verb == Verb::Give {
            return None;
        }
        sure = true;
    }
    let (mut end, enter) = with_enter(&said, at);
    if at >= end {
        return None;
    }
    match verb {
        // "Gib Berlin ein." But "Gib Berlin als Ziel ein" says where.
        // "Gib ein: Berlin". But "Gib ein Beispiel".
        Verb::Give | Verb::Type if end > at + 1 && said[at].2 == "ein" && text[..said[at].1].ends_with([':', ',']) => {
            at += 1;
            sure = true;
        }
        Verb::Give if end > at + 1 && said[end - 1].2 == "ein" && !said[at..end].iter().any(|(.., w)| matches!(w.as_str(), "als" | "bei" | "im" | "ins")) => end -= 1,
        Verb::Give => return None,
        // "Tippe Hallo Welt ein." But "Tippe ich lade dich ein".
        Verb::Type if (at + 2..=at + 4).contains(&end) && said[end - 1].2 == "ein" && !matches!(said[end - 2].2.as_str(), "dich" | "euch" | "sie" | "ihn" | "uns" | "mich" | "mir" | "dir") => end -= 1,
        _ => {}
    }
    // "Schreib Hallo in dieses Feld hier"
    if end > at + 2 && said[end - 2].2.ends_with("feld") && matches!(said[end - 1].2.as_str(), "hier" | "da" | "dort") {
        end -= 1;
    }
    // "Schreib Hallo rein, bitte"
    if end > at + 2 && said[end - 1].2 == "bitte" && matches!(said[end - 2].2.as_str(), "rein" | "hinein" | "hin" | "hierhin" | "dahin") {
        end -= 1;
    }
    // "Schreib Hallo rein", "Schreib da Hallo Max rein".
    if verb == Verb::Write && sure && end > at + 1 && said[end - 1].2 == "hin" {
        end -= 1;
    } else if let Some(behind) = PLACES_BEHIND.iter().find(|place| end > at + place.len() && ends_with(&said[at..end], place)) {
        if behind.len() > 1 || !said[at..end].iter().any(|(.., w)| GOES_IN.iter().any(|verb| w.strip_prefix(verb).is_some_and(|end| matches!(end, "" | "e" | "t" | "st" | "en" | "te" | "ten" | "et")))) {
            end -= behind.len();
            sure = true;
            // "Schreib Hallo Max bitte rein"
            end -= usize::from(end > at + 1 && matches!(said[end - 1].2.as_str(), "bitte" | "mal"));
        }
    }
    let rest = &said[at..end];
    let (first, last) = (rest[0].2.as_str(), rest[rest.len() - 1].2.as_str());
    // "Tipp auf Speichern", "Tipp das an": a click. "Tippe Enter": a key.
    if verb == Verb::Type && !place && (matches!(first, "auf" | "an" | "drauf" | "rauf" | "darauf" | "doppelt" | "zweimal") || (rest.len() <= 3 && last == "an") || (rest.len() == 1 && is_a_key(first))) {
        return None;
    }
    // "Schreib viel langsamer", "Tippe schneller", "Schreib nicht so schnell"
    if !place && MANNERS.contains(&last) && rest[..rest.len() - 1].iter().all(|(.., w)| matches!(w.as_str(), "nicht" | "so" | "viel" | "etwas" | "noch" | "ein" | "bisschen" | "wieder" | "immer" | "zu" | "ganz" | "alles" | "das" | "es")) {
        return None;
    }
    if !place && !text[..rest[0].0].trim_end().ends_with(':') && about_writing(text, rest) {
        return None;
    }
    // "Tippe ins Suchfeld Katzen", "Schreib Hallo in den Chat", "… auf Englisch", "… darunter".
    if elsewhere(rest) || (rest.len() > 1 && WHERE_TO.contains(&last)) || times(rest) {
        return None;
    }
    let quoted = text[..rest[0].0].trim_end().ends_with(':');
    // "Schreib da nicht rein", "Schreib es rein": nothing of that is to be read there.
    if !quoted && rest.len() == 1 && matches!(first, "nicht" | "nichts" | "es" | "ihn") {
        return None;
    }
    let made_up = verb == Verb::Dictate && NOT_WORDS.contains(&first) && a_message(rest);
    if made_up || to_think_up(text, rest, quoted, verb == Verb::Give) || !sure && (NOT_WORDS.contains(&first) && capital.is_none() && !a_saying(rest) && !states(rest) || a_message(rest) || to_somebody(text, rest)) {
        return None;
    }
    if !quoted && rest.len() > 1 && how_it_looks(text, rest) {
        return None;
    }
    // "… und schick es ab": sending is never done on the quick. "… und speicher das" is a second wish.
    if sends(rest) || and_then_does(rest) || presses(text, rest) || !quoted && (!sure || verb == Verb::Write) && maybe_does_more(rest) {
        return None;
    }
    let raw = &text[rest[0].0..rest[rest.len() - 1].1];
    let mut text = spoken(&tidy(raw, rest.len()));
    // "w w w punkt …": in the end an address, and no sentence.
    if !text.contains(char::is_whitespace) {
        text = spoken(&tidy(raw, 1));
    }
    (!text.trim().is_empty()).then_some(Typed { text, enter, sure })
}

/// "Schreib ich dir gleich", "Schreib, wenn du da bist", "Schreib mal wieder", "Schreib Tim an": said
/// about writing, on the phone or in the room, and no words to write. In "Schreib ich komme gleich"
/// the verb follows, as in every sentence.
fn about_writing(text: &str, rest: &[Word]) -> bool {
    const NO_VERB: &[&str] = &[
        "dir", "ihm", "ihr", "ihnen", "euch", "dem", "der", "den", "das", "es", "mir", "mal", "gleich", "später", "nachher", "morgen", "heute", "jetzt", "noch", "nicht", "nie", "doch", "gerade", "grade", "dann", "immer", "schon", "nur", "lieber", "halt", "eben", "um", "am", "bis", "zu", "selber", "selbst",
    ];
    let word = |at: usize| rest.get(at).map_or("", |(.., w)| w.as_str());
    match word(0) {
        "ich" | "du" | "wir" => NO_VERB.contains(&word(1)) || rest.get(1).is_some_and(|(at, ..)| text[*at..].starts_with(char::is_uppercase)),
        "wenn" | "sobald" | "falls" => matches!(word(1), "du" | "ihr" | "was"),
        "wieder" | "ab" => rest.len() == 1,
        _ => rest.len() == 2 && word(1) == "an",
    }
}

/// "Schreib den Satz", and nothing after it yet.
fn only_a_quote(rest: &[Word]) -> bool {
    QUOTES.iter().any(|quote| quote.len() == rest.len() && begins_with(rest, quote))
}

/// "Schreib hier rein" and then a breath: the words are still to come.
pub fn waits(text: &str) -> bool {
    let said = words(text);
    let Some(opening) = opening(&said) else { return false };
    let rest = &said[opening.from..];
    match opening.verb {
        _ if only_a_quote(rest) => true,
        Verb::Give => matches!(rest, [(.., one)] if one == "ein"),
        // "Tipp hier" is a click.
        Verb::Type | Verb::Dictate => rest.is_empty() && opening.place,
        // "Schreib das …", "Schreib an …"
        Verb::Write => rest.is_empty() || matches!(rest, [(.., one)] if matches!(one.as_str(), "das" | "mir" | "an" | "ihm" | "ihr" | "ihnen" | "uns" | "dem" | "der" | "den" | "auf" | "meinem" | "meiner")),
    }
}

/// Whether what comes after such a beginning are the words themselves; after "Schreib an …" it is
/// somebody's name.
pub fn words_follow(text: &str) -> bool {
    let said = words(text);
    waits(text) && opening(&said).is_some_and(|opening| opening.from == said.len() || opening.verb == Verb::Give || only_a_quote(&said[opening.from..]))
}

/// "In den Chat", "auf Englisch", at the beginning or the end.
fn elsewhere(rest: &[Word]) -> bool {
    let word = |at: usize| rest.get(at).map_or("", |(.., w)| w.as_str());
    (0..rest.len()).filter(|at| matches!(word(*at), "in" | "ins" | "im" | "auf" | "bei" | "über" | "per")).any(|at| {
        let named = at + 1 + usize::from(matches!(word(at + 1), "der" | "die" | "das" | "den" | "dem"));
        // "In das erste Feld … und in das andere"
        let which = named > at + 1 && (super::count::place(word(named)).is_some() || matches!(word(named), "andere" | "anderen" | "nächste" | "nächsten" | "obere" | "obersten" | "untere" | "linke" | "rechte"));
        // "Max auf Discord Hallo". But "Wir sind auf Discord erreichbar".
        let theirs = named == at + 1 && (1..=2).contains(&at) && PROGRAMS.contains(&word(named)) && !rest[..at].iter().any(|(.., w)| NO_NAMES.contains(&w.as_str()) || matches!(w.as_str(), "bin" | "ist" | "sind" | "war" | "geht" | "schreib"));
        which && matches!(word(named + 1), "" | "feld" | "textfeld" | "zeile" | "spalte" | "und") || ELSEWHERE.contains(&word(named)) && (at == 0 || named + 1 == rest.len()) || theirs || word(named) == "zelle" && named + 2 == rest.len()
    })
}

/// "Hallo ohne Punkt", "Hallo mit drei Ausrufezeichen", "Hallo groß", "stattdessen Tschüss": told
/// about the words, and none of them.
fn how_it_looks(text: &str, rest: &[Word]) -> bool {
    let word = |back: usize| rest.len().checked_sub(back).map_or("", |at| rest[at].2.as_str());
    let mark = matches!(word(1), "punkt" | "punkte" | "punkten" | "komma" | "kommas" | "ausrufezeichen" | "fragezeichen" | "doppelpunkt" | "leerzeichen" | "satzzeichen" | "bindestrich");
    let with = |w: &str| matches!(w, "mit" | "ohne");
    let instead = |w: &str| matches!(w, "stattdessen" | "anstatt" | "statt");
    // "Lieber Max" has a capital.
    let rather = rest[0].2 == "lieber" && text[rest[0].0..].starts_with('l');
    mark && rest.len() > 2 && (with(word(2)) || rest.len() > 3 && with(word(3))) || rest.len() == 2 && matches!(word(1), "groß" | "klein") || instead(&rest[0].2) || rest.len() == 3 && instead(word(2)) || rather
}

/// "Schreib dreimal Hallo", "Tippe 10 mal …".
fn times(rest: &[Word]) -> bool {
    let number = |w: &str| super::count::number(w).is_some();
    rest[0].2.strip_suffix("mal").is_some_and(number) || rest.len() > 2 && number(&rest[0].2) && rest[1].2 == "mal"
}

const SENDS: &[&str] = &["schick", "send", "verschick", "post", "abschick", "absend", "abzuschick"];

/// "… und schick es ab", "… dann abschicken", "… und sende das".
fn sends(rest: &[Word]) -> bool {
    let is_sent = |w: &str| SENDS.iter().any(|send| w.starts_with(send));
    let last = rest.last().map_or("", |(.., w)| w.as_str());
    rest.windows(2).any(|pair| matches!(pair[0].2.as_str(), "und" | "dann" | "danach") && is_sent(&pair[1].2)) || rest.len() > 1 && matches!(last, "abschicken" | "absenden") || rest.len() > 3 && last == "ab" && rest.iter().rev().take(4).any(|(.., w)| is_sent(w))
}

/// "… und klick auf OK", "… und speicher das": the text isn't all of it. What "… und bestätige"
/// says yes to, the AI looks at first.
fn and_then_does(rest: &[Word]) -> bool {
    let from = rest.len().saturating_sub(6);
    rest[from..].windows(2).any(|pair| matches!(pair[0].2.as_str(), "und" | "dann") && matches!(pair[1].2.as_str(), "klick" | "klicke" | "speicher" | "speichere" | "speichern" | "abspeichern" | "bestätige" | "bestätigen"))
}

fn is_a_key(word: &str) -> bool {
    matches!(word, "enter" | "tab" | "tabulator" | "esc" | "escape" | "rücktaste" | "leertaste" | "eingabetaste" | "entertaste") || word.ends_with("-taste")
}

/// "Tippe Hallo und drück Tab", "Schreib Hallo, drück Enter und schreib …": keys, and what comes
/// after them. "Ich drück dann auf Enter" is text.
fn presses(text: &str, rest: &[Word]) -> bool {
    let key = |w: &str| is_a_key(w) || matches!(w, "strg" | "steuerung" | "alt" | "shift" | "umschalt" | "knopf" | "button" | "auf");
    (1..rest.len()).any(|at| {
        let told = matches!(rest[at - 1].2.as_str(), "und" | "dann" | "danach") || text[..rest[at - 1].1].ends_with(['.', ',', '!', '?']);
        told && matches!(rest[at].2.as_str(), "drück" | "drücke" | "drückt") && rest[at + 1..].iter().take(3).any(|(.., w)| key(w))
    })
}

/// "Schreib Hallo und mach das fett", "… und öffne Paint": most likely a second wish. Only the AI
/// can tell it from "Geh raus und mach Sport".
fn maybe_does_more(rest: &[Word]) -> bool {
    const DOES: &[&str] = &["mach", "öffne", "schließ", "schließe", "lösch", "lösche", "such", "suche", "markier", "markiere", "kopier", "kopiere", "druck", "drucke", "start", "starte", "färb", "füg", "füge", "setz", "stell", "zeig", "minimier", "maximier", "wechsel", "scroll", "spiel"];
    rest.windows(3).skip(1).any(|three| matches!(three[0].2.as_str(), "und" | "dann") && DOES.contains(&three[1].2.as_str())) || rest.windows(3).any(|three| three[0].2 == "und" && three[1].2 == "dann" && DOES.contains(&three[2].2.as_str()))
}

/// "Schreib hier eine Entschuldigung rein", "Tippe mein Passwort", "Schreib hier rein, dass ich
/// später komme", "Schreib da oben Hallo": however plainly said, these aren't the words
/// themselves. `quoted`: behind a colon they mostly are.
fn to_think_up(text: &str, rest: &[Word], quoted: bool, give: bool) -> bool {
    const THINGS: &[&str] = &[
        "gedicht", "mail", "email", "nachricht", "brief", "bewerbung", "liste", "geschichte", "aufsatz", "zusammenfassung", "antwort", "entschuldigung", "einladung", "kündigung", "text", "kommentar", "artikel", "rede", "witz", "programm", "skript", "script", "code", "rezept", "bericht", "referat", "satz", "beschreibung",
    ];
    let word = |at: usize| rest.get(at).map_or("", |(.., w)| w.as_str());
    let thing = rest.iter().take(5).any(|(.., w)| THINGS.contains(&w.as_str()));
    let its = matches!(word(0), "das" | "den" | "die" | "der" | "mein" | "meine" | "meinen" | "dein" | "deine" | "deinen" | "seinen" | "ihren" | "unser" | "unsere" | "unseren");
    let made = match word(0) {
        "dass" | "ob" => true,
        "ein" | "eine" | "einen" | "irgendein" | "irgendeine" | "irgendeinen" => thing || !quoted && rest.len() <= 6,
        "irgendwas" | "irgendetwas" => !quoted,
        "mir" | "uns" | "ihm" | "ihnen" => !quoted && !a_saying(rest),
        "sie" => !quoted && rest.len() == 1,
        // "Als Überschrift Einkaufsliste": how it is meant.
        "als" => matches!(word(1), "überschrift" | "titel" | "betreff" | "antwort" | "kommentar" | "notiz" | "name" | "namen" | "status" | "unterschrift" | "liste" | "erstes" | "nächstes" | "letztes"),
        // "Was Schönes". But "Was machst du heute?"
        "was" | "etwas" => !quoted && (rest.len() == 1 || rest.len() <= 4 && word(1).ends_with("es") && text[rest[1].0..].starts_with(char::is_uppercase)),
        "oben" | "unten" | "links" | "rechts" | "drunter" | "darunter" | "drüber" | "darüber" | "daneben" | "dahinter" | "davor" => !quoted && rest.len() > 1,
        // "Die Zahlen von eins bis zehn"
        "die" | "alle" if matches!(word(1), "zahlen" | "buchstaben") => word(2) == "von" || rest.len() == 2,
        // "Den Namen Müller": what it is called, and maybe where it goes.
        _ if its && !quoted && !states(rest) && matches!(word(1), "namen" | "name" | "titel" | "betreff" | "adresse" | "anschrift" | "e-mail" | "email" | "straße" | "ort" | "datum" | "postleitzahl" | "telefonnummer" | "handynummer") => true,
        _ => its && !quoted && (give || rest.len() <= 2),
    };
    // "Python Code für Tetris"
    made || (1..rest.len().min(4)).any(|at| matches!(word(at - 1), "code" | "programm" | "skript" | "script") && matches!(word(at), "für" | "zum" | "der" | "das" | "die"))
}

/// "Der Film war gut", "Mein Name ist Max": told, and nothing to be made up.
fn states(rest: &[Word]) -> bool {
    rest.len() > 3 && matches!(rest[0].2.as_str(), "der" | "die" | "das" | "mein" | "meine" | "dein" | "deine" | "unser" | "unsere") && matches!(rest[2].2.as_str(), "ist" | "war" | "sind" | "waren" | "hat" | "kommt" | "wird" | "geht" | "kann")
}

/// "Schreib kein Problem", "… was machst du", "… mit freundlichen Grüßen": begins like something to
/// be made up, and is only ever the words themselves.
fn a_saying(rest: &[Word]) -> bool {
    let has = |wanted: &[&str]| rest.iter().skip(1).any(|(.., w)| wanted.contains(&w.as_str()));
    let Some((.., next)) = rest.get(1) else { return false };
    let next = next.as_str();
    match rest[0].2.as_str() {
        "was" => next.len() > 4 && next.ends_with("st") || matches!(next, "geht" | "gehts" | "ist" | "war" | "gibt" | "gibts" | "kostet" | "macht" | "hast" | "bist"),
        "es" | "das" => matches!(next, "tut" | "ist" | "war" | "geht" | "gibt" | "wird" | "hat" | "klingt" | "wäre" | "passt" | "stimmt" | "freut" | "macht" | "reicht" | "regnet" | "dauert"),
        "mir" => matches!(next, "geht" | "gehts" | "ist" | "tut" | "reicht" | "passt" | "gefällt"),
        "alles" => matches!(next, "gut" | "gute" | "klar" | "liebe" | "okay" | "ok" | "super" | "bestens"),
        "mit" => matches!(next, "freundlichen" | "freundlichem" | "besten" | "lieben" | "herzlichen"),
        "kein" | "keine" | "keinen" => rest.len() <= 3 && has(&["problem", "stress", "ding", "thema", "sorge", "ahnung", "zeit", "lust", "panik", "angst", "plan", "bock", "hunger"]),
        "nicht" => matches!(next, "schlecht" | "schlimm" | "so" | "heute" | "wirklich" | "ganz"),
        "noch" => has(&["schönen", "schönes", "viel"]) && has(&["tag", "abend", "wochenende", "spaß", "erfolg", "glück"]),
        "auf" => matches!(next, "wiedersehen" | "jeden" | "keinen"),
        "in" | "um" | "über" => rest.windows(2).any(|pair| matches!(pair[0].2.as_str(), "bin" | "komme" | "sind" | "kommen") && matches!(pair[1].2.as_str(), "ich" | "wir")),
        _ => false,
    }
}

/// "Schreib Max, dass ich später komme": to somebody, not into a field.
fn a_message(rest: &[Word]) -> bool {
    rest.iter().take(4).any(|(.., w)| matches!(w.as_str(), "dass" | "ob" | "er" | "sie")) || rest.iter().any(|(.., w)| matches!(w.as_str(), "nachricht" | "mail" | "email" | "whatsapp" | "gedicht" | "bewerbung" | "liste" | "brief" | "geschichte" | "aufsatz" | "zusammenfassung"))
}

/// "Schreib Max wann kommst du", "Schreib Lisa: Bin da", "Schreib Luca Hallo", "Schreib Hallo an
/// Max", "Schreib der Oma Hallo". A name shows by its capital, and by what follows it.
fn to_somebody(text: &str, rest: &[Word]) -> bool {
    let first = &text[rest[0].0..rest[0].1];
    let named = first.chars().next().is_some_and(char::is_uppercase) && !NO_NAMES.contains(&rest[0].2.as_str()) && !ASKS.contains(&rest[0].2.as_str());
    let goes_on = rest.get(1).is_some_and(|(.., w)| matches!(w.as_str(), "ich" | "wir" | "du" | "wann" | "wo" | "wie" | "was" | "warum" | "kannst" | "bitte" | "hallo" | "hi" | "hey" | "danke" | "vielen" | "viele" | "alles" | "guten" | "gute" | "ja" | "nein" | "ok" | "okay"));
    let to_her = rest.len() <= 4 && !states(rest) && matches!(rest[0].2.as_str(), "der" | "dem" | "den") && rest.get(1).is_some_and(|(at, ..)| text[*at..].starts_with(char::is_uppercase));
    let addressed = rest.len() > 1 && first.ends_with(':');
    let to = rest.len() > 2 && rest[rest.len() - 2].2 == "an" && text[rest[rest.len() - 1].0..].chars().next().is_some_and(char::is_uppercase);
    named && (goes_on || addressed) || to || to_her
}

/// "… und drück Enter": where the words before it end, and Enter.
fn with_enter(said: &[Word], from: usize) -> (usize, bool) {
    const AROUND: &[&str] = &["und", "dann", "danach", "anschließend", "drück", "drücke", "drückt", "drücken", "auf", "die", "mit", "bestätige", "bestätigen", "noch", "enter", "ente", "eingabetaste", "return"];
    let tail = said[from.min(said.len())..].iter().rev().take_while(|(.., w)| AROUND.contains(&w.as_str())).count();
    let mut at = said.len() - tail;
    // "Schreib ich drück auf Enter": what stands in front of "und" belongs to the text.
    if let Some(and) = (at..said.len()).find(|i| matches!(said[*i].2.as_str(), "und" | "dann" | "danach" | "drück" | "drücke" | "drückt" | "enter")) {
        at = and;
    }
    let tail = &said[at..];
    // "Ich mag die Taste Enter": there it is a word like any other.
    let a_word = tail.len() == 1 && at > from && matches!(said[at - 1].2.as_str(), "taste" | "die" | "das" | "der" | "mit" | "auf" | "von" | "per" | "heißt" | "ohne");
    // "Drück Ente" is how it is heard now and then.
    let presses = tail.iter().any(|(.., w)| w.starts_with("drück"));
    let enter = !a_word && tail.iter().any(|(.., w)| matches!(w.as_str(), "enter" | "eingabetaste" | "return") || presses && w == "ente");
    if enter && at > from { (at, true) } else { (said.len(), false) }
}

/// The recognizer ends everything with a full stop. After a word or two (a name, a search) it
/// was never meant; after a sentence it is.
fn tidy(text: &str, count: usize) -> String {
    let quote = |c| matches!(c, '„' | '“' | '”' | '"');
    let text = text.trim().trim_matches(|c| c == ':' || quote(c)).trim();
    // "google.de" is no sentence.
    let short = count <= 4 && !text.contains(['!', '?']) && !text.contains(". ");
    let text = if short { text.trim_end_matches(|c| matches!(c, '.' | ',') || quote(c)) } else { text.trim_end_matches(',') };
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if !short && !has_its_own_case(text) => first.to_uppercase().chain(chars).collect(),
        _ => text.to_string(),
    }
}

/// "max@web.de", "heise.de", "iPhone": written like that at the beginning of a sentence too.
fn has_its_own_case(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or_default().trim_end_matches(MARKS);
    first.contains(['@', '.']) || first.chars().nth(1).is_some_and(char::is_uppercase)
}

/// The marks and new lines that were said in one sentence to type.
fn spoken(text: &str) -> String {
    written(text, &words(text), false).iter().map(|part| match part {
        Dictated::Text(text) => text.as_str(),
        Dictated::NewParagraph => "\n\n",
        _ => "\n",
    }).collect()
}

/// The words of a phrase without what is said around a command.
fn plain(text: &str) -> Vec<String> {
    const AROUND: &[&str] = &["bitte", "mal", "doch", "einfach", "jetzt", "nova", "wieder", "danke"];
    words(text).into_iter().map(|(.., w)| w).skip_while(|w| BEFORE.contains(&w.as_str())).filter(|w| !AROUND.contains(&w.as_str())).collect()
}

/// "Diktat", as it is heard ("Dichtab beenden", "Dick tat").
const DICTATION: &[&str] = &["diktat", "diktats", "diktate", "diktart", "dicktat", "dichtab", "dichtat", "detacht", "diktieren", "diktiermodus", "diktierfunktion", "diktatmodus"];

/// "Diktat", "Ich will diktieren", "Schreib mit": from now on everything is written down.
pub fn begins(text: &str) -> bool {
    const AROUND: &[&str] = &[
        "an", "ein", "los", "auf", "start", "starte", "starten", "beginn", "beginne", "beginnen", "mach", "mache", "machen", "schalt", "schalte", "aktiviere", "aktivieren", "nimm", "aufnehmen", "öffne", "einschalten", "anschalten", "anmachen", "ich", "wir", "will", "möchte", "würde", "gern", "gerne", "brauche", "kann", "darf", "kannst", "könntest", "du",
        "das", "den", "die", "einen", "eine", "neues", "zum", "in", "mit", "geht", "modus", "dir", "mir", "was", "etwas", "nun", "lass", "mich", "kurz", "schnell", "hier",
    ];
    /// "Schreib alles mit, was ich sage."
    const WITH_ME: &[&str] = &["alles", "was", "ich", "sage", "dir", "mir", "das", "auf", "mit", "ab", "kannst", "könntest", "du", "hier", "diktiere", "einfach", "kurz"];
    let said = plain(text);
    let all = |fine: &[&str], but: &dyn Fn(&str) -> bool| said.iter().all(|w| fine.contains(&w.as_str()) || but(w));
    let has = |word: &str| said.iter().any(|w| w == word);
    if said.is_empty() || said.len() > 9 {
        return false;
    }
    let writes = |w: &str| matches!(w, "schreib" | "schreibe" | "schreibt" | "schreit");
    if said.iter().any(|w| writes(w)) && (has("mit") || has("sage")) && all(WITH_ME, &writes) || has("mitschreiben") && all(WITH_ME, &|w| w == "mitschreiben") {
        return true;
    }
    let speaks = |w: &str| DICTATION.contains(&w) || matches!(w, "diktiere" | "diktier");
    said.iter().any(|w| speaks(w)) && all(AROUND, &speaks) && !matches!(said[0].as_str(), "was" | "das" | "die")
}

/// "Diktat beenden", "Mach das Diktat aus", "Diktat ist fertig".
fn ends<S: AsRef<str>>(said: &[S]) -> bool {
    const OVER: &[&str] = &["beenden", "beendet", "beende", "beend", "aus", "ende", "stopp", "stop", "stoppen", "stoppe", "fertig", "schluss", "ausschalten", "ausmachen", "abbrechen", "abschalten", "verlassen", "schließen"];
    const AROUND: &[&str] = &["das", "des", "den", "dem", "vom", "mit", "ist", "ich", "will", "möchte", "du", "kannst", "könntest", "mach", "mache", "schalt", "schalte", "zu", "hör", "auf", "modus", "nun", "hey"];
    let (mut dictation, mut over) = (false, false);
    said.iter().map(AsRef::as_ref).all(|w| {
        let (is_it, is_over) = (DICTATION.contains(&w), OVER.contains(&w));
        dictation |= is_it;
        over |= is_over;
        is_it || is_over || AROUND.contains(&w)
    }) && dictation && over
}

/// "Gib Berlin ein", "Schreib Hallo rein", "Schreib mit": whole, although other sentences don't end
/// with such a word.
pub fn is_whole(text: &str) -> bool {
    let said = words(text);
    let last = said.last().map_or("", |(.., w)| w.as_str());
    // "Trag Berlin ein", "Schalt das Licht ein"
    let turns = said.first().is_some_and(|(.., w)| matches!(w.as_str(), "trag" | "trage" | "füg" | "füge" | "schalt" | "schalte" | "stell" | "stelle" | "blend" | "blende"));
    let before = said.len().checked_sub(2).map_or("", |at| said[at].2.as_str());
    let writes = opening(&said).is_some_and(|opening| opening.from + 1 < said.len());
    // "Schreib bis dann", "Schreib ich bringe Kuchen mit", "Öffne Word und schreib mit"
    let ends_so = match last {
        "dann" => writes && !matches!(before, "und" | "oder"),
        "mit" => before == "schreib" || writes && said.iter().any(|(.., w)| ["bring", "komm", "nehm", "nimm", "geh", "fahr", "mach", "spiel"].iter().any(|verb| w.starts_with(verb))),
        _ => false,
    };
    begins(text) || is_over(text) || ends_so || last == "ein" && said.len() > 2 && turns || last == "ein" && said.len() > 2 && opening(&said).is_some_and(|opening| matches!(opening.verb, Verb::Type | Verb::Give))
}

/// "Diktat beenden", "Schreib nicht mehr mit", with none running any more: nothing to do, and
/// nothing for the AI.
pub fn is_over(text: &str) -> bool {
    let said = plain(text);
    ends(&said) || alone(text) == Some(Dictated::End) && said.iter().any(|w| w.contains("schreib") || w.contains("diktier"))
}

/// "Diktat beenden und speichern", "Diktat beenden. Öffne Paint.": over, and there is more to do.
pub fn ends_for_more(text: &str) -> bool {
    let said = words(text);
    said.len() > 2 && ends(&[&said[0].2, &said[1].2]) && (matches!(said[2].2.as_str(), "und" | "dann") || text[..said[1].1].ends_with(['.', ',', '!'])) && dictated(text) != [Dictated::End]
}

/// A phrase that is a command as a whole.
fn alone(text: &str) -> Option<Dictated> {
    let said = plain(text);
    if ends(&said) {
        return Some(Dictated::End);
    }
    // "Schreib" is heard as "Schreibt" just as well.
    let said: Vec<&str> = said.iter().map(|w| if matches!(w.as_str(), "schreibt" | "schreit") { "schreib" } else { w }).collect();
    Some(match said.join(" ").as_str() {
        "fertig" | "ich bin fertig" | "fertig diktiert" | "ende" | "stopp" | "stop" | "stopp stopp" | "stop stop" | "halt" | "halt stopp" | "hör auf" | "hör auf zu schreiben" | "hör aufzuschreiben" | "hör auf mitzuschreiben" | "hör auf zu diktieren" | "nicht mehr mitschreiben" | "nicht mitschreiben" | "schreib nicht mehr mit" | "schreib nicht mit" | "schreib nicht weiter" | "nicht weiter schreiben" | "schreib nicht mehr" | "aufhören" | "bitte aufhören" | "aufhören bitte" | "mitschreiben beenden" | "schreiben beenden" | "schluss" | "schluss jetzt" | "abbrechen" => Dictated::End,
        // "Neue Zeit" is how a lone "Neue Zeile" is heard now and then.
        "neue zeile" | "eine neue zeile" | "neuer zeile" | "neue zeilen" | "neuzeile" | "neue zeit" | "nächste zeile" | "in die nächste zeile" | "zeilenumbruch" | "neue zeile einfügen" => Dictated::NewLine,
        "neuer absatz" | "neuen absatz" | "ein neuer absatz" | "nächster absatz" | "neuer abschnitt" | "absatz" | "leere zeile" | "leerzeile" | "eine leerzeile" => Dictated::NewParagraph,
        "lösch das letzte wort" | "lösche das letzte wort" | "löscht das letzte wort" | "lösch das wort" | "lösche das wort" | "lösch letztes wort" | "letztes wort löschen" | "das letzte wort löschen" | "das wort löschen" | "wort löschen" | "letztes wort weg" | "das letzte wort weg" | "streich das letzte wort" | "streiche das letzte wort" => Dictated::TakeBackWord,
        "lösch alles" | "lösche alles" | "löscht alles" | "alles löschen" | "alles weg" | "das alles löschen" | "lösch das alles" | "lösche das alles" | "streich alles" | "lösch den ganzen text" | "lösche den ganzen text" => Dictated::TakeBackAll,
        "lösch das" | "lösche das" | "löscht das" | "das löschen" | "löschen" | "lösch" | "lösch es" | "lösch das letzte" | "lösche das letzte" | "das letzte löschen" | "streich das" | "streiche das" | "streicht das" | "das streichen" | "streichen" | "weg damit" | "das weg" | "mach das weg" | "mach das letzte weg" | "nimm das weg" | "nimm das zurück" | "rückgängig" | "mach das rückgängig" | "das rückgängig machen" | "rückgängig machen" | "letzten satz löschen"
        | "den letzten satz löschen" | "lösch den satz" | "lösche den satz" | "lösch den letzten satz" | "lösche den letzten satz" | "löscht den letzten satz" | "streich den satz" | "streich den letzten satz" | "streiche den letzten satz" | "lösch die letzte zeile" | "lösche die letzte zeile" | "letzte zeile löschen" => Dictated::TakeBack,
        "enter" | "drück enter" | "drücke enter" | "drückt enter" | "drück auf enter" | "drücke auf enter" | "enter drücken" | "auf enter drücken" | "eingabetaste" | "drück die eingabetaste" => Dictated::Enter,
        "abschicken" | "schick ab" | "schick das ab" | "schick es ab" | "schicke es ab" | "absenden" | "senden" | "sende das" | "sende es" | "sende ab" | "send das" | "schicken" | "schick es" | "nachricht senden" | "nachricht abschicken" | "schick die nachricht ab" => Dictated::Send,
        _ => return None,
    })
}

/// A phrase heard during a dictation: what is to be written, and the commands in between or behind
/// it ("Viele Grüße, neue Zeile, Peter, Diktat beenden"). Nothing for a cough, or for "Diktat"
/// said a second time.
pub fn dictated(text: &str) -> Vec<Dictated> {
    let text = text.trim();
    let said = words(text);
    if said.iter().all(|(.., w)| matches!(w.as_str(), "äh" | "ähm" | "öh" | "öhm" | "hm" | "hmm" | "mh" | "mhm")) || begins(text) {
        return Vec::new();
    }
    let sentences: Vec<&str> = text.split_inclusive(['.', '!', '?']).filter(|part| part.contains(char::is_alphanumeric)).collect();
    // "Lösch das. Lösch das."
    let commands: Vec<Dictated> = sentences.iter().map_while(|part| alone(part)).collect();
    if sentences.len() > 1 && commands.len() == sentences.len() {
        return commands;
    }
    let (until, last) = last_command(text, &said);
    // "Ich mache jetzt Schluss. Diktat beenden.": the first sentence is text all the same.
    let first_sentence = sentences.len() > 1 && last.is_some() && until > 1 && text[..said[until - 1].1].ends_with(['.', '!', '?']);
    if let Some(one) = alone(text).filter(|_| !first_sentence) {
        return vec![one];
    }
    written(text, &said[..until], last.is_some()).into_iter().chain(last).collect()
}

/// The command a phrase ends with, and how many words come before it.
fn last_command(text: &str, said: &[Word]) -> (usize, Option<Dictated>) {
    let stops = |at: usize| at > 0 && text[..said[at - 1].1].ends_with(['.', '!', '?', ',', ';']);
    for from in (1..said.len()).rev().take(4).rev() {
        let tail: Vec<&str> = said[from..].iter().map(|(.., w)| w.as_str()).filter(|w| !matches!(*w, "bitte" | "nova" | "jetzt" | "danke")).collect();
        let Some(first) = tail.first() else { continue };
        // "Morgen muss ich das Diktat beenden" is a sentence.
        let article = matches!(said[from - 1].2.as_str(), "das" | "dem" | "ein" | "dieses" | "mein" | "sein" | "unser" | "des" | "zum" | "im" | "beim" | "vom");
        if (DICTATION.contains(first) || matches!(*first, "beende" | "stopp" | "stop")) && !article && ends(&tail) {
            return (from, Some(Dictated::End));
        }
        // "… bis morgen. Stopp.", "Hallo Max, Enter.": set apart by the recognizer itself.
        let command = match tail.join(" ").as_str() {
            "stopp" | "stop" => Dictated::End,
            "enter" | "drück enter" | "drücke enter" => Dictated::Enter,
            "lösch das" | "lösche das" | "löscht das" => Dictated::TakeBack,
            "abschicken" | "absenden" => Dictated::Send,
            _ => continue,
        };
        if stops(from) {
            return (from, Some(command));
        }
    }
    (said.len(), None)
}

/// "Eine neue Zeile", "der neue Absatz": words of a sentence, not a command.
const NO_COMMAND_AFTER: &[&str] = &["eine", "einer", "die", "der", "diese", "dieser", "jede", "jeder", "keine", "keiner", "ein", "einen", "einem", "den", "dem", "kein", "keinen", "pro", "in", "im", "ans"];

/// The words with the marks in them that were said, and the lines that were said to begin.
/// `goes_on`: a command follows, so a comma at the end isn't meant either.
fn written(text: &str, said: &[Word], goes_on: bool) -> Vec<Dictated> {
    let word = |at: usize| said.get(at).map_or("", |(.., w)| w.as_str());
    let (mut found, mut from, mut at, mut capital) = (Vec::new(), 0, 0, false);
    let mut push = |found: &mut Vec<Dictated>, range: std::ops::Range<usize>, line: bool| {
        if !range.is_empty() {
            let part = &text[said[range.start].0..said[range.end - 1].1];
            // The comma is the recognizer's, which took "neue Zeile" for a part of the sentence.
            let part = if line && !greets(&said[range]) || !line && goes_on { part.trim_end_matches(',') } else { part };
            let part = with_marks(part, &mut capital);
            capital |= line && part.ends_with(['.', '?', '!']);
            if !part.is_empty() {
                found.push(Dictated::Text(part));
            }
        }
    };
    while at < said.len() {
        let line = match (word(at), word(at + 1)) {
            // "Neue Zeilen sind gut."
            ("neue", "zeilen") if at + 2 < said.len() && !text[..said[at + 1].1].ends_with(['.', ',']) => None,
            ("neue" | "neuer" | "neuen" | "nächste", "zeile" | "zeilen" | "zeil") => Some((2, Dictated::NewLine)),
            ("neuzeile" | "zeilenumbruch", _) => Some((1, Dictated::NewLine)),
            ("neuer" | "neue" | "neuen" | "nächster", "absatz") => Some((2, Dictated::NewParagraph)),
            _ => None,
        };
        // "… und dann eine neue Zeile": told, and none of the words.
        let then = at >= 2 && matches!(word(at - 1), "eine" | "ein" | "einen") && word(at - 2) == "dann";
        match line.filter(|_| at == 0 || then || !NO_COMMAND_AFTER.contains(&word(at - 1))) {
            Some((count, line)) => {
                let mut until = at - usize::from(then);
                while until > from + 1 && matches!(word(until - 1), "und" | "dann" | "danach") {
                    until -= 1;
                }
                push(&mut found, from..until, true);
                found.push(line);
                at += count;
                at += usize::from(word(at) == "bitte");
                // "… neue Zeile und dann Max"
                at += if (word(at), word(at + 1)) == ("und", "dann") && at + 2 < said.len() && text[said[at].0..].starts_with('u') { 2 } else { 0 };
                from = at;
            }
            None => at += 1,
        }
    }
    push(&mut found, from..said.len(), false);
    found
}

/// "Liebe Frau Müller," at the head of a letter: that comma stays.
fn greets(said: &[Word]) -> bool {
    said.len() <= 6 && matches!(said[0].2.as_str(), "liebe" | "lieber" | "liebes" | "hallo" | "hi" | "hey" | "guten" | "moin" | "servus" | "sehr" | "sehrgeehrte") && !said.iter().any(|(.., w)| w.starts_with("gr") && (w.ends_with("ße") || w.ends_with("ßen") || w.ends_with("uß")))
}

#[cfg(test)]
fn marks(text: &str) -> String {
    with_marks(text, &mut false)
}

/// Punctuation said as a word ("Hallo Max Komma wie geht's Fragezeichen"). `capital`: a sentence
/// ended before this, so the next word begins one.
fn with_marks(text: &str, capital: &mut bool) -> String {
    const SAID: &[(&str, &str)] = &[("komma", ","), ("punkt", "."), ("fragezeichen", "?"), ("fragzeichen", "?"), ("ausrufezeichen", "!"), ("ausrufungszeichen", "!"), ("doppelpunkt", ":"), ("semikolon", ";"), ("strichpunkt", ";")];
    // "Ich komme späterpunkt": heard as one word. Real ones ("Treffpunkt") have a capital.
    let apart = |word: &'_ str| -> Option<usize> {
        let end = word.trim_end_matches(MARKS).len();
        let name = SAID.iter().find(|(name, _)| word[..end].ends_with(name) && end > name.len() + 1)?.0;
        word.starts_with(char::is_lowercase).then_some(end - name.len())
    };
    let raw: Vec<&str> = text.split_whitespace().flat_map(|word| match apart(word) {
        Some(at) => vec![&word[..at], &word[at..]],
        None => vec![word],
    }).collect();
    let plain: Vec<String> = raw.iter().map(|word| bare(word)).collect();
    let mut out = String::new();
    // What was put there last was said, so it isn't the recognizer's own guess.
    let (mut said_mark, mut at) = (false, 0);
    while at < raw.len() {
        // "Ausrufe Zeichen" is heard as two words.
        let (name, count) = match plain.get(at + 1) {
            Some(next) if next == "zeichen" && matches!(plain[at].as_str(), "frage" | "frages" | "ausrufe" | "ausrufungs") => (if plain[at].starts_with('f') { "fragezeichen" } else { "ausrufezeichen" }, 2),
            _ => (plain[at].as_str(), 1),
        };
        if let Some(sign) = in_an_address(&plain, at).filter(|_| !out.is_empty()) {
            out.truncate(out.trim_end_matches(['.', ',']).len());
            out.push(sign);
            out.push_str(raw[at + 1].to_lowercase().trim_end_matches(['.', ',']));
            at += 2;
            // "Die Datei heißt Rechnung Punkt PDF.": that sentence ends there.
            if at == raw.len() && at > 4 && raw[at - 1].ends_with('.') {
                out.push('.');
            }
            said_mark = false;
            continue;
        }
        let mark = SAID.iter().find(|(said, _)| *said == name).map(|(_, mark)| *mark).filter(|_| !is_a_word(&raw, &plain, at));
        match mark {
            Some(mark) => {
                if !said_mark {
                    let kept = out.trim_end_matches(['.', ',', '?', '!', ':', ';']).len();
                    out.truncate(kept);
                }
                out.push_str(mark);
                said_mark = true;
                *capital = matches!(mark, "." | "?" | "!");
            }
            None => {
                if !out.is_empty() {
                    out.push(' ');
                }
                let mut letters = raw[at].chars();
                match letters.next() {
                    Some(first) if *capital => out.extend(first.to_uppercase().chain(letters)),
                    _ if said_mark => out.push_str(&after_a_comma(raw[at])),
                    _ => out.push_str(raw[at]),
                }
                (*capital, said_mark) = (false, false);
            }
        }
        at += count;
    }
    out
}

/// "Google punkt de", "max punkt müller at gmail punkt com": the sign that word stands for.
fn in_an_address(plain: &[String], at: usize) -> Option<char> {
    // "3 Komma 5"
    let digits = |at: Option<usize>| at.and_then(|at| plain.get(at)).is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()));
    if plain.get(at)? == "komma" && digits(at.checked_sub(1)) && digits(Some(at + 1)) {
        return Some(',');
    }
    let sign = match plain.get(at)?.as_str() {
        "punkt" => '.',
        "at" | "ät" | "klammeraffe" => '@',
        "minus" | "bindestrich" => '-',
        _ => return None,
    };
    let ends = sign == '.' && plain.get(at + 1).is_some_and(|w| matches!(w.as_str(), "de" | "com" | "net" | "org" | "at" | "ch" | "pdf" | "png" | "jpg" | "txt" | "docx" | "xlsx" | "zip" | "exe" | "mp3" | "mp4"));
    (ends || in_an_address(plain, at + 2).is_some()).then_some(sign)
}

/// "Der Punkt", "ein wichtiger Punkt", "Da fehlt ein Komma", "drei Komma fünf": the word is meant
/// and not the mark.
fn is_a_word(raw: &[&str], plain: &[String], at: usize) -> bool {
    let word = |at: Option<usize>| at.and_then(|at| plain.get(at)).map_or("", String::as_str);
    let (name, before, after) = (word(Some(at)), word(at.checked_sub(1)), word(Some(at + 1)));
    let number = |w: &str| super::count::number(w).is_some();
    if name == "komma" && number(before) && number(after) || name == "punkt" && (after == "für" || before == "für" || number(after)) {
        return true;
    }
    // Where the recognizer ended a sentence before it, the word stands alone.
    if before.is_empty() || raw[at - 1].ends_with(['.', ',', '?', '!', ':', ';']) {
        return false;
    }
    let two_before = word(at.checked_sub(2));
    // "Das Komma fehlt." But "Das Komma was du sagst".
    if before == "das" && !matches!(after, "" | "was") && (at == 1 || raw[at - 2].ends_with(['.', '?', '!'])) {
        return true;
    }
    let to_it = |w: &str| matches!(w, "einem" | "dem" | "keinem" | "diesem" | "jedem" | "welchem" | "am" | "im" | "zum" | "beim" | "vom");
    if !name.ends_with("punkt") {
        // "Lädst du mich ein Fragezeichen" is a question, "Da fehlt ein Fragezeichen" isn't.
        return to_it(before) || matches!(before, "kein" | "dieses" | "jedes") || before == "ein" && (name == "komma" || matches!(two_before, "fehlt" | "ist" | "noch" | "steht" | "kommt" | "mit" | "gehört" | "wäre")) || two_before == "ein" && before.ends_with("es");
    }
    let it = |w: &str| matches!(w, "der" | "dieser" | "jeder" | "welcher");
    let one = |w: &str| matches!(w, "ein" | "kein" | "mein" | "dein" | "unser");
    let the_one = |w: &str| to_it(w) || matches!(w, "den" | "einen" | "keinen" | "meinen" | "deinen" | "diesen" | "jeden" | "welchen");
    let small = raw[at - 1].chars().next().is_some_and(char::is_lowercase);
    it(before) || one(before) || the_one(before) || matches!(before, "nächster" | "erster" | "zweiter" | "dritter" | "vierter" | "letzter" | "weiterer")
        || small && (it(two_before) && before.ends_with('e') || one(two_before) && before.ends_with("er") || the_one(two_before) && before.ends_with("en"))
}

/// "Hallo Max," – "Wie geht es dir?": the recognizer begins every phrase with a capital. Only words
/// that are surely written small.
fn after_a_comma(text: &str) -> String {
    const SMALL: &[&str] = &[
        "wie", "was", "wo", "wann", "wer", "warum", "wohin", "ich", "du", "er", "es", "wir", "und", "aber", "oder", "weil", "dass", "denn", "sondern", "damit", "wenn", "ob", "als", "da", "dann", "das", "die", "der", "den", "dem", "ein", "eine", "einen", "mein", "meine", "dein", "deine", "kannst", "hast", "bist", "vielen", "mit", "in", "auf", "zu", "nicht",
        "auch", "noch", "bitte", "vielleicht", "danke", "hier", "heute", "gestern", "übermorgen", "jetzt", "immer", "wieder", "nur", "schon", "gar", "sehr", "sogar", "etwa", "ungefähr", "mehr", "weniger",
        "im", "am", "um", "an", "bei", "beim", "von", "vom", "für", "nach", "vor", "über", "unter", "aus", "bis", "ab", "zum", "zur", "ohne", "gegen", "durch", "seit", "zwischen", "während", "einem", "einer", "meinen", "meinem", "meiner", "deinen", "deinem", "deiner", "unser", "unsere",
        "unseren", "seine", "seinen", "kein", "keine", "keinen", "diese", "dieser", "dieses", "diesen", "diesem", "ist", "sind", "war", "hat", "kann", "soll", "muss", "wird", "man", "mich", "mir", "dich", "dir", "uns", "sich", "ihn", "ihm", "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht",
        "neun", "zehn", "elf", "zwölf",
    ];
    let first = text.split_whitespace().next().map(bare).unwrap_or_default();
    let mut chars = text.chars();
    match chars.next() {
        Some(capital) if SMALL.contains(&first.as_str()) => capital.to_lowercase().chain(chars).collect(),
        _ => text.to_string(),
    }
}

const MARKS: [char; 6] = [',', '.', '?', '!', ':', ';'];

/// What was dictated as a phrase of its own, put behind `before` (what stands in front of the
/// cursor, as far as NOVA knows): how many characters of that go first, and what is typed then.
pub fn continued(before: &str, text: &str) -> (u32, String) {
    /// No sentence ends with one of these: the user only thought for a moment, and the full stop
    /// is the recognizer's.
    const GOES_ON: &[&str] = &[
        "und", "oder", "aber", "weil", "dass", "wenn", "eine", "einen", "einem", "einer", "den", "dem", "des", "im", "zum", "zur", "vom", "beim", "für", "von", "sehr", "meine", "meinen", "meinem", "meiner", "deine", "deinen", "deinem", "deiner", "unsere", "unseren", "unserem", "unserer", "ihren", "ihrem",
    ];
    let words = before.trim_end_matches([' ', '\u{a0}']);
    let spaces = if words.is_empty() { 0 } else { before.chars().count() - words.chars().count() };
    let without_mark = ((spaces + usize::from(words.ends_with(MARKS))) as u32, words.trim_end_matches(MARKS));
    // "Wie geht es dir." – "Fragezeichen": instead of the recognizer's full stop.
    if text.starts_with(MARKS) {
        return (without_mark.0, text.to_string());
    }
    if words.ends_with('.') && !words.ends_with("..") {
        let last = without_mark.1.rsplit(char::is_whitespace).next().map(bare).unwrap_or_default();
        if GOES_ON.contains(&last.as_str()) {
            return (without_mark.0, format!(" {}", after_a_comma(text)));
        }
        // "Ich wollte sagen." – "Dass ich später komme."
        if matches!(bare(text.split_whitespace().next().unwrap_or_default()).as_str(), "dass" | "sodass" | "sondern") {
            return (without_mark.0, format!(", {}", text.chars().next().into_iter().flat_map(char::to_lowercase).chain(text.chars().skip(1)).collect::<String>()));
        }
    }
    // "Um halb neun" – "Im Rathaus": nothing ended there, so no sentence begins.
    let text = if words.ends_with(|c: char| c.is_alphanumeric() || matches!(c, ',' | '%' | '€' | ')')) { after_a_comma(text) } else { text.to_string() };
    (0, if joins(before, &text) { format!(" {text}") } else { text })
}

/// Whether a space belongs between what stands there and this.
pub fn joins(before: &str, text: &str) -> bool {
    // Word ends a table's cell with a mark of its own.
    let open = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '(' | '[' | '{' | '<' | '/' | '\\' | '@' | '#' | '„' | '‚' | '«' | '=' | '_' | '-' | '\u{feff}' | '\u{200b}' | '\u{fffc}');
    let quote = before.strip_suffix('"').is_some_and(|before| before.is_empty() || before.ends_with(char::is_whitespace));
    !quote && !text.starts_with(MARKS) && !text.starts_with('\n') && before.chars().next_back().is_some_and(|c| !open(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(said: &str) -> Option<(String, bool)> {
        typed(said).map(|t| (t.text, t.sure))
    }

    #[test]
    fn types_what_follows_as_it_was_said() {
        assert_eq!(text("Tippe Hallo Welt."), Some(("Hallo Welt".into(), true)));
        assert_eq!(text("Schreib hier rein: Bin gleich da!"), Some(("Bin gleich da!".into(), true)));
        assert_eq!(text("Hey NOVA, schreib bitte mal Hallo Max, wie geht es dir?"), Some(("Hallo Max, wie geht es dir?".into(), false)));
        assert_eq!(text("Gib Berlin ein."), Some(("Berlin".into(), false)));
        assert_eq!(text("Diktiere ich komme heute etwas später nach Hause."), Some(("Ich komme heute etwas später nach Hause.".into(), true)));
        assert_eq!(text("Schreib ins Feld Müller"), Some(("Müller".into(), true)));
        let with_enter = typed("Schreib Guten Morgen und drück Enter.").unwrap();
        assert_eq!((with_enter.text.as_str(), with_enter.enter), ("Guten Morgen", true));
        // Only words in a text field: what they say doesn't matter.
        assert_eq!(text("Tippe bitte lösch die alte Datei"), Some(("lösch die alte Datei".into(), true)));
    }

    #[test]
    fn what_has_to_be_thought_up_or_sent_goes_to_the_ai() {
        for said in [
            "Schreib ein Gedicht über den Winter", "Schreib Max, dass ich später komme", "Schreib eine Mail an Luca", "Schreib mir eine Liste", "Tipp auf Speichern", "Tipp das an", "Schreib", "Tippe", "Schreib Luca eine Nachricht", "Schreib das Wort nochmal", "Schreib Hallo und schick es ab", "Gib mir mal die Datei", "Öffne Paint",
            "Mal ein Haus", "",
        ] {
            assert_eq!(typed(said), None, "{said}");
        }
    }

    #[test]
    fn a_dictation_begins_ends_and_is_corrected_by_voice() {
        for said in ["Diktat", "Ich will diktieren.", "Hey NOVA, schreib mit!", "Diktiermodus an"] {
            assert!(begins(said), "{said}");
        }
        assert!(!begins("Diktiere Hallo"));
        assert_eq!(dictated("Diktat beenden."), [Dictated::End]);
        assert_eq!(dictated("Fertig."), [Dictated::End]);
        assert_eq!(dictated("Neue Zeile."), [Dictated::NewLine]);
        assert_eq!(dictated("Neuer Absatz"), [Dictated::NewParagraph]);
        assert_eq!(dictated("Lösch das."), [Dictated::TakeBack]);
        assert_eq!(dictated("Abschicken"), [Dictated::Send]);
        // A sentence with those words in it is just a sentence.
        assert_eq!(dictated("Ich bin fertig mit der Arbeit."), [Dictated::Text("Ich bin fertig mit der Arbeit.".into())]);
        assert_eq!(dictated("Öffne bitte das Fenster."), [Dictated::Text("Öffne bitte das Fenster.".into())]);
    }

    #[test]
    fn punctuation_can_be_said() {
        assert_eq!(marks("Hallo Max Komma wie geht es dir Fragezeichen"), "Hallo Max, wie geht es dir?");
        assert_eq!(marks("Das ist der Punkt an der Sache Punkt."), "Das ist der Punkt an der Sache.");
        assert_eq!(marks("Komma"), ",");
        assert!(!joins("Hallo", ", und"));
        assert!(joins("Hallo", "und"));
    }

    /// Sentences as the recognizer wrote them, said by NOVA's own and two other voices.
    #[test]
    fn a_sentence_to_type_is_understood_as_it_is_said_and_heard() {
        for (said, text, sure) in [
            ("Schreib Hallo rein.", "Hallo", true),
            ("Schreibt da Hallo rein.", "Hallo", true),
            ("Schreib da mal Hallo hin", "Hallo", true),
            ("Schreib Hallo Welt in das Textfeld.", "Hallo Welt", true),
            ("Schreibt ins Textfeld Hallo Welt.", "Hallo Welt", true),
            ("Schreit hier rein, bin gleich da.", "bin gleich da", true),
            ("Schreib Hallo Welt hierhin", "Hallo Welt", true),
            ("Schreib in dieses Feld hier Hallo", "Hallo", true),
            ("Schreib Hallo Welt in dieses Feld hier", "Hallo Welt", true),
            ("Schreib den Satz: ich bin gleich da", "ich bin gleich da", true),
            ("Schreib das Wort Haus", "Haus", true),
            ("Schreib die Zahl 5", "5", true),
            ("Schreib Hallo Max bitte rein", "Hallo Max", true),
            ("Schreib Bitte melde dich", "Bitte melde dich", false),
            ("Schreib Können wir das morgen machen?", "Können wir das morgen machen?", false),
            ("Schreib Hallo Max rein, bitte.", "Hallo Max", true),
            ("Tippe den Code 1234 ein", "1234", true),
            ("Tippe max@web.de ist meine neue Adresse", "max@web.de ist meine neue Adresse", true),
            ("Tippe iPhone ist mir zu teuer", "iPhone ist mir zu teuer", true),
            ("Schreib Hallo Welt und dann neue Zeile und dann Max", "Hallo Welt\nMax", false),
            ("Schreib ich komme vorbei und drück dich ganz fest", "Ich komme vorbei und drück dich ganz fest", false),
            ("Tippe den Text Hallo Welt", "Hallo Welt", true),
            ("Schreib Hallo und dann neue Zeile", "Hallo\n", false),
            ("Schreib komm doch rein.", "komm doch rein", false),
            ("Tippe Hallo Welt ein.", "Hallo Welt", true),
            ("Tippe ich lade dich ein", "ich lade dich ein", true),
            ("Type Hallo Max.", "Hallo Max", true),
            ("Tippe google.de.", "google.de", true),
            ("Tippe Google Punkt de", "Google.de", true),
            ("Tippe Rechnung Punkt PDF", "Rechnung.pdf", true),
            ("Tippe 20 %", "20 %", true),
            ("Tippe max punkt müller at gmail punkt com", "max.müller@gmail.com", true),
            ("Schreib Hallo Max, komma, wie geht es dir? Fragezeichen.", "Hallo Max, wie geht es dir?", false),
            ("Schreib Milch, neue Zeile, Brot, neue Zeile, Eier.", "Milch\nBrot\nEier.", false),
            ("Schreib einfach nur Hallo.", "Hallo", false),
            ("Schreib „Hallo Welt“.", "Hallo Welt", false),
            ("Nein, schreib Hallo Welt.", "Hallo Welt", false),
            ("Schreib ein Berlin", "", false),
            ("Gib ein: Berlin", "Berlin", true),
            ("Tippe ein: Hallo Welt", "Hallo Welt", true),
            ("Tippe was machst du heute", "was machst du heute", true),
            ("Schreib hier rein: ein Bier bitte", "ein Bier bitte", true),
            ("Schreib Hallo Luca", "Hallo Luca", false),
            ("Schreib ich komme und bringe Kuchen mit", "Ich komme und bringe Kuchen mit", false),
            ("Schreib hier rein, mir geht es gut", "mir geht es gut", true),
            ("Tippe Lösch das und schließ das Fenster", "Lösch das und schließ das Fenster", true),
            ("Schreib wir fahren in den Urlaub.", "Wir fahren in den Urlaub.", false),
            ("Schreib viele Grüße an deine Frau.", "Viele Grüße an deine Frau.", false),
        ] {
            assert_eq!(super::typed(said).map(|t| (t.text, t.sure)), (!text.is_empty()).then(|| (text.to_string(), sure)), "{said}");
        }
        for said in ["Tippe Hallo Welt und drück Enter.", "Tippe Hallo Welt Enter.", "Tippe Hallo Welt und drück Ente", "Tippe Hallo Welt, dann Enter", "Gib Hallo Welt ein und drück Enter.", "Tippe Hallo Welt und bestätige mit Enter", "Schreib Hallo Welt rein und dann auf Enter drücken"] {
            assert_eq!(super::typed(said).map(|t| (t.text, t.enter)), Some(("Hallo Welt".into(), true)), "{said}");
        }
        for said in ["Schreib wir treffen uns danach", "Schreib ich drücke die Taste Enter", "Schreib heute gibt es Ente"] {
            assert_eq!(super::typed(said).map(|t| t.enter), Some(false), "{said}");
        }
    }

    #[test]
    fn where_it_goes_whom_it_is_for_and_what_else_there_is_to_do_is_for_the_ai() {
        for said in [
            "Tippe ins Suchfeld Katzen", "Tippe in das Suchfeld Katzen ein.", "Gib bei Google Berlin ein", "Gib Berlin als Ziel ein", "Schreib Hallo in den Chat", "Schreib Hallo in Word", "Schreib Hallo darunter", "Schreib Hallo auf Englisch", "Schreib dreimal Hallo", "Schreib 10 mal Hallo", "Schreib Milch auf",
            "Schreib Mama ich komme später", "Schreib Max, wann kommst du", "Schreib Lisa: Bin gleich da", "Schreib Hallo an Max", "Diktiere eine Mail an Luca", "Schreib nichts mehr", "Schreib Hallo und dann schick es ab", "Schreib Hallo und abschicken", "Schreib Hallo, schick es ab", "Schreib Hallo und klick auf OK", "Tippe 500 und bestätige", "Tipp da drauf", "Tippe Enter",
            "Schreibt ihr noch?", "Tippt er schon wieder?", "Schreiben wir morgen eine Arbeit?",
            "Schreib hier eine Entschuldigung rein", "Schreib hier ein kurzes Gedicht über Katzen", "Schreib hier rein: ein Gedicht über Katzen", "Tippe einen Text über Hunde", "Schreib da irgendwas rein", "Schreib da was Schönes rein", "Schreib hier rein, dass ich später komme", "Schreib da oben Hallo rein", "Gib mein Passwort ein", "Gib den Code 1234 ein", "Tippe das Passwort",
            "Gib ein Beispiel", "Schreib Luca Hallo", "Schreib der Oma Hallo", "Schreib den Text neu", "Schreib den Text etwas freundlicher", "Schreib den Satz zu Ende", "Schreib Hallo in die Gruppe", "Schreib Hallo und mach das fett", "Schreib Hallo Welt und dann öffne Paint", "Schreib Hallo in das erste Feld und Tschüss in das zweite", "Schreibt mir einer mal rein", "Schreiben Sie hier rein", "Schreib Python Code für Tetris", "Schreib als Überschrift Einkaufsliste", "Tippe als Antwort Hallo", "Schreib die Zahlen von eins bis zehn", "Schreib das Wort 3 mal", "Schreib langsamer", "Schreib da nicht rein", "Schreib es rein", "Schreib Hallo ohne Punkt", "Schreib Hallo mit drei Ausrufezeichen", "Schreib Hallo in Anführungszeichen", "Schreib Hallo groß", "Schreib stattdessen Tschüss", "Schreib lieber Tschüss", "Schreib Hallo statt Tschüss", "Tippe Escape", "Schreib den Namen Müller rein", "Schreib bei Name Max", "Schreib Hallo in Zelle B2", "Schreib den Code Zeile für Zeile", "Tippe Hallo und drück Tab", "Tippe Hallo und drück Strg S", "Schreib Hallo Welt, drück Enter und schreib wie geht's", "Schreib hier Hallo und mach das fett", "Schreib Hallo und drück auf Senden", "Schreib nicht so schnell", "Tippe schneller", "Schreib mein Passwort rein", "Schreib Max auf Discord Hallo", "Schreib Max im Teams Chat Hallo",
        ] {
            assert_eq!(super::typed(said), None, "{said}");
        }
    }

    #[test]
    fn talk_about_writing_is_typed_nowhere() {
        for said in [
            "Schreib ich dir gleich.", "Ja, schreib ich dir nachher.", "Okay, dann schreib ich ihm mal.", "Schreibe ich dir.", "Schreib ich heute noch.", "Schreib ich nicht.", "Schreib ich Mama später.", "Schreib du ihm doch.", "Tippe ich gerade.", "Schreib, wenn du da bist.", "Ja, schreib, wenn du zu Hause bist.", "Schreib einfach, wenn was ist.",
            "Schreib, sobald du da bist.", "Schreib mal wieder.", "Schreib ab.", "Schreib ihn an.", "Schreib Tim an.", "Tipp nicht so laut!",
        ] {
            assert_eq!(super::typed(said), None, "{said}");
        }
        for (said, text) in [
            ("Schreib ich komme um acht", "ich komme um acht"), ("Schreib ich bin gleich da", "ich bin gleich da"), ("Schreib ich auch", "ich auch"), ("Schreib: Ich dir auch", "Ich dir auch"), ("Schreib wir kommen später", "wir kommen später"), ("Schreib du fehlst mir", "du fehlst mir"), ("Schreib ich hab dich lieb", "ich hab dich lieb"), ("Schreib hier rein wenn du da bist", "wenn du da bist"),
        ] {
            assert_eq!(super::typed(said).map(|t| t.text).as_deref(), Some(text), "{said}");
        }
    }

    #[test]
    fn a_breath_before_the_words_is_no_end() {
        for said in ["Schreib hier rein.", "Schreibt hier rein.", "Schreib ins Textfeld", "Tippe hier rein", "Schreib folgendes:", "Schreib den Satz", "Tippe den Text", "Schreib das", "Gib ein"] {
            assert!(waits(said), "{said}");
        }
        assert!(words_follow("Schreib hier rein.") && words_follow("Schreib") && words_follow("Gib ein"));
        assert!(!words_follow("Schreib an") && !words_follow("Schreib das"));
        for said in ["Tipp hier", "Schreib Hallo", "Gib Berlin ein", "Schreib mit", "Hallo"] {
            assert!(!waits(said), "{said}");
        }
    }

    #[test]
    fn a_dictation_begins_however_it_is_asked_for() {
        for said in [
            "Starte bitte ein Diktat.", "Mach mal ein Diktat", "Mach das Diktat an", "Nimm ein Diktat auf", "Schreibt mit.", "Schreib bitte alles mit, was ich sage.", "Schreibt alles auf, was ich sage.", "Schreib mir auf, was ich sage", "Kannst du bitte mitschreiben?", "Ich diktiere dir jetzt was.", "Lass mich diktieren", "Ich will dir was diktieren",
        ] {
            assert!(begins(said), "{said}");
            assert_eq!(dictated(said), [], "said twice it is not written down: {said}");
        }
        for said in ["Was ist ein Diktat?", "Wir schreiben morgen ein Diktat", "Ich habe ein Diktat geschrieben", "Schreib Max mit", "Diktat beenden", "Schreib nicht mit", "Was hast du mitgeschrieben"] {
            assert!(!begins(said), "{said}");
        }
    }

    #[test]
    fn a_dictation_ends_however_it_is_said_and_heard() {
        for said in ["Diktat beenden, bitte.", "Beende bitte das Diktat.", "Mach das Diktat aus.", "Ich möchte das Diktat beenden.", "Diktat ist fertig", "Dichtab beenden", "Detacht beenden.", "Hör aufzuschreiben", "Okay, fertig.", "Stopp.", "Halt.", "Aufhören.", "Schluss jetzt.", "Schreib nicht mehr."] {
            assert_eq!(dictated(said), [Dictated::End], "{said}");
        }
        let text = |text: &str| Dictated::Text(text.into());
        // Without a pause it is one phrase with the words before it.
        assert_eq!(dictated("Viele Grüße, neue Zeile, Peter, Diktat beenden."), [text("Viele Grüße"), Dictated::NewLine, text("Peter"), Dictated::End]);
        assert_eq!(dictated("Ich komme um acht Diktat Ende"), [text("Ich komme um acht"), Dictated::End]);
        assert_eq!(dictated("Ich mache jetzt Schluss. Diktat beenden."), [text("Ich mache jetzt Schluss."), Dictated::End]);
        assert_eq!(dictated("Hallo Max, abschicken."), [text("Hallo Max"), Dictated::Send]);
        assert_eq!(dictated("Lösch das. Lösch das."), [Dictated::TakeBack, Dictated::TakeBack]);
        assert_eq!(dictated("Ich komme um acht. Stopp."), [text("Ich komme um acht."), Dictated::End]);
        assert_eq!(dictated("Hallo Max, Enter."), [text("Hallo Max"), Dictated::Enter]);
        assert_eq!(dictated("Morgen muss ich das Diktat beenden."), [text("Morgen muss ich das Diktat beenden.")]);
        assert_eq!(dictated("Ich muss aufhören."), [text("Ich muss aufhören.")]);
        assert_eq!(dictated("Drück dann auf Enter."), [text("Drück dann auf Enter.")]);
        assert!(ends_for_more("Diktat beenden und speichern.") && ends_for_more("Diktat beenden. Öffne Paint."));
        assert!(!ends_for_more("Diktat beenden, bitte.") && !ends_for_more("Das Diktat beenden und gehen") && !ends_for_more("Diktat beenden"));
        assert!(is_over("Diktat beenden") && is_over("Schreibt nicht mehr mit."));
        assert!(!is_over("Diktat"));
    }

    #[test]
    fn small_words_are_text_too_and_a_cough_is_nothing() {
        for said in ["Hallo.", "Danke.", "Okay.", "Ja.", "Und?", "Bitte.", "Das kostet 5 €", "Ich brauche 20 % mehr – mindestens."] {
            assert_eq!(dictated(said), [Dictated::Text(said.into())], "{said}");
        }
        assert_eq!(dictated("Äh."), []);
        assert_eq!(dictated("Hm, hm."), []);
    }

    #[test]
    fn new_lines_can_be_said_in_the_middle() {
        let text = |text: &str| Dictated::Text(text.into());
        assert_eq!(dictated("Liebe Frau Müller, neue Zeile, vielen Dank für Ihre Nachricht. Punkt."), [text("Liebe Frau Müller,"), Dictated::NewLine, text("vielen Dank für Ihre Nachricht.")]);
        assert_eq!(dictated("Das war es, Punkt Neuer Absatz mit freundlichen Grüßen, neue Zeile Peter Schmidt"), [text("Das war es."), Dictated::NewParagraph, text("Mit freundlichen Grüßen"), Dictated::NewLine, text("Peter Schmidt")]);
        assert_eq!(dictated("Hallo Max und dann eine neue Zeile"), [text("Hallo Max"), Dictated::NewLine]);
        assert_eq!(dictated("Neuzeile, zweitens Brot"), [Dictated::NewLine, text("zweitens Brot")]);
        for said in ["Füge eine neue Zeile ein.", "In der neuen Zeile steht nichts.", "Neue Zeilen sind gut.", "Dann kommt ein neuer Absatz."] {
            assert_eq!(dictated(said), [text(said)], "{said}");
        }
    }

    #[test]
    fn words_and_all_of_it_are_taken_back() {
        for said in ["Lösch das bitte.", "Löscht das.", "Streicht das.", "Nein, lösch das.", "Löscht den letzten Satz."] {
            assert_eq!(dictated(said), [Dictated::TakeBack], "{said}");
        }
        for said in ["Lösch das letzte Wort.", "Löscht das letzte Wort.", "Letztes Wort löschen"] {
            assert_eq!(dictated(said), [Dictated::TakeBackWord], "{said}");
        }
        assert_eq!(dictated("Alles löschen."), [Dictated::TakeBackAll]);
    }

    #[test]
    fn a_mark_is_told_from_the_word_for_it() {
        for (said, written) in [
            ("Hallo Max, komma, wie geht es dir? Fragezeichen.", "Hallo Max, wie geht es dir?"),
            ("Ich komme morgen Punkt, bis dann Punkt.", "Ich komme morgen. Bis dann."),
            ("Ich komme morgen. Punkt. Bis dann. Punkt.", "Ich komme morgen. Bis dann."),
            ("Das ist gut. Ausrufe Zeichen.", "Das ist gut!"),
            ("Kann das sein Fragezeichen", "Kann das sein?"),
            ("Kannst du das machen Fragezeichen", "Kannst du das machen?"),
            ("Lädst du mich ein Fragezeichen", "Lädst du mich ein?"),
            ("Geht das Fragezeichen Ausrufezeichen", "Geht das?!"),
            ("Na ja Punkt Punkt Punkt", "Na ja..."),
            ("Ich komme heute späterpunkt, bis dann!", "Ich komme heute später. Bis dann!"),
            ("Das Komma was du sagst Komma stimmt", "Das, was du sagst, stimmt"),
            ("Ich brauche 3 Komma 5 Kilo.", "Ich brauche 3,5 Kilo."),
            ("Die Datei heißt Rechnung Punkt PDF.", "Die Datei heißt Rechnung.pdf."),
        ] {
            assert_eq!(marks(said), written, "{said}");
        }
        for said in ["Das ist ein wichtiger Punkt.", "Das ist der Punkt.", "Das ist unser Treffpunkt.", "Zu diesem Punkt habe ich eine Frage.", "Wir treffen uns Punkt acht.", "Punkt für Punkt.", "Da fehlt ein Komma.", "Das Komma fehlt.", "Da fehlt ein Fragezeichen.", "Ich habe drei Komma fünf Prozent."] {
            assert_eq!(marks(said), said);
        }
    }

    #[test]
    fn a_phrase_goes_on_where_the_last_one_ended() {
        assert_eq!(continued("Wie geht es dir.", "?"), (1, "?".into()), "instead of the recognizer's full stop");
        assert_eq!(continued("Hallo Max ", ","), (1, ",".into()));
        assert_eq!(continued("Ich gehe in den.", "Supermarkt."), (1, " Supermarkt.".into()), "a moment to think is no end");
        assert_eq!(continued("Ich wollte sagen. ", "Dass ich später komme."), (2, ", dass ich später komme.".into()));
        assert_eq!(continued("Ich kaufe ein.", "Dann komme ich."), (0, " Dann komme ich.".into()));
        assert_eq!(continued("Ich habe eine...", "Idee"), (0, " Idee".into()));
        assert_eq!(continued("Hallo Max", ", wie geht's?"), (0, ", wie geht's?".into()));
        assert_eq!(continued("Hallo Max,", "Wie geht es dir?"), (0, " wie geht es dir?".into()), "no new sentence");
        assert_eq!(continued("Hallo Max.", "Wie geht es dir?"), (0, " Wie geht es dir?".into()));
        assert_eq!(continued("Um halb neun", "Im Rathaus."), (0, " im Rathaus.".into()));
        assert_eq!(continued("Um halb neun\n", "Im Rathaus."), (0, "Im Rathaus.".into()), "a line of its own");
        assert_eq!(continued("", "Hallo"), (0, "Hallo".into()));
        for open in ["(", "Er sagte \"", "\"", "Name\u{7}", "Hallo\n"] {
            assert_eq!(continued(open, "Hallo"), (0, "Hallo".into()), "{open:?}");
        }
        assert_eq!(continued("\"Hallo\"", "sagte er"), (0, " sagte er".into()));
        assert_eq!(continued("Hallo\r", "Max"), (0, "Max".into()));
    }

    #[test]
    fn everyday_words_need_no_ai() {
        for said in [
            "Der Film war gut", "Mein Name ist Max", "das Essen ist fertig", "kein Problem", "was machst du", "was geht", "es tut mir leid", "das ist super", "mir geht es gut", "alles klar", "alles Gute zum Geburtstag", "mit freundlichen Grüßen", "nicht schlimm", "noch einen schönen Tag", "auf jeden Fall", "in zehn Minuten bin ich da",
        ] {
            assert!(super::typed(&format!("Schreib {said}")).is_some_and(|t| !t.sure), "{said}");
        }
        for said in ["Schreib was über Hunde", "Schreib was du willst", "Schreib was Schönes", "Schreib was", "Schreib das Wort nochmal", "Schreib das nochmal", "Schreib es neu", "Schreib alles neu", "Schreib alles groß", "Schreib mit Kommas", "Schreib mir was", "Schreib keine Kommas", "Schreib nicht mehr", "Schreib noch einen Satz", "Schreib in Rot", "Schreib auf Milch kaufen", "Schreib um", "Schreib über Hunde"] {
            assert_eq!(super::typed(said), None, "{said}");
        }
    }
}
