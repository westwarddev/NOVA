//! Letters made of single strokes, the way a pen writes them: words in a drawing look drawn, and
//! they work in every drawing app. Each glyph is on a grid: 0 the top of a capital, 2 of a small
//! letter, 6 the line it stands on, 8 how far a "g" hangs down.

type Point = (f64, f64);

/// Top of a capital to the line it stands on, in grid steps.
const TALL: f64 = 6.0;
const GAP: f64 = 1.6;
const SPACE: f64 = 2.6;
const LINE: f64 = 10.0;

/// How wide it is, then its strokes: pairs of digits (x, y), "~" for one with rounded corners.
fn glyph(letter: char) -> Option<(f64, &'static str)> {
    Some(match letter {
        'A' => (4.0, "062046 1434"),
        'B' => (4.0, "06003041423303 3344453606"),
        'C' => (4.0, "~4130100105163645"),
        'D' => (4.0, "060020314244352606"),
        'E' => (4.0, "40000646 0333"),
        'F' => (4.0, "400006 0333"),
        'G' => (4.0, "~4130100105163645 454333"),
        'H' => (4.0, "0006 4046 0343"),
        'I' => (0.0, "0006"),
        'J' => (3.0, "~3035261605"),
        'K' => (4.0, "0006 4004 1346"),
        'L' => (3.0, "000636"),
        'M' => (4.0, "0600244046"),
        'N' => (4.0, "06004640"),
        'O' => (4.0, "~20100105163645413020"),
        'P' => (4.0, "06003041423303"),
        'Q' => (4.0, "~20100105163645413020 3447"),
        'R' => (4.0, "06003041423303 2346"),
        'S' => (4.0, "~413010010213334445361605"),
        'T' => (4.0, "0040 2026"),
        'U' => (4.0, "~000516364540"),
        'V' => (4.0, "002640"),
        'W' => (6.0, "0016325660"),
        'X' => (4.0, "0046 4006"),
        'Y' => (4.0, "002340 2326"),
        'Z' => (4.0, "00400646"),
        'Ä' => (4.0, "062146 1434 00 40"),
        'Ö' => (4.0, "~21110205163645423121 10 30"),
        'Ü' => (4.0, "~020516364542 10 30"),
        'a' => (3.0, "~3322120305162635 3236"),
        'b' => (3.0, "0006 ~0312223335261605"),
        'c' => (3.0, "~3322120305162635"),
        'd' => (3.0, "3036 ~3322120305162635"),
        'e' => (3.0, "~04343322120305162635"),
        'f' => (3.0, "~30201116 0232"),
        'g' => (3.0, "~3322120305162635 ~3237281807"),
        'h' => (3.0, "0006 ~0312223336"),
        'i' => (0.0, "0206 00"),
        'j' => (1.0, "~121708 10"),
        'k' => (3.0, "0006 3205 1436"),
        'l' => (0.0, "0006"),
        'm' => (4.0, "0206 ~03122326 ~23324346"),
        'n' => (3.0, "0206 ~0312223336"),
        'o' => (3.0, "~221203051626353322"),
        'p' => (3.0, "0208 ~0312223335261605"),
        'q' => (3.0, "3238 ~3322120305162635"),
        'r' => (2.0, "0206 ~031222"),
        's' => (3.0, "~33221203142435261605"),
        't' => (3.0, "~10152636 0232"),
        'u' => (3.0, "~0205162635 3236"),
        'v' => (4.0, "022642"),
        'w' => (4.0, "0216233642"),
        'x' => (3.0, "0236 3206"),
        'y' => (4.0, "0226 4218"),
        'z' => (3.0, "02320636"),
        'ä' => (3.0, "~3322120305162635 3236 00 30"),
        'ö' => (3.0, "~221203051626353322 00 30"),
        'ü' => (3.0, "~0205162635 3236 00 30"),
        'ß' => (3.0, "~06011020312334352616"),
        '0' => (3.0, "~201001051626353120"),
        '1' => (1.0, "011016"),
        '2' => (3.0, "01102031320636"),
        '3' => (3.0, "~01102031322313 ~233435261605"),
        '4' => (3.0, "26200434"),
        '5' => (3.0, "300003233435261605"),
        '6' => (3.0, "~312010010516263534231304"),
        '7' => (3.0, "003016"),
        '8' => (3.0, "~130201102031322313 ~130405162635342313"),
        '9' => (3.0, "~051626353120100102132332"),
        '.' => (0.0, "06"),
        ',' => (0.0, "0507"),
        '!' => (0.0, "0004 06"),
        '?' => (3.0, "011020313214 16"),
        ':' => (0.0, "03 06"),
        '-' | '–' => (3.0, "0434"),
        '+' => (4.0, "0444 2226"),
        '=' => (3.0, "0333 0535"),
        '\'' | '’' => (0.0, "0001"),
        '"' | '„' | '“' => (1.0, "0001 1011"),
        '/' => (3.0, "3006"),
        '(' => (1.0, "~10010516"),
        ')' => (1.0, "~00111506"),
        _ => return None,
    })
}

fn point(pair: &[u8]) -> Point {
    (f64::from(pair[0] - b'0'), f64::from(pair[1] - b'0'))
}

/// The strokes that write `text`, centred on `at`, capitals `size` high. Smaller where it
/// wouldn't fit into `room` otherwise. Letters nobody drew here are left out.
pub fn write(text: &str, at: Point, size: f64, room: f64) -> Vec<Vec<Point>> {
    let lines: Vec<(f64, Vec<Vec<Point>>)> = text.lines().map(line).collect();
    let widest = lines.iter().map(|(width, _)| *width).fold(0.0, f64::max);
    if widest <= 0.0 && lines.iter().all(|(_, strokes)| strokes.is_empty()) {
        return Vec::new();
    }
    let unit = (size / TALL).min(room / widest.max(1.0));
    let high = TALL + LINE * (lines.len() as f64 - 1.0);
    let mut out = Vec::new();
    for (row, (width, strokes)) in lines.into_iter().enumerate() {
        let (left, top) = (at.0 - width * unit / 2.0, at.1 - high * unit / 2.0 + row as f64 * LINE * unit);
        out.extend(strokes.into_iter().map(|stroke| stroke.into_iter().map(|(x, y)| (left + x * unit, top + y * unit)).collect()));
    }
    out
}

/// One line of text: how wide, and its strokes from the left, in grid steps.
fn line(text: &str) -> (f64, Vec<Vec<Point>>) {
    let mut strokes = Vec::new();
    let mut x = 0.0;
    let mut wide = 0.0;
    for letter in text.chars() {
        let Some((width, drawn)) = glyph(letter) else {
            if letter.is_whitespace() {
                x += SPACE;
            }
            continue;
        };
        for stroke in drawn.split(' ') {
            let round = stroke.starts_with('~');
            let points: Vec<Point> = stroke.trim_start_matches('~').as_bytes().chunks_exact(2).map(point).collect();
            let points = if round { super::smooth(&points, false) } else { points };
            strokes.push(points.into_iter().map(|(px, py)| (x + px, py)).collect());
        }
        wide = x + width;
        x = wide + GAP;
    }
    (wide, strokes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_stays_on_its_grid() {
        for letter in "ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜabcdefghijklmnopqrstuvwxyzäöüß0123456789.,!?:-–+='’\"„“/()".chars() {
            let (width, strokes) = glyph(letter).unwrap_or_else(|| panic!("{letter} is missing"));
            for stroke in strokes.split(' ') {
                let digits = stroke.trim_start_matches('~');
                assert!(!digits.is_empty() && digits.len() % 2 == 0 && digits.bytes().all(|b| b.is_ascii_digit()), "{letter}: {stroke}");
                assert!(digits.as_bytes().chunks_exact(2).map(point).all(|(x, y)| x <= width && y <= 8.0), "{letter}: {stroke}");
            }
        }
    }

    #[test]
    fn words_are_centred_and_fit() {
        let bounds = |strokes: &[Vec<Point>]| strokes.iter().flatten().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
        let (left, top, right, bottom) = bounds(&write("LUCA", (500.0, 300.0), 60.0, 900.0));
        assert!(((left + right) / 2.0 - 500.0).abs() < 3.0, "{left} {right}");
        assert!((top - 270.0).abs() < 2.0 && (bottom - 330.0).abs() < 2.0, "{top} {bottom}");
        let (left, _, right, _) = bounds(&write("Alles Gute zum Geburtstag, liebe Oma!", (500.0, 300.0), 200.0, 900.0));
        assert!(left >= 48.0 && right <= 952.0, "{left} {right}");
        assert_eq!(write("", (1.0, 1.0), 10.0, 100.0).len() + write("  ☃", (1.0, 1.0), 10.0, 100.0).len(), 0);
        assert!(bounds(&write("a\nb", (0.0, 0.0), 6.0, 100.0)).3 > 7.0, "two lines, one below the other");
    }
}
