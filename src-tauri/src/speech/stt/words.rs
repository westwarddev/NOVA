//! What a phrase is likely to be about, and what was no phrase at all.
//!
//! The recognizer knows 25 languages and guesses the language anew for every phrase. In two or
//! three words there is little to go by: "Öffne Paint" came out as "Of a pint", "Lauter" as
//! "Later", "Leiser" as "Liza". So it is told the words people say to NOVA; where two readings
//! sound alike, the one with such a word wins (`parakeet::tdt_decode`).

use std::collections::HashSet;
use std::sync::LazyLock;

/// Commands, what they are about, and the names of well-known programs and sites. Without "nova"
/// (the television would call it) and without "ja", "nein" and "okay" (a cough would say them).
const COMMANDS: &str = "\
    öffne öffnen starte starten schließ schließe such suche suchen nach mach mache mal male malen zeichne schreib \
    schreibe tippe tipp klick klicke drück drücke spiel spiele stopp halt pause weiter zurück runter hoch rauf \
    oben unten links rechts lauter leiser laut leise stumm ton musik lied nächstes nächster nächste letzter letzte \
    voriges tab tabs neuer neues neue seite fenster maximieren minimieren vollbild desktop bild bildschirm foto \
    screenshot nummern nummer zeig zeige mir das den die der dem ein eine einen einem und auf aus an ab zu bitte \
    live beenden beende kopier kopieren kopiere einfügen füg rückgängig speichern speicher lösch lösche löschen \
    markier alles nochmal noch mehr weniger viel bisschen timer stell stelle minuten minute sekunden stunde uhr \
    spät wie ist es was dach blau rot grün gelb schwarz weiß braun haus baum katze hund sonne himmel zoom rein \
    raus enter escape leertaste scroll scrolle diktat zeile absatz punkt komma eins zwei drei vier fünf sechs \
    sieben acht neun zehn elf zwölf dreizehn vierzehn fünfzehn zwanzig dreißig vierzig fünfzig hundert paint \
    youtube spotify discord google chrome explorer einstellungen hallo fertig wechsel wechsle zum zur nimm schick \
    antworte lies warte abbrechen anmelden lautstärke helligkeit größer kleiner wo wer warum wann heute morgen \
    wetter stop kreis rechteck quadrat dreieck stern herz linie pfeil farbe farben pinsel stift radierer \
    radiergummi füll fülle dicker dünner orange lila rosa grau auto blume gesicht vogel fisch mond wolke berg \
    wasser wiese tür garten edge firefox word excel steam minecraft roblox whatsapp netflix twitch amazon \
    wikipedia instagram tiktok reddit gmail pinterest editor rechner taskleiste papierkorb downloads ordner datei \
    browser video videos lofi";

/// Worth so much for each letter that fits, for as many letters as count. Measured with recordings
/// of 250 spoken requests and 300 from synthetic voices: less corrects less, and the double was no
/// better any more. Sentences without such a word came out as before.
const PER_LETTER: f32 = 0.5;
const LETTERS: usize = 8;

pub struct Words {
    whole: HashSet<&'static str>,
    begun: HashSet<&'static str>,
}

/// The words people say to NOVA.
pub static LIKELY: LazyLock<Words> = LazyLock::new(|| Words::new(COMMANDS));

impl Words {
    pub fn new(words: &'static str) -> Self {
        let whole: HashSet<&str> = words.split_whitespace().collect();
        let begun = whole.iter().flat_map(|word| word.char_indices().map(|(at, c)| &word[..at + c.len_utf8()])).collect();
        Self { whole, begun }
    }

    /// What a word is worth while it is still being spelled.
    pub fn so_far(&self, word: &str) -> f32 {
        if self.begun.contains(word) { worth(word) } else { 0.0 }
    }

    /// What it is worth once it is complete: nothing if it became another word.
    pub fn complete(&self, word: &str) -> f32 {
        if self.whole.contains(word) { worth(word) } else { 0.0 }
    }
}

fn worth(word: &str) -> f32 {
    PER_LETTER * word.chars().count().min(LETTERS) as f32
}

/// The voice detector was this sure of so few moments (32 ms each) of a phrase: rather a cough or
/// a cup than a word. Coughs, snoring, sipping and dogs stayed below it in 33 of 41 cases, people
/// only with a very short word.
const FEW: u32 = 4;

/// What was said, going by what the recognizer read: nothing where a noise was read as a word.
/// `sure`: how many moments of the phrase were speech without doubt (`Segmenter::sure`).
/// `writes`: NOVA takes down what is said, so "Haha" may be meant.
pub fn said(text: &str, sure: u32, writes: bool) -> String {
    /// How the recognizer writes breathing, coughing and humming.
    const SOUNDS: &[&str] = &["mm", "mmm", "mhm", "hm", "hmm", "uh", "um", "huh", "ah", "oh", "eh", "äh", "ähm", "öh", "ha", "he", "haha", "hahaha", "yoh"];
    /// "Ja", read as English; and what sipping and snoring are read as most often.
    const YES: &[&str] = &["yeah", "yes", "yep"];
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    if words.is_empty() {
        return String::new();
    }
    let laughs = |word: &str| word.starts_with("ha") || word == "he";
    if words.iter().all(|word| SOUNDS.contains(&word.as_str()) && !(writes && laughs(word)) || word.chars().count() == 1 && word.chars().all(char::is_alphabetic)) {
        return String::new();
    }
    let known = |word: &String| LIKELY.whole.contains(word.as_str()) || matches!(word.as_str(), "ja" | "nein" | "okay" | "ok" | "nova") || word.chars().all(|c| c.is_ascii_digit());
    if sure < FEW && !words.iter().any(known) {
        return String::new();
    }
    if !writes && words.iter().all(|word| YES.contains(&word.as_str())) {
        return "Ja.".into();
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_counts_while_it_is_spelled_and_only_if_it_is_finished() {
        let words = Words::new("öffne paint");
        assert_eq!((words.so_far("ö"), words.so_far("öff"), words.so_far("of")), (0.5, 1.5, 0.0));
        assert_eq!((words.complete("öffne"), words.complete("öff"), words.complete("öffnet")), (2.5, 0.0, 0.0));
        assert!(LIKELY.complete("paint") > 0.0 && LIKELY.complete("rückgängig") == PER_LETTER * LETTERS as f32);
        // Whoever only talks shouldn't call NOVA or agree to something.
        assert!(["nova", "ja", "nein", "okay"].iter().all(|word| LIKELY.complete(word) == 0.0));
    }

    #[test]
    fn a_noise_is_nothing_said() {
        for noise in ["Mm-hmm.", "Uh", "Oh.", "Ha ha ha.", "H", "Mm.", "S.", "", " ."] {
            assert_eq!(said(noise, 20, false), "", "{noise}");
        }
        // Sipping and a dog, as they were read. A person says it longer.
        for (noise, sure) in [("Yeah.", 0), ("What the", 1), ("Boom boom boom", 3), ("Thank you.", 0)] {
            assert_eq!(said(noise, sure, false), "", "{noise}");
        }
    }

    #[test]
    fn a_short_word_is_still_a_word() {
        assert_eq!(said("Stopp.", 2, false), "Stopp.");
        assert_eq!(said("Stop.", 1, false), "Stop.");
        assert_eq!(said("12.", 1, false), "12.");
        assert_eq!(said("Ja.", 3, false), "Ja.");
        assert_eq!(said("Hallo Max", 9, true), "Hallo Max");
        assert_eq!(said("Oh, das ist schön", 9, false), "Oh, das ist schön");
        // "Ja" in German is often read as English.
        assert_eq!(said("Yeah.", 8, false), "Ja.");
        assert_eq!(said("Haha", 8, true), "Haha");
    }
}
