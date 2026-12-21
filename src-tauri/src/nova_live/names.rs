//! Names of apps as the speech recognition writes them: "Öffne Peint" means Paint. Found by
//! how they sound (Kölner Phonetik, made for German) and by how many letters differ, so that
//! NOVA Live opens them at once instead of asking the AI what was meant (about a second).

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

/// The one of `names` that was meant by `heard`; none if it is no clear case.
pub fn closest<'a>(heard: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let heard = letters(heard);
    let length = heard.chars().count();
    // Short words sound like too many others.
    if length < 4 {
        return None;
    }
    let its_sound = sound(&heard);
    // (letters that differ, the word that matched, the name)
    let mut found: Vec<(usize, String, &'a str)> = Vec::new();
    for name in names {
        let words = name.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(letters);
        let best = std::iter::once(letters(name))
            .chain(words)
            .filter_map(|word| {
                let differ = crate::closing::edit_distance(&plain(&heard), &plain(&word));
                let allowed = if sound(&word) == its_sound { length / 2 } else { [0, 1, 2][usize::from(length >= 5) + usize::from(length >= 8)] };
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

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: &[&str] = &["Paint", "Paint 3D", "Spotify", "Discord", "Blender 4.2", "Visual Studio Code", "Wallpaper Engine", "Rechner", "Editor", "Notepad++", "OBS Studio", "Steam", "Opera GX Browser", "7-Zip File Manager", "Excel", "Word"];

    fn meant(heard: &str) -> Option<&'static str> {
        closest(heard, APPS.iter().copied())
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
    fn other_words_open_nothing() {
        for heard in ["Musik", "Haus", "Pinterest", "das", "Tor", "Fenster", "Bild", "Minecraft", ""] {
            assert_eq!(meant(heard), None, "{heard}");
        }
    }
}
