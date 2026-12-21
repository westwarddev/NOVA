//! The signs a folder can carry: the same line icons NOVA's pages use (Lucide, ISC license), as
//! lines that can be drawn in any size.

use std::f32::consts::{PI, TAU};

/// Each sign by the name the page uses, in a square of 24; "|" starts over at the upper left.
pub const SIGNS: [(&str, &str); 17] = [
    ("music", "M21 16V3a1 1 0 0 0-1.28-.96l-10 2.917a1 1 0 0 0-.72.96V19|M15 16a3 3 0 1 0 6 0a3 3 0 1 0 -6 0z|M3 19a3 3 0 1 0 6 0a3 3 0 1 0 -6 0z"),
    ("image", "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2z|M7 9a2 2 0 1 0 4 0a2 2 0 1 0 -4 0z|m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"),
    ("film", "m12.296 3.464 3.02 3.956|M20.2 6 3 11l-.9-2.4c-.3-1.1.3-2.2 1.3-2.5l13.5-4c1.1-.3 2.2.3 2.5 1.3z|M3 11h18v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z|m6.18 5.276 3.1 3.899"),
    ("text", "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z|M14 2v5a1 1 0 0 0 1 1h5|M10 9H8|M16 13H8|M16 17H8"),
    ("games", "M6 11L10 11|M8 9L8 13|M15 12L15.01 12|M18 10L18.01 10|M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z"),
    ("code", "m18 16 4-4-4-4|m6 8-4 4 4 4|m14.5 4-5 16"),
    ("download", "M12 15V3|M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4|m7 10 5 5 5-5"),
    ("work", "M16 20V4a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v16|M4 6h16a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2z"),
    ("school", "M21.42 10.922a1 1 0 0 0-.019-1.838L12.83 5.18a2 2 0 0 0-1.66 0L2.6 9.08a1 1 0 0 0 0 1.832l8.57 3.908a2 2 0 0 0 1.66 0z|M22 10v6|M6 12.5V16a6 3 0 0 0 12 0v-3.5"),
    ("travel", "M17.8 19.2 16 11l3.5-3.5C21 6 21.5 4 21 3c-1-.5-3 0-4.5 1.5L13 8 4.8 6.2c-.5-.1-.9.1-1.1.5l-.3.5c-.2.5-.1 1 .3 1.3L9 12l-2 3H4l-1 1 3 2 2 3 1-1v-3l3-2 3.5 5.3c.3.4.8.5 1.3.3l.5-.2c.4-.3.6-.7.5-1.2z"),
    ("camera", "M13.997 4a2 2 0 0 1 1.76 1.05l.486.9A2 2 0 0 0 18.003 7H20a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h1.997a2 2 0 0 0 1.759-1.048l.489-.904A2 2 0 0 1 10.004 4z|M9 13a3 3 0 1 0 6 0a3 3 0 1 0 -6 0z"),
    ("books", "M12 5v16|M20.001 19A2 2 0 0022 17V5a2 2 0 00-1.999-2L16 3.002A5 5 0 0012 5a5 5 0 00-4-2H4a2 2 0 00-2 2v12a2 2 0 001.999 2H8a5 5 0 014 2 5 5 0 014-2z"),
    ("art", "M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z|M13 6.5a0.5 0.5 0 1 0 1 0a0.5 0.5 0 1 0 -1 0z|M17 10.5a0.5 0.5 0 1 0 1 0a0.5 0.5 0 1 0 -1 0z|M6 12.5a0.5 0.5 0 1 0 1 0a0.5 0.5 0 1 0 -1 0z|M8 7.5a0.5 0.5 0 1 0 1 0a0.5 0.5 0 1 0 -1 0z"),
    ("archive", "M3 3h18a1 1 0 0 1 1 1v3a1 1 0 0 1 -1 1h-18a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1z|M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8|M10 12h4"),
    ("money", "M19 7V4a1 1 0 0 0-1-1H5a2 2 0 0 0 0 4h15a1 1 0 0 1 1 1v4h-3a2 2 0 0 0 0 4h3a1 1 0 0 0 1-1v-2a1 1 0 0 0-1-1|M3 5v14a2 2 0 0 0 2 2h15a1 1 0 0 0 1-1v-4"),
    ("heart", "M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"),
    ("star", "M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"),
];

type Point = (f32, f32);

/// The lines of a sign, curves cut into short straight pieces.
pub fn lines(sign: &str) -> Option<Vec<Vec<Point>>> {
    let (_, path) = SIGNS.iter().find(|(name, _)| *name == sign)?;
    Some(path.split('|').flat_map(strokes).collect())
}

/// Reads numbers the way they are packed in a path: "a2 2 0 0022 17", "1.5.5", "3-2".
struct Numbers<'a> {
    rest: &'a str,
}

impl Numbers<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', ',']);
    }

    /// The next letter, if a command comes next.
    fn command(&mut self) -> Option<char> {
        self.skip();
        let letter = self.rest.chars().next().filter(char::is_ascii_alphabetic)?;
        self.rest = &self.rest[1..];
        Some(letter)
    }

    fn number(&mut self) -> f32 {
        self.skip();
        let mut dot = false;
        let end = self.rest.char_indices().find(|(at, c)| {
            let goes_on = c.is_ascii_digit() || (*c == '-' && *at == 0) || (*c == '.' && !dot);
            dot |= *c == '.';
            !goes_on
        });
        let (number, rest) = self.rest.split_at(end.map_or(self.rest.len(), |(at, _)| at));
        self.rest = rest;
        number.parse().unwrap_or(0.0)
    }

    /// A yes or no inside an arc is one digit, often without a space after it.
    fn flag(&mut self) -> bool {
        self.skip();
        let on = self.rest.starts_with('1');
        self.rest = self.rest.get(1..).unwrap_or("");
        on
    }

    fn point(&mut self, from: Point) -> Point {
        (from.0 + self.number(), from.1 + self.number())
    }
}

fn strokes(path: &str) -> Vec<Vec<Point>> {
    let mut read = Numbers { rest: path };
    let mut done: Vec<Vec<Point>> = Vec::new();
    let mut line: Vec<Point> = Vec::new();
    let (mut at, mut start, mut bend): (Point, Point, Point) = ((0.0, 0.0), (0.0, 0.0), (0.0, 0.0));
    let mut command = 'M';
    loop {
        match read.command() {
            Some(letter) => command = letter,
            None if read.rest.is_empty() => break,
            // More numbers without a letter: the same again; after a start, plain lines.
            None if command == 'm' => command = 'l',
            None if command == 'M' => command = 'L',
            None => {}
        }
        let from = if command.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        let before = at;
        match command.to_ascii_lowercase() {
            'm' => {
                done.push(std::mem::take(&mut line));
                at = read.point(from);
                start = at;
                line.push(at);
            }
            'l' => at = read.point(from),
            'h' => at.0 = from.0 + read.number(),
            'v' => at.1 = from.1 + read.number(),
            'z' => at = start,
            'c' | 's' => {
                let first = if command.eq_ignore_ascii_case(&'c') { read.point(from) } else { bend };
                let second = read.point(from);
                at = read.point(from);
                for step in 1..12 {
                    let (t, u) = (step as f32 / 12.0, 1.0 - step as f32 / 12.0);
                    let on = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    line.push((on(before.0, first.0, second.0, at.0), on(before.1, first.1, second.1, at.1)));
                }
                bend = (2.0 * at.0 - second.0, 2.0 * at.1 - second.1);
            }
            'a' => {
                let radius = (read.number(), read.number());
                read.number();
                let (large, sweep) = (read.flag(), read.flag());
                at = read.point(from);
                arc(&mut line, before, at, radius, large, sweep);
            }
            _ => return Vec::new(),
        }
        if !matches!(command, 'm' | 'M') {
            line.push(at);
        }
        if !matches!(command, 'c' | 'C' | 's' | 'S') {
            bend = at;
        }
    }
    done.push(line);
    done.retain(|line| line.len() > 1);
    done
}

/// The points between two ends of an arc (none of Lucide's are turned).
fn arc(line: &mut Vec<Point>, from: Point, to: Point, radius: Point, large: bool, sweep: bool) {
    let half = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let reach = (half.0 / radius.0).powi(2) + (half.1 / radius.1).powi(2);
    // Too small to span both ends: as small as it can be.
    let grow = reach.sqrt().max(1.0);
    let (rx, ry) = (radius.0 * grow, radius.1 * grow);
    let (a, b) = ((rx * half.1).powi(2), (ry * half.0).powi(2));
    let mut off = (((rx * ry).powi(2) - a - b) / (a + b).max(1e-9)).max(0.0).sqrt();
    if large == sweep {
        off = -off;
    }
    let mid = (off * rx * half.1 / ry, -off * ry * half.0 / rx);
    let center = (mid.0 + (from.0 + to.0) / 2.0, mid.1 + (from.1 + to.1) / 2.0);
    let angle = |p: Point| ((p.1 - center.1) / ry).atan2((p.0 - center.0) / rx);
    let first = angle(from);
    let mut turn = angle(to) - first;
    if sweep && turn < 0.0 {
        turn += TAU;
    } else if !sweep && turn > 0.0 {
        turn -= TAU;
    }
    let steps = (turn.abs() / PI * 14.0).ceil().max(1.0) as usize;
    for step in 1..steps {
        let here = first + turn * step as f32 / steps as f32;
        line.push((center.0 + rx * here.cos(), center.1 + ry * here.sin()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_is_drawn_within_its_square() {
        for (name, _) in SIGNS {
            let lines = lines(name).unwrap();
            assert!(!lines.is_empty(), "{name}");
            let points: Vec<Point> = lines.concat();
            assert!(points.iter().all(|(x, y)| (0.9..=23.1).contains(x) && (0.9..=23.1).contains(y)), "{name}");
            let (left, right) = points.iter().fold((24.0f32, 0.0f32), |(l, r), (x, _)| (l.min(*x), r.max(*x)));
            assert!(right - left > 15.0, "{name} {left} {right}");
        }
        assert_eq!(lines("pfeil"), None);
    }

    #[test]
    fn reads_packed_paths_like_a_browser() {
        // A circle of two arcs: every point three away from its middle.
        let circle = &strokes("M9 13a3 3 0 1 0 6 0a3 3 0 1 0 -6 0z")[0];
        assert!(circle.len() > 20 && circle.iter().all(|(x, y)| ((x - 12.0).hypot(y - 13.0) - 3.0).abs() < 0.01));
        // Flags without spaces, numbers that only a dot or a minus separates, repeated commands.
        assert_eq!(strokes("M20 19A2 2 0 0022 17")[0].last(), Some(&(22.0, 17.0)));
        assert_eq!(strokes("m6 8-4 4 4 4"), [vec![(6.0, 8.0), (2.0, 12.0), (6.0, 16.0)]]);
        assert_eq!(strokes("M1 1l.5.5h2V4"), [vec![(1.0, 1.0), (1.5, 1.5), (3.5, 1.5), (3.5, 4.0)]]);
    }
}
