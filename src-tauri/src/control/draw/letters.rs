//! Letters made of single strokes, the way a pen writes them: words in a drawing look drawn, and
//! they work in every drawing app. Each glyph is on a grid: 0 the top of a capital, 2 of a small
//! letter, 6 the line it stands on, 8 how far a "g" hangs down.

type Point = (f64, f64);

/// Top of a capital to the line it stands on, in grid steps.
const TALL: f64 = 6.0;
const GAP: f64 = 1.6;
const SPACE: f64 = 2.6;
const LINE: f64 = 10.0;
/// How far a "g" hangs below the line.
const HANGS: f64 = 2.0;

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
        'ß' | 'ẞ' => (3.0, "~06011020312334352616"),
        'á' => (3.0, "~3322120305162635 3236 1120"),
        'à' => (3.0, "~3322120305162635 3236 1021"),
        'â' => (3.0, "~3322120305162635 3236 011021"),
        'å' => (3.0, "~3322120305162635 3236 ~1020211110"),
        'é' => (3.0, "~04343322120305162635 1120"),
        'è' => (3.0, "~04343322120305162635 1021"),
        'ê' => (3.0, "~04343322120305162635 011021"),
        'ë' => (3.0, "~04343322120305162635 00 30"),
        'ó' => (3.0, "~221203051626353322 1120"),
        'ò' => (3.0, "~221203051626353322 1021"),
        'ô' => (3.0, "~221203051626353322 011021"),
        'ø' => (3.0, "~221203051626353322 3107"),
        'ú' => (3.0, "~0205162635 3236 1120"),
        'ù' => (3.0, "~0205162635 3236 1021"),
        'û' => (3.0, "~0205162635 3236 011021"),
        'í' | 'ì' => (1.0, "0206 0110"),
        'ñ' => (3.0, "0206 ~0312223336 ~01102130"),
        'ç' => (3.0, "~3322120305162635 162718"),
        'ş' => (3.0, "~33221203142435261605 162718"),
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
        '"' | '“' | '”' => (1.0, "0001 1011"),
        '„' => (1.0, "0507 1517"),
        '‚' => (0.0, "0507"),
        ';' => (0.0, "03 0507"),
        '…' => (4.0, "06 26 46"),
        '·' | '•' => (0.0, "04"),
        '°' => (2.0, "~1001122110"),
        '´' => (1.0, "1001"),
        '`' => (1.0, "0011"),
        '«' => (3.0, "130415 332435"),
        '»' => (3.0, "031405 233425"),
        '<' => (3.0, "320436"),
        '>' => (3.0, "023406"),
        '[' => (1.0, "10000616"),
        ']' => (1.0, "00101606"),
        '|' => (0.0, "0006"),
        '\\' => (3.0, "0036"),
        '_' => (4.0, "0747"),
        '~' => (4.0, "~0413243543"),
        '*' => (4.0, "2125 0244 4204"),
        '×' => (3.0, "0336 3306"),
        '÷' => (4.0, "0444 22 26"),
        '#' => (4.0, "1006 4036 0242 0444"),
        '%' => (4.0, "4006 ~1001122110 ~3425364534"),
        '&' => (4.0, "~46130110211204153643"),
        '@' => (6.0, "~4333244443 ~43455563412002041636"),
        '€' => (4.0, "~4130201115263645 0333 0434"),
        '$' => (4.0, "~413010010213334445361605 2027"),
        '♥' | '❤' | '♡' => (4.0, "~2110010225 ~2130414225"),
        '/' => (3.0, "3006"),
        '(' => (1.0, "~10010516"),
        ')' => (1.0, "~00111506"),
        _ => return None,
    })
}

fn point(pair: &[u8]) -> Point {
    (f64::from(pair[0] - b'0'), f64::from(pair[1] - b'0'))
}

/// The letter below an accent there is no room for: "Çağla" had better be "Cagla" than "ala".
fn plain(letter: char) -> char {
    match letter {
        'À'..='Å' | 'Ā' | 'Ă' | 'Ą' => 'A',
        'Ç' | 'Ć' | 'Č' => 'C',
        'Ď' | 'Đ' => 'D',
        'È'..='Ë' | 'Ē' | 'Ė' | 'Ę' | 'Ě' => 'E',
        'Ğ' => 'G',
        'Ì'..='Ï' | 'Ī' | 'İ' => 'I',
        'Ł' => 'L',
        'Ñ' | 'Ń' | 'Ň' => 'N',
        'Ò'..='Õ' | 'Ø' | 'Ō' | 'Ő' => 'O',
        'Ř' => 'R',
        'Ś' | 'Ş' | 'Š' | 'Ș' => 'S',
        'Ţ' | 'Ť' | 'Ț' => 'T',
        'Ù'..='Û' | 'Ū' | 'Ů' | 'Ű' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'Ź' | 'Ż' | 'Ž' => 'Z',
        'ã' | 'ā' | 'ă' | 'ą' => 'a',
        'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ń' | 'ň' => 'n',
        'õ' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        '—' | '‑' | '−' => '–',
        '‘' | '‛' => '\'',
        other => other,
    }
}

/// The strokes that write `text`, centred on `at`, capitals `size` high, and how high they are in
/// the end: smaller where it wouldn't fit on the `sheet` otherwise. Where it would run over an
/// edge it moves back. Letters nobody drew here are left out.
pub fn write(text: &str, at: Point, size: f64, sheet: Point) -> (Vec<Vec<Point>>, f64) {
    /// The share of the sheet that text may take.
    const MOST: f64 = 0.96;
    let lines: Vec<(f64, Vec<Vec<Point>>)> = text.lines().map(line).collect();
    let widest = lines.iter().map(|(width, _)| *width).fold(0.0, f64::max);
    if lines.iter().all(|(_, strokes)| strokes.is_empty()) {
        return (Vec::new(), 0.0);
    }
    let high = TALL + LINE * (lines.len() as f64 - 1.0);
    let unit = (size / TALL).min(sheet.0 * MOST / widest.max(1.0)).min(sheet.1 * MOST / (high + HANGS));
    let kept = |at: f64, before: f64, after: f64, end: f64| at.min(end * (1.0 + MOST) / 2.0 - after).max(end * (1.0 - MOST) / 2.0 + before);
    let middle = kept(at.0, widest * unit / 2.0, widest * unit / 2.0, sheet.0);
    let top = kept(at.1, high * unit / 2.0, (high / 2.0 + HANGS) * unit, sheet.1) - high * unit / 2.0;
    let mut out = Vec::new();
    for (row, (width, strokes)) in lines.into_iter().enumerate() {
        let (left, top) = (middle - width * unit / 2.0, top + row as f64 * LINE * unit);
        out.extend(strokes.into_iter().map(|stroke| stroke.into_iter().map(|(x, y)| (left + x * unit, top + y * unit)).collect()));
    }
    (out, unit * TALL)
}

/// One line of text: how wide, and its strokes from the left, in grid steps.
fn line(text: &str) -> (f64, Vec<Vec<Point>>) {
    let mut strokes = Vec::new();
    let mut x = 0.0;
    let mut wide = 0.0;
    for letter in text.chars() {
        let Some((width, drawn)) = glyph(letter).or_else(|| glyph(plain(letter))) else {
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
        for letter in "ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜabcdefghijklmnopqrstuvwxyzäöüß0123456789.,!?:-–+='’\"„“/();…·•°´`«»<>[]|\\_~*×÷#%&@€$♥❤ẞáàâåéèêëóòôøúùûíñçş".chars() {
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
        const SHEET: Point = (1000.0, 600.0);
        let bounds = |strokes: &[Vec<Point>]| strokes.iter().flatten().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
        let (strokes, high) = write("LUCA", (500.0, 300.0), 60.0, SHEET);
        let (left, top, right, bottom) = bounds(&strokes);
        assert!(((left + right) / 2.0 - 500.0).abs() < 3.0, "{left} {right}");
        assert!((top - 270.0).abs() < 2.0 && (bottom - 330.0).abs() < 2.0 && high == 60.0, "{top} {bottom}");
        // What is too long gets smaller, and says how small: the pen has to follow.
        let (strokes, high) = write("Alles Gute zum Geburtstag, liebe Oma!", (500.0, 300.0), 200.0, SHEET);
        let (left, top, right, bottom) = bounds(&strokes);
        assert!(left >= 18.0 && right <= 982.0, "{left} {right}");
        assert!(high < 50.0 && (bottom - top) < high * 1.5, "{high}");
        assert_eq!(write("", (1.0, 1.0), 10.0, SHEET).0.len() + write("  ☃", (1.0, 1.0), 10.0, SHEET).0.len(), 0);
        assert!(bounds(&write("a\nb", (500.0, 300.0), 6.0, SHEET).0).3 > 306.0, "two lines, one below the other");
        assert!(bounds(&write("1\n2\n3\n4\n5\n6\n7\n8", (500.0, 300.0), 100.0, SHEET).0).3 < 600.0, "eight lines fit");
    }

    #[test]
    fn words_near_an_edge_move_back_onto_the_sheet() {
        for (x, y) in [(60.0, 20.0), (950.0, 590.0), (0.0, 0.0), (1000.0, 600.0)] {
            let (strokes, high) = write("Alles Gute, Jörg", (x, y), 70.0, (1000.0, 600.0));
            assert!(high == 70.0 && strokes.iter().flatten().all(|(x, y)| (10.0..=990.0).contains(x) && (5.0..=595.0).contains(y)), "at {x},{y}");
        }
    }

    #[test]
    fn no_letter_of_a_name_is_lost() {
        let count = |text: &str| write(text, (500.0, 300.0), 40.0, (1000.0, 600.0)).0.len();
        assert_eq!(count("Çağla Žižek"), count("Cagla Zizek"));
        assert!(count("Ayşe") > count("Aye") && count("Café") > count("Caf") && count("20 €") > count("20"));
        // The opening quote stands on the line, the closing one hangs above.
        let (low, high) = (glyph('„').unwrap().1, glyph('“').unwrap().1);
        assert!(low.starts_with("05") && high.starts_with("00"));
    }
}
