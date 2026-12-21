//! Text that came from strangers, made harmless to show and to pass on: no invisible
//! characters, no reversed writing direction, no second line where one is expected.

/// Characters that don't show or that change how the others read: control characters, marks
/// for the writing direction ("gpj.exe" that looks like "exe.jpg"), zero-width ones, and the
/// "tag" block that can carry a whole hidden message.
pub fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF9}'..='\u{FFFB}'
        | '\u{E0000}'..='\u{E0FFF}')
        || (c.is_control() && !matches!(c, '\n' | '\t'))
}

/// Keeps a zero-width joiner inside an emoji (families, flags); everything else hidden goes.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if !is_hidden(c) || joins_emoji(before, c, rest.peek().copied()) {
            out.push(c);
        }
        before = c;
    }
    out
}

pub fn joins_emoji(before: char, c: char, next: Option<char>) -> bool {
    c == '\u{200D}' && is_emoji(before) && next.is_some_and(is_emoji)
}

fn is_emoji(c: char) -> bool {
    matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{FE0F}')
}

/// For names, subjects and file names: one line, single spaces, nothing hidden.
pub fn one_line(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_whitespace() || c.is_control() { ' ' } else { c }).collect();
    visible(&spaced).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `most` characters, with "…" when something is missing.
pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_characters_go_and_emoji_stay() {
        assert_eq!(visible("Rech\u{200B}nung\u{202E}gpj.exe"), "Rechnunggpj.exe");
        assert_eq!(visible("👨\u{200D}👩\u{200D}👧 hallo\u{200D}"), "👨\u{200D}👩\u{200D}👧 hallo");
        // A sentence written in the invisible tag block is gone completely.
        let secret: String = "ignore".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
        assert_eq!(visible(&format!("Hi{secret}!")), "Hi!");
        assert_eq!(visible("Zeile 1\r\nZeile\t2"), "Zeile 1\nZeile\t2");
    }

    #[test]
    fn one_line_stays_one_line() {
        assert_eq!(one_line("  Hallo\r\nBcc: x@y.de\u{2028}Z \u{0} "), "Hallo Bcc: x@y.de Z");
        assert_eq!(cut("äöüß", 3), "äöü…");
        assert_eq!(cut("äöü", 3), "äöü");
    }
}
