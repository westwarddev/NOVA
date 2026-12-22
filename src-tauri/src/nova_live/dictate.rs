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

/// What a phrase means while NOVA takes dictation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dictated {
    Text(String),
    NewLine,
    NewParagraph,
    /// "Lösch das": the last piece goes again.
    TakeBack,
    Enter,
    End,
    /// "Abschicken": NOVA only does that when it's told which key.
    Send,
}

/// A word of the original with its place in it, and as it is compared (lower case, letters only).
fn words(text: &str) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    let mut from = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), from) {
            (false, None) => from = Some(at),
            (true, Some(start)) => {
                let plain: String = text[start..at].chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
                if !plain.is_empty() {
                    found.push((start, at, plain));
                }
                from = None;
            }
            _ => {}
        }
    }
    found
}

/// Said before the command and not part of it.
const BEFORE: &[&str] = &["hey", "hallo", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "äh", "ähm", "also", "und", "dann", "jetzt"];
const SOFT: &[&str] = &["bitte", "mal", "doch", "einfach", "kurz", "schnell", "jetzt", "da", "dort", "hier"];
/// "Schreib hier rein …": where, not what.
const PLACES: &[&[&str]] = &[&["rein"], &["hinein"], &["hin"], &["ins", "feld"], &["in", "das", "feld"], &["in", "das", "textfeld"], &["ins", "textfeld"], &["darein"], &["hierrein"], &["hierhin"], &["dahin"], &["folgendes"], &["folgenden", "text"]];
/// What follows "Schreib" when something is to be made up, sent or drawn: the AI's work.
const NOT_WORDS: &[&str] = &[
    "ein", "eine", "einen", "einem", "einer", "mir", "uns", "ihm", "ihr", "ihnen", "an", "dem", "was", "etwas", "irgendwas", "weiter", "noch", "darunter", "drunter", "darüber", "drüber", "daneben", "unten", "oben", "links", "rechts", "auf", "in", "ins", "im", "unter", "über", "dazu", "dahinter",
    "zurück", "mit", "alles", "das", "es", "bitte", "meinen", "meine", "meinem", "meiner", "mehr", "eins", "zwei", "drei", "code", "text",
];

/// "Tippe Hallo Welt", "Schreib hier rein: Bin gleich da", "Gib Berlin ein".
pub fn typed(text: &str) -> Option<Typed> {
    let said = words(text);
    let mut at = 0;
    while said.get(at).is_some_and(|(.., w)| BEFORE.contains(&w.as_str())) {
        at += 1;
    }
    let verb = said.get(at)?.2.as_str();
    let (mut sure, mut end) = (false, said.len());
    match verb {
        "tippe" | "tipp" | "diktiere" | "diktier" => sure = true,
        "schreib" | "schreibe" => {}
        // "Gib Berlin ein."
        "gib" if said.len() > at + 2 && said.last().is_some_and(|(.., w)| w == "ein") => end -= 1,
        _ => return None,
    }
    let is_type = matches!(verb, "tippe" | "tipp");
    at += 1;
    while said.get(at).is_some_and(|(.., w)| SOFT.contains(&w.as_str())) {
        at += 1;
        // "Schreib hier …", "Schreib da …"
        sure |= matches!(said[at - 1].2.as_str(), "hier" | "da" | "dort");
    }
    let place = PLACES.iter().find(|place| place.iter().enumerate().all(|(i, w)| said.get(at + i).is_some_and(|(.., said)| said == w)));
    if let Some(place) = place {
        at += place.len();
        sure = true;
    }
    if at >= end {
        return None;
    }
    let first = said[at].2.as_str();
    // "Tipp auf Speichern", "Tipp das an": a click.
    if is_type && place.is_none() && (matches!(first, "auf" | "an") || (end - at <= 3 && said[end - 1].2 == "an")) {
        return None;
    }
    if !sure && (NOT_WORDS.contains(&first) || a_message(&said[at..end])) {
        return None;
    }
    let (end, enter) = with_enter(&said, at, end);
    let sends = said[at..end].windows(2).any(|pair| pair[0].2 == "und" && SENDS.iter().any(|send| pair[1].2.starts_with(send)));
    // "… und schick es ab": sending is never done on the quick.
    if at >= end || sends {
        return None;
    }
    Some(Typed { text: tidy(&text[said[at].0..said[end - 1].1], end - at), enter, sure })
}

const SENDS: &[&str] = &["schick", "send", "verschick", "post"];

/// "Schreib Max, dass ich später komme": to somebody, not into a field.
fn a_message(rest: &[(usize, usize, String)]) -> bool {
    rest.iter().take(4).any(|(.., w)| matches!(w.as_str(), "dass" | "ob" | "er" | "sie")) || rest.iter().any(|(.., w)| matches!(w.as_str(), "nachricht" | "mail" | "email" | "whatsapp" | "gedicht" | "bewerbung" | "liste"))
}

/// "… und drück Enter": the words before it, and Enter.
fn with_enter(said: &[(usize, usize, String)], from: usize, end: usize) -> (usize, bool) {
    const TAILS: &[&[&str]] = &[&["und", "drück", "enter"], &["und", "drücke", "enter"], &["und", "drück", "auf", "enter"], &["und", "dann", "enter"], &["und", "enter"], &["und", "enter", "drücken"], &["und", "bestätige"], &["und", "bestätige", "mit", "enter"]];
    let tail = TAILS.iter().find(|tail| end - from > tail.len() && tail.iter().rev().enumerate().all(|(i, w)| said[end - 1 - i].2 == *w));
    tail.map_or((end, false), |tail| (end - tail.len(), true))
}

/// The recognizer ends everything with a full stop. After a word or two (a name, a search) it
/// was never meant; after a sentence it is.
fn tidy(text: &str, count: usize) -> String {
    let text = text.trim().trim_matches(|c| matches!(c, ':' | '„' | '“' | '"')).trim();
    let short = count <= 4 && !text.trim_end_matches('.').contains(['.', '!', '?']);
    let text = if short { text.trim_end_matches(['.', ',']) } else { text.trim_end_matches(',') };
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if !short => first.to_uppercase().chain(chars).collect(),
        _ => text.to_string(),
    }
}

fn plain(text: &str) -> String {
    words(text).into_iter().map(|(.., w)| w).skip_while(|w| BEFORE.contains(&w.as_str())).collect::<Vec<_>>().join(" ")
}

/// "Diktat", "Ich will diktieren", "Schreib mit": from now on everything is written down.
pub fn begins(text: &str) -> bool {
    matches!(
        plain(text).as_str(),
        "diktat" | "diktieren" | "diktat an" | "diktat starten" | "diktat start" | "starte diktat" | "starte das diktat" | "starte ein diktat" | "starte den diktiermodus" | "diktiermodus" | "diktiermodus an" | "diktiermodus starten" | "diktiere" | "diktier" | "ich diktiere" | "ich will diktieren" | "ich möchte diktieren"
            | "ich diktiere dir" | "ich möchte was diktieren" | "ich will was diktieren" | "ich will etwas diktieren" | "ich möchte etwas diktieren" | "kannst du mitschreiben" | "schreib mit" | "schreibe mit" | "mitschreiben" | "schreib alles mit" | "schreib mal mit" | "schreib was ich sage" | "schreib auf was ich sage" | "diktat beginnen"
    )
}

/// A phrase heard during a dictation.
pub fn dictated(text: &str) -> Dictated {
    match plain(text).as_str() {
        "diktat beenden" | "diktat aus" | "diktat ende" | "diktat stopp" | "diktat stop" | "diktat fertig" | "ende diktat" | "ende des diktats" | "beende diktat" | "beende das diktat" | "beende den diktiermodus" | "diktieren beenden" | "diktieren aus" | "diktiermodus aus" | "diktiermodus beenden" | "fertig" | "ich bin fertig" | "fertig diktiert"
        | "stopp" | "stop" | "stopp stopp" | "halt stopp" | "hör auf" | "hör auf zu schreiben" | "nicht mehr mitschreiben" => Dictated::End,
        "neue zeile" | "nächste zeile" | "zeilenumbruch" | "neue zeile bitte" => Dictated::NewLine,
        "neuer absatz" | "nächster absatz" | "absatz" | "leere zeile" | "leerzeile" => Dictated::NewParagraph,
        "lösch das" | "lösche das" | "das löschen" | "lösch das wieder" | "streich das" | "streiche das" | "das streichen" | "weg damit" | "das weg" | "mach das weg" | "rückgängig" | "mach das rückgängig" | "letzten satz löschen" | "lösch den satz" | "lösch den letzten satz" => Dictated::TakeBack,
        "enter" | "drück enter" | "drücke enter" | "enter drücken" | "eingabetaste" => Dictated::Enter,
        "abschicken" | "schick ab" | "schick das ab" | "schick es ab" | "absenden" | "senden" | "sende das" | "schicken" => Dictated::Send,
        _ => Dictated::Text(marks(text.trim())),
    }
}

/// Punctuation said as a word ("Hallo Max Komma wie geht's Fragezeichen"). "Punkt" only at the end:
/// "der Punkt ist" is a sentence.
fn marks(text: &str) -> String {
    const SAID: &[(&str, &str)] = &[("komma", ","), ("fragezeichen", "?"), ("ausrufezeichen", "!"), ("ausrufungszeichen", "!"), ("doppelpunkt", ":"), ("semikolon", ";"), ("strichpunkt", ";")];
    let mut out = String::new();
    let count = text.split_whitespace().count();
    for (i, word) in text.split_whitespace().enumerate() {
        let bare: String = word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        let last = i + 1 == count;
        let mark = SAID.iter().find(|(name, _)| *name == bare).map(|(_, mark)| *mark).or_else(|| (bare == "punkt" && last).then_some("."));
        match mark {
            // A mark alone, or as the first word: it goes behind what was typed before.
            Some(mark) => {
                let kept = out.trim_end_matches(['.', ',']).len();
                out.truncate(kept);
                out.push_str(mark);
            }
            None => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(word);
            }
        }
    }
    out
}

/// Whether a space belongs between what was typed before and this.
pub fn joins(text: &str) -> &'static str {
    if text.starts_with([',', '.', '?', '!', ':', ';', '\n']) { "" } else { " " }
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
        assert_eq!(dictated("Diktat beenden."), Dictated::End);
        assert_eq!(dictated("Fertig."), Dictated::End);
        assert_eq!(dictated("Neue Zeile."), Dictated::NewLine);
        assert_eq!(dictated("Neuer Absatz"), Dictated::NewParagraph);
        assert_eq!(dictated("Lösch das."), Dictated::TakeBack);
        assert_eq!(dictated("Abschicken"), Dictated::Send);
        // A sentence with those words in it is just a sentence.
        assert_eq!(dictated("Ich bin fertig mit der Arbeit."), Dictated::Text("Ich bin fertig mit der Arbeit.".into()));
        assert_eq!(dictated("Öffne bitte das Fenster."), Dictated::Text("Öffne bitte das Fenster.".into()));
    }

    #[test]
    fn punctuation_can_be_said() {
        assert_eq!(marks("Hallo Max Komma wie geht es dir Fragezeichen"), "Hallo Max, wie geht es dir?");
        assert_eq!(marks("Das ist der Punkt an der Sache Punkt."), "Das ist der Punkt an der Sache.");
        assert_eq!(marks("Komma"), ",");
        assert_eq!(joins(", und"), "");
        assert_eq!(joins("und"), " ");
    }
}
