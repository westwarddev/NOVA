//! The look as numbers: which colours a window gets, in front or behind another one.
//! Windows draws a frame in one colour only; it has no gradients, and neither does NOVA claim so.
//! The page draws its preview with the same rules (src/features/design/windows/frames.ts);
//! `frames-colors.json` there is what both are tested against.

use super::{Border, Corners, Look, Others, TitleBar};

/// A colour as red, green, blue.
pub type Rgb = [u8; 3];

/// What one window gets. None: as Windows, or the program itself, has it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wear {
    pub border: Option<Line>,
    /// Windows' number for the corners (DWM_WINDOW_CORNER_PREFERENCE).
    pub corners: Option<u32>,
    pub title: Option<Title>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Line {
    Color(Rgb),
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Title {
    pub back: Rgb,
    pub text: Rgb,
    /// Its buttons are drawn in white (Windows' dark title bar) instead of black.
    pub dark: bool,
}

const WHITE: Rgb = [0xff; 3];
/// Windows' own dark title bar, in front and behind.
const DARK: Rgb = [0x20, 0x20, 0x20];
const DARK_BEHIND: Rgb = [0x2b, 0x2b, 0x2b];
const BLACK: Rgb = [0x14, 0x15, 0x19];
const LIGHT_BEHIND: Rgb = [0xd9, 0xda, 0xde];
const QUIET: Rgb = [0x4b, 0x4e, 0x57];

/// "#rrggbb" as numbers.
pub fn parse(hex: &str) -> Option<Rgb> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    Some([(number >> 16) as u8, (number >> 8) as u8, number as u8])
}

/// As Windows wants a colour (COLORREF): blue, green, red.
pub fn number(color: Rgb) -> u32 {
    u32::from(color[0]) | u32::from(color[1]) << 8 | u32::from(color[2]) << 16
}

/// `share` percent of `with`, the rest of `color`.
fn mix(color: Rgb, with: Rgb, share: u32) -> Rgb {
    std::array::from_fn(|i| ((u32::from(color[i]) * (100 - share) + u32::from(with[i]) * share + 50) / 100) as u8)
}

fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = color.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// White is readable on it (contrast 4.5 and up).
fn carries_white(color: Rgb) -> bool {
    1.05 / (luminance(color) + 0.05) >= 4.5
}

/// The accent as a title bar: darkened until white reads on it. NOVA's accents are made to
/// shine on dark glass; as a whole bar they would glare.
fn deep(accent: Rgb) -> Rgb {
    (0..=80).step_by(10).map(|share| mix(accent, BLACK, share)).find(|c| carries_white(*c)).unwrap_or(DARK)
}

fn title(back: Rgb, active: bool) -> Title {
    let dark = carries_white(back);
    if active {
        return Title { back, text: if dark { WHITE } else { BLACK }, dark };
    }
    // Behind, the bar steps back but stays as dark or light as it was: so do its buttons.
    let back = mix(back, if dark { DARK_BEHIND } else { LIGHT_BEHIND }, 65);
    Title { back, text: mix(if dark { WHITE } else { BLACK }, back, 40), dark }
}

impl Wear {
    /// What a window gets. `accent`: NOVA's; `active`: it is in front.
    pub fn of(look: &Look, accent: Rgb, active: bool) -> Wear {
        let border = if active {
            match look.border {
                Border::Windows => None,
                Border::Accent => Some(Line::Color(accent)),
                Border::Own => parse(&look.border_color).map(Line::Color),
            }
        } else {
            match look.others {
                Others::Windows => None,
                Others::Quiet => Some(Line::Color(mix(QUIET, accent, 18))),
                Others::None => Some(Line::Hidden),
            }
        };
        let corners = match look.corners {
            Corners::Windows => None,
            Corners::Square => Some(1),
            Corners::Round => Some(2),
            Corners::Slight => Some(3),
        };
        let bar = match look.title_bar {
            TitleBar::Windows => None,
            TitleBar::Dark if active => Some(Title { back: DARK, text: WHITE, dark: true }),
            TitleBar::Dark => Some(title(DARK_BEHIND, false)),
            TitleBar::Accent => Some(title(deep(accent), active)),
            TitleBar::Own => parse(&look.title_color).map(|color| title(color, active)),
        };
        Wear { border, corners, title: bar }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn hex(color: Rgb) -> String {
        format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
    }

    fn shown(wear: Wear) -> Value {
        json!({
            "border": wear.border.map(|line| match line { Line::Color(c) => hex(c), Line::Hidden => "none".into() }),
            "corners": wear.corners,
            "title": wear.title.map(|t| json!({ "back": hex(t.back), "text": hex(t.text), "dark": t.dark })),
        })
    }

    /// The page's preview promises what the windows get: both are tested against one file.
    #[test]
    fn gives_windows_the_colours_the_preview_shows() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../../../../src/features/design/windows/frames-colors.json")).unwrap();
        assert!(cases.len() >= 5);
        for case in cases {
            let look: Look = serde_json::from_value(case["look"].clone()).unwrap();
            let accent = parse(case["accent"].as_str().unwrap()).unwrap();
            assert_eq!(shown(Wear::of(&look, accent, true)), case["front"], "front of {}", case["look"]);
            assert_eq!(shown(Wear::of(&look, accent, false)), case["behind"], "behind of {}", case["look"]);
        }
    }

    #[test]
    fn writes_colours_the_way_windows_reads_them() {
        assert_eq!(parse("#8fb6ff").map(number), Some(0x00ff_b68f));
        assert!(parse("8fb6ff").is_none() && parse("#8fb6f").is_none() && parse("#8fb6fé").is_none());
    }

    #[test]
    fn text_stays_readable_on_every_title_bar() {
        let contrast = |a: Rgb, b: Rgb| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for color in ["#000000", "#ffffff", "#8fb6ff", "#ff7eb3", "#9cf06a", "#767676", "#ff0000", "#0000ff", "#f5f5f7"] {
            let color = parse(color).unwrap();
            for bar in [title(color, true), title(deep(color), true)] {
                assert!(contrast(bar.back, bar.text) >= 4.0, "{bar:?}");
            }
            assert!(deep(color) == color || title(deep(color), true).dark);
            assert!(contrast(title(color, false).back, title(color, false).text) >= 2.3, "{:?}", title(color, false));
        }
    }
}
