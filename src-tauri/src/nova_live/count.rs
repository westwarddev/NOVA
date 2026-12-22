//! Numbers as they are said in German: "drei", "dreißig", "fünfundzwanzig", "die Dritte", "30".

const ONES: &[(&str, u32)] = &[
    ("null", 0), ("eins", 1), ("ein", 1), ("eine", 1), ("einen", 1), ("einer", 1), ("zwei", 2), ("zwo", 2), ("drei", 3), ("vier", 4), ("fünf", 5), ("sechs", 6), ("sieben", 7), ("acht", 8), ("neun", 9),
    ("zehn", 10), ("elf", 11), ("zwölf", 12), ("dreizehn", 13), ("vierzehn", 14), ("fünfzehn", 15), ("sechzehn", 16), ("siebzehn", 17), ("achtzehn", 18), ("neunzehn", 19),
];
const TENS: &[(&str, u32)] = &[("zwanzig", 20), ("dreißig", 30), ("dreissig", 30), ("vierzig", 40), ("fünfzig", 50), ("sechzig", 60), ("siebzig", 70), ("achtzig", 80), ("neunzig", 90)];
const PLACES: &[(&str, u32)] = &[("erst", 1), ("zweit", 2), ("dritt", 3), ("viert", 4), ("fünft", 5), ("sechst", 6), ("siebt", 7), ("acht", 8), ("neunt", 9), ("zehnt", 10), ("elft", 11), ("zwölft", 12)];

fn of(list: &[(&str, u32)], word: &str) -> Option<u32> {
    list.iter().find(|(name, _)| *name == word).map(|(_, value)| *value)
}

/// One word (lower case) as a number up to 999: "drei", "einunddreißig", "hundertzwanzig", "30".
pub fn number(word: &str) -> Option<u32> {
    if !word.is_empty() && word.len() <= 5 && word.bytes().all(|b| b.is_ascii_digit()) {
        return word.parse().ok();
    }
    if let Some(value) = of(ONES, word).or_else(|| of(TENS, word)) {
        return Some(value);
    }
    if let Some((before, after)) = word.split_once("hundert") {
        let hundreds = if before.is_empty() { 1 } else { of(ONES, before).filter(|n| (1..=9).contains(n))? };
        let rest = after.strip_prefix("und").unwrap_or(after);
        return Some(hundreds * 100 + if rest.is_empty() { 0 } else { number(rest)? });
    }
    let (one, ten) = word.split_once("und")?;
    Some(of(TENS, ten)? + of(ONES, one).filter(|n| (1..=9).contains(n))?)
}

/// "Die Dritte", "dritter Tab", "die Fünfzehnte", "die Einundzwanzigste": which one in a row.
pub fn place(word: &str) -> Option<u32> {
    let stem = ["er", "en", "es", "e"].iter().find_map(|end| word.strip_suffix(end))?;
    of(PLACES, stem).or_else(|| stem.strip_suffix("st").and_then(number).filter(|n| *n >= 20)).or_else(|| stem.strip_suffix('t').and_then(number).filter(|n| (13..20).contains(n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_as_they_are_said() {
        for (said, value) in [("null", 0), ("eins", 1), ("drei", 3), ("zwölf", 12), ("siebzehn", 17), ("dreißig", 30), ("einundzwanzig", 21), ("fünfundsiebzig", 75), ("hundert", 100), ("hundertzwanzig", 120), ("zweihundertfünf", 205), ("30", 30), ("7", 7)] {
            assert_eq!(number(said), Some(value), "{said}");
        }
        for said in ["", "und", "runter", "hund", "drehen", "nullundzwanzig", "123456", "hundertmal"] {
            assert_eq!(number(said), None, "{said}");
        }
        assert_eq!(place("dritte"), Some(3));
        assert_eq!(place("zweiter"), Some(2));
        assert_eq!(place("erstes"), Some(1));
        assert_eq!(place("achten"), Some(8));
        assert_eq!(place("fünfzehnte"), Some(15));
        assert_eq!(place("einundzwanzigste"), Some(21));
        assert_eq!(place("dreißigster"), Some(30));
        assert_eq!(place("hundertste"), Some(100));
        for said in ["weiter", "seite", "bitte", "leiste", "kiste", "beste", "nächste", "fünfzigen"] {
            assert_eq!(place(said), None, "{said}");
        }
        assert_eq!(place("letzter"), None);
        assert_eq!(place("drei"), None);
    }
}
