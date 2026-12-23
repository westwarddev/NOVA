//! Drawing for the user (2.0): NOVA's AI names shapes on a sheet of 1000 × 600, NOVA puts them on
//! the canvas. Guessing pixels in a screenshot went wrong too often; here the AI never sees one:
//!
//! - In Paint, NOVA finds the canvas, the pens, the paint bucket and the colours itself (`paint`,
//!   through UI Automation). In any other drawing app it draws with the pen that is chosen there,
//!   inside the area the AI names.
//! - Every stroke is looked at afterwards (`pixels`): one that didn't arrive is taken back and
//!   drawn again, slower. Paint is only poured where it can't run out.
//! - The AI gets a picture of the sheet in its own coordinates, and can take back its last shapes
//!   (`undo`). NOVA checks that the canvas is then as it was, and never takes back what the user
//!   did in between.

mod letters;
mod paint;
mod pixels;
mod watch;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{AppHandle, Runtime};

use super::{input, may_click_at, Done, MouseAction};
use crate::agent::pc;
use crate::faultlog;
use pixels::{apart, arrived, gaps, hatch, Area, Inside, Picture, Rgb, Spot};

/// The sheet the AI draws on.
pub const SHEET: (f64, f64) = (1000.0, 600.0);
const MOST_SHAPES: usize = 150;
const MOST_POINTS: usize = 400;
/// This close to the sheet's edge a shape runs on to the edge of the canvas.
const TO_THE_EDGE: f64 = 4.0;

/// The colours by name, as Paint has them.
const COLOURS: &[(&str, Rgb)] = &[
    ("black", [0, 0, 0]),
    ("gray", [127, 127, 127]),
    ("dark_red", [136, 0, 21]),
    ("red", [237, 28, 36]),
    ("orange", [255, 127, 39]),
    ("yellow", [255, 242, 0]),
    ("green", [34, 177, 76]),
    ("blue", [0, 162, 232]),
    ("indigo", [63, 72, 204]),
    ("purple", [163, 73, 164]),
    ("white", [255, 255, 255]),
    ("light_gray", [195, 195, 195]),
    ("brown", [185, 122, 87]),
    ("pink", [255, 174, 201]),
    ("gold", [255, 201, 14]),
    ("light_yellow", [239, 228, 176]),
    ("lime", [181, 230, 29]),
    ("light_blue", [153, 217, 234]),
    ("blue_gray", [112, 146, 190]),
    ("lavender", [200, 191, 231]),
];

pub fn colour_names() -> Vec<&'static str> {
    COLOURS.iter().map(|(name, _)| *name).collect()
}

/// Colours models name that Paint doesn't have (`like` finds the one it has instead).
const MORE_COLOURS: &[(&str, u32)] = &[
    ("aqua", 0x00ffff), ("cyan", 0x00ffff), ("turquoise", 0x40e0d0), ("teal", 0x008080), ("azure", 0x87ceeb), ("sky", 0x87ceeb), ("skyblue", 0x87ceeb), ("deepskyblue", 0x00bfff), ("dodgerblue", 0x1e90ff), ("royalblue", 0x4169e1), ("steelblue", 0x4682b4),
    ("cornflowerblue", 0x6495ed), ("navy", 0x000080), ("midnightblue", 0x191970), ("powderblue", 0xb0e0e6), ("slategray", 0x708090), ("mint", 0x98ffb0), ("mintgreen", 0x98ffb0), ("palegreen", 0x98fb98), ("forestgreen", 0x228b22), ("seagreen", 0x2e8b57),
    ("limegreen", 0x32cd32), ("lawngreen", 0x7cfc00), ("grassgreen", 0x4caf50), ("yellowgreen", 0x9acd32), ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("beige", 0xefe4b0), ("cream", 0xefe4b0), ("sand", 0xefe4b0), ("tan", 0xd2b48c), ("wheat", 0xf5deb3),
    ("khaki", 0xf0e68c), ("ivory", 0xfffff0), ("snow", 0xfffafa), ("offwhite", 0xfffafa), ("bisque", 0xffe4c4), ("skin", 0xffdbac), ("peach", 0xffcba4), ("salmon", 0xfa8072), ("coral", 0xff7f50), ("tomato", 0xff6347), ("orangered", 0xff4500), ("amber", 0xffbf00),
    ("goldenrod", 0xdaa520), ("crimson", 0x880015), ("maroon", 0x800000), ("burgundy", 0x800020), ("firebrick", 0xb22222), ("saddlebrown", 0x8b4513), ("sienna", 0xa0522d), ("chocolate", 0x7b3f00), ("peru", 0xcd853f), ("rust", 0xa0522d), ("wood", 0x8b5a2b),
    ("terracotta", 0xa0522d), ("copper", 0xb87333), ("rose", 0xffaec9), ("hotpink", 0xff69b4), ("deeppink", 0xff1493), ("magenta", 0xa349a4), ("fuchsia", 0xa349a4), ("violet", 0xa349a4), ("orchid", 0xda70d6), ("plum", 0xdda0dd), ("lilac", 0xc8bfe7),
    ("silver", 0xc3c3c3), ("charcoal", 0x36454f), ("anthracite", 0x383e42),
    ("schwarz", 0x000000), ("weiß", 0xffffff), ("weiss", 0xffffff), ("grau", 0x7f7f7f), ("rot", 0xed1c24), ("gelb", 0xfff200), ("grün", 0x22b14c), ("gruen", 0x22b14c), ("blau", 0x00a2e8), ("braun", 0xb97a57), ("rosa", 0xffaec9), ("lila", 0xa349a4),
    ("violett", 0xa349a4), ("türkis", 0x40e0d0), ("hautfarbe", 0xffdbac),
];

fn rgb(value: u32) -> Rgb {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

/// By name, as #rrggbb, or by a name that isn't in the list but says the same: "dark_green",
/// "darkgreen", "Dark Green", "hellblau".
fn colour(name: &str) -> Option<Rgb> {
    let name = name.trim().to_lowercase();
    let name = name.replace("grey", "gray");
    let digits = name.trim_start_matches('#').trim_start_matches("0x");
    let hex = digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_hexdigit()) && (digits.len() < name.len() || matches!(digits.len(), 6 | 8));
    if hex {
        let long: String = if digits.len() <= 4 { digits.chars().take(3).flat_map(|c| [c, c]).collect() } else { digits.chars().take(6).collect() };
        return u32::from_str_radix(&long, 16).ok().filter(|_| long.len() == 6).map(|value| like(rgb(value)));
    }
    if let Some(parts) = name.strip_prefix("rgb") {
        let parts: Vec<u8> = numbers(&Value::from(parts)).into_iter().take(3).map(|n| n.clamp(0.0, 255.0) as u8).collect();
        return <Rgb>::try_from(parts).ok().map(like);
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    // "very dark green", "reddish brown": what it is stands at the end.
    (0..words.len()).find_map(|from| by_name(&words[from..].concat()))
}

/// A colour by its name in one word.
fn by_name(name: &str) -> Option<Rgb> {
    let known = |name: &str| {
        let plain = COLOURS.iter().find(|(n, _)| n.replace('_', "") == name).map(|(_, colour)| *colour);
        plain.or_else(|| MORE_COLOURS.iter().find(|(n, _)| *n == name).map(|(_, value)| like(rgb(*value))))
    };
    // "Dark …" and "light …" of any of them: where Paint has another colour for it, that one.
    const LIGHT: &[&str] = &["light", "pale", "soft", "pastel", "hell"];
    const DARK: &[&str] = &["dark", "deep", "dunkel"];
    const PLAIN: &[&str] = &["bright", "vivid", "medium", "mid"];
    let of = |words: &[&str]| words.iter().find_map(|word| known(name.strip_prefix(word)?));
    let named = |name: &str| known(name).unwrap_or_default();
    let other = |colour: Rgb, pairs: &[(&str, &str)]| pairs.iter().find(|(from, _)| named(from) == colour).map_or(colour, |(_, to)| named(to));
    known(name)
        .or_else(|| of(LIGHT).map(|colour| other(colour, &[("green", "lime"), ("blue", "lightblue"), ("indigo", "lightblue"), ("gray", "lightgray"), ("red", "pink"), ("orange", "gold"), ("yellow", "lightyellow"), ("purple", "lavender")])))
        .or_else(|| of(DARK).map(|colour| other(colour, &[("blue", "indigo"), ("red", "darkred"), ("pink", "purple"), ("yellow", "gold"), ("lightgray", "gray"), ("lightblue", "blue")])))
        .or_else(|| of(PLAIN))
}

/// The colour of Paint's palette a person would take for this one. Paint takes the nearest by
/// numbers, and by those a brown trunk (#8b4513) is dark red and a dark green (#006400) black.
fn like(colour: Rgb) -> Rgb {
    let [r, g, b] = colour.map(i32::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let span = most - least;
    let name = if span <= 24 + most / 12 {
        match most {
            ..72 => "black",
            72..160 => "gray",
            160..228 => "light_gray",
            _ if span > 12 && b == most && b - g >= 15 => "lavender",
            _ if span > 12 && least <= 215 && g == most && g - r > 12 && g - b > 12 => "lime",
            _ if span > 12 && least <= 215 && b == least => "light_yellow",
            _ => "white",
        }
    } else {
        let turn = |from: i32, part: i32| f64::from(from) + 60.0 * f64::from(part) / f64::from(span);
        let hue = if most == r { turn(0, g - b).rem_euclid(360.0) } else if most == g { turn(120, b - r) } else { turn(240, r - g) };
        match hue as i32 {
            5..14 if most < 175 && span * 10 < most * 6 => "brown",
            ..14 | 346.. if least >= 110 => "pink",
            ..14 | 346.. => if most < 175 { "dark_red" } else { "red" },
            ..20 if least >= 120 => "pink",
            ..68 if least >= 120 => "light_yellow",
            ..60 if most < 190 => "brown",
            ..46 if most < 215 => "brown",
            ..40 => "orange",
            ..53 => "gold",
            ..68 => if most < 190 { "green" } else { "yellow" },
            ..96 if most >= 150 => "lime",
            ..166 => if least >= 110 { "lime" } else { "green" },
            ..222 if least >= 130 => "light_blue",
            175..222 if span < 90 => if most >= 100 { "blue_gray" } else { "gray" },
            ..196 if most < 170 => "green",
            ..222 => if most >= 170 { "blue" } else { "indigo" },
            ..256 => if least >= 170 { "lavender" } else { "indigo" },
            ..325 => if least < 170 { "purple" } else if hue < 290.0 { "lavender" } else { "pink" },
            _ => if most >= 200 { "pink" } else { "purple" },
        }
    };
    let chosen = COLOURS.iter().find(|(n, _)| *n == name).map_or(colour, |(_, colour)| *colour);
    // Where the numbers say the same, the colour stays exactly what was asked for.
    let nearest = COLOURS.iter().map(|(_, c)| *c).min_by(|a, b| apart(*a, colour).total_cmp(&apart(*b, colour)));
    if nearest == Some(chosen) { colour } else { chosen }
}

/// One shape on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The strokes that draw it. A closed outline ends where it starts.
    paths: Vec<Vec<(f64, f64)>>,
    closed: bool,
    line: Option<Rgb>,
    fill: Option<Rgb>,
    width: f64,
    /// Which entry of the AI's list it is, counted from 1.
    entry: usize,
    /// Letters.
    writes: bool,
}

/// All numbers in it, in their order: [1, 2], [[1, 2], …], [{"x": 1, "y": 2}, …] or the same as text.
fn numbers(value: &Value) -> Vec<f64> {
    match value {
        Value::Number(_) => value.as_f64().into_iter().collect(),
        Value::String(text) => text.split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-')).filter_map(|n| n.parse().ok()).collect(),
        Value::Array(items) => items.iter().flat_map(numbers).collect(),
        Value::Object(point) => ["x", "y"].iter().filter_map(|key| point.get(*key)).flat_map(numbers).collect(),
        _ => Vec::new(),
    }
}

/// The points of a line, whichever way they are written. One that is only half there is left out
/// instead of moving all that follow.
fn points(value: &Value) -> Vec<(f64, f64)> {
    let pairs = |flat: Vec<f64>| flat.chunks_exact(2).map(|p| (p[0], p[1])).collect::<Vec<_>>();
    match value.as_array() {
        Some(items) if items.iter().all(|item| item.is_array() || item.is_object()) => items.iter().map(numbers).flat_map(|flat| if flat.len() % 2 == 0 { pairs(flat) } else { pairs(flat.into_iter().take(2).collect()) }).collect(),
        _ => pairs(numbers(value)),
    }
}

/// A shape as the tool's schema has it, from the other ways models write one: {"type": "circle",
/// "cx": …}, {"rect": {"x": …, "width": …}}, "stroke" for the colour of the line.
fn plain(value: &Value) -> Value {
    let Some(fields) = value.as_object() else { return Value::Null };
    let mut fields = fields.clone();
    let kind_of = |word: &str| match word {
        "rect" | "rectangle" | "square" => Some("rect"),
        "ellipse" | "circle" | "oval" => Some("ellipse"),
        "polygon" | "triangle" => Some("polygon"),
        "line" | "polyline" => Some("line"),
        "curve" | "path" | "spline" => Some("curve"),
        "text" | "label" => Some("text"),
        _ => None,
    };
    let mut kind = ["type", "shape", "kind"].iter().find_map(|key| kind_of(&fields.get(*key)?.as_str()?.trim().to_lowercase()));
    for key in ["rect", "rectangle", "square", "ellipse", "circle", "oval", "polygon", "triangle", "line", "polyline", "curve", "path", "text", "label"] {
        match fields.get(key) {
            Some(Value::Object(inner)) => {
                kind = kind_of(key);
                let inner = inner.clone();
                fields.remove(key);
                // The width outside is the line's, the one inside the form's.
                if let Some(thick) = fields.remove("width") {
                    fields.insert(if inner.contains_key("width") { "line_width" } else { "width" }.into(), thick);
                }
                fields.extend(inner);
            }
            // A list under a name that isn't quite the schema's.
            Some(Value::Array(_)) => {
                if let Some(name) = kind_of(key).filter(|name| *name != key && !fields.contains_key(*name)) {
                    let list = fields[key].clone();
                    fields.insert(name.into(), list);
                }
            }
            _ => {}
        }
    }
    for (name, others) in [("color", &["stroke", "stroke_color", "strokeColor", "outline", "outline_color", "line_color", "lineColor", "colour"][..]), ("fill", &["fill_color", "fillColor", "background", "filled"]), ("size", &["font_size", "fontSize"]), ("at", &["position", "center", "middle"])] {
        if !fields.contains_key(name) {
            if let Some(other) = others.iter().find_map(|other| fields.get(*other)).filter(|other| !other.is_object()).cloned() {
                fields.insert(name.into(), other);
            }
        }
    }
    let number = |names: &[&str]| names.iter().find_map(|name| fields.get(*name)).and_then(|part| numbers(part).first().copied());
    let thick = number(&["stroke_width", "strokeWidth", "line_width", "lineWidth", "thickness"]);
    let list = ["points", "coords", "coordinates", "vertices"].iter().find_map(|name| fields.get(*name)).cloned();
    // A rectangle by its corners.
    let corners = list.as_ref().filter(|_| kind == Some("rect")).map(points).unwrap_or_default();
    if corners.len() > 2 {
        kind = Some("polygon");
    }
    let corner = (number(&["x", "left", "x1"]), number(&["y", "top", "y1"]));
    let middle = numbers(fields.get("at").unwrap_or(&Value::Null));
    let size = (number(&["width", "w"]), number(&["height", "h"]));
    let mut box_given = false;
    let shape: Option<Value> = match kind.or(list.is_some().then_some(if fields.contains_key("fill") { "polygon" } else { "line" })) {
        Some("rect") => match (corner, size, (number(&["x2", "right"]), number(&["y2", "bottom"]))) {
            ((Some(x), Some(y)), (Some(w), Some(h)), _) => {
                box_given = true;
                Some(serde_json::json!([x, y, w, h]))
            }
            ((Some(x), Some(y)), _, (Some(right), Some(bottom))) => Some(serde_json::json!([x, y, right - x, bottom - y])),
            _ if corners.len() == 2 => Some(serde_json::json!([corners[0].0, corners[0].1, corners[1].0 - corners[0].0, corners[1].1 - corners[0].1])),
            _ => list,
        },
        Some("ellipse") => {
            let radius = |own: &[&str]| number(own).or_else(|| number(&["r", "radius"]));
            match ((number(&["cx", "x"]).or(middle.first().copied()), number(&["cy", "y"]).or(middle.get(1).copied())), (radius(&["rx", "radius_x", "radiusX"]), radius(&["ry", "radius_y", "radiusY"])), size) {
                ((Some(x), Some(y)), (Some(rx), Some(ry)), _) => Some(serde_json::json!([x, y, rx, ry])),
                // The box around it.
                ((Some(x), Some(y)), _, (Some(w), Some(h))) => {
                    box_given = true;
                    Some(serde_json::json!([x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0]))
                }
                _ => list,
            }
        }
        Some("line") => match (corner, (number(&["x2"]), number(&["y2"]))) {
            ((Some(x), Some(y)), (Some(to_x), Some(to_y))) => Some(serde_json::json!([[x, y], [to_x, to_y]])),
            _ => list,
        },
        Some("text") => fields.get("content").or(fields.get("value")).cloned(),
        Some(_) => list,
        None => None,
    };
    if let (Some(x), Some(y), true) = (corner.0, corner.1, matches!(kind, None | Some("text")) && !fields.contains_key("at")) {
        fields.insert("at".into(), serde_json::json!([x, y]));
    }
    if box_given {
        fields.remove("width");
    }
    if let Some(thick) = thick {
        fields.insert("width".into(), thick.into());
    }
    let name = kind.unwrap_or(if fields.contains_key("fill") { "polygon" } else { "line" });
    if let Some(shape) = shape.filter(|_| fields.get(name).is_none_or(|own| !own.is_array() && !own.is_string())) {
        fields.insert(name.into(), shape);
    }
    Value::Object(fields)
}

/// One `shapes` entry of the `draw` tool. Now and then a model writes on a form in the same entry
/// ({"rect": …, "text": "Kiosk"}): then the writing is a second shape in its middle.
pub fn read_entry(value: &Value, entry: usize) -> Result<Vec<Shape>, String> {
    let as_text = value.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
    let value = plain(as_text.as_ref().unwrap_or(value));
    let mut shapes = vec![read_shape(&value)?];
    if !shapes[0].writes && value["text"].as_str().is_some_and(|text| !text.trim().is_empty()) {
        let mut writing = value.clone();
        for key in ["rect", "ellipse", "circle", "polygon", "line", "curve", "fill", "width"] {
            writing[key] = Value::Null;
        }
        let (left, top, right, bottom) = shapes[0].paths[0].iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
        // (Filled in for nothing counts as not said.)
        let said = |key: &str| numbers(&value[key]).iter().any(|n| *n != 0.0);
        if !said("at") {
            writing["at"] = serde_json::json!([(left + right) / 2.0, (top + bottom) / 2.0]);
        }
        if !said("size") {
            // So that it fits inside: a letter is about three quarters as wide as it is high.
            let letters = value["text"].as_str().map_or(1, |text| text.trim().chars().count()) as f64;
            writing["size"] = ((bottom - top) * 0.5).min((right - left) * 0.9 / (letters * 0.75)).clamp(14.0, 60.0).into();
        }
        shapes.extend(read_shape(&writing).ok());
    }
    for shape in &mut shapes {
        shape.entry = entry;
    }
    Ok(shapes)
}

/// One form, or one piece of writing.
fn read_shape(value: &Value) -> Result<Shape, String> {
    // Some models fill in every field they don't need: "", [], 0. That is none.
    let some = |key: &str, enough: usize| Some(numbers(&value[key])).filter(|n| n.len() >= enough);
    let size = |from: &[f64]| from.iter().any(|n| *n != 0.0);
    let round = |key: &str| some(key, 3).filter(|n| size(&n[2..])).map(|n| (n[0], n[1], n[2], *n.get(3).unwrap_or(&n[2])));
    let path = |key: &str, enough: usize| Some(points(&value[key])).filter(|p| p.len() >= enough);
    let text = value["text"].as_str().filter(|text| !text.trim().is_empty());
    let mut writes = false;
    let mut given = 0;
    let mut closed = true;
    // Of letters, as they are written in the end.
    let mut high = 0.0;
    let paths = if let Some(n) = some("rect", 4).filter(|n| size(&n[2..4])) {
        let (x, y, w, h) = (n[0], n[1], n[2], n[3]);
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]]
    } else if let Some((x, y, rx, ry)) = round("ellipse").or_else(|| round("circle")) {
        let (rx, ry) = (rx.abs().max(1.0), ry.abs().max(1.0));
        // So many corners that nobody sees them.
        let corners = (rx.max(ry).sqrt() * 5.0).clamp(16.0, 90.0) as i32;
        vec![(0..=corners).map(|i| f64::from(i) / f64::from(corners) * std::f64::consts::TAU).map(|a| (x + rx * a.sin(), y - ry * a.cos())).collect()]
    } else if let Some(mut ring) = path("polygon", 3) {
        if !together(ring[0], ring[ring.len() - 1]) {
            ring.push(ring[0]);
        }
        vec![ring]
    } else if let Some(path) = path("line", 1) {
        closed = path.len() > 3 && together(path[0], path[path.len() - 1]);
        vec![path]
    } else if let Some(path) = path("curve", 1) {
        given = path.len();
        closed = path.len() > 3 && together(path[0], path[path.len() - 1]);
        vec![smooth(&path, closed)]
    } else if let Some(text) = text {
        let at = some("at", 2).filter(|at| size(at)).map_or((SHEET.0 / 2.0, SHEET.1 / 2.0), |n| (n[0], n[1]));
        (closed, writes) = (false, true);
        let (strokes, size) = letters::write(text, at, letter_size(value), SHEET);
        high = size;
        if strokes.is_empty() {
            return Err(format!("Von „{text}“ kann NOVA nichts schreiben"));
        }
        strokes
    } else if !points(&value["polygon"]).is_empty() {
        return Err("polygon braucht mindestens 3 Punkte".into());
    } else {
        return Err("Eine Form braucht rect, ellipse, polygon, line, curve oder text".into());
    };
    // A curve counts with the points it was given, not with those that make it round.
    let most = if writes { MOST_POINTS * 20 } else if given > 0 { usize::MAX } else { MOST_POINTS };
    if given > MOST_POINTS || paths.iter().flatten().count() > most {
        return Err(format!("höchstens {MOST_POINTS} Punkte in einer Form"));
    }
    if paths.iter().flatten().any(|(x, y)| !x.is_finite() || !y.is_finite() || !(-2000.0..=3000.0).contains(x) || !(-2000.0..=2600.0).contains(y)) {
        return Err("Ein Punkt liegt weit neben dem Blatt (1000 × 600)".into());
    }
    // Pixels of a screenshot instead of the sheet's units: all of it would be a line at the edge.
    let all = |beside: fn(&(f64, f64)) -> bool| paths.iter().flatten().all(beside);
    if all(|p| p.0 < 0.0) || all(|p| p.0 > SHEET.0) || all(|p| p.1 < 0.0) || all(|p| p.1 > SHEET.1) {
        return Err("Die Form liegt ganz neben dem Blatt: es geht von 0 bis 1000 nach rechts und von 0 bis 600 nach unten".into());
    }
    let named = |key: &str| -> Result<Option<Rgb>, String> {
        if value[key].is_array() {
            let parts: Vec<u8> = numbers(&value[key]).into_iter().map(|n| n.clamp(0.0, 255.0) as u8).collect();
            return Ok(<Rgb>::try_from(parts).ok().map(like));
        }
        match value[key].as_str().map(str::trim).filter(|name| !name.is_empty() && !matches!(name.to_lowercase().as_str(), "none" | "transparent" | "null" | "no" | "keine" | "kein" | "false" | "true" | "yes")) {
            None => Ok(None),
            Some(name) => colour(name).map(Some).ok_or_else(|| format!("{key}: „{name}“ kennt NOVA nicht. Es gibt {} oder #rrggbb", colour_names().join(", "))),
        }
    };
    let width = some("width", 1).map(|n| n[0]);
    let (mut line, mut fill) = (named("color")?, named("fill")?);
    // "fill": true, with its colour in the other field.
    if value["fill"] == true || value["fill"].as_str().is_some_and(|text| matches!(text.trim().to_lowercase().as_str(), "true" | "yes")) {
        fill = line.take().or(Some(COLOURS[0].1));
    }
    // Writing, or a line with nothing inside: whatever colour is there is the colour of the pen.
    if writes || !encloses(&paths[0]) {
        line = line.or(fill.take());
    }
    // No outline at all is also written as one without any width.
    if fill.is_some() && width.is_some_and(|width| width <= 0.0) {
        line = None;
    }
    // A filled shape needs no outline; anything else is black where nothing is said.
    if fill.is_none() && line.is_none() {
        line = Some(COLOURS[0].1);
    }
    // Letters that were made smaller to fit need a thinner pen, or they are only blots.
    let (usual, most) = if writes { ((high / 11.0).clamp(1.5, 14.0), (high / 5.0).max(1.5)) } else { (4.0, 80.0) };
    Ok(Shape { paths, closed, line, fill, width: width.filter(|width| *width > 0.0).unwrap_or(usual).clamp(1.0, most), entry: 1, writes })
}

fn letter_size(value: &Value) -> f64 {
    numbers(&value["size"]).first().copied().filter(|size| *size > 0.0).unwrap_or(60.0).clamp(10.0, 500.0)
}

/// Whether there is anything inside a line to be filled: more than a straight there and back.
fn encloses(path: &[(f64, f64)]) -> bool {
    let from = path[0];
    let far = |p: &(f64, f64)| (p.0 - from.0).hypot(p.1 - from.1);
    let to = path.iter().copied().max_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from);
    let length = far(&to).max(1.0);
    path.iter().any(|p| ((p.0 - from.0) * (to.1 - from.1) - (p.1 - from.1) * (to.0 - from.0)).abs() / length > 1.0)
}

fn together(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5
}

/// A curve through all points (Catmull-Rom), `closed`: without a corner where it meets.
fn smooth(points: &[(f64, f64)], closed: bool) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    const STEPS: i32 = 8;
    let last = points.len() - 1;
    let before = |i: usize| if i > 0 { points[i - 1] } else if closed { points[last - 1] } else { points[0] };
    let after = |i: usize| if i < last { points[i + 1] } else if closed { points[1] } else { points[last] };
    let mut out = vec![points[0]];
    for i in 0..last {
        let (a, b, c, d) = (before(i), points[i], points[i + 1], after(i + 1));
        for step in 1..=STEPS {
            let t = f64::from(step) / f64::from(STEPS);
            let on = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

/// Where the sheet lies on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sheet {
    /// The part of the canvas that can be drawn on: left, top, right, bottom, in screen pixels.
    canvas: (i32, i32, i32, i32),
    left: f64,
    top: f64,
    scale: f64,
}

impl Sheet {
    /// As big as it fits, in the middle.
    fn on(canvas: (i32, i32, i32, i32)) -> Sheet {
        let (width, height) = (f64::from(canvas.2 - canvas.0), f64::from(canvas.3 - canvas.1));
        let scale = (width / SHEET.0).min(height / SHEET.1);
        Sheet { canvas, left: f64::from(canvas.0) + (width - SHEET.0 * scale) / 2.0, top: f64::from(canvas.1) + (height - SHEET.1 * scale) / 2.0, scale }
    }

    /// Where a point of the sheet lies on the screen; one beside the sheet lies beside the canvas.
    fn place(&self, (x, y): (f64, f64)) -> Spot {
        // What touches the sheet's edge runs on to the canvas' edge: a sky is a whole sky.
        let run = |at: f64, end: f64, on: f64, low: i32, high: i32| {
            let on = on.round() as i32;
            if at.abs() <= TO_THE_EDGE {
                low
            } else if (at - end).abs() <= TO_THE_EDGE {
                high
            } else if at < 0.0 {
                on.min(low)
            } else if at > end {
                on.max(high)
            } else {
                on.clamp(low, high)
            }
        };
        let (left, top, right, bottom) = self.on_canvas();
        (run(x, SHEET.0, self.left + x * self.scale, left, right), run(y, SHEET.1, self.top + y * self.scale, top, bottom))
    }

    /// Where a stroke may go: left, top, right, bottom.
    fn on_canvas(&self) -> (i32, i32, i32, i32) {
        let (left, top, right, bottom) = self.canvas;
        (left + 1, top + 1, right - 2, bottom - 2)
    }

    fn path(&self, points: &[(f64, f64)]) -> Vec<Spot> {
        let mut out: Vec<Spot> = Vec::with_capacity(points.len());
        for point in points {
            let spot = self.place(*point);
            if out.last() != Some(&spot) {
                out.push(spot);
            }
        }
        out
    }

    fn pixels(&self, units: f64) -> f64 {
        (units * self.scale).max(1.0)
    }

    /// The sheet itself, on the screen: left, top, width, height.
    fn area(&self) -> (i32, i32, i32, i32) {
        (self.left.round() as i32, self.top.round() as i32, (SHEET.0 * self.scale).round() as i32, (SHEET.1 * self.scale).round() as i32)
    }
}

/// What draws: Paint with its colours and its bucket, or whatever pen another app has in hand.
trait Hands {
    /// How that colour will look. None: it can't be chosen here, the pen draws as it does.
    fn mix(&self, colour: Rgb) -> Option<Rgb>;
    /// One stroke, `width` screen pixels wide. `calm`: slowly, after a quick one got lost.
    fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, calm: bool) -> Result<(), String>;
    /// How many pixels of the screen one of the picture takes: more than one on a small picture
    /// that is shown big. No pen is thinner than that.
    fn grain(&self) -> f64;
    /// Whether there is a paint bucket.
    fn pours(&self) -> bool;
    fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String>;
    /// Takes back the last strokes.
    fn undo(&mut self, steps: u32) -> Result<(), String>;
    /// Brings the last thing back that `undo` took: it wasn't NOVA's, or belonged to another shape.
    fn redo(&mut self) -> Result<(), String>;
    /// Looks up pens and colours anew: something didn't work as expected.
    fn again(&mut self) -> Result<(), String>;
    /// All of the stroke came, but from the tool or in the colour of before: they take longer here
    /// than NOVA waited. The next try needn't be a slow one for that.
    fn too_soon(&mut self) {}
    /// This colour comes out like that, whatever the palette shows: strokes in it look so from now on.
    fn comes_out(&mut self, _colour: Rgb, _like: Rgb) {}
    /// Takes the pointer off the canvas: apps show what the pen would draw under it.
    fn aside(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// The canvas now, once the app has drawn.
    fn look(&mut self) -> Result<Picture, String>;
    /// The canvas now, also after NOVA was stopped.
    fn glance(&mut self) -> Result<Picture, String>;
    /// An empty sheet. How many steps that takes to undo.
    fn clear(&mut self) -> Result<u32, String>;
    /// Its window, and what can be drawn on: left, top, right, bottom, in screen pixels.
    fn canvas(&self) -> (isize, (i32, i32, i32, i32));
    /// Whether that is all of the canvas, and paint can't run out over its edge.
    fn whole(&self) -> bool {
        false
    }
    /// What the AI has to know: something is missing here, so the drawing can't be as planned.
    fn lacks(&self) -> Option<&'static str> {
        None
    }
}

/// How much of a stroke has to be there.
const ENOUGH: f64 = 0.9;
/// So many pixels may be missing in one piece: more than that is a corner cut off, because the app
/// was busy and drew a straight line from one side of it to the other.
const HOLE: f64 = 20.0;
/// So little of it is nothing at all: the wrong tool is in hand, or something lies over the canvas.
const NOTHING: f64 = 0.2;

/// Draws one shape and checks it. How many steps the app will have to undo, and what didn't work.
fn put(hands: &mut dyn Hands, sheet: &Sheet, shape: &Shape, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let mut steps = 0;
    let mut problem = None;
    let mut note = |what: Option<String>| {
        if problem.is_none() {
            problem = what;
        }
    };
    if let Some(fill) = shape.fill {
        // Cut off at the canvas' edge: with its points moved there one by one, a mountain that goes
        // on beside the sheet had another slope.
        let ring = pixels::cut(&sheet.path(&shape.paths[0]), sheet.on_canvas());
        // A thin outline doesn't hide the soft edge of what lies below.
        let line = shape.line.map(|_| sheet.pixels(shape.width));
        let hides = line.is_some_and(|line| shape.width >= 3.5 && line >= 3.5 * hands.grain().max(1.0));
        if !ring.is_empty() {
            let (count, what) = fill_in(hands, &begun_inside(ring, sheet.canvas), fill, line.zip(shape.line), hides, seen)?;
            steps += count;
            note(what);
        }
    }
    // A pen that stays as it is has drawn the outline already, with the rim of what was to be filled.
    if let Some(line) = shape.line.filter(|line| shape.fill.is_none() || hands.mix(*line).is_some()) {
        for path in shape.paths.iter().flat_map(|path| pixels::pieces(&sheet.path(path), sheet.on_canvas())) {
            let path = if path.len() > 3 && path.first() == path.last() { begun_inside(path, sheet.canvas) } else { path };
            let (count, what) = draw_line(hands, &path, line, sheet.pixels(shape.width), seen)?;
            steps += count;
            note(what);
        }
    }
    Ok((steps, problem))
}

/// A closed outline that starts at the edge of the canvas starts a third along its first side
/// instead: in the corners apps have handles to pull the canvas bigger.
fn begun_inside(ring: Vec<Spot>, (left, top, right, bottom): (i32, i32, i32, i32)) -> Vec<Spot> {
    let (a, b) = (ring[0], ring[1.min(ring.len() - 1)]);
    if a.0 - left > 8 && a.1 - top > 8 && right - a.0 > 8 && bottom - a.1 > 8 {
        return ring;
    }
    let start = (a.0 + (b.0 - a.0) / 3, a.1 + (b.1 - a.1) / 3);
    std::iter::once(start).chain(ring[1..].iter().copied()).chain([start]).collect()
}

/// How the error begins when strokes get lost: the hands are fine, and another shape may work.
const LOST: &str = "Auf der Zeichenfläche kommt kein Strich an";

/// One stroke, looked at afterwards: what didn't arrive is taken back and drawn again.
fn draw_line(hands: &mut dyn Hands, path: &[Spot], colour: Rgb, width: f64, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let mut tries = 0;
    // Steps of earlier tries that no undo took back.
    let mut left = 0;
    loop {
        tries += 1;
        hands.stroke(path, colour, width, tries > 1)?;
        let look = hands.mix(colour);
        // Between two pixels of the picture a line is shared out, however big they are on the screen.
        let own = width / hands.grain().max(1.0);
        let share = |path: &[Spot], now: &Picture| arrived(path, look, own, seen, now);
        // (Where any change counts, a line along another of the same ink changes nothing.)
        let there = |now: &Picture| share(path, now) >= ENOUGH && (look.is_none() || watch::hole(path, |spot| share(&[spot], now) > 0.0) <= HOLE);
        let mut now = watch::watch(hands, seen, watch::STROKE, &there)?;
        let flooded = watch::flooded(path, look, width, seen, &now);
        if there(&now) && !flooded {
            *seen = now;
            return Ok((left + 1, None));
        }
        // What the pen would draw shows under the pointer: that is no stroke.
        hands.aside()?;
        now = hands.look()?;
        if there(&now) && !flooded {
            *seen = now;
            return Ok((left + 1, None));
        }
        let changed = now.differing(seen) > 0;
        faultlog::note("Paint", || format!("Strich {:?} bis {:?} in {colour:?}, Versuch {tries}: {:.0} % sind da, {} Bildpunkte anders{}", path.first(), path.last(), share(path, &now) * 100.0, now.differing(seen), if flooded { ", übergelaufen" } else { "" }));
        if tries == 3 {
            let share = share(path, &now);
            let other = look.and_then(|_| watch::other_colour(path, seen, &now)).filter(|_| !flooded && share < ENOUGH);
            let before = std::mem::replace(seen, now);
            if let Some(other) = other {
                // It is there, only not in the colour that the palette shows: no reason to give up,
                // nor to try each of the next strokes three times. (A thin line only looks paler.)
                if width >= 5.0 {
                    hands.comes_out(colour, other);
                }
                return Ok((left + 1, Some("a stroke came out in another colour than the one chosen".into())));
            }
            if share < NOTHING || flooded {
                if flooded {
                    // Better no line than a sheet full of its colour.
                    let whole = seen.clone();
                    *seen = undone(hands, &before, whole, &mut left)?;
                }
                return Err(format!("{LOST} ({:.0} % nach {tries} Versuchen). Vielleicht liegt etwas darüber, oder dort ist gerade ein anderes Werkzeug aktiv.", share * 100.0));
            }
            return Ok((left + u32::from(changed), Some(format!("only {:.0} % of a stroke is there", share * 100.0))));
        }
        if tries == 1 && (flooded || watch::all_along(path, seen, &now)) {
            hands.too_soon();
        }
        // Undo only what is there to undo: the step before belongs to another shape.
        if changed {
            undone(hands, seen, now, &mut left)?;
        }
        hands.again()?;
        now = hands.look()?;
        if !changed && there(&now) {
            // It only took its time.
            *seen = now;
            return Ok((left + 1, None));
        }
        *seen = now;
    }
}

/// Takes back a stroke that went wrong. If it wasn't one after all, the step before it goes, and
/// has to come back. `left` counts the steps that stay.
fn undone(hands: &mut dyn Hands, before: &Picture, now: Picture, left: &mut u32) -> Result<Picture, String> {
    hands.undo(1)?;
    let back = watch::watch(hands, &now, watch::CHANGE, &|picture| picture.same_as(before) && picture.differing(&now) > 0)?;
    if back.differing(&now) == 0 {
        *left += 1;
        return Ok(back);
    }
    if back.differing(before) <= now.differing(before) {
        return Ok(back);
    }
    hands.redo()?;
    watch::watch(hands, &back, watch::CHANGE, &|picture| picture.same_as(&now))
}

/// Fills a closed outline: its rim with the pen, the inside from the bucket, or with the pen where
/// the paint would run out. `outline`: how thick the one is that comes on top, and its colour;
/// `hides`: thick enough to hide the soft edge between rim and paint.
fn fill_in(hands: &mut dyn Hands, ring: &[Spot], fill: Rgb, outline: Option<(f64, Rgb)>, hides: bool, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let (outline, ink) = (outline.map(|(line, _)| line), outline.and_then(|(_, ink)| hands.mix(ink)));
    // Without an outline of its own a shape reaches a pixel further: two that touch leave no hair.
    let over = if outline.is_some() { 0.0 } else { 1.0 };
    let (left, right) = (ring.iter().map(|p| p.0).min().unwrap_or(0), ring.iter().map(|p| p.0).max().unwrap_or(0));
    let (top, bottom) = (ring.iter().map(|p| p.1).min().unwrap_or(0), ring.iter().map(|p| p.1).max().unwrap_or(0));
    let inside = Inside::of(ring, hands.canvas().1);
    // The thinnest pen that covers what it goes over.
    let fine = (2.0 * hands.grain()).max(4.0);
    let (mut steps, mut problem) = (0, None);
    let look = hands.mix(fill);
    // An outline hides what lies below it, but not what reaches out on its other side.
    let line = outline.filter(|_| hides);
    let least = hands.grain().max(2.0);
    let thin = outline.map_or(fine, |line| (line / 2.0).clamp(least, fine.max(8.0)));
    // A small shape is done with one stroke along its rim, as wide as it takes to the middle, a
    // narrow one with one through its middle. With corners a thin one along the rim goes ahead.
    // A pixel more than it takes: apps round how thick a pen is.
    let pen = inside.most() + 3.0;
    if let Some(look) = look.filter(|_| pen <= 60.0) {
        let rim = |pen: f64| inside.inset(pen / 2.0 - over).map(|path| (path, pen));
        let through = |pen: f64| inside.spine(pen).map(|path| (path, pen));
        let slim = 2.0 * inside.most();
        let thin = outline.map_or(fine, |line| (line - 1.0).clamp(least, fine));
        let beyond = outline.map_or(3.0, |line| (line / 2.0).clamp(1.5, 3.0));
        let under = line.map_or(0.0, |line| line / 2.0 - 0.5);
        let ways: [(&dyn Fn() -> Option<Vec<(Vec<Spot>, f64)>>, f64); 8] = [
            (&|| Some(vec![rim(pen)?]), 2.5),
            (&|| Some(vec![through((slim + 1.0).max(fine))?]), 2.5),
            (&|| Some(vec![rim(fine)?, rim(pen)?]), -0.5),
            (&|| Some(vec![(ring.to_vec(), thin)]), -0.5),
            (&|| Some(vec![(ring.to_vec(), thin), rim(pen).map(|(path, pen)| (path, pen + 1.0))?]), -0.2),
            (&|| Some(vec![(ring.to_vec(), thin), through((slim - 1.0).max(fine))?]), 0.3),
            (&|| Some([(ring.to_vec(), thin)].into_iter().chain(inside.insets(fine)).collect()), 0.3),
            (&|| Some([(ring.to_vec(), least)].into_iter().chain(inside.insets(least)).collect()), 0.3),
        ];
        if let Some(strokes) = ways.iter().find_map(|(way, beside)| way().filter(|strokes| inside.is_done_by(strokes, *beside, under) && inside.holds(strokes, beyond))) {
            for (path, pen) in &strokes {
                let (more, what) = draw_line(hands, path, fill, *pen, seen)?;
                steps += more;
                problem = problem.or(what);
            }
            // The edge of a stroke is soft, the wider the more the canvas is zoomed.
            let full = |seen: &Picture| inside.covered(seen, look, under.max(1.5)) >= 0.75 && inside.covered(seen, look, under.max(3.0)) >= 0.97;
            if !full(seen) {
                // Under the pointer some apps show how thick the pen is.
                hands.aside()?;
                *seen = watch::until(hands, &full)?;
            }
            if full(seen) {
                return Ok((steps, problem));
            }
            // The pen isn't as thick as it was told to be: the long way.
        }
    }
    let before = seen.clone();
    // Under an outline half as thick: its soft edge lies below.
    let path = if hides { None } else { inside.inset(fine / 2.0 - over).filter(|path| inside.has_tips(path, fine / 2.0)) };
    let pen = if path.is_some() { fine } else { thin };
    // The edge of the canvas is a rim already: around a whole sky that is most of the way.
    let whole = look.is_some() && hands.pours() && hands.whole();
    let deep = fine.ceil() as i32;
    let rims = inside.off_the_edge(path.as_deref().unwrap_or(ring), |a, b| whole && inside.one_colour(&before, (a, b), deep, None));
    for rim in &rims {
        let (more, what) = draw_line(hands, rim, fill, pen, seen)?;
        steps += more;
        problem = problem.or(what);
    }
    // Some apps have a pen that stays as it is, whatever NOVA wants.
    let real = rims.iter().find_map(|rim| pixels::pen(rim, &before, seen));
    let fixed = real.map(|(_, real)| real).filter(|real| (real - pen).abs() > (pen * 0.35).max(2.5));
    // What the rim doesn't cover.
    let within = (fixed.unwrap_or(pen) / 2.0 + if path.is_some() { fine / 2.0 - over } else { 0.0 }).round() as i32 + 1;
    let area = Area::within(ring, within);
    let Some(look) = look else {
        // The ink isn't the colour that was meant: a sky, a wall and a door filled with it would
        // only be one black patch. The outline says more. And nobody waits minutes for a surface.
        let Some((ink, pen)) = real.filter(|(ink, pen)| apart(*ink, fill) < 100.0 && area.size() as f64 / pen < 24_000.0) else { return Ok((steps, problem)) };
        let (more, what) = hatch_in(hands, ring, &area, fill, ink, Some(pen), seen)?;
        return Ok((steps + more, problem.or(what)));
    };
    if !hands.pours() {
        let (more, what) = hatch_in(hands, ring, &area, fill, look, fixed, seen)?;
        return Ok((steps + more, problem.or(what)));
    }
    let mut poured = 0;
    while let Some(pour) = area.next_pour(seen, look, 14) {
        // Many small pieces (a detailed drawing below), or an outline that isn't closed.
        if !pour.safe || poured >= 10 {
            break;
        }
        hands.pour(pour.at, fill)?;
        let hit = |now: &Picture| now.at(pour.at).is_some_and(|c| apart(c, look) < 40.0);
        let now = watch::until(hands, &hit)?;
        let changed = now.differing(seen) > 0;
        let ran_out = |now: &Picture, before: &Picture| now.spilled(before, look, (left - 6, top - 6, right + 6, bottom + 6)) > 40;
        if ran_out(&now, seen) {
            // It did run out: back, and by hand.
            hands.undo(1)?;
            *seen = watch::until(hands, &|now| !ran_out(now, seen))?;
            break;
        }
        poured += 1;
        steps += u32::from(changed);
        let hit = hit(&now);
        *seen = now;
        if !hit {
            hands.again()?;
            if poured >= 2 {
                break;
            }
        }
    }
    let mut bare = None;
    if area.covered(seen, look) < 0.97 {
        let (more, what) = hatch_in(hands, ring, &area, fill, look, fixed, seen)?;
        steps += more;
        bare = what;
    }
    // Twice at most: what still shows after that is too little to see.
    for _ in 0..2 {
        let (hairs, patches) = pixels::hairs(&inside, &Area::within(ring, within + pixels::INSET), seen, look);
        if hairs.is_empty() && patches.is_empty() {
            break;
        }
        for (path, thick) in &hairs {
            hands.stroke(path, fill, *thick, false)?;
            steps += 1;
        }
        // The outline of something below that the bucket couldn't reach: the pen goes over that part.
        for (left, top, right, bottom) in patches {
            const ROOM: i32 = 9;
            let part = pixels::cut(ring, (left - ROOM, top - ROOM, right + ROOM, bottom + ROOM));
            if part.len() > 3 {
                let (more, what) = hatch_in(hands, &part, &Area::within(&part, within), fill, look, fixed, seen)?;
                steps += more;
                bare = bare.or(what);
            }
        }
        *seen = hands.look()?;
    }
    let done = |seen: &Picture, a: Spot, b: Spot| whole && inside.one_colour(seen, (a, b), deep, Some(look));
    // An outline hides what is below it, and not the soft edge of another that was there before: that
    // of the wall showed as a light line right above that of the roof, the old one inside the new.
    let peeps = line.is_some_and(|line| {
        let near = Area::within(ring, within + pixels::INSET);
        let odd = |c: Rgb| apart(c, look) > 60.0 && ink.is_none_or(|ink| apart(c, ink) > 100.0);
        let long: f64 = ring.windows(2).map(|p| f64::from(p[1].0 - p[0].0).hypot(f64::from(p[1].1 - p[0].1))).sum();
        // (Where another line only goes across, a few specks of it are left.)
        Area::within(ring, within.max((line / 2.0) as i32)).spots().filter(|spot| !near.has(*spot) && seen.at(*spot).is_some_and(odd)).count() as f64 > (long * 0.07).max(12.0)
    });
    // A pen that stays as it is may have drawn a rim as thick as the outline: that hides nothing.
    if peeps || !line.is_some_and(|line| !fixed.is_some_and(|pen| pen + 1.0 >= line)) {
        // Once more along the rim: between pen and paint a hair of the ground shows.
        let all = |pen: f64| inside.inset(pen / 2.0 - over).filter(|path| inside.has_tips(path, pen / 2.0)).map(|path| vec![(path, pen)]);
        // At the edge of the canvas half of the pen is outside: a thinner one doesn't get there.
        let mut paths = all(fine * 2.0).or_else(|| all(fine * 1.5).filter(|_| inside.at_the_edge(0.0).is_empty())).unwrap_or_else(|| inside.insets(fine));
        if paths.is_empty() {
            paths.push((ring.to_vec(), fine + 1.0));
        }
        for (path, pen) in paths.iter().flat_map(|(path, pen)| inside.off_the_edge(path, |a, b| done(seen, a, b)).into_iter().map(|path| (path, *pen))) {
            hands.stroke(&path, fill, pen, false)?;
            steps += 1;
        }
        *seen = hands.look()?;
    } else {
        // There the outline doesn't hide it.
        let wide = (pen + 4.0).max(fine * 2.0);
        for path in inside.at_the_edge(wide / 2.0).into_iter().filter(|path| !done(seen, path[0], path[1])).collect::<Vec<_>>() {
            hands.stroke(&path, fill, wide, false)?;
            steps += 1;
            *seen = hands.look()?;
        }
    }
    // Of a small star that last stroke filled the rest, or the outline hides it.
    let shows = || Area::within(ring, within.max(line.map_or(0, |line| (line / 2.0).ceil() as i32)));
    Ok((steps, problem.or(bare.filter(|_| shows().is_bare(seen, look)))))
}

/// Fills with the pen alone. `look`: how the colour looks; `fixed`: how thick the pen is, where
/// NOVA can't choose that.
fn hatch_in(hands: &mut dyn Hands, ring: &[Spot], area: &Area, fill: Rgb, look: Rgb, fixed: Option<f64>, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let slim = (ring.iter().map(|p| p.0).max().unwrap_or(0) - ring.iter().map(|p| p.0).min().unwrap_or(0)).min(ring.iter().map(|p| p.1).max().unwrap_or(0) - ring.iter().map(|p| p.1).min().unwrap_or(0));
    let mut steps = 0;
    let fine = fixed.unwrap_or((2.0 * hands.grain()).max(4.0));
    let pen = fixed.unwrap_or((f64::from(slim) / 6.0).clamp(fine, 22.0f64.max(fine)));
    for stroke in hatch(ring, pen) {
        hands.stroke(&stroke, fill, pen, false)?;
        steps += 1;
    }
    // Only a tip or two may be missing now. What isn't shown yet would be drawn a second time.
    *seen = watch::until(hands, &|now| area.covered(now, look) >= 0.9)?;
    for stroke in gaps(area, seen, look, fine) {
        hands.stroke(&stroke, fill, fine, false)?;
        steps += 1;
    }
    *seen = hands.look()?;
    Ok((steps, area.is_bare(seen, look).then(|| format!("only {:.0} % of a surface is filled", area.covered(seen, look) * 100.0))))
}

/// What NOVA drew last, to take it back.
struct Drawn {
    window: isize,
    /// For each shape: the canvas before it, and how many steps it took.
    shapes: Vec<(Picture, u32)>,
    after: Picture,
    /// And before the stroke NOVA was stopped in. The pointer still lay on the canvas in `after` then,
    /// and what the pen would draw shows under it: with the pointer gone, this is there again.
    before: Option<Picture>,
    /// All that is on the sheet is NOVA's: it was empty when NOVA began.
    own: bool,
}

impl Drawn {
    /// What NOVA drew on that sheet before, or nothing yet.
    fn on(last: Option<Drawn>, window: isize, seen: &Picture) -> Drawn {
        let now = seen.small();
        let blank = seen.blank().is_some();
        // The window has another size now, and the canvas looks otherwise: nothing to compare with.
        match last.filter(|drawn| drawn.window == window && (drawn.after.width, drawn.after.height) == (now.width, now.height)) {
            Some(drawn) => Drawn { own: blank || drawn.own && drawn.is_still(&now), ..drawn },
            None => Drawn { window, shapes: Vec::new(), after: now, before: None, own: blank },
        }
    }

    /// Remembers the canvas as it is now that NOVA is done with it, or was stopped.
    fn leave(&mut self, hands: &mut dyn Hands, stopped: bool, seen: &mut Picture) {
        self.before = stopped.then(|| hands.glance().ok()).flatten().map(|now| std::mem::replace(seen, now).small());
        self.after = seen.small();
    }

    /// Nobody has changed anything since.
    fn is_still(&self, now: &Picture) -> bool {
        now.same_as(&self.after) || self.before.as_ref().is_some_and(|before| now.is_between(&self.after, before))
    }
}

static LAST: Mutex<Option<Drawn>> = Mutex::new(None);
/// Where on the screen its canvas was: left, top, right, bottom.
static WHERE: Mutex<(i32, i32, i32, i32)> = Mutex::new((0, 0, 0, 0));

/// NOVA drew something in the window that is in front now.
pub fn drew_in_front() -> bool {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|drawn| !drawn.shapes.is_empty() && input::foreground() == Some(drawn.window))
}

/// And it still looks as NOVA left it: the last step in there is NOVA's, not the user's.
pub fn as_nova_left_it() -> bool {
    let (left, top, right, bottom) = *WHERE.lock().unwrap_or_else(|e| e.into_inner());
    let (width, height) = (right - left, bottom - top);
    let _left_out = crate::capture::leave_out_all_of_nova();
    let Some(rgba) = drew_in_front().then(|| crate::capture::grab(left, top, width, height).ok()).flatten() else { return false };
    let now = Picture { left, top, width, height, rgba }.small();
    LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|drawn| drawn.is_still(&now))
}

/// One drawing at a time: the one before may still be letting go of the mouse.
static DRAWING: Mutex<()> = Mutex::new(());

/// What the `draw` tool asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    /// For the user: "Haus".
    pub what: String,
    pub place: Place,
    /// So many of the last shapes are taken back first.
    pub undo: usize,
    /// An empty sheet first.
    pub clear: bool,
    pub shapes: Vec<Shape>,
    /// Shapes nobody can draw, and why: the others are drawn without them.
    pub left_out: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// Paint; None: it isn't open yet.
    Paint(Option<pc::Target>),
    /// Another drawing app: the free part of its canvas on the screen (left, top, right, bottom).
    Area(pc::Target, (i32, i32, i32, i32)),
}

impl Place {
    /// For the guard and the question to the user.
    pub fn label(&self) -> String {
        match self {
            Place::Paint(Some(target)) | Place::Area(target, _) => target.label.clone(),
            Place::Paint(None) => "Paint (mspaint)".into(),
        }
    }
}

fn is_paint(window: &pc::WindowInfo) -> bool {
    // Its dialogs have no canvas.
    window.process == "mspaint" && !pc::is_dialog(window.hwnd)
}

/// Paint itself, not paint.net or Paint 3D.
fn is_paints_name(app: &str) -> bool {
    matches!(app.trim().to_lowercase().as_str(), "paint" | "mspaint" | "mspaint.exe" | "ms paint" | "microsoft paint")
}

/// Paint was told to open a moment ago.
struct Coming {
    since: Instant,
    /// Its windows that were open before.
    known: Vec<isize>,
}

static COMING: Mutex<Option<Coming>> = Mutex::new(None);
/// So long Paint may take to come up on a slow PC, and where another of its windows would do as well.
const COMES_UP: Duration = Duration::from_secs(15);
const ANOTHER_COMES_UP: Duration = Duration::from_secs(3);

impl Coming {
    /// It may still come up.
    fn may_come(&self) -> bool {
        self.since.elapsed() < if self.known.is_empty() { COMES_UP } else { ANOTHER_COMES_UP }
    }
}

/// Starts an app. If it is Paint, a drawing right after that ("Öffne Paint und mal ein Haus")
/// waits for this window, instead of opening Paint once more because none is there yet.
pub fn opening(name: &str, open: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let known = is_paints_name(name).then(|| pc::open_windows().iter().filter(|w| is_paint(w)).map(|w| w.hwnd).collect());
    open()?;
    if let Some(known) = known {
        *COMING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Coming { since: Instant::now(), known });
    }
    Ok(())
}

/// Paint is still on its way up.
fn is_coming() -> bool {
    COMING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(Coming::may_come)
}

/// The Paint window to draw in. None: there is none (yet).
fn paint_window() -> Option<pc::Target> {
    let windows = pc::open_windows();
    paint_among(&windows, COMING.lock().unwrap_or_else(|e| e.into_inner()).as_ref()).map(|w| pc::Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) })
}

/// The one that was just told to open, else the one in front, else the one nearest to it.
fn paint_among<'a>(windows: &'a [pc::WindowInfo], coming: Option<&Coming>) -> Option<&'a pc::WindowInfo> {
    let paints = || windows.iter().filter(|w| is_paint(w));
    match coming.filter(|coming| coming.may_come()) {
        Some(coming) => paints().find(|w| !coming.known.contains(&w.hwnd)),
        None => paints().find(|w| w.foreground).or_else(|| paints().next()),
    }
}

/// Reads what the AI wants, and where. Nothing is drawn yet.
pub fn read(input: &Value) -> Result<Job, String> {
    let mut job = head(input)?;
    let listed = entries(&input["shapes"]);
    // An empty list is a look at the sheet as it is; no list at all is a mistake.
    if input["shapes"].is_null() && job.undo == 0 && !job.clear {
        return Err("shapes fehlt: mindestens eine Form, oder [] für ein Bild der Zeichenfläche, wie sie jetzt ist".into());
    }
    for (i, shape) in listed.iter().take(MOST_SHAPES).enumerate() {
        match read_entry(shape, i + 1) {
            Ok(shapes) => job.shapes.extend(shapes),
            Err(problem) => job.left_out.push(format!("Form {}: {problem}", i + 1)),
        }
    }
    if job.shapes.is_empty() && !listed.is_empty() {
        return Err(job.left_out.join("; "));
    }
    // Drawn as far as they go: NOVA Live has them on the canvas by now, and a call that is
    // refused as a whole would be written, and drawn, all over again.
    if listed.len() > MOST_SHAPES {
        job.left_out.push(format!("alles ab Form {} (höchstens {MOST_SHAPES} auf einmal, den Rest mit dem nächsten Aufruf)", MOST_SHAPES + 1));
    }
    Ok(job)
}

/// The list of shapes, also where a model sends it as text, wrapped in something, or one shape
/// without a list.
fn entries(shapes: &Value) -> Vec<Value> {
    match shapes {
        Value::Array(list) => match list.as_slice() {
            [Value::Array(inner)] if inner.iter().all(Value::is_object) => inner.clone(),
            _ => list.clone(),
        },
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(list) if !list.is_string() => entries(&list),
            // A bracket too few or too many: what can be read of it.
            _ => Reader { list: Some(0), at: text.find('[').map_or(0, |at| at + 1) }.next(text),
        },
        Value::Object(fields) => match ["shapes", "items"].iter().find_map(|key| fields.get(*key)) {
            Some(list) => entries(list),
            None if fields.is_empty() => Vec::new(),
            None => vec![shapes.clone()],
        },
        _ => Vec::new(),
    }
}

/// A call whose JSON is broken somewhere (a comma or bracket missing in a list of thirty shapes):
/// what stands before the shapes, and every shape that is whole. None: there is nothing to draw.
pub fn mended(raw: &str) -> Option<Value> {
    let mut reader = Reader::default();
    let mut call = reader.head(raw)?;
    let shapes = reader.next(raw);
    if shapes.iter().all(Value::is_null) {
        return None;
    }
    call["shapes"] = Value::Array(shapes);
    Some(call)
}

/// All but the shapes.
fn head(input: &Value) -> Result<Job, String> {
    // 2, 2.0 and "2"; true and "true".
    let clear = input["clear"].as_bool().unwrap_or_else(|| input["clear"].as_str().is_some_and(|text| text.trim().eq_ignore_ascii_case("true")));
    // An empty sheet takes everything along, one by one would only take longer.
    let undo = if clear { 0 } else { numbers(&input["undo"]).first().copied().unwrap_or(0.0).clamp(0.0, MOST_SHAPES as f64) as usize };
    let place = place(input)?;
    let place = if undo > 0 && matches!(place, Place::Paint(_)) { where_it_drew(place, &pc::open_windows(), LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|drawn| drawn.window)) } else { place };
    Ok(Job { what: input["what"].as_str().unwrap_or_default().trim().chars().take(60).collect(), place, undo, clear, shapes: Vec::new(), left_out: Vec::new() })
}

/// "Mach die Katze rot" takes back what NOVA drew, and that is in one window only. The user's own
/// picture may be in front by now, and it would have got the red cat.
fn where_it_drew(place: Place, windows: &[pc::WindowInfo], drew: Option<isize>) -> Place {
    windows.iter().find(|w| Some(w.hwnd) == drew && is_paint(w)).map_or(place, |w| Place::Paint(Some(target(w))))
}

/// Reads the shapes out of the tool's input while the AI is still writing it.
#[derive(Default)]
struct Reader {
    /// Where the list begins, and how far it is read.
    list: Option<usize>,
    at: usize,
}

impl Reader {
    /// What stands before the shapes, once they begin.
    fn head(&mut self, raw: &str) -> Option<Value> {
        let key = raw.find("\"shapes\"")?;
        let after = &raw[key + 8..];
        let open = after.find('[').filter(|at| after[..*at].trim() == ":")?;
        self.list = Some(key + 8 + open + 1);
        self.at = key + 8 + open + 1;
        serde_json::from_str(&format!("{}}}", raw[..key].trim_end().trim_end_matches(','))).ok()
    }

    /// The shapes that are complete now and weren't before.
    fn next(&mut self, raw: &str) -> Vec<Value> {
        let mut out = Vec::new();
        if self.list.is_none() {
            return out;
        }
        let (mut depth, mut from, mut quoted, mut escaped) = (0, self.at, false, false);
        for (i, byte) in raw.bytes().enumerate().skip(self.at) {
            match byte {
                _ if escaped => escaped = false,
                b'\\' if quoted => escaped = true,
                b'"' => quoted = !quoted,
                _ if quoted => {}
                b'{' => {
                    if depth == 0 {
                        from = i;
                    }
                    depth += 1;
                }
                b'}' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        // One that is broken keeps its place, so the others keep their numbers.
                        out.push(serde_json::from_str(&raw[from..=i]).unwrap_or(Value::Null));
                        self.at = i + 1;
                    }
                }
                // The list is done.
                b']' if depth == 0 => {
                    self.list = None;
                    break;
                }
                _ => {}
            }
        }
        out
    }
}

/// A drawing that began while the AI was still planning it (NOVA Live).
struct Ahead {
    undo: usize,
    clear: bool,
    place: Place,
    /// What was handed over to be drawn so far.
    sent: Arc<Mutex<Vec<Shape>>>,
    /// Nobody wants the rest of it any more.
    dropped: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<(Done, Drew), String>>,
}

/// What `run` did.
struct Drew {
    /// Shapes, as `undo` counts them.
    count: usize,
    /// On a sheet that was empty.
    empty: bool,
    /// In another window than the one that was meant: in that one is a picture of the user's.
    moved: Option<pc::Target>,
}

impl Ahead {
    /// Waits until it is through: what the AI gets, and what was drawn.
    fn wait(&self) -> Result<(Done, Drew), String> {
        self.result.recv().map_err(|_| "Das Zeichnen ist abgebrochen.")?
    }
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);
/// One that was called off and may still have the mouse for a moment.
static ENDING: Mutex<Option<mpsc::Receiver<Result<(Done, Drew), String>>>> = Mutex::new(None);

fn take_ahead() -> Option<Ahead> {
    AHEAD.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Draws along while the AI writes: a picture of thirty shapes takes it many seconds, and nobody
/// wants to watch an empty canvas meanwhile.
#[derive(Default)]
pub struct Sketch {
    reader: Reader,
    /// Where the shapes go, and a list of them.
    shapes: Option<(mpsc::Sender<Shape>, Arc<Mutex<Vec<Shape>>>)>,
    /// Entries of the list so far.
    entries: usize,
    /// Not this time: it isn't Paint, or it can't be told yet.
    waits: bool,
}

impl Sketch {
    /// `raw`: the tool's input so far. What is being drawn, once it starts.
    pub fn feed<R: Runtime>(&mut self, app: &AppHandle<R>, raw: &str) -> Option<String> {
        let mut started = None;
        if self.shapes.is_none() {
            if self.waits || !raw.contains("\"shapes\"") {
                return None;
            }
            let head = self.reader.head(raw);
            if self.reader.list.is_none() {
                return None;
            }
            let Some(job) = head.and_then(|value| head_in_paint(&value).filter(|job| is_certain(&value, job, something_to_take_back()))) else {
                self.waits = true;
                return None;
            };
            started = Some(if job.what.is_empty() { "Zeichnet".to_string() } else { format!("Zeichnet: {}", job.what) });
            self.shapes = Some(begin(app, job));
        }
        for value in self.reader.next(raw) {
            self.entries += 1;
            // One that can't be read is named once the whole call is there.
            if let (Ok(shapes), Some((canvas, sent)), true) = (read_entry(&value, self.entries), &self.shapes, self.entries <= MOST_SHAPES) {
                for shape in shapes {
                    sent.lock().unwrap_or_else(|e| e.into_inner()).push(shape.clone());
                    let _ = canvas.send(shape);
                }
            }
        }
        started
    }
}

fn head_in_paint(value: &Value) -> Option<Job> {
    head(value).ok().filter(|job| matches!(job.place, Place::Paint(_)))
}

/// Whether nothing that may still come after the shapes changes where they go. "clear" or "undo"
/// often stand behind them (many models write the fields by the alphabet), and a cat that was
/// painted over the house of before has to be drawn all over again.
fn is_certain(value: &Value, job: &Job, to_take_back: bool) -> bool {
    matches!(job.place, Place::Paint(None)) || (!value["clear"].is_null() && (job.clear || !value["undo"].is_null() || !to_take_back))
}

fn something_to_take_back() -> bool {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|drawn| !drawn.shapes.is_empty())
}

fn begin<R: Runtime>(app: &AppHandle<R>, job: Job) -> (mpsc::Sender<Shape>, Arc<Mutex<Vec<Shape>>>) {
    let (send, shapes) = mpsc::channel();
    let (tell, result) = mpsc::channel();
    let (sent, dropped) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
    let earlier = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).replace(Ahead { undo: job.undo, clear: job.clear, place: job.place.clone(), sent: sent.clone(), dropped: dropped.clone(), result });
    if let Some(earlier) = earlier {
        earlier.dropped.store(true, Ordering::SeqCst);
    }
    let app = app.clone();
    let errand = input::errand();
    let spawned = std::thread::Builder::new().name("nova-draw".into()).spawn(move || {
        let _ = tell.send(errand.run(|| run(&app, &job, &mut shapes.into_iter().take_while(|_| !dropped.load(Ordering::SeqCst)), false)));
    });
    if spawned.is_err() {
        // Nobody draws ahead then: the whole of it once the call is there.
        take_ahead();
    }
    (send, sent)
}

/// The AI's answer broke off, or the request is over: what was begun ends there, and only that. The
/// user stopped nothing, so what they said meanwhile still gets its turn (`nova_live::work_done`).
pub fn abandon() {
    if let Some(ahead) = take_ahead() {
        // Also where it only waits for the next shape.
        ahead.dropped.store(true, Ordering::SeqCst);
        input::call_off();
        *ENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(ahead.result);
    }
}

/// Waits until a drawing that was called off has let go of the mouse: with a slow Paint its last
/// stroke may still be under way, and the next request would find the mouse taken.
pub fn has_let_go() {
    let ending = ENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(result) = ending {
        let _ = result.recv_timeout(Duration::from_secs(5));
    }
}

/// The call that a drawing was begun for came to nothing after all: it ends after the shape it is
/// at, and the AI is told what there is on the canvas now.
pub fn leave_off() -> Option<String> {
    let ahead = take_ahead()?;
    ahead.dropped.store(true, Ordering::SeqCst);
    match ahead.wait() {
        Ok((_, Drew { count: 0, .. })) => None,
        Ok((_, Drew { count, .. })) => Some(format!("While you were writing this call NOVA already drew the first {count} of its shapes in Paint. They are on the canvas: go on from there, or take them back with undo: {count}.")),
        Err(why) => Some(format!("While you were writing this call NOVA already began to draw it in Paint, and that failed: {why}")),
    }
}

/// How what was drawn ahead fits the whole call, now that it is there.
#[derive(Debug, PartialEq)]
enum Fits {
    /// All of it but the shapes from here on.
    From(usize),
    /// It began with the wrong thing: something that belongs before the shapes came after them, or
    /// the AI began its answer anew.
    Not,
}

/// `empty`: it began on an empty sheet, so there was nothing to empty or to take back.
fn fits(ahead: (usize, bool, &[Shape]), empty: bool, job: &Job) -> Fits {
    let (undo, clear, sent) = ahead;
    let same = |(a, b): (&Shape, &Shape)| Shape { entry: 0, ..a.clone() } == Shape { entry: 0, ..b.clone() };
    let begins = sent.len() <= job.shapes.len() && sent.iter().zip(&job.shapes).all(same);
    if matches!(job.place, Place::Paint(_)) && (empty || (undo, clear) == (job.undo, job.clear)) && begins { Fits::From(sent.len()) } else { Fits::Not }
}

/// Draws `job`, or waits for it where it began already.
pub fn finish<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<Done, String> {
    // The test version's terminal: what was planned, to see later why a picture looks as it does.
    #[cfg(debug_assertions)]
    eprintln!("[NOVA] draw \"{}\" clear {} undo {}: {} shapes, left out {:?}", job.what, job.clear, job.undo, job.shapes.len(), job.left_out);
    let whole = |job: &Job| run(app, job, &mut job.shapes.iter().cloned(), true);
    let (mut done, _) = match take_ahead() {
        None => whole(job)?,
        Some(ahead) => {
            let sent = ahead.sent.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let fits = |empty: bool| fits((ahead.undo, ahead.clear, &sent), empty, job);
            // Paint wasn't open: its sheet will have been empty.
            let expected = fits(ahead.place == Place::Paint(None));
            if expected == Fits::Not {
                ahead.dropped.store(true, Ordering::SeqCst);
            }
            let (done, Drew { count, empty, moved }) = ahead.wait()?;
            // The rest goes where the beginning went.
            let there = matches!(job.place, Place::Paint(_)).then(|| moved.clone()).flatten();
            let job = &there.map_or_else(|| job.clone(), |window| Job { place: Place::Paint(Some(window)), ..job.clone() });
            match if expected == Fits::Not { expected } else { fits(empty) } {
                Fits::From(there) if there == job.shapes.len() && (there > 0 || !job.clear) => (done, Drew { count, empty, moved }),
                Fits::From(there) => run(app, &Job { undo: 0, clear: job.clear && there == 0, ..job.clone() }, &mut job.shapes[there..].iter().cloned(), true)?,
                Fits::Not => {
                    if matches!(job.place, Place::Paint(_)) {
                        // (An empty sheet takes along what was begun.)
                        let undo = if job.clear { 0 } else { count + job.undo.saturating_sub(ahead.undo) };
                        whole(&Job { undo, ..job.clone() })?
                    } else {
                        run(app, &Job { place: ahead.place.clone(), undo: count, clear: false, ..job.clone() }, &mut std::iter::empty(), true)?;
                        whole(job)?
                    }
                }
            }
        }
    };
    if !job.left_out.is_empty() {
        done.text = format!("Not drawn: {}. {}", job.left_out.join("; "), done.text);
    }
    Ok(done)
}

/// "Paint", "mspaint.exe", "Unbenannt – Paint": Paint itself, whether it is open or not. Not
/// "Paint 3D", "paint.net" or a page about painting.
fn means_paint(name: &str) -> bool {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.contains(&"mspaint") || words.last() == Some(&"paint")
}

/// The window that is meant, None: Paint, whichever window of it, open or not.
fn wanted(windows: &[pc::WindowInfo], name: &str) -> Result<Option<pc::Target>, String> {
    if means_paint(name) {
        let title = name.trim().to_lowercase();
        let named = windows.iter().find(|w| is_paint(w) && w.title.to_lowercase() == title);
        return Ok(named.map(target));
    }
    match pc::pick_window(windows, name) {
        Ok(window) => Ok(Some(window)),
        // Its number from before, and the window was closed meanwhile.
        Err(_) if name.trim_start_matches('#').parse::<i64>().is_ok() => Ok(None),
        Err(problem) => Err(format!("{problem} Für Paint window weglassen.")),
    }
}

fn target(window: &pc::WindowInfo) -> pc::Target {
    pc::Target { hwnd: window.hwnd, pid: window.pid, label: format!("{} ({})", window.title, window.process) }
}

fn place(input: &Value) -> Result<Place, String> {
    let windows = pc::windows();
    let named = input["window"].as_str().map(str::trim).filter(|name| !name.is_empty());
    let wanted = named.map(|name| wanted(&windows, name)).transpose()?.flatten();
    let is_open_paint = |w: &pc::Target| windows.iter().any(|info| info.hwnd == w.hwnd && is_paint(info));
    // Four zeros are how some models leave it out.
    let area = Some(numbers(&input["area"])).filter(|area| area.len() >= 4 && area[2] > 0.0 && area[3] > 0.0);
    let in_paint = match (&wanted, named) {
        (Some(window), _) => is_open_paint(window),
        (None, Some(_)) => true,
        // Only an area, seen in the picture of Paint itself.
        (None, None) => area.is_none() || windows.iter().any(|w| w.foreground && is_paint(w)),
    };
    if in_paint {
        return Ok(Place::Paint(wanted.or_else(paint_window)));
    }
    let Some(area) = area else {
        return Err(format!("In {} findet NOVA die Zeichenfläche nicht selbst: Es braucht area, [x, y, width, height] der freien Fläche im letzten Screenshot. Stift und Farbe vorher mit mouse wählen.", wanted.map_or_else(String::new, |other| other.label)));
    };
    let geometry = crate::capture::last_geometry().ok_or("Für area erst ein Screenshot mit look_at_screen: Es zählt dessen Pixel.")?;
    let corner = |x: f64, y: f64| geometry.to_screen(x, y).ok_or("area liegt außerhalb des letzten Screenshots");
    let ((left, top), (right, bottom)) = (corner(area[0], area[1])?, corner(area[0] + area[2], area[1] + area[3])?);
    if right - left < 60 || bottom - top < 40 {
        return Err("area ist zu klein zum Zeichnen".into());
    }
    // SECURITY: the same rules as for a drag with the mouse, wherever it may go.
    let mut label = String::new();
    for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom), ((left + right) / 2, (top + bottom) / 2)] {
        label = may_click_at(x, y, MouseAction::Drag, &windows)?;
    }
    let window = windows.iter().find(|w| format!("{} ({})", w.title, w.process) == label).ok_or("In area liegt kein Fenster")?;
    if is_paint(window) {
        return Ok(Place::Paint(Some(target(window))));
    }
    Ok(Place::Area(target(window), (left, top, right, bottom)))
}

/// Whether a new picture has to go to another sheet: on this one is something that isn't NOVA's.
/// "Mal eine Katze" with a photo open in Paint, and the photo was gone. An empty sheet that is asked
/// for as such (no shape follows) is another matter.
fn is_the_users(job: &Job, seen: &Picture, drawn: Option<&Drawn>) -> bool {
    job.clear && matches!(job.place, Place::Paint(_)) && seen.blank().is_none() && !drawn.is_some_and(|drawn| drawn.own && drawn.is_still(&seen.small()))
}

/// The sheet once it is empty or NOVA's, or once it stays as it is: a Paint that has only just come up
/// isn't all there yet, and looks like somebody's picture.
fn all_there(hands: &mut dyn Hands, job: &Job, last: Option<&Drawn>) -> Result<Picture, String> {
    hands.aside()?;
    watch::until(hands, &|now| !is_the_users(job, now, last))
}

/// Draws it, shape by shape as they come, and shows how it turned out. `all`: the AI has written the
/// whole call, so where no shape comes none was meant.
fn run<R: Runtime>(app: &AppHandle<R>, job: &Job, shapes: &mut dyn Iterator<Item = Shape>, all: bool) -> Result<(Done, Drew), String> {
    let _one_at_a_time = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    // Called off before it began: the mouse stays the user's.
    input::check()?;
    super::take_over(app);
    // Where Paint was just started from NOVA's dock, the pointer still rests on it, and the dock's
    // window takes the mouse right over the lower half of the canvas.
    let dock = crate::dock::step_aside();
    dock.wait();
    let since = Instant::now();
    // The canvas is compared stroke by stroke, and the island says what NOVA draws right over Paint's
    // colours: they were read off the island then, and strokes that were there counted as lost.
    let _left_out = crate::capture::leave_out_all_of_nova();
    crate::shell::with_com(false, || {
        let mut hands: Box<dyn Hands> = match &job.place {
            Place::Paint(Some(target)) if !is_coming() => Box::new(paint::Paint::open(target.clone())?),
            Place::Paint(_) => Box::new(paint::Paint::open(paint::start(app)?)?),
            Place::Area(target, area) => Box::new(paint::Pen::new(target.clone(), *area)?),
        };
        let (window, canvas) = hands.canvas();
        *WHERE.lock().unwrap_or_else(|e| e.into_inner()) = canvas;
        let mut sheet = Sheet::on(canvas);
        let mut seen = hands.look()?;
        let mut empty = seen.blank().is_some();
        let mut said = Vec::new();
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|drawn| drawn.window == window);
        if job.undo > 0 {
            match input::at_it(|| take_back(&mut *hands, &mut last, job.undo, &mut seen)) {
                Ok(how) => said.push(how),
                Err(why) => {
                    // Stopped halfway: the rest can still be taken back.
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = last;
                    return Err(why);
                }
            }
        }
        if is_the_users(job, &seen, last.as_ref()) {
            seen = all_there(&mut *hands, job, last.as_ref())?;
            empty = seen.blank().is_some();
        }
        let mut drawn = Drawn::on(last, window, &seen);
        let mut shapes = shapes.peekable();
        let mut moved = None;
        if is_the_users(job, &seen, Some(&drawn)) && (shapes.peek().is_some() || !all) {
            // Put back: taking back what NOVA drew here before still works that way.
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(drawn);
            if shapes.peek().is_none() {
                return Ok((Done { text: "Nothing was drawn.".into(), image: None }, Drew { count: 0, empty, moved }));
            }
            faultlog::note("Paint", || "In Paint ist ein Bild, das nicht von NOVA ist: weiter in einem neuen Fenster".to_string());
            let new = paint::another(app)?;
            hands = Box::new(paint::Paint::open(new.clone())?);
            let (window, canvas) = hands.canvas();
            *WHERE.lock().unwrap_or_else(|e| e.into_inner()) = canvas;
            (sheet, seen, moved) = (Sheet::on(canvas), all_there(&mut *hands, job, None)?, Some(new));
            (empty, drawn) = (seen.blank().is_some(), Drawn::on(None, window, &seen));
            said.push("There is a picture in Paint that isn't NOVA's, or was changed since. It was left as it is, and this one is in a new Paint window: tell the user that in a few words.".into());
            // SECURITY: never on something of the user's, also where Paint showed that once more.
            if is_the_users(job, &seen, Some(&drawn)) {
                return Err(paint::TAKEN.into());
            }
        }
        if job.clear {
            let before = seen.small();
            let steps = match input::at_it(|| emptied(&mut *hands, &mut seen)) {
                Ok(steps) => steps,
                Err(why) => {
                    drawn.after = hands.glance().map_or_else(|_| before.clone(), |now| now.small());
                    if !drawn.after.same_as(&before) {
                        drawn.shapes.push((before, 1));
                    }
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(drawn);
                    return Err(why);
                }
            };
            if steps > 0 {
                said.push(if seen.blank().is_some() { "The sheet was cleared; for undo that counts as one more shape.".into() } else { "The sheet couldn't be cleared.".to_string() });
                drawn.shapes.push((before, steps));
            }
            drawn.own |= seen.blank().is_some();
        }
        faultlog::note("Paint", || {
            let sheet = if empty { "leer" } else if drawn.own { "von NOVA" } else { "nicht nur von NOVA" };
            format!("Bereit nach {} ms, das Blatt war {sheet}; zurück {}, leeren {}. {}", since.elapsed().as_millis(), job.undo, job.clear, said.join(" "))
        });
        let How { done, entry, problems, mut stopped, begun } = one_by_one(&mut *hands, &sheet, &mut shapes, &mut seen, &mut drawn);
        if stopped.is_none() {
            match hands.aside().and_then(|()| watch::still(&mut *hands)) {
                Ok(now) => seen = now,
                Err(why) => stopped = Some(why),
            }
        }
        drawn.leave(&mut *hands, stopped.is_some(), &mut seen);
        if drawn.shapes.len() > MOST_SHAPES {
            let too_many = drawn.shapes.len() - MOST_SHAPES;
            drawn.shapes.drain(..too_many);
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(drawn);
        if let Some(why) = stopped {
            faultlog::note("Paint", || format!("Nach {done} Formen und {} ms aufgehört: {why}", since.elapsed().as_millis()));
            // The user took the mouse back, or the window is gone: nobody goes on after that. For
            // anything else the AI may, but not from the beginning, over what is there.
            return Err(match done {
                0 => why,
                _ if input::stopped() => format!("Nach {done} Formen angehalten: {why}"),
                _ => {
                    let piece = if begun { " Ein Stück der nächsten ist auch schon da und zählt bei undo als eine Form." } else { "" };
                    format!("Nach {done} Formen angehalten: {} Alles bis Form {entry} ist schon gezeichnet, es fehlt nur der Rest ab Form {}.{piece}", ended(&why), entry + 1)
                }
            });
        }
        if done > 0 {
            said.push(format!("{done} {} drawn{}.", if done == 1 { "shape" } else { "shapes" }, if problems.is_empty() { ", every stroke checked on the canvas".to_string() } else { format!("; not right: {}", problems.join("; ")) }));
        }
        said.extend(hands.lacks().filter(|_| done > 0).map(str::to_string));
        if done > 0 && matches!(job.place, Place::Area(..)) {
            said.push("The pen in hand here keeps its colour and width, so only surfaces of its own colour were filled; of all others there is the outline. That is as intended: don't draw them again because of it.".into());
        }
        faultlog::note("Paint", || format!("{done} Formen in {} ms: {}", since.elapsed().as_millis(), said.join(" ")));
        #[cfg(debug_assertions)]
        eprintln!("[NOVA] drew {done} shapes in {:?}: {}", since.elapsed(), said.join(" "));
        let (x, y, width, height) = sheet.area();
        let image = crate::capture::capture_as(x, y, width, height, SHEET.0 as u32, SHEET.1 as u32, &job.what).ok();
        said.push(match (&image, done + job.undo + usize::from(job.clear)) {
            (None, _) => "NOVA couldn't take a picture of the sheet this time.",
            (_, 0) => "Nothing was drawn. The picture shows the sheet as it is now, in the coordinates of the shapes (1000 × 600): plan what to add or change with it, then call draw with the shapes.",
            _ => "The picture shows the sheet as it is now, in the coordinates of the shapes. Compare it with what was asked: is everything there, in the right place, the right way up, and does it look like it? If not, call draw once more with undo (how many of the last shapes to take back) and better shapes. If it is right, say so in a few words.",
        }.into());
        Ok((Done { text: said.join(" "), image: image.map(|shot| (shot.mime.to_string(), shot.data)) }, Drew { count: done, empty, moved }))
    })
}

/// With a full stop at its end, so another sentence can follow.
fn ended(sentence: &str) -> String {
    let sentence = sentence.trim();
    if sentence.ends_with(['.', '!', '?']) { sentence.to_string() } else { format!("{sentence}.") }
}

/// How the shapes went.
#[derive(Debug, Default)]
struct How {
    done: usize,
    /// The last one in the AI's own counting.
    entry: usize,
    /// What isn't right about them.
    problems: Vec<String>,
    /// Why it ended early.
    stopped: Option<String>,
    /// There is a piece of the one it ended at.
    begun: bool,
}

/// Draws the shapes as they come.
fn one_by_one(hands: &mut dyn Hands, sheet: &Sheet, shapes: &mut dyn Iterator<Item = Shape>, seen: &mut Picture, drawn: &mut Drawn) -> How {
    let mut how = How::default();
    let mut lost = false;
    for shape in shapes {
        let before = seen.small();
        let since = Instant::now();
        let mut counted = Counted { hands: &mut *hands, steps: 0 };
        let result = input::at_it(|| put(&mut counted, sheet, &shape, seen));
        // Everything NOVA did, also what this PC hadn't shown yet when it was looked at: one step
        // too many is noticed while taking back, many that are missing stay there.
        let steps = counted.steps;
        faultlog::note("Paint", || {
            let how = match &result {
                Ok((_, None)) => "da".to_string(),
                Ok((_, Some(problem))) => format!("da, aber: {problem}"),
                Err(why) => format!("FEHLER: {why}"),
            };
            format!("Form {} (Linie {:?}, Füllung {:?}, Breite {:.0}) nach {} ms, {steps} Schritte: {how}", shape.entry, shape.line, shape.fill, shape.width, since.elapsed().as_millis())
        });
        // Writing on a form: for the AI, and for its undo, one shape.
        let same = how.entry == shape.entry;
        let gone = result.as_ref().is_err_and(|why| why.starts_with(LOST));
        let ends = match result {
            Ok((_, problem)) => {
                lost = false;
                how.problems.extend(problem.map(|what| format!("shape {}: {what}", shape.entry)));
                None
            }
            // One shape that didn't work out is no reason to leave a cat without a tail. If the
            // next one doesn't either, or not even the first one did, nothing will.
            Err(_) if gone && how.done > 0 && !lost => {
                lost = true;
                how.problems.push(format!("shape {}: {} isn't there", shape.entry, if same { "its writing" } else { "it" }));
                None
            }
            Err(why) => Some(why),
        };
        // What is there of one that broke off can be taken back as well.
        match drawn.shapes.last_mut().filter(|_| same) {
            Some((_, both)) => *both += steps,
            None if ends.is_none() || steps > 0 => drawn.shapes.push((before, steps)),
            None => {}
        }
        if ends.is_some() {
            (how.stopped, how.begun) = (ends, !same && steps > 0);
            return how;
        }
        how.done += usize::from(!same);
        how.entry = shape.entry;
    }
    how
}

/// Counts the steps of a shape that breaks off in the middle.
struct Counted<'a> {
    hands: &'a mut dyn Hands,
    steps: u32,
}

impl Hands for Counted<'_> {
    fn mix(&self, colour: Rgb) -> Option<Rgb> {
        self.hands.mix(colour)
    }

    fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, calm: bool) -> Result<(), String> {
        // Also one that was stopped halfway.
        self.steps += 1;
        self.hands.stroke(path, colour, width, calm)
    }

    fn grain(&self) -> f64 {
        self.hands.grain()
    }

    fn pours(&self) -> bool {
        self.hands.pours()
    }

    fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String> {
        self.steps += 1;
        self.hands.pour(at, colour)
    }

    fn undo(&mut self, steps: u32) -> Result<(), String> {
        self.steps = self.steps.saturating_sub(steps);
        self.hands.undo(steps)
    }

    fn redo(&mut self) -> Result<(), String> {
        self.hands.redo()
    }

    fn again(&mut self) -> Result<(), String> {
        self.hands.again()
    }

    fn too_soon(&mut self) {
        self.hands.too_soon();
    }

    fn comes_out(&mut self, colour: Rgb, like: Rgb) {
        self.hands.comes_out(colour, like);
    }

    fn aside(&mut self) -> Result<(), String> {
        self.hands.aside()
    }

    fn look(&mut self) -> Result<Picture, String> {
        self.hands.look()
    }

    fn glance(&mut self) -> Result<Picture, String> {
        self.hands.glance()
    }

    fn clear(&mut self) -> Result<u32, String> {
        self.hands.clear()
    }

    fn canvas(&self) -> (isize, (i32, i32, i32, i32)) {
        self.hands.canvas()
    }

    fn whole(&self) -> bool {
        self.hands.whole()
    }

    fn lacks(&self) -> Option<&'static str> {
        self.hands.lacks()
    }
}

/// Makes the sheet white, whatever is on it. How many steps that took; 0: it was white already.
fn emptied(hands: &mut dyn Hands, seen: &mut Picture) -> Result<u32, String> {
    const WHITE: Rgb = [255; 3];
    let white = |picture: &Picture| picture.blank().is_some_and(|colour| apart(colour, WHITE) < 12.0);
    let mut steps = 0;
    // An app that isn't quite in front yet misses the keys: once more then.
    for _ in 0..2 {
        if white(seen) {
            return Ok(steps);
        }
        if seen.blank().is_none() || steps == 0 {
            steps += hands.clear()?;
            hands.aside()?;
            // Paint takes a moment to let go of the selection's frame.
            *seen = watch::watch(hands, seen, watch::CHANGE, &|picture| picture.blank().is_some())?;
        }
    }
    // It is empty, but in the second colour that is chosen in Paint.
    if seen.blank().is_some() && !white(seen) && hands.pours() {
        let (_, (left, top, right, bottom)) = hands.canvas();
        hands.pour(((left + right) / 2, (top + bottom) / 2), WHITE)?;
        steps += 1;
        hands.aside()?;
        *seen = watch::watch(hands, seen, watch::CHANGE, &white)?;
    }
    Ok(steps)
}

/// Takes back the last `count` shapes, but nothing the user did since.
fn take_back(hands: &mut dyn Hands, last: &mut Option<Drawn>, count: usize, seen: &mut Picture) -> Result<String, String> {
    let Some(drawn) = last.as_mut().filter(|drawn| !drawn.shapes.is_empty()) else {
        return Ok("There is nothing of NOVA's to take back here.".into());
    };
    hands.aside()?;
    *seen = watch::watch(hands, seen, watch::CHANGE, &|picture| drawn.is_still(&picture.small()))?;
    let now = seen.small();
    if (now.width, now.height) != (drawn.after.width, drawn.after.height) {
        *last = None;
        return Ok("Nothing was taken back: the canvas has another size on the screen now, so NOVA can't tell what is its own.".into());
    }
    if !drawn.is_still(&now) {
        *last = None;
        return Ok("Nothing was taken back: the canvas was changed since, and undo would take back the user's own work.".into());
    }
    let from = drawn.shapes.len().saturating_sub(count);
    let gone = drawn.shapes.split_off(from);
    let steps: u32 = gone.iter().map(|(_, steps)| steps).sum();
    let goal = &gone[0].0;
    let mut undone = 0;
    if let Err(why) = back_to(hands, goal, steps, &mut undone, seen) {
        // Stopped halfway: what is left of these shapes counts as one.
        if let Ok(now) = hands.glance() {
            *seen = now;
        }
        drawn.after = seen.small();
        drawn.shapes.push((goal.clone(), steps.saturating_sub(undone).max(1)));
        return Err(why);
    }
    drawn.after = seen.small();
    let back = seen.small().same_as(goal);
    if let Some((_, before)) = drawn.shapes.last_mut() {
        *before += steps.saturating_sub(undone);
    }
    Ok(if back { format!("The last {} taken back, the sheet is as it was before.", if gone.len() == 1 { "shape was".to_string() } else { format!("{} shapes were", gone.len()) }) } else { "Undo didn't bring the sheet back to how it was; look at the picture.".into() })
}

/// Undoes `steps` steps until the canvas looks like `goal`. `undone` counts them.
fn back_to(hands: &mut dyn Hands, goal: &Picture, steps: u32, undone: &mut u32, seen: &mut Picture) -> Result<(), String> {
    // How long this PC takes to show that something was taken back. Where a step changed nothing
    // that can be seen (white on white) nothing comes, and that needn't cost a second each time.
    let mut shows: Option<Duration> = None;
    // Before all steps are done "nearly the same" may still have an eye too many.
    while !seen.small().exactly(goal) && !(*undone >= steps && seen.small().same_as(goal)) && *undone < steps + 5 {
        // The last ones singly: a stroke that got lost was counted but isn't there to undo, and
        // apps count otherwise now and then.
        let many = shows.map_or(1, |_| steps.saturating_sub(3 + steps / 4 + *undone).max(1));
        let patience = shows.map_or(watch::CHANGE, |shows| watch::Patience { silent: shows, still: shows, ..watch::CHANGE });
        let before = seen.clone();
        hands.undo(many)?;
        let since = std::time::Instant::now();
        *seen = watch::watch(hands, &before, patience, &|picture| many == 1 && picture.differing(&before) > 0)?;
        *undone += many;
        if many > 1 {
            continue;
        }
        if seen.differing(&before) > 0 {
            shows = shows.max(Some((since.elapsed() * 2 + Duration::from_millis(80)).min(watch::CHANGE.silent * 2)));
        }
        let further = seen.small().differing(goal) > before.small().differing(goal);
        if further && (*undone > steps || before.small().same_as(goal)) {
            // That was a shape before these, or the user's own work.
            let gone = seen.clone();
            hands.redo()?;
            *seen = watch::watch(hands, &gone, watch::CHANGE, &|picture| picture.small().same_as(&before.small()))?;
            *undone -= 1;
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const AT: (i32, i32) = (100, 50);
    /// Milliseconds in strokes and in looking, for the test in the real Paint.
    pub(super) static HAND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub(super) static EYES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// A canvas that behaves like Paint's, and can lose strokes like it.
    struct Fake {
        now: Picture,
        before: Vec<Picture>,
        /// These strokes (counted from 0) don't arrive.
        lost: Vec<usize>,
        /// These arrive with a hole in the middle.
        holed: Vec<usize>,
        strokes: usize,
        pours: usize,
        bucket: bool,
        blind: bool,
        /// Its pen has soft edges, as Paint's brushes have.
        soft: bool,
        /// How thick its pen is, whatever it is told.
        fixed: Option<f64>,
        /// Taken back, and can be brought back.
        after: Vec<Picture>,
        /// What is drawn shows only so many looks later.
        late: usize,
        shown: std::collections::VecDeque<Picture>,
        /// The pen shows a dot where the pointer is.
        dot: bool,
        pointer: Option<Spot>,
        /// The bucket is still in hand for these strokes.
        poured: Vec<usize>,
        /// This colour comes out as that one, and NOVA learns it.
        off: Option<(Rgb, Rgb)>,
        taught: Vec<(Rgb, Rgb)>,
        /// This stroke goes straight from a little before its third point to a little after it.
        cut: Option<usize>,
        /// So many steps can be taken back until the user takes the mouse.
        held: Option<usize>,
        /// The mouse is the user's from this stroke on.
        stopped: Option<usize>,
        /// Half of that one is there, and the pointer a bit further already.
        half: bool,
        /// How far the dot reaches.
        reach: i32,
        /// How often a stroke came before its tool or colour was in hand.
        soon: usize,
        /// The canvas goes on beyond what can be drawn on.
        cropped: bool,
        /// How far the pen went, in pixels.
        way: f64,
    }

    impl Fake {
        fn new(width: i32, height: i32) -> Fake {
            let now = Picture { left: AT.0, top: AT.1, width, height, rgba: vec![255; (width * height * 4) as usize] };
            Fake { now, before: Vec::new(), lost: Vec::new(), holed: Vec::new(), strokes: 0, pours: 0, bucket: true, blind: false, soft: false, fixed: None, after: Vec::new(), late: 0, shown: Default::default(), dot: false, pointer: None, poured: Vec::new(), off: None, taught: Vec::new(), cut: None, held: None, stopped: None, half: false, reach: 4, soon: 0, cropped: false, way: 0.0 }
        }

        fn set(&mut self, x: i32, y: i32, colour: Rgb) {
            if x >= 0 && y >= 0 && x < self.now.width && y < self.now.height {
                let i = ((y * self.now.width + x) * 4) as usize;
                self.now.rgba[i..i + 3].copy_from_slice(&colour);
            }
        }

        fn colour(&self, x: f64, y: f64) -> Rgb {
            let sheet = Sheet::on(self.canvas().1);
            self.now.at(((sheet.left + x * sheet.scale).round() as i32, (sheet.top + y * sheet.scale).round() as i32)).unwrap()
        }

        /// For one shape on a canvas `scale` times as big as the sheet, but of that canvas only what
        /// lies around the shape: the rest stays white, and comparing it takes minutes.
        fn around(shape: &Value, scale: f64) -> (Fake, Sheet) {
            const ROOM: i32 = 40;
            let mut sheet = Sheet::on((AT.0, AT.1, AT.0 + (SHEET.0 * scale) as i32, AT.1 + (SHEET.1 * scale) as i32));
            let ring = sheet.path(&read_shape(shape).unwrap().paths[0]);
            let ends = |of: fn(&Spot) -> i32| (ring.iter().map(of).min().unwrap() - ROOM, ring.iter().map(of).max().unwrap() + ROOM);
            let ((left, right), (top, bottom)) = (ends(|p| p.0), ends(|p| p.1));
            assert!(left > AT.0 && top > AT.1 && right < sheet.canvas.2 && bottom < sheet.canvas.3, "at the edge it is another matter");
            let fake = Fake::new(right - left, bottom - top);
            (sheet.left, sheet.top, sheet.canvas) = (sheet.left - f64::from(left - AT.0), sheet.top - f64::from(top - AT.1), fake.canvas().1);
            (fake, sheet)
        }

        fn draw(&mut self, shapes: Value) -> Vec<(u32, Option<String>)> {
            self.draw_on(&Sheet::on(self.canvas().1), shapes)
        }

        fn draw_on(&mut self, sheet: &Sheet, shapes: Value) -> Vec<(u32, Option<String>)> {
            let mut seen = self.look().unwrap();
            shapes.as_array().unwrap().iter().map(|shape| put(self, sheet, &read_shape(shape).unwrap(), &mut seen).unwrap()).collect()
        }
    }

    impl Fake {
        /// What the pen would draw lies under the pointer.
        fn with_dot(&mut self, mut picture: Picture) -> Picture {
            if let Some((x, y)) = self.pointer.filter(|_| self.dot) {
                std::mem::swap(&mut self.now, &mut picture);
                let reach = -self.reach..=self.reach;
                reach.clone().for_each(|dy| reach.clone().for_each(|dx| self.set(x - AT.0 + dx, y - AT.1 + dy, [120, 120, 120])));
                std::mem::swap(&mut self.now, &mut picture);
            }
            picture
        }
    }

    impl Hands for Fake {
        fn mix(&self, colour: Rgb) -> Option<Rgb> {
            let known = |colour: Rgb| self.taught.iter().find(|(of, _)| *of == colour).map_or(colour, |(_, comes)| *comes);
            (!self.blind).then(|| known(COLOURS.iter().map(|(_, c)| *c).min_by(|a, b| apart(*a, colour).total_cmp(&apart(*b, colour))).unwrap()))
        }

        fn too_soon(&mut self) {
            self.soon += 1;
        }

        fn comes_out(&mut self, colour: Rgb, like: Rgb) {
            self.taught.push((colour, like));
        }

        fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, _: bool) -> Result<(), String> {
            let number = self.strokes;
            self.strokes += 1;
            if self.stopped.is_some_and(|from| number >= from) {
                self.pointer = path.first().copied();
                if std::mem::take(&mut self.half) {
                    let ((x, y), to, stopped) = (path[0], path[path.len() - 1], self.stopped.take());
                    let middle = ((x + to.0) / 2, (y + to.1) / 2);
                    self.stroke(&[(x, y), middle], colour, width, false)?;
                    (self.stopped, self.reach, self.pointer) = (stopped, (width / 2.0) as i32, Some((middle.0 + 9, middle.1 + 5)));
                }
                return Err("Du hast die Maus übernommen.".into());
            }
            self.pointer = path.last().copied();
            self.way += path.windows(2).map(|p| f64::from(p[1].0 - p[0].0).hypot(f64::from(p[1].1 - p[0].1))).sum::<f64>();
            let mut path = path.to_vec();
            if self.cut == Some(number) {
                let short = |from: Spot, to: Spot| (to.0 + (from.0 - to.0) / 12, to.1 + (from.1 - to.1) / 12);
                path.splice(2..3, [short(path[1], path[2]), short(path[3], path[2])]);
            }
            let path = &path[..];
            assert!(width >= 1.0, "a pen {width} pixels wide");
            let width = self.fixed.unwrap_or(width);
            if self.lost.contains(&number) {
                return Ok(());
            }
            if self.poured.contains(&number) {
                return self.pour(path[0], colour);
            }
            self.before.push(self.now.clone());
            let colour = if self.blind { [0, 0, 0] } else { self.mix(colour).unwrap() };
            let colour = self.off.filter(|(of, _)| *of == colour).map_or(colour, |(_, comes)| comes);
            if self.soft {
                let reach = width.ceil() as i32 + 1;
                let (xs, ys) = (path.iter().map(|p| p.0 - AT.0), path.iter().map(|p| p.1 - AT.1));
                let (left, right) = (xs.clone().min().unwrap_or(0) - reach, xs.max().unwrap_or(0) + reach);
                let (top, bottom) = (ys.clone().min().unwrap_or(0) - reach, ys.max().unwrap_or(0) + reach);
                for (x, y) in (top.max(0)..=bottom.min(self.now.height - 1)).flat_map(|y| (left..=right).map(move |x| (x, y))).collect::<Vec<_>>() {
                    let far = path.windows(2).map(|p| pixels::aside((x + AT.0, y + AT.1), p[0], p[1])).fold(f64::MAX, f64::min);
                    let share = (width / 2.0 + 0.5 - far).clamp(0.0, 1.0).min(width);
                    if let Some(was) = self.now.at((x + AT.0, y + AT.1)).filter(|_| share > 0.0) {
                        self.set(x, y, [0, 1, 2].map(|i| (f64::from(was[i]) * (1.0 - share) + f64::from(colour[i]) * share).round() as u8));
                    }
                }
                return Ok(());
            }
            let (r, spots) = ((width / 2.0).max(0.6), pixels::along(path, 1.0));
            let hole = if self.holed.contains(&number) { spots.len() / 3..spots.len() * 2 / 3 } else { 0..0 };
            for (_, (x, y)) in spots.iter().copied().enumerate().filter(|(i, _)| !hole.contains(i)) {
                let reach = r.ceil() as i32;
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        if f64::from(dx * dx + dy * dy) <= r * r {
                            self.set(x - AT.0 + dx, y - AT.1 + dy, colour);
                        }
                    }
                }
            }
            Ok(())
        }

        fn pours(&self) -> bool {
            self.bucket
        }

        fn grain(&self) -> f64 {
            1.0
        }

        fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String> {
            self.pours += 1;
            self.before.push(self.now.clone());
            let (from, colour) = (self.now.at(at).unwrap(), self.mix(colour).unwrap());
            if from == colour {
                return Ok(());
            }
            let (width, pixels) = (self.now.width as usize, &mut self.now.rgba);
            let mut open = vec![(at.1 - AT.1) as usize * width + (at.0 - AT.0) as usize];
            while let Some(i) = open.pop() {
                if pixels[i * 4..i * 4 + 3] == from {
                    pixels[i * 4..i * 4 + 3].copy_from_slice(&colour);
                    let beside = [(i % width + 1 < width, 1), (i % width > 0, -1), (true, width as isize), (i >= width, -(width as isize))];
                    let next = beside.into_iter().filter(|(there, _)| *there).map(|(_, by)| i.wrapping_add_signed(by));
                    open.extend(next.filter(|n| pixels.get(n * 4..n * 4 + 3).is_some_and(|c| *c == from)));
                }
            }
            Ok(())
        }

        fn undo(&mut self, steps: u32) -> Result<(), String> {
            for _ in 0..steps {
                if let Some(left) = &mut self.held {
                    *left = left.checked_sub(1).ok_or("Du hast die Maus übernommen.")?;
                }
                if let Some(before) = self.before.pop() {
                    self.after.push(std::mem::replace(&mut self.now, before));
                }
            }
            Ok(())
        }

        fn redo(&mut self) -> Result<(), String> {
            if let Some(after) = self.after.pop() {
                self.before.push(std::mem::replace(&mut self.now, after));
            }
            Ok(())
        }

        fn aside(&mut self) -> Result<(), String> {
            self.pointer = None;
            Ok(())
        }

        fn again(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn look(&mut self) -> Result<Picture, String> {
            self.shown.push_back(self.now.clone());
            while self.shown.len() > self.late + 1 {
                self.shown.pop_front();
            }
            let picture = self.shown[0].clone();
            Ok(self.with_dot(picture))
        }

        fn glance(&mut self) -> Result<Picture, String> {
            Ok(self.with_dot(self.now.clone()))
        }

        fn clear(&mut self) -> Result<u32, String> {
            self.before.push(self.now.clone());
            self.now.rgba.fill(255);
            Ok(1)
        }

        fn canvas(&self) -> (isize, (i32, i32, i32, i32)) {
            (1, (AT.0, AT.1, AT.0 + self.now.width, AT.1 + self.now.height))
        }

        fn whole(&self) -> bool {
            !self.cropped
        }
    }

    fn named(name: &str) -> Rgb {
        colour(name).unwrap()
    }

    fn house() -> Value {
        json!([
            { "rect": [0, 0, 1000, 420], "fill": "light_blue" },
            { "rect": [0, 420, 1000, 180], "fill": "green" },
            { "ellipse": [860, 100, 55, 55], "fill": "yellow" },
            { "rect": [330, 260, 340, 230], "fill": "light_yellow", "color": "black" },
            { "polygon": [[290, 260], [500, 110], [710, 260]], "fill": "dark_red", "color": "black" },
            { "rect": [465, 370, 70, 120], "fill": "brown", "color": "black" },
            { "rect": [370, 310, 65, 60], "fill": "white", "color": "black" },
            { "curve": [[100, 200], [150, 170], [200, 200], [150, 230], [100, 200]], "fill": "white" },
        ])
    }

    fn check_house(fake: &Fake) {
        for (x, y, name) in [(20.0, 20.0, "light_blue"), (980.0, 580.0, "green"), (860.0, 100.0, "yellow"), (500.0, 200.0, "dark_red"), (500.0, 430.0, "brown"), (400.0, 340.0, "white"), (600.0, 420.0, "light_yellow"), (150.0, 200.0, "white"), (300.0, 300.0, "light_blue"), (330.0, 300.0, "black"), (370.0, 340.0, "black")] {
            assert_eq!(fake.colour(x, y), named(name), "at {x},{y}");
        }
    }

    #[test]
    fn a_house_comes_out_as_planned() {
        for (width, height) in [(1152, 648), (1000, 600), (1300, 560), (700, 700)] {
            let mut fake = Fake::new(width, height);
            let drawn = fake.draw(house());
            assert!(drawn.iter().all(|(_, problem)| problem.is_none()), "{width}×{height}: {drawn:?}");
            check_house(&fake);
            // The sky is a whole sky, right up to the canvas' corners.
            assert_eq!(fake.now.at((AT.0 + width - 1, AT.1)), Some(named("light_blue")));
            assert!(fake.pours <= 14, "{width}×{height}: poured {} times", fake.pours);
            // As many steps as the app counted: all of it can be taken back.
            assert_eq!(drawn.iter().map(|(steps, _)| *steps as usize).sum::<usize>(), fake.before.len());
        }
    }

    #[test]
    fn a_soft_brush_leaves_no_seams() {
        // Each with how many steps it may take: a small one is done with a stroke or two.
        for (mut shape, most) in [
            (json!({ "rect": [200, 100, 300, 200] }), 3),
            (json!({ "ellipse": [500, 300, 200, 120] }), 3),
            (json!({ "ellipse": [500, 300, 9, 9] }), 1),
            (json!({ "rect": [200, 100, 45, 45] }), 3),
            (json!({ "polygon": [[200, 100], [320, 100], [320, 160]] }), 4),
            // A ray of the sun, a slanting bar, a road marking.
            (json!({ "polygon": [[200, 100], [290, 145], [197, 106]] }), 3),
            (json!({ "polygon": [[364, 319], [367, 323], [377, 332]] }), 1),
            (json!({ "polygon": [[400, 200], [560, 360], [564, 356], [404, 196]] }), 2),
            (json!({ "rect": [200, 100, 300, 8] }), 2),
            // Narrower at its end: a pen as thick as its middle has no room there.
            (json!({ "curve": [[734, 189], [745, 238], [714, 264], [656, 136], [636, 91], [669, 83], [753, 144], [734, 189]] }), 3),
            // One of many stars in the sky.
            (json!({ "polygon": [[553, 217], [557, 227], [567, 228], [559, 234], [562, 244], [553, 239], [544, 244], [547, 234], [539, 228], [549, 227]] }), 5),
            // A star in one go: its lines part the middle from the tips.
            (json!({ "polygon": [[500, 100], [618, 461], [311, 238], [689, 238], [382, 461]] }), 12),
        ] {
            shape["fill"] = json!("red");
            for scale in [1.0, 1.2] {
                let (mut fake, sheet) = Fake::around(&shape, scale);
                fake.soft = true;
                let drawn = fake.draw_on(&sheet, json!([shape]));
                assert!(drawn[0].1.is_none() && drawn[0].0 <= most && drawn[0].0 as usize == fake.before.len(), "{shape} at {scale}: {drawn:?}");
                let ring = sheet.path(&read_shape(&shape).unwrap().paths[0]);
                let area = Area::within(&ring, 0);
                assert!(Area::within(&ring, 1).bare(&fake.now, named("red")) <= 2, "{shape} at {scale}: {} bare", Area::within(&ring, 1).bare(&fake.now, named("red")));
                // And it is no bigger than it was meant to be.
                let colour = named("red");
                let red = (0..fake.now.width * fake.now.height).map(|i| (AT.0 + i % fake.now.width, AT.1 + i / fake.now.width)).filter(|spot| fake.now.at(*spot).is_some_and(|c| apart(c, colour) < 60.0));
                let far = red.filter(|spot| !area.has(*spot)).map(|spot| ring.windows(2).map(|p| pixels::aside(spot, p[0], p[1])).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
                assert!(far <= 3.0, "{shape} at {scale}: {far} beyond its outline");
            }
        }
    }

    #[test]
    fn where_two_outlines_touch_nothing_shows_between_them() {
        for (size, width) in [(1000, 3.5), (1000, 4.0), (1000, 5.0), (1060, 4.0), (1152, 4.0), (1300, 4.0), (1152, 3.5), (1400, 6.0)] {
            let mut fake = Fake::new(size, size * 6 / 10);
            fake.soft = true;
            fake.draw(json!([
                { "rect": [0, 0, 1000, 420], "fill": "light_blue" },
                { "rect": [330, 260, 340, 230], "fill": "light_yellow", "color": "black", "width": width },
                { "polygon": [[290, 260], [500, 110], [710, 260]], "fill": "dark_red", "color": "black", "width": width },
            ]));
            let sheet = Sheet::on(fake.canvas().1);
            let at = |x: f64, y: f64| sheet.place((x, y));
            let ((left, top), (right, bottom)) = (at(345.0, 240.0), at(655.0, 275.0));
            // Above the wall only the roof and its outline, and nothing of the sky.
            let odd: Vec<Vec<Rgb>> = [left, (left + right) / 2, right].iter().map(|x| (top..bottom).map(|y| fake.now.at((*x, y)).unwrap()).filter(|c| apart(*c, named("light_blue")) < 100.0).collect()).collect();
            assert!(odd.iter().all(Vec::is_empty), "{size} {width}: {odd:?}");
            // "Mach das Dach blau": nothing of the red one looks out below the new outline.
            fake.draw(json!([{ "polygon": [[290, 260], [500, 110], [710, 260]], "fill": "blue", "color": "black", "width": width }]));
            let ((left, top), (right, bottom)) = (at(285.0, 105.0), at(715.0, 265.0));
            let red = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y))).filter(|spot| fake.now.at(*spot).is_some_and(|c| c[0] > 90 && c[1] < 60)).count();
            assert!(red <= 12, "{size} {width}: {red}");
        }
    }

    #[test]
    fn along_the_edge_of_the_canvas_only_the_bucket_goes() {
        let sky = json!([{ "rect": [0, 0, 1000, 420], "fill": "light_blue" }]);
        let ground = json!([{ "rect": [0, 420, 1000, 180], "fill": "green" }]);
        let is = |fake: &Fake, name: &str, (left, top, right, bottom): (i32, i32, i32, i32)| (top..bottom).all(|y| (left..right).all(|x| fake.now.at((AT.0 + x, AT.1 + y)).is_some_and(|c| apart(c, named(name)) < 24.0)));
        let mut fake = Fake::new(1000, 600);
        fake.soft = true;
        fake.draw(sky.clone());
        // To and fro below it, and not three times as far round it.
        assert!(fake.way < 2100.0, "{}", fake.way);
        fake.draw(ground.clone());
        assert!(fake.way < 4200.0, "{}", fake.way);
        assert!(is(&fake, "light_blue", (0, 0, 1000, 416)) && is(&fake, "green", (0, 424, 1000, 600)));
        // A whole sheet needs no pen at all.
        fake.way = 0.0;
        fake.draw(json!([{ "rect": [0, 0, 1000, 600], "fill": "black" }]));
        fake = Fake::new(1000, 600);
        fake.draw(json!([{ "rect": [0, 0, 1000, 600], "fill": "black" }]));
        assert!(fake.way == 0.0 && is(&fake, "black", (0, 0, 1000, 600)), "{}", fake.way);
        // Something else lies at the edge: the bucket alone would leave it there.
        fake = Fake::new(1000, 600);
        fake.stroke(&[(AT.0 + 2, AT.1 + 100), (AT.0 + 2, AT.1 + 300)], named("red"), 6.0, false).unwrap();
        fake.draw(sky.clone());
        assert!(is(&fake, "light_blue", (0, 0, 1000, 416)));
        // The canvas goes on below Paint's sliders: the paint would run on there, and come back.
        fake = Fake::new(1000, 600);
        (fake.cropped, fake.soft) = (true, true);
        fake.draw(sky);
        assert!(fake.way > 5000.0 && is(&fake, "light_blue", (0, 0, 1000, 416)), "{}", fake.way);
    }

    #[test]
    fn what_a_thick_outline_covers_need_not_be_filled() {
        let star = json!({ "polygon": [[724, 518], [727, 527], [737, 525], [731, 533], [737, 540], [727, 539], [724, 548], [721, 539], [711, 540], [717, 533], [711, 525], [721, 527]], "fill": "gray", "color": "green", "width": 14 });
        for scale in [1.0, 1.44] {
            let mut fake = Fake::new((1000.0 * scale) as i32, (600.0 * scale) as i32);
            fake.soft = true;
            let drawn = fake.draw(json!([star]));
            assert!(drawn[0].1.is_none() && drawn[0].0 <= 5, "{drawn:?}");
        }
    }

    #[test]
    fn a_pen_that_stays_thin_leaves_nothing_empty_under_a_thick_outline() {
        for (pen, size) in [(4.0, 1.0), (4.0, 2.0), (5.0, 1.0), (8.0, 2.0)] {
            let mut fake = Fake::new(1000, 600);
            (fake.soft, fake.fixed) = (true, Some(pen));
            let star: Vec<_> = [(724, 518), (727, 527), (737, 525), (731, 533), (737, 540), (727, 539), (724, 548), (721, 539), (711, 540), (717, 533), (711, 525), (721, 527)].iter().map(|(x, y)| json!([500.0 + f64::from(x - 724) * size, 300.0 + f64::from(y - 533) * size])).collect();
            let drawn = fake.draw(json!([{ "polygon": star, "fill": "red", "color": "red", "width": if size > 1.0 { 14 } else { 4 } }]));
            let middle = (-4..=4).flat_map(|x| (-4..=4).map(move |y| (AT.0 + 500 + x, AT.1 + 300 + y)));
            let red = named("red");
            let bare: Vec<_> = middle.filter(|spot| fake.now.at(*spot).is_some_and(|c| apart(c, red) > 60.0)).collect();
            assert!(bare.is_empty() && drawn[0].1.is_none(), "{pen}, {size}: {drawn:?}, {bare:?}");
        }
    }

    #[test]
    fn nothing_shows_on_the_other_side_of_an_outline() {
        // A star, a narrow bar, a needle, an eye.
        let shapes = [
            json!({ "polygon": [[300, 100], [330, 180], [410, 180], [345, 230], [370, 310], [300, 260], [230, 310], [255, 230], [190, 180], [270, 180]] }),
            json!({ "polygon": [[142, 479], [612, 478], [142, 472]] }),
            json!({ "polygon": [[790, 555], [509, 178], [786, 558]] }),
            json!({ "ellipse": [500, 300, 9, 9] }),
        ];
        for (shape, width) in shapes.iter().flat_map(|shape| [1.0f64, 2.0, 3.0, 4.0, 8.0].map(|width| (shape, width))) {
            let (mut fake, sheet) = Fake::around(shape, 1.0);
            fake.soft = true;
            let mut shape = shape.clone();
            (shape["fill"], shape["color"], shape["width"]) = (json!("red"), json!("blue"), json!(width));
            let drawn = fake.draw_on(&sheet, json!([shape]));
            assert!(drawn[0].1.is_none(), "{shape}: {drawn:?}");
            let ring = sheet.path(&read_shape(&shape).unwrap().paths[0]);
            let inside = Inside::of(&ring, fake.canvas().1);
            let (red, white) = (named("red"), named("white"));
            for spot in (0..fake.now.width * fake.now.height).map(|i| (AT.0 + i % fake.now.width, AT.1 + i / fake.now.width)) {
                let (now, far) = (fake.now.at(spot).unwrap(), ring.windows(2).map(|p| pixels::aside(spot, p[0], p[1])).fold(f64::MAX, f64::min));
                if far > width.max(2.0) / 2.0 + 1.0 {
                    if inside.has(spot) {
                        assert!(apart(now, red) < 40.0 || far < width / 2.0 + 1.5, "{shape}: {now:?} at {spot:?}");
                    } else {
                        assert!(apart(now, white) < 40.0, "{shape}: {now:?} at {spot:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn paint_that_shows_late_is_not_poured_again() {
        let mut fake = Fake::new(1152, 648);
        fake.late = 4;
        let drawn = fake.draw(house());
        assert!(drawn.iter().all(|(_, problem)| problem.is_none()), "{drawn:?}");
        check_house(&fake);
        assert_eq!(drawn.iter().map(|(steps, _)| *steps as usize).sum::<usize>(), fake.before.len());
        let mut quick = Fake::new(1152, 648);
        quick.draw(house());
        assert_eq!((fake.pours, fake.strokes), (quick.pours, quick.strokes));
    }

    #[test]
    fn thin_lines_arrive_at_the_first_try() {
        let mut fake = Fake::new(1152, 648);
        fake.soft = true;
        let drawn = fake.draw(json!([{ "line": [[100, 100], [300, 133]], "color": "black", "width": 1 }, { "line": [[0, 400], [1000, 400]], "color": "gray", "width": 0.5 }, { "ellipse": [600, 200, 80, 60], "color": "light_gray", "width": 1 }]));
        assert!(drawn.iter().all(|(steps, problem)| *steps == 1 && problem.is_none()) && fake.before.len() == 3, "{drawn:?}");
    }

    #[test]
    fn a_pen_that_keeps_its_colour_draws_outlines_only() {
        let mut fake = Fake::new(1000, 600);
        (fake.bucket, fake.blind) = (false, true);
        let drawn = fake.draw(house());
        assert!(drawn.iter().all(|(steps, problem)| *steps == 1 && problem.is_none()), "{drawn:?}");
        // Nothing is one black patch, and the outlines are there.
        assert_eq!((fake.colour(20.0, 20.0), fake.colour(400.0, 340.0), fake.colour(330.0, 300.0)), ([255; 3], [255; 3], [0; 3]));
        // What is meant to be black is.
        assert!(fake.draw(json!([{ "ellipse": [150, 350, 60, 40], "fill": "black" }]))[0].1.is_none());
        assert_eq!((fake.colour(150.0, 350.0), fake.colour(180.0, 340.0)), ([0; 3], [0; 3]));
    }

    #[test]
    fn a_stroke_that_got_lost_is_drawn_again() {
        let mut fake = Fake::new(1152, 648);
        (fake.lost, fake.holed) = (vec![0, 5, 11], vec![3, 8, 14]);
        let drawn = fake.draw(house());
        assert!(drawn.iter().all(|(_, problem)| problem.is_none()), "{drawn:?}");
        check_house(&fake);
        let counted = drawn.iter().map(|(steps, _)| *steps as usize).sum::<usize>();
        assert!(counted.abs_diff(fake.before.len()) <= 1, "{counted} for {}", fake.before.len());
    }

    #[test]
    fn what_never_arrives_is_said() {
        let mut fake = Fake::new(1000, 600);
        fake.lost = (0..50).collect();
        let sheet = Sheet::on(fake.canvas().1);
        let mut seen = fake.look().unwrap();
        // Three tries, then it stops instead of dragging the mouse around for a minute.
        for shape in [json!({ "line": [[100, 100], [300, 300]] }), json!({ "rect": [100, 100, 300, 300], "fill": "red" })] {
            fake.strokes = 0;
            let said = put(&mut fake, &sheet, &read_shape(&shape).unwrap(), &mut seen).unwrap_err();
            assert!(said.contains("kein Strich") && fake.strokes == 3, "{said}");
        }
    }

    #[test]
    fn a_corner_that_was_cut_off_is_drawn_again() {
        let roof = [(200, 500), (600, 150), (1000, 500), (200, 500)];
        let mut fake = Fake::new(1152, 648);
        let mut seen = fake.look().unwrap();
        fake.cut = Some(0);
        let (steps, problem) = draw_line(&mut fake, &roof, [0, 0, 0], 5.0, &mut seen).unwrap();
        assert_eq!((steps, problem, fake.strokes, fake.before.len()), (1, None, 2, 1));
        assert_eq!(fake.now.at((1000, 500)), Some([0, 0, 0]));
    }

    /// Everything put into one drawing, as `run` does it.
    fn all(fake: &mut Fake, shapes: Value) -> (Drawn, Picture, (usize, Vec<String>, Option<String>)) {
        // NOVA's hands count as busy meanwhile (`at_it`), which other tests ask about.
        let _one = input::tests::FLAGS.lock().unwrap_or_else(|e| e.into_inner());
        let sheet = Sheet::on(fake.canvas().1);
        let mut seen = fake.look().unwrap();
        let mut drawn = Drawn { window: 1, shapes: Vec::new(), after: seen.small(), before: None, own: true };
        let mut shapes = shapes.as_array().unwrap().iter().enumerate().flat_map(|(i, shape)| read_entry(shape, i + 1).unwrap());
        let how = one_by_one(fake, &sheet, &mut shapes, &mut seen, &mut drawn);
        // Once it was stopped the pointer stays where it is.
        if how.stopped.is_none() {
            fake.aside().unwrap();
            seen = watch::still(fake).unwrap();
        }
        drawn.leave(fake, how.stopped.is_some(), &mut seen);
        assert_eq!(drawn.shapes.len(), how.done + usize::from(how.begun), "what the AI is told is what undo counts");
        (drawn, seen, (how.done, how.problems, how.stopped))
    }

    #[test]
    fn a_stroke_that_shows_late_is_not_drawn_twice() {
        let shapes = json!([{ "line": [[100, 100], [600, 300]], "width": 6 }, { "ellipse": [500, 300, 100, 80], "width": 6 }]);
        let mut fake = Fake::new(500, 300);
        fake.late = 4;
        let drawn = fake.draw(shapes);
        assert_eq!((fake.strokes, fake.before.len()), (2, 2), "{drawn:?}");
        assert!(drawn.iter().all(|(steps, problem)| *steps == 1 && problem.is_none()), "{drawn:?}");
    }

    #[test]
    fn the_pens_dot_is_no_stroke_and_nothing_else_is_taken_back_for_it() {
        let mut fake = Fake::new(1000, 600);
        fake.dot = true;
        fake.lost = vec![1];
        let drawn = fake.draw(json!([{ "line": [[100, 100], [600, 100]], "color": "red", "width": 6 }, { "line": [[100, 300], [600, 300]], "color": "blue", "width": 6 }]));
        assert_eq!((fake.colour(300.0, 100.0), fake.colour(300.0, 300.0)), (named("red"), named("blue")), "{drawn:?}");
        assert_eq!((drawn.iter().map(|(steps, _)| *steps).sum::<u32>(), fake.before.len()), (2, 2));
    }

    #[test]
    fn an_outline_drawn_with_the_bucket_is_taken_back() {
        let mut fake = Fake::new(1000, 600);
        fake.poured = vec![0];
        let drawn = fake.draw(json!([{ "rect": [200, 200, 300, 200], "color": "black", "width": 6 }]));
        assert_eq!((fake.colour(300.0, 300.0), fake.colour(50.0, 50.0), fake.colour(200.0, 300.0)), ([255; 3], [255; 3], named("black")), "{drawn:?}");
        assert!(drawn[0].1.is_none() && drawn[0].0 == 1);
        // If nothing helps there is no line, but no sheet full of its colour either.
        fake.poured = (2..5).collect();
        let mut seen = fake.look().unwrap();
        let sheet = Sheet::on(fake.canvas().1);
        assert!(put(&mut fake, &sheet, &read_shape(&json!({ "line": [[600, 100], [900, 100]], "color": "blue", "width": 6 })).unwrap(), &mut seen).unwrap_err().starts_with(LOST));
        assert_eq!((fake.colour(50.0, 50.0), fake.before.len()), ([255; 3], 1));
        // A thick line that covers a lot is none.
        assert!(fake.draw(json!([{ "line": [[100, 500], [900, 500]], "color": "red", "width": 40 }]))[0].1.is_none());
        assert_eq!(fake.strokes, 6);
    }

    #[test]
    fn a_tool_that_comes_late_is_told_from_a_stroke_that_gets_lost() {
        let mut fake = Fake::new(1000, 600);
        (fake.poured, fake.lost, fake.holed) = (vec![0], vec![2], vec![4]);
        let line = |y: i32| json!({ "line": [[100, y], [600, y]], "color": "red", "width": 6 });
        fake.draw(json!([line(100)]));
        assert_eq!((fake.strokes, fake.soon), (2, 1), "the bucket was still in hand");
        fake.draw(json!([line(200), line(300)]));
        assert_eq!((fake.strokes, fake.soon), (6, 1), "these didn't arrive, or not all of them");
        // On another ground than most of the sheet has, too.
        fake.draw(json!([{ "rect": [100, 450, 500, 100], "fill": "blue" }]));
        fake.lost = vec![fake.strokes];
        fake.draw(json!([line(500)]));
        assert_eq!((fake.soon, fake.colour(300.0, 500.0)), (1, named("red")));
        fake.off = Some((named("green"), [90, 120, 90]));
        fake.draw(json!([{ "line": [[100, 400], [600, 400]], "color": "green", "width": 6 }]));
        assert_eq!(fake.soon, 2, "another colour, but all of it");
    }

    #[test]
    fn a_colour_that_comes_out_otherwise_does_not_end_the_drawing() {
        let mut fake = Fake::new(1000, 600);
        fake.off = Some((named("green"), [90, 120, 90]));
        let line = |y: i32| json!({ "line": [[100, y], [600, y]], "color": "green", "width": 6 });
        let (_, _, (done, problems, stopped)) = all(&mut fake, json!([line(100), line(200), line(300)]));
        assert_eq!((done, stopped, problems.len()), (3, None, 1), "{problems:?}");
        assert!(problems[0].contains("another colour"));
        // The first one three times, the others once.
        assert_eq!((fake.strokes, fake.before.len(), fake.colour(300.0, 300.0)), (5, 3, [90, 120, 90]));
    }

    #[test]
    fn one_lost_shape_does_not_end_the_drawing_but_two_do() {
        let line = |y: i32| json!({ "line": [[100, y], [600, y]], "width": 6 });
        let mut fake = Fake::new(1000, 600);
        fake.lost = vec![1, 2, 3];
        let (drawn, _, (done, problems, stopped)) = all(&mut fake, json!([line(100), line(200), line(300)]));
        assert_eq!((done, stopped, drawn.shapes.len()), (3, None, 3));
        assert!(problems.len() == 1 && problems[0].starts_with("shape 2"), "{problems:?}");
        assert_eq!(fake.colour(300.0, 300.0), named("black"));
        let mut fake = Fake::new(1000, 600);
        fake.lost = (1..50).collect();
        let (_, _, (done, _, stopped)) = all(&mut fake, json!([line(100), line(200), line(300), line(400)]));
        assert!(done == 2 && stopped.is_some_and(|why| why.starts_with(LOST)) && fake.strokes == 7);
        // Not even the first one: nothing will work here.
        let mut fake = Fake::new(1000, 600);
        fake.lost = (0..50).collect();
        assert_eq!(all(&mut fake, json!([line(100), line(200)])).2.0, 0);
        assert_eq!(fake.strokes, 3);
    }

    #[test]
    fn writing_on_a_form_goes_back_with_it() {
        let mut fake = Fake::new(1000, 600);
        let shapes = json!([{ "line": [[100, 500], [900, 500]], "width": 6 }, { "rect": [300, 100, 400, 200], "color": "black", "width": 6, "text": "Kiosk" }, { "line": [[100, 550], [900, 550]], "width": 6 }]);
        let (drawn, mut seen, (done, problems, stopped)) = all(&mut fake, shapes);
        assert_eq!((done, stopped, drawn.shapes.len()), (3, None, 3), "{problems:?}");
        let mut last = Some(drawn);
        let said = take_back(&mut fake, &mut last, 2, &mut seen).unwrap();
        assert!(said.contains("as it was") && fake.before.len() == 1, "{said}");
        assert_eq!((fake.colour(300.0, 200.0), fake.colour(500.0, 500.0)), ([255; 3], named("black")));
    }

    #[test]
    fn what_was_drawn_until_the_user_took_the_mouse_goes_back() {
        let mut fake = Fake::new(1000, 600);
        fake.stopped = Some(2);
        let shapes = json!([{ "line": [[100, 100], [600, 100]], "width": 6 }, { "rect": [300, 200, 300, 200], "fill": "red", "color": "black", "width": 6 }, { "line": [[1, 2], [3, 4]] }]);
        let (drawn, mut seen, (done, _, stopped)) = all(&mut fake, shapes);
        assert!(done >= 1 && stopped.is_some_and(|why| why.contains("Maus")) && fake.before.len() > 1);
        let last = drawn.shapes.len() - 1;
        assert!(last >= 1, "the unfinished one counts");
        fake.stopped = None;
        let said = take_back(&mut fake, &mut Some(drawn), last, &mut seen).unwrap();
        assert!(said.contains("as it was"), "{said}");
        assert_eq!((fake.before.len(), fake.colour(300.0, 100.0), fake.colour(400.0, 300.0)), (1, named("black"), [255; 3]));
    }

    #[test]
    fn what_the_pen_showed_when_nova_was_stopped_is_not_the_users() {
        let cat = Job { what: "Katze".into(), place: Place::Paint(None), undo: 0, clear: true, shapes: Vec::new(), left_out: Vec::new() };
        // Between two strokes, and in the middle of one.
        let stopped = |half: bool| {
            let mut fake = Fake::new(1000, 600);
            (fake.dot, fake.stopped, fake.half) = (true, Some(2), half);
            let (drawn, _, (done, _, why)) = all(&mut fake, json!([{ "line": [[100, 100], [600, 100]], "width": 6 }, { "line": [[100, 200], [600, 200]], "width": 6 }, { "line": [[100, 300], [600, 380]], "width": 40, "color": "gray" }]));
            assert!(done == 2 && why.is_some());
            fake.stopped = None;
            // The next thing NOVA does is move the pointer off the canvas.
            fake.aside().unwrap();
            let seen = fake.look().unwrap();
            (fake, drawn, seen)
        };
        for half in [false, true] {
            // "Stopp", "Mal lieber eine Katze": on the same sheet.
            let (_, drawn, seen) = stopped(half);
            assert!(!is_the_users(&cat, &seen, Some(&drawn)), "half: {half}");
            assert!(!is_the_users(&cat, &seen, Some(&Drawn::on(Some(drawn), 1, &seen))));
            // "Stopp", "Nimm das zurück".
            let (mut fake, drawn, mut seen) = stopped(half);
            let count = drawn.shapes.len();
            let said = take_back(&mut fake, &mut Some(drawn), count, &mut seen).unwrap();
            assert!(said.contains("as it was") && seen.blank().is_some(), "{said}");
        }
        // What the user draws there is theirs, right where the pen was as well.
        let (mut fake, drawn, _) = stopped(false);
        fake.stroke(&[(AT.0 + 96, AT.1 + 296), (AT.0 + 108, AT.1 + 304)], named("blue"), 9.0, false).unwrap();
        fake.aside().unwrap();
        let mut seen = fake.look().unwrap();
        assert!(is_the_users(&cat, &seen, Some(&drawn)));
        assert!(take_back(&mut fake, &mut Some(drawn), 1, &mut seen).unwrap().contains("changed since"));
    }

    #[test]
    fn a_small_eye_goes_back_as_well_and_nothing_more() {
        let mut fake = Fake::new(1152, 648);
        let shapes = json!([{ "ellipse": [500, 300, 200, 150], "width": 6 }, { "line": [[430, 250], [431, 250]], "width": 7 }, { "line": [[570, 250], [571, 250]], "width": 7 }]);
        let (drawn, mut seen, _) = all(&mut fake, shapes);
        let mut last = Some(drawn);
        let said = take_back(&mut fake, &mut last, 1, &mut seen).unwrap();
        assert!(said.contains("as it was"), "{said}");
        assert_eq!((fake.colour(570.0, 250.0), fake.colour(430.0, 250.0)), ([255; 3], named("black")));
        // Counted wrong: one step too many. The shape before stays.
        let drawn = last.as_mut().unwrap();
        drawn.shapes.last_mut().unwrap().1 += 1;
        fake.late = 3;
        take_back(&mut fake, &mut last, 1, &mut seen).unwrap();
        fake.late = 0;
        assert_eq!((fake.colour(430.0, 250.0), fake.colour(300.0, 300.0)), ([255; 3], named("black")));
    }

    #[test]
    fn taking_back_that_was_stopped_goes_on_later() {
        let mut fake = Fake::new(1000, 600);
        let line = |y: i32| json!({ "line": [[100, y], [600, y]], "width": 6 });
        let (drawn, mut seen, _) = all(&mut fake, json!([line(100), line(200), line(300), line(400)]));
        let mut last = Some(drawn);
        fake.held = Some(1);
        assert!(take_back(&mut fake, &mut last, 3, &mut seen).is_err());
        assert_eq!(fake.before.len(), 3);
        fake.held = None;
        let said = take_back(&mut fake, &mut last, 1, &mut seen).unwrap();
        assert!(said.contains("as it was"), "{said}");
        assert_eq!((fake.before.len(), fake.colour(300.0, 100.0)), (1, named("black")));
    }

    #[test]
    fn paint_that_shows_late_is_counted_as_well() {
        let mut fake = Fake::new(576, 324);
        fake.late = 6;
        let (drawn, mut seen, _) = all(&mut fake, json!([{ "rect": [0, 420, 1000, 180], "fill": "green" }, { "rect": [330, 260, 340, 230], "fill": "light_yellow", "color": "black" }]));
        assert_eq!(drawn.shapes.iter().map(|(_, steps)| *steps as usize).sum::<usize>(), fake.before.len());
        let said = take_back(&mut fake, &mut Some(drawn), 2, &mut seen).unwrap();
        assert!(said.contains("as it was"), "{said}");
        assert_eq!((fake.before.len(), seen.blank()), (0, Some([255; 3])));
    }

    #[test]
    fn undo_that_leads_away_is_brought_back() {
        // The sheet doesn't look as it did before NOVA's line even when that is gone, and before it
        // lies the user's own.
        let mut fake = Fake::new(1000, 600);
        fake.stroke(&[(200, 200), (700, 200)], named("purple"), 9.0, false).unwrap();
        let (mut drawn, mut seen, _) = all(&mut fake, json!([{ "line": [[100, 400], [600, 400]], "width": 6 }]));
        drawn.shapes[0].0.rgba[..80].fill(0);
        let said = take_back(&mut fake, &mut Some(drawn), 1, &mut seen).unwrap();
        assert!(said.contains("didn't bring"), "{said}");
        assert_eq!((fake.now.at((300, 200)), fake.colour(300.0, 400.0)), (Some(named("purple")), [255; 3]));
    }

    #[test]
    fn a_sheet_is_empty_when_it_is_white() {
        let mut fake = Fake::new(1000, 600);
        let mut seen = fake.look().unwrap();
        assert_eq!(emptied(&mut fake, &mut seen), Ok(0));
        // All blue is not empty.
        fake.now.rgba.chunks_exact_mut(4).for_each(|c| c[..3].copy_from_slice(&[0, 162, 232]));
        seen = fake.look().unwrap();
        assert_eq!((emptied(&mut fake, &mut seen), seen.blank()), (Ok(1), Some([255; 3])));
    }

    #[test]
    fn paint_that_was_just_told_to_open_is_waited_for() {
        let window = |hwnd: isize, process: &str, foreground: bool| pc::WindowInfo { hwnd, title: "Unbenannt – Paint".into(), process: process.into(), pid: 1, app_pid: 1, hung: false, minimized: false, foreground };
        let picked = |windows: &[pc::WindowInfo], coming: Option<&Coming>| paint_among(windows, coming).map(|w| w.hwnd);
        let open = [window(1, "opera", false), window(2, "mspaint", false), window(3, "mspaint", true)];
        assert_eq!((picked(&open, None), picked(&open[..2], None), picked(&open[..1], None)), (Some(3), Some(2), None), "the one in front, else the nearest");
        // "Mach die Katze rot", with the user's photo in front of NOVA's cat.
        let changed = |drew: Option<isize>| where_it_drew(Place::Paint(Some(target(&open[2]))), &open, drew);
        assert_eq!((changed(Some(2)), changed(Some(3))), (Place::Paint(Some(target(&open[1]))), Place::Paint(Some(target(&open[2])))));
        assert_eq!([changed(Some(1)), changed(Some(9)), changed(None)], [(); 3].map(|()| Place::Paint(Some(target(&open[2])))), "that one is gone, or was another app");
        // "Öffne Paint und mal ein Haus": its window isn't there yet, and must not come up a second time.
        let coming = |known: &[isize], ago: Duration| Coming { since: Instant::now().checked_sub(ago).unwrap(), known: known.to_vec() };
        assert!(coming(&[], Duration::from_secs(5)).may_come() && !coming(&[], Duration::from_secs(16)).may_come());
        assert_eq!(picked(&open, Some(&coming(&[2], Duration::from_secs(1)))), Some(3), "the new one, whatever is in front");
        assert_eq!(picked(&open, Some(&coming(&[2, 3], Duration::from_secs(1)))), None, "not the old ones while it comes");
        assert_eq!(picked(&open, Some(&coming(&[2, 3], Duration::from_secs(5)))), Some(3), "it didn't, so one of those");
        for (name, is) in [("Paint", true), (" mspaint.exe ", true), ("Microsoft Paint", true), ("paint.net", false), ("Paint 3D", false), ("Paint-Tipps – Opera", false)] {
            assert_eq!(is_paints_name(name), is, "{name}");
        }
    }

    #[test]
    fn without_a_bucket_the_pen_fills() {
        let mut fake = Fake::new(1000, 600);
        fake.bucket = false;
        let drawn = fake.draw(json!([{ "ellipse": [500, 300, 150, 100], "fill": "red", "color": "black" }]));
        assert!(drawn[0].1.is_none(), "{drawn:?}");
        assert_eq!((fake.colour(500.0, 300.0), fake.colour(400.0, 300.0), fake.colour(300.0, 300.0)), (named("red"), named("red"), [255, 255, 255]));
        // In an app whose colours NOVA doesn't know, only that something came counts.
        let mut fake = Fake::new(1000, 600);
        (fake.bucket, fake.blind) = (false, true);
        assert!(fake.draw(json!([{ "line": [[100, 100], [600, 300]], "color": "red" }]))[0].1.is_none());
    }

    #[test]
    fn the_last_shapes_go_back_but_not_the_users() {
        let mut fake = Fake::new(1000, 600);
        let sheet = Sheet::on(fake.canvas().1);
        let mut seen = fake.look().unwrap();
        let mut drawn = Drawn { window: 1, shapes: Vec::new(), after: seen.small(), before: None, own: true };
        for shape in house().as_array().unwrap() {
            let before = seen.small();
            let (steps, _) = put(&mut fake, &sheet, &read_shape(shape).unwrap(), &mut seen).unwrap();
            drawn.shapes.push((before, steps));
        }
        drawn.after = seen.small();
        let mut last = Some(drawn);
        let said = take_back(&mut fake, &mut last, 3, &mut seen).unwrap();
        assert!(said.contains("as it was"), "{said}");
        assert_eq!((fake.colour(500.0, 430.0), fake.colour(500.0, 200.0)), (named("light_yellow"), named("dark_red")));
        // The user draws something: NOVA leaves everything as it is.
        fake.stroke(&[(200, 200), (400, 400)], named("purple"), 9.0, false).unwrap();
        let mut seen = fake.look().unwrap();
        let steps = fake.before.len();
        let said = take_back(&mut fake, &mut last, 1, &mut seen).unwrap();
        assert!(said.contains("changed since") && last.is_none(), "{said}");
        assert_eq!(fake.before.len(), steps);
        assert!(take_back(&mut fake, &mut last, 1, &mut seen).unwrap().contains("nothing of NOVA's"));
    }

    #[test]
    fn a_new_picture_never_takes_the_place_of_the_users() {
        let cat = Job { what: "Katze".into(), place: Place::Paint(None), undo: 0, clear: true, shapes: Vec::new(), left_out: Vec::new() };
        let mut fake = Fake::new(1000, 600);
        // An empty sheet is anybody's, and what NOVA drew on it is NOVA's.
        let seen = fake.look().unwrap();
        let mut drawn = Drawn::on(None, 1, &seen);
        assert!(!is_the_users(&cat, &seen, Some(&drawn)));
        fake.draw(json!([{ "rect": [100, 100, 300, 200], "fill": "red" }]));
        let mut seen = fake.look().unwrap();
        drawn.after = seen.small();
        drawn = Drawn::on(Some(drawn), 1, &seen);
        assert!(!is_the_users(&cat, &seen, Some(&drawn)));
        // The user went on with it: theirs now, also once NOVA has drawn on it again.
        fake.stroke(&[(AT.0 + 500, AT.1 + 300), (AT.0 + 900, AT.1 + 500)], named("blue"), 6.0, false).unwrap();
        seen = fake.look().unwrap();
        drawn = Drawn::on(Some(drawn), 1, &seen);
        assert!(is_the_users(&cat, &seen, Some(&drawn)));
        drawn.after = seen.small();
        assert!(is_the_users(&cat, &seen, Some(&Drawn::on(Some(drawn), 1, &seen))));
        // A photo that was open in Paint, and a picture in another window of it.
        assert!(is_the_users(&cat, &seen, Some(&Drawn::on(None, 1, &seen))));
        let elsewhere = Drawn { window: 2, shapes: Vec::new(), after: seen.small(), before: None, own: true };
        assert!(is_the_users(&cat, &seen, Some(&Drawn::on(Some(elsewhere), 1, &seen))));
        // Paint has just come up, and its window is still being drawn: no reason to open another.
        let mut opening = Fake::new(1000, 600);
        (opening.late, opening.shown) = (3, vec![seen.clone(); 3].into());
        assert!(all_there(&mut opening, &cat, None).unwrap().blank().is_some());
        assert!(all_there(&mut fake, &cat, None).unwrap().blank().is_none());
        // Something added to it stays on it.
        assert!(!is_the_users(&Job { clear: false, ..cat }, &seen, Some(&Drawn::on(None, 1, &seen))));
    }

    #[test]
    fn shapes_are_read_as_models_write_them() {
        let read = |value: Value| read_shape(&value);
        let circle = read(json!({ "circle": [500, 300, 50], "color": "Dark Blue" })).unwrap();
        assert!(circle.closed && circle.fill.is_none() && circle.line == Some(named("indigo")));
        assert!(circle.paths[0].iter().all(|(x, y)| ((x - 500.0).hypot(y - 300.0) - 50.0).abs() < 0.01));
        assert_eq!(read(json!({ "rect": [10, 10, 5, 5], "fill": "#ff0000" })).unwrap().fill, Some([255, 0, 0]));
        assert_eq!(read(json!({ "rect": [10, 10, 5, 5], "fill": "red" })).unwrap().line, None);
        let flat = read(json!({ "polygon": [0, 0, 100, 0, 50, 80], "fill": "red", "color": "none" })).unwrap();
        assert_eq!((flat.paths[0].len(), flat.line), (4, None));
        assert_eq!(read(json!({ "line": [{ "x": 1, "y": 2 }, { "x": 3, "y": 4 }] })).unwrap().paths, vec![vec![(1.0, 2.0), (3.0, 4.0)]]);
        assert!(!read(json!({ "text": "Hallo", "at": [500, 80] })).unwrap().paths.is_empty());
        for wrong in [json!({}), json!({ "rect": [1, 2] }), json!({ "rect": [1, 2, 3, 4], "fill": "ultraviolett" }), json!({ "line": [[1, 2], [90_000, 3]] }), json!({ "polygon": [[1, 2], [3, 4]] })] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    fn one(value: Value) -> Shape {
        read_entry(&value, 1).unwrap_or_else(|problem| panic!("{value}: {problem}")).remove(0)
    }

    #[test]
    fn fields_filled_in_for_nothing_change_nothing() {
        // Some models send every field there is. With "text": "" a house was only black outlines.
        let plain = one(json!({ "rect": [0, 0, 1000, 420], "fill": "light_blue" }));
        assert_eq!((plain.fill, plain.line), (Some(named("light_blue")), None));
        assert_eq!(one(json!({ "rect": [0, 0, 1000, 420], "ellipse": [], "polygon": [], "line": [], "curve": [], "text": "", "at": [], "size": 0, "color": "", "fill": "light_blue", "width": 0 })), plain);
        assert_eq!(one(json!({ "rect": [0, 0, 1000, 420], "ellipse": null, "text": null, "color": null, "fill": "light_blue", "width": null })), plain);
        // The form that says something counts, not the first one with zeros in it.
        let sun = one(json!({ "rect": [0, 0, 0, 0], "ellipse": [860, 100, 55, 55], "polygon": [[0, 0]], "text": "", "fill": "yellow", "width": 4 }));
        assert_eq!(sun, Shape { width: 4.0, ..one(json!({ "ellipse": [860, 100, 55, 55], "fill": "yellow" })) });
        // No outline, said in numbers.
        assert_eq!(one(json!({ "rect": [1, 2, 30, 40], "fill": "red", "color": "black", "width": 0 })).line, None);
        assert_eq!(one(json!({ "line": [[1, 2], [30, 40]], "width": 0 })).width, 4.0);
    }

    #[test]
    fn shapes_in_other_words_are_the_same_shapes() {
        let same = [
            (json!({ "rect": [10, 20, 300, 40], "fill": "red" }), vec![
                json!({ "type": "rect", "x": 10, "y": 20, "width": 300, "height": 40, "fill": "red" }),
                json!({ "rect": { "x": 10, "y": 20, "width": 300, "height": 40 }, "fill": "red" }),
                json!({ "rect": { "x": 10, "y": 20, "width": 300, "height": 40, "fill": "red" }, "width": 4 }),
                json!({ "rectangle": ["10", "20", "300", "40"], "fill": "red" }),
                json!({ "type": "rect", "points": [[10, 20], [310, 60]], "fill": "red" }),
                json!({ "shape": "rectangle", "x1": 10, "y1": 20, "x2": 310, "y2": 60, "fill": "red" }),
                json!("{\"rect\": [10, 20, 300, 40], \"fill\": \"red\"}"),
            ]),
            (json!({ "ellipse": [500, 300, 50, 50], "color": "black", "width": 6 }), vec![
                json!({ "circle": [500, 300, 50], "stroke": "black", "stroke_width": 6 }),
                json!({ "type": "circle", "cx": 500, "cy": 300, "r": 50, "color": "black", "width": 6 }),
                json!({ "circle": { "center": [500, 300], "radius": 50 }, "color": "black", "width": 6 }),
                json!({ "type": "ellipse", "x": 450, "y": 250, "width": 100, "height": 100, "color": "black", "stroke_width": 6 }),
            ]),
            (json!({ "line": [[1, 2], [30, 40]], "color": "brown" }), vec![
                json!({ "type": "line", "x1": 1, "y1": 2, "x2": 30, "y2": 40, "stroke": "brown" }),
                json!({ "line": [1, 2, 30, 40], "color": "brown" }),
                json!({ "line": "[[1, 2], [30, 40]]", "color": "brown" }),
                json!({ "line": [[1, 2], [null, 7], [30, 40]], "color": "brown" }),
                // A line can't be filled: that is meant as its colour. (It came out a hair thin.)
                json!({ "line": [[1, 2], [30, 40]], "fill": "brown" }),
            ]),
            (json!({ "ellipse": [500, 300, 50, 50], "fill": "red" }), vec![
                json!({ "ellipse": [500, 300, 50, 50], "color": "red", "fill": true }),
                json!({ "circle": [500, 300, 50], "color": "red", "filled": "true" }),
                json!({ "ellipse": [500, 300, 50, 50], "fill": [237, 28, 36] }),
            ]),
            (json!({ "polygon": [[0, 0], [100, 0], [50, 80]], "fill": "red" }), vec![
                json!({ "triangle": [[0, 0], [100, 0], [50, 80]], "fill": "red" }),
                json!({ "type": "polygon", "points": [[0, 0], [100, 0], [50, 80]], "fill": "red" }),
                json!({ "points": "0,0 100,0 50,80", "fill": "red" }),
                json!({ "type": "rect", "points": [[0, 0], [100, 0], [50, 80]], "fill": "red" }),
                json!({ "polygon": [[[0, 0], [100, 0], [50, 80]]], "fill": "red" }),
            ]),
            (json!({ "text": "Hallo", "at": [500, 80], "size": 50, "color": "red" }), vec![
                json!({ "type": "text", "content": "Hallo", "x": 500, "y": 80, "font_size": 50, "color": "red" }),
                json!({ "text": { "text": "Hallo", "x": 500, "y": 80, "size": 50 }, "color": "red" }),
                // Letters are filled in most formats: red is meant, not black.
                json!({ "text": "Hallo", "at": [500, 80], "size": 50, "fill": "red" }),
            ]),
        ];
        for (shape, others) in same {
            for other in others {
                assert_eq!(one(other.clone()), one(shape.clone()), "{other}");
            }
        }
        // A box around the writing isn't how thick the pen is.
        assert_eq!(one(json!({ "text": "Hallo", "at": [500, 80], "size": 50, "width": 300 })).width, 10.0);
        // A bow tie has as much on one side as on the other, and is filled all the same.
        assert!(one(json!({ "polygon": [[0, 0], [100, 100], [100, 0], [0, 100]], "fill": "red" })).fill.is_some());
        // All of it beside the sheet: that became a line down its edge. Partly beside is fine.
        assert!(read_entry(&json!({ "ellipse": [1400, 300, 80, 80], "fill": "red" }), 1).unwrap_err().contains("neben dem Blatt"));
        assert!(read_entry(&json!({ "rect": [200, 700, 80, 80], "fill": "red" }), 1).is_err());
        assert!(read_entry(&json!({ "ellipse": [1000, 0, 80, 80], "fill": "red" }), 1).is_ok() && read_entry(&json!({ "line": [[0, 600], [1000, 600]] }), 1).is_ok());
        // Sixty points are not too many, whatever it takes to make them round.
        let cloud: Vec<Value> = (0..60).map(|i| json!([500.0 + 200.0 * f64::from(i).cos(), 300.0 + 90.0 * f64::from(i).sin()])).collect();
        assert!(read_entry(&json!({ "curve": cloud }), 1).is_ok());
    }

    #[test]
    fn writing_on_a_form_is_not_lost() {
        let sign = read_entry(&json!({ "rect": [300, 100, 400, 100], "fill": "white", "color": "black", "text": "Kiosk" }), 7).unwrap();
        assert_eq!((sign.len(), sign[0].fill, sign[0].entry, sign[1].entry), (2, Some(named("white")), 7, 7));
        let spots = || sign[1].paths.iter().flatten();
        assert!(sign[1].writes && spots().all(|(x, y)| (300.0..=700.0).contains(x) && (100.0..=200.0).contains(y)), "in the middle of the sign");
        assert_eq!(read_entry(&json!({ "rect": [300, 100, 400, 100], "fill": "white", "color": "black", "text": "Kiosk", "at": [], "size": 0, "line": [] }), 7).unwrap(), sign);
        assert_eq!(read_entry(&json!({ "text": "Kiosk" }), 1).unwrap().len(), 1);
    }

    #[test]
    fn colours_come_out_as_a_person_would_name_them() {
        for (name, _) in COLOURS {
            assert_eq!((colour(name), colour(&name.replace('_', "")), like(named(name))), (Some(named(name)), Some(named(name)), named(name)), "{name}");
        }
        let nearest = |name: &str| {
            let wanted = colour(name).unwrap_or_else(|| panic!("{name} is unknown"));
            COLOURS.iter().min_by(|a, b| apart(a.1, wanted).total_cmp(&apart(b.1, wanted))).unwrap().0
        };
        for (name, paint) in [
            ("#8b4513", "brown"), ("#654321", "brown"), ("#5d4037", "brown"), ("#4e342e", "brown"), ("saddlebrown", "brown"), ("dunkelbraun", "brown"), ("wood", "brown"),
            ("#006400", "green"), ("darkgreen", "green"), ("Dark Green", "green"), ("#228B22", "green"), ("grün", "green"), ("#90ee90", "lime"), ("light green", "lime"), ("hellgrün", "lime"),
            ("#87ceeb", "light_blue"), ("skyblue", "light_blue"), ("light-blue", "light_blue"), ("hellblau", "light_blue"), ("blau", "blue"), ("#0000ff", "indigo"), ("navy", "indigo"), ("darkblue", "indigo"), ("dark_blue", "indigo"),
            ("#ff0000", "red"), ("rot", "red"), ("dunkelrot", "dark_red"), ("#8b0000", "dark_red"), ("#ffa500", "orange"), ("#ffd700", "gold"), ("#ffff00", "yellow"), ("#fc0", "gold"), ("rgb(255, 0, 0)", "red"),
            ("#009688", "green"), ("#5f9ea0", "blue_gray"), ("#2c3e50", "gray"), ("#c8e6c9", "lime"), ("bright red", "red"), ("light brown", "brown"), ("very dark green", "green"), ("reddish-brown", "brown"), ("off-white", "white"), ("beige", "light_yellow"), ("#f5deb3", "light_yellow"), ("skin", "light_yellow"), ("#ffc0cb", "pink"), ("rosa", "pink"), ("lightpink", "pink"), ("#800080", "purple"), ("lila", "purple"),
            ("#333333", "black"), ("dark grey", "gray"), ("#808080", "gray"), ("lightgrey", "light_gray"), ("#d3d3d3", "light_gray"), ("#f5f5f5", "white"), ("weiß", "white"), ("#ff000080", "red"),
        ] {
            assert_eq!(nearest(name), paint, "{name}");
        }
        assert!(["ultraviolett", "", "#12", "#ggg", "rgb(1)", "light"].iter().all(|name| colour(name).is_none()));
    }

    /// Draws `NOVA_DRAW` (a file with `shapes`) into the Paint window that is open, takes the last
    /// three shapes back and draws them again, and saves what the AI would see.
    /// cargo test --lib real_paint -- --ignored --nocapture
    #[test]
    #[cfg(windows)]
    #[ignore = "moves the real mouse in a real Paint window"]
    fn real_paint_draws_what_was_planned() {
        use base64::Engine;
        let shapes = std::env::var("NOVA_DRAW").ok().map_or_else(house, |file| serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap());
        let shapes: Vec<Shape> = shapes.as_array().unwrap().iter().map(|shape| read_shape(shape).unwrap()).collect();
        let out = std::env::var("NOVA_DRAW_OUT").unwrap_or_else(|_| std::env::temp_dir().join("nova-draw").to_string_lossy().into_owned());
        input::reset();
        input::begin_takeover();
        input::set_quick(true);
        let worked = crate::shell::with_com(false, || {
            let window = pc::windows().into_iter().find(is_paint).ok_or("open Paint first")?;
            let since = std::time::Instant::now();
            let mut hands = paint::Paint::open(pc::Target { hwnd: window.hwnd, pid: window.pid, label: format!("{} ({})", window.title, window.process) })?;
            println!("found everything in {:?}: canvas {:?}", since.elapsed(), hands.canvas());
            let (window, canvas) = hands.canvas();
            let sheet = Sheet::on(canvas);
            hands.clear()?;
            let mut seen = hands.look()?;
            let save = |name: &str| -> Result<(), String> {
                let (x, y, width, height) = sheet.area();
                let shot = crate::capture::capture_as(x, y, width, height, SHEET.0 as u32, SHEET.1 as u32, "test")?;
                std::fs::write(format!("{out}-{name}.{}", shot.mime.rsplit('/').next().unwrap_or("png")), base64::engine::general_purpose::STANDARD.decode(shot.data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
            };
            let mut drawn = Drawn { window, shapes: Vec::new(), after: seen.small(), before: None, own: true };
            for (i, shape) in shapes.iter().enumerate() {
                let (since, before) = (std::time::Instant::now(), seen.small());
                let (hand, eyes) = (HAND.swap(0, std::sync::atomic::Ordering::Relaxed), EYES.swap(0, std::sync::atomic::Ordering::Relaxed));
                let _ = (hand, eyes);
                let (steps, problem) = put(&mut hands, &sheet, shape, &mut seen)?;
                println!("shape {}: {steps} steps, {:?} (hand {} ms, eyes {} ms) {}", i + 1, since.elapsed(), HAND.load(std::sync::atomic::Ordering::Relaxed), EYES.load(std::sync::atomic::Ordering::Relaxed), problem.unwrap_or_default());
                drawn.shapes.push((before, steps));
            }
            println!("all {} shapes in {:?}", shapes.len(), since.elapsed());
            hands.aside()?;
            seen = hands.look()?;
            drawn.after = seen.small();
            save("whole")?;
            let mut last = Some(drawn);
            println!("{}", take_back(&mut hands, &mut last, 3, &mut seen)?);
            save("back")?;
            for shape in shapes.iter().rev().take(3).rev() {
                put(&mut hands, &sheet, shape, &mut seen)?;
            }
            save("again")
        });
        input::end_takeover();
        worked.unwrap();
    }

    #[test]
    fn shapes_come_out_while_the_ai_still_writes() {
        let whole = r#"{"what": "Haus \"A\" [1]", "clear": true, "shapes": [{"rect": [0,0,10,10], "fill": "red"}, {"text": "a}]\"b", "at": [1,2]},{"curve": [[1,2],[3,4]]}], "window": "x"}"#;
        for size in [1, 7, 40, 500] {
            let (mut reader, mut head, mut shapes) = (Reader::default(), None, Vec::new());
            for end in (0..whole.len()).step_by(size).skip(1).chain([whole.len()]) {
                if head.is_none() {
                    head = reader.head(&whole[..end]);
                }
                shapes.extend(reader.next(&whole[..end]));
            }
            let (whole, head): (Value, Value) = (serde_json::from_str(whole).unwrap(), head.unwrap());
            assert_eq!((head["what"].as_str(), head["clear"].as_bool()), (whole["what"].as_str(), Some(true)));
            assert_eq!(Value::from(shapes), whole["shapes"], "{size} at a time");
        }
    }

    #[test]
    fn a_broken_off_answer_stops_its_picture_and_nothing_else() {
        let _one = input::tests::FLAGS.lock().unwrap_or_else(|e| e.into_inner());
        input::reset();
        let (_tell, result) = mpsc::channel();
        *AHEAD.lock().unwrap() = Some(Ahead { undo: 0, clear: false, place: Place::Paint(None), sent: Arc::default(), dropped: Arc::default(), result });
        let picture = input::errand();
        abandon();
        assert!(picture.run(input::check).is_err());
        assert!(!input::stopped(), "nobody said Stopp: what waits for its turn gets it");
        // Nothing was begun: nothing ends.
        let other = input::errand();
        abandon();
        assert!(other.run(input::check).is_ok());
    }

    #[test]
    fn a_drawing_that_was_called_off_is_waited_for() {
        let (tell, result) = mpsc::channel();
        *ENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
        let since = std::time::Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            let _ = tell.send(Err("angehalten".into()));
        });
        has_let_go();
        assert!(since.elapsed() >= Duration::from_millis(200));
        let since = std::time::Instant::now();
        has_let_go();
        assert!(since.elapsed() < Duration::from_millis(200), "nothing left to wait for");
    }

    #[test]
    fn a_shape_nobody_can_draw_is_left_out() {
        let job = read(&json!({ "what": "Haus", "shapes": [{ "rect": [1, 2, 3, 4] }, { "star": 5 }] })).unwrap();
        assert_eq!((job.shapes.len(), job.left_out.len()), (1, 1));
        assert!(job.left_out[0].starts_with("Form 2"));
        assert_eq!(read(&json!({ "shapes": "[{\"rect\":[1,2,3,4]}]" })).unwrap().shapes.len(), 1);
        assert!(read(&json!({ "shapes": [{ "star": 5 }] })).is_err() && read(&json!({ "what": "Haus" })).is_err());
        assert!(read(&json!({ "undo": 2 })).is_ok());
        // An empty list only looks at the sheet.
        let look = read(&json!({ "what": "Haus", "clear": false, "shapes": [] })).unwrap();
        assert!(look.shapes.is_empty() && look.undo == 0 && !look.clear && look.left_out.is_empty());
        for (said, wanted) in [(json!({ "undo": 2.0 }), (2, false)), (json!({ "undo": "3", "clear": "false", "shapes": "[]" }), (3, false)), (json!({ "undo": 3, "clear": "true" }), (0, true))] {
            let job = read(&said).unwrap();
            assert_eq!((job.undo, job.clear), wanted, "{said}");
        }
        for list in [json!({ "items": [{ "rect": [1, 2, 3, 4] }] }), json!({ "rect": [1, 2, 3, 4] }), json!([[{ "rect": [1, 2, 3, 4] }]]), json!("[{\"rect\":[1,2,3,4]},")] {
            assert_eq!(read(&json!({ "shapes": list })).unwrap().shapes.len(), 1, "{list}");
        }
    }

    #[test]
    fn a_list_that_is_too_long_is_drawn_as_far_as_it_may_go() {
        let job = read(&json!({ "shapes": vec![json!({ "rect": [1, 2, 3, 4] }); MOST_SHAPES + 9] })).unwrap();
        assert_eq!((job.shapes.len(), job.left_out.len()), (MOST_SHAPES, 1));
        assert!(job.left_out[0].contains(&format!("ab Form {}", MOST_SHAPES + 1)), "{:?}", job.left_out);
    }

    #[test]
    fn a_call_with_a_bracket_missing_is_not_lost() {
        let raw = r#"{"what": "Haus", "clear": true, "shapes": [{"rect": [0,0,10,10], "fill": "red"}, {"rect": [0,0,10,10, "fill": "red"}, {"ellipse": [5,5,3,3]}"#;
        assert!(serde_json::from_str::<Value>(raw).is_err());
        let job = read(&mended(raw).unwrap()).unwrap();
        assert_eq!((job.what.as_str(), job.clear, job.shapes.len(), job.shapes[1].entry), ("Haus", true, 2, 3));
        assert!(job.left_out.len() == 1 && job.left_out[0].starts_with("Form 2: "), "{:?}", job.left_out);
        assert!(mended(r#"{"what": "Haus", "shapes": ["#).is_none() && mended("{").is_none());
    }

    #[test]
    fn what_was_drawn_ahead_has_to_be_what_was_asked_for() {
        let job = |input: Value| read(&input).unwrap();
        let house = json!([{ "rect": [1, 2, 3, 4] }, { "line": [[1, 2], [3, 4]] }]);
        let whole = job(json!({ "what": "Haus", "shapes": house }));
        assert_eq!(fits((0, false, &whole.shapes), false, &whole), Fits::From(2));
        // The last one came when nobody was looking any more: only that one is missing.
        assert_eq!(fits((0, false, &whole.shapes[..1]), false, &whole), Fits::From(1));
        // "clear" stood after the shapes: the cat is on top of the house of before. Unless Paint
        // wasn't even open.
        let anew = job(json!({ "shapes": house, "clear": true }));
        assert_eq!((fits((0, false, &whole.shapes), false, &anew), fits((0, false, &whole.shapes), true, &anew)), (Fits::Not, Fits::From(2)));
        assert_eq!(fits((0, false, &whole.shapes), false, &job(json!({ "shapes": house, "undo": 3 }))), Fits::Not);
        // The AI's first try was dropped, and it began anew with something else.
        assert_eq!(fits((0, false, &whole.shapes), true, &job(json!({ "shapes": [{ "rect": [9, 9, 9, 9] }] }))), Fits::Not);
    }

    #[test]
    fn it_begins_ahead_only_where_nothing_can_come_after() {
        let paint = || Place::Paint(Some(pc::Target { hwnd: 1, pid: 1, label: "Unbenannt - Paint (mspaint)".into() }));
        let begins = |head: Value, place: Place, to_take_back: bool| {
            let job = Job { place, ..super::head(&head).unwrap() };
            is_certain(&head, &job, to_take_back)
        };
        // A new picture: at once, whatever stood there before.
        assert!(begins(json!({ "clear": true }), paint(), true) && begins(json!({ "what": "Haus", "clear": true }), paint(), true));
        assert!(begins(json!({ "clear": false }), paint(), false) && begins(json!({ "clear": false, "undo": 4 }), paint(), true));
        // "undo" may still come, behind the shapes that are drawn better this time.
        assert!(!begins(json!({ "clear": false }), paint(), true));
        assert!(!begins(json!({ "what": "Haus" }), paint(), false) && !begins(json!({}), paint(), false));
        // Paint isn't open: the sheet will be empty in any case.
        assert!(begins(json!({}), Place::Paint(None), false));
    }

    #[test]
    fn paint_is_meant_by_many_names() {
        for name in ["Paint", "paint", "mspaint", "mspaint.exe", "MS Paint", "Unbenannt - Paint", "Haus.png – Paint", "Unbenannt - Paint (mspaint)"] {
            assert!(means_paint(name), "{name}");
        }
        for name in ["Paint 3D", "paint.net", "How to paint a cat - YouTube", "Krita", "Blender"] {
            assert!(!means_paint(name), "{name}");
        }
        let window = |hwnd, title: &str, process: &str, foreground| pc::WindowInfo { hwnd, title: title.into(), process: process.into(), pid: 1, app_pid: 1, hung: false, minimized: false, foreground };
        let open = [window(1, "Paint a cat - YouTube", "chrome", true), window(2, "Unbenannt - Paint", "mspaint", false), window(3, "Haus.png - Paint", "mspaint", false)];
        // Not the page that has the word in its title, though it is in front.
        assert_eq!(wanted(&open, "Paint").unwrap(), None);
        assert_eq!(wanted(&open[..1], "Paint").unwrap(), None);
        assert_eq!(wanted(&open, "Haus.png - Paint").unwrap().unwrap().hwnd, 3);
        // Another app that isn't open is said, instead of drawing in Paint. A window that is gone isn't.
        assert!(wanted(&open, "Krita").unwrap_err().contains("window weglassen"));
        assert_eq!(wanted(&open, "#4711").unwrap(), None);
    }

    #[test]
    fn the_sheet_fits_in_the_middle_of_the_canvas() {
        let sheet = Sheet::on((100, 50, 1300, 650));
        assert_eq!((sheet.place((500.0, 300.0)), sheet.scale), ((700, 350), 1.0));
        // Its edge runs on to the canvas' edge, what lies inside stays where it is.
        assert_eq!((sheet.place((0.0, 0.0)), sheet.place((1000.0, 600.0)), sheet.place((10.0, 300.0))), ((101, 51), (1298, 648), (210, 350)));
        assert_eq!(sheet.area(), (200, 50, 1000, 600));
        // What goes on beside the sheet goes on beside the canvas, too.
        assert_eq!((sheet.place((-150.0, 300.0)), sheet.place((500.0, 700.0)), sheet.place((-50.0, 640.0))), ((50, 350), (700, 750), (101, 690)));
    }

    #[test]
    fn a_shape_that_goes_on_beside_the_sheet_is_cut_off_there() {
        let mut fake = Fake::new(1000, 600);
        // A mountain whose foot lies outside, a circle on the edge, and a line across everything.
        let drawn = fake.draw(json!([
            { "polygon": [[-200, 600], [200, 200], [600, 600]], "fill": "gray", "color": "black" },
            { "ellipse": [1000, 300, 100, 100], "color": "red" },
            { "line": [[600, -100], [800, 100], [1100, 100]], "color": "blue" },
        ]));
        assert!(drawn.iter().all(|(_, problem)| problem.is_none()), "{drawn:?}");
        // One that lies beside it altogether isn't even read; drawn it is nothing.
        let mut beside = read_shape(&json!({ "rect": [200, 100, 50, 50], "fill": "red", "color": "black" })).unwrap();
        beside.paths[0].iter_mut().for_each(|point| point.0 += 1000.0);
        let (sheet, mut seen) = (Sheet::on(fake.canvas().1), fake.look().unwrap());
        assert_eq!(put(&mut fake, &sheet, &beside, &mut seen), Ok((0, None)));
        // Its slope is straight, down to the left edge of the sheet and no further.
        let all = [(100.0, 300.0, "black"), (50.0, 350.0, "black"), (10.0, 390.0, "black"), (100.0, 280.0, "white"), (30.0, 340.0, "white"), (100.0, 330.0, "gray"), (20.0, 420.0, "gray"), (300.0, 300.0, "black"), (500.0, 500.0, "black")];
        // Nothing runs along the edge: there the drawing ends, not the circle or the line.
        let more = [(900.0, 300.0, "red"), (996.0, 300.0, "white"), (996.0, 240.0, "white"), (720.0, 20.0, "blue"), (650.0, 3.0, "white"), (900.0, 100.0, "blue"), (4.0, 500.0, "gray"), (996.0, 130.0, "white")];
        for (x, y, name) in all.into_iter().chain(more) {
            assert_eq!(fake.colour(x, y), named(name), "at {x},{y}");
        }
        // No hair of the ground between rim and paint where the outline doesn't hide it.
        let mut fake = Fake::new(1000, 600);
        fake.soft = true;
        fake.draw(json!([{ "rect": [-50, 200, 1100, 500], "fill": "purple", "color": "black", "width": 8 }]));
        assert!((20..980).step_by(60).all(|x| (585..600).all(|y| fake.now.at((AT.0 + x, AT.1 + y)).is_some_and(|c| apart(c, named("purple")) < 20.0))));
    }
}
