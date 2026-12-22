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

use std::sync::{mpsc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Runtime};

use super::{input, may_click_at, Done, MouseAction};
use crate::agent::pc;
use pixels::{apart, arrived, gaps, hatch, Area, Picture, Rgb, Spot};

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

/// By name, as #rrggbb, or by a name that isn't in the list but says the same.
fn colour(name: &str) -> Option<Rgb> {
    let name = name.trim().to_lowercase().replace([' ', '-'], "_").replace("grey", "gray");
    if let Some(hex) = name.strip_prefix('#') {
        let long: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
        let value = u32::from_str_radix(&long, 16).ok().filter(|_| long.len() == 6)?;
        return Some([(value >> 16) as u8, (value >> 8) as u8, value as u8]);
    }
    let known = |name: &str| COLOURS.iter().find(|(n, _)| *n == name).map(|(_, colour)| *colour);
    known(&name).or_else(|| {
        known(match name.as_str() {
            "dark_gray" => "gray",
            "sky" | "sky_blue" | "cyan" | "turquoise" | "aqua" => "light_blue",
            "dark_blue" | "navy" => "indigo",
            "dark_green" | "forest_green" => "green",
            "light_green" => "lime",
            "beige" | "cream" | "sand" | "tan" => "light_yellow",
            "dark_brown" => "brown",
            "violet" | "magenta" => "purple",
            "rose" | "light_pink" | "skin" => "pink",
            "crimson" | "maroon" => "dark_red",
            "silver" => "light_gray",
            _ => return None,
        })
    })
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
}

/// One `shapes` entry of the `draw` tool.
pub fn read_shape(value: &Value) -> Result<Shape, String> {
    let numbers = |key: &str| -> Option<Vec<f64>> {
        // [x, y, x, y, …], [[x, y], …] or [{x, y}, …], as models write it.
        let mut flat = Vec::new();
        for item in value[key].as_array()? {
            match item {
                Value::Array(inner) => flat.extend(inner.iter().filter_map(Value::as_f64)),
                Value::Object(_) => flat.extend([item["x"].as_f64(), item["y"].as_f64()].into_iter().flatten()),
                other => flat.extend(other.as_f64()),
            }
        }
        (!flat.is_empty()).then_some(flat)
    };
    let points = |key: &str| numbers(key).map(|flat| flat.chunks_exact(2).map(|p| (p[0], p[1])).collect::<Vec<_>>());
    let four = |key: &str| numbers(key).filter(|n| n.len() >= 4).map(|n| (n[0], n[1], n[2], n[3]));
    let mut closed = true;
    let paths = if let Some((x, y, w, h)) = four("rect") {
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]]
    } else if let Some((x, y, rx, ry)) = four("ellipse").or_else(|| four("circle")).or_else(|| numbers("circle").or_else(|| numbers("ellipse")).filter(|n| n.len() == 3).map(|n| (n[0], n[1], n[2], n[2]))) {
        let (rx, ry) = (rx.abs().max(1.0), ry.abs().max(1.0));
        // So many corners that nobody sees them.
        let corners = (rx.max(ry).sqrt() * 5.0).clamp(16.0, 90.0) as i32;
        vec![(0..=corners).map(|i| f64::from(i) / f64::from(corners) * std::f64::consts::TAU).map(|a| (x + rx * a.sin(), y - ry * a.cos())).collect()]
    } else if let Some(mut ring) = points("polygon") {
        if ring.len() < 3 {
            return Err("polygon braucht mindestens 3 Punkte".into());
        }
        if !together(ring[0], ring[ring.len() - 1]) {
            ring.push(ring[0]);
        }
        vec![ring]
    } else if let Some(path) = points("line") {
        closed = path.len() > 3 && together(path[0], path[path.len() - 1]);
        vec![path]
    } else if let Some(path) = points("curve") {
        closed = path.len() > 3 && together(path[0], path[path.len() - 1]);
        vec![smooth(&path, closed)]
    } else if let Some(text) = value["text"].as_str() {
        let at = numbers("at").filter(|n| n.len() >= 2).map_or((SHEET.0 / 2.0, SHEET.1 / 2.0), |n| (n[0], n[1]));
        closed = false;
        let strokes = letters::write(text, at, value["size"].as_f64().unwrap_or(60.0).clamp(10.0, 500.0), SHEET.0 * 0.96);
        if strokes.is_empty() {
            return Err(format!("Von „{text}“ kann NOVA nichts schreiben"));
        }
        strokes
    } else {
        return Err("Eine Form braucht rect, ellipse, polygon, line, curve oder text".into());
    };
    let writing = value["text"].is_string();
    if paths.iter().flatten().count() > MOST_POINTS * if writing { 20 } else { 1 } {
        return Err(format!("höchstens {MOST_POINTS} Punkte in einer Form"));
    }
    if paths.iter().flatten().any(|(x, y)| !x.is_finite() || !y.is_finite() || !(-2000.0..=3000.0).contains(x) || !(-2000.0..=2600.0).contains(y)) {
        return Err("Ein Punkt liegt weit neben dem Blatt (1000 × 600)".into());
    }
    let named = |key: &str| -> Result<Option<Rgb>, String> {
        match value[key].as_str().map(str::trim).filter(|name| !name.is_empty() && !matches!(name.to_lowercase().as_str(), "none" | "transparent")) {
            None => Ok(None),
            Some(name) => colour(name).map(Some).ok_or_else(|| format!("{key}: „{name}“ kennt NOVA nicht. Es gibt {} oder #rrggbb", colour_names().join(", "))),
        }
    };
    let fill = named("fill")?.filter(|_| !writing);
    let line = match named("color")? {
        Some(line) => Some(line),
        // A filled shape needs no outline; anything else is black where nothing is said.
        None => fill.is_none().then_some(COLOURS[0].1),
    };
    let usual = if writing { (value["size"].as_f64().unwrap_or(60.0) / 11.0).clamp(3.0, 14.0) } else { 4.0 };
    Ok(Shape { paths, closed, line, fill, width: value["width"].as_f64().unwrap_or(usual).clamp(1.0, 80.0) })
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

    fn place(&self, (x, y): (f64, f64)) -> Spot {
        // What touches the sheet's edge runs on to the canvas' edge: a sky is a whole sky.
        let run = |at: f64, end: f64, on: f64, low: i32, high: i32| {
            if at <= TO_THE_EDGE {
                low
            } else if at >= end - TO_THE_EDGE {
                high
            } else {
                (on.round() as i32).clamp(low, high)
            }
        };
        let (left, top, right, bottom) = self.canvas;
        (run(x, SHEET.0, self.left + x * self.scale, left + 1, right - 2), run(y, SHEET.1, self.top + y * self.scale, top + 1, bottom - 2))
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
    /// Whether there is a paint bucket.
    fn pours(&self) -> bool;
    fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String>;
    /// Takes back the last strokes.
    fn undo(&mut self, steps: u32) -> Result<(), String>;
    /// Brings the last thing back that `undo` took: it wasn't NOVA's, or belonged to another shape.
    fn redo(&mut self) -> Result<(), String>;
    /// Looks up pens and colours anew: something didn't work as expected.
    fn again(&mut self) -> Result<(), String>;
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
        let mut ring = sheet.path(&shape.paths[0]);
        if ring.first() != ring.last() {
            ring.push(ring[0]);
        }
        let ring = begun_inside(ring, sheet.canvas);
        // A little thinner than the outline that comes on top: its soft edge lies under that one.
        let rim = if shape.line.is_some() { (sheet.pixels(shape.width) - 2.0).clamp(2.0, 8.0) } else { 4.0 };
        let (count, what) = fill_in(hands, &ring, fill, rim, shape.line.is_none(), seen)?;
        steps += count;
        note(what);
    }
    if let Some(line) = shape.line {
        for path in &shape.paths {
            let (count, what) = draw_line(hands, &sheet.path(path), line, sheet.pixels(shape.width), seen)?;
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
        let share = |path: &[Spot], now: &Picture| arrived(path, look, seen, now);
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
/// the paint would run out. `bare`: no outline comes on top.
fn fill_in(hands: &mut dyn Hands, ring: &[Spot], fill: Rgb, rim: f64, bare: bool, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let (left, right) = (ring.iter().map(|p| p.0).min().unwrap_or(0), ring.iter().map(|p| p.0).max().unwrap_or(0));
    let (top, bottom) = (ring.iter().map(|p| p.1).min().unwrap_or(0), ring.iter().map(|p| p.1).max().unwrap_or(0));
    let slim = (right - left).min(bottom - top);
    // Hardly wider than the pen: the pen alone does it.
    if slim < 6 {
        return draw_line(hands, ring, fill, f64::from(slim.max(3)), seen);
    }
    let (mut steps, mut problem) = draw_line(hands, ring, fill, rim, seen)?;
    let area = Area::within(ring, (rim / 2.0).round() as i32 + 1);
    let Some(look) = hands.mix(fill).filter(|_| hands.pours()) else {
        let (more, what) = hatch_in(hands, ring, &area, fill, seen)?;
        return Ok((steps + more, problem.or(what)));
    };
    let outside = |now: &Picture, before: &Picture| {
        let far = Area::within(&widened((left, top, right, bottom), 6), 0);
        // Everything that changed, less what changed in and around the shape.
        now.differing(before).saturating_sub((far.changed(before, now) * far.size() as f64).ceil() as usize)
    };
    let mut poured = 0;
    while let Some(pour) = area.next_pour(seen, look, 14) {
        // Many small pieces (a detailed drawing below), or an outline that isn't closed.
        if !pour.safe || poured >= 10 {
            break;
        }
        hands.pour(pour.at, fill)?;
        let mut now = hands.look()?;
        if now.at(pour.at).is_none_or(|c| apart(c, look) > 40.0) {
            input::pause(Duration::from_millis(120))?;
            now = hands.look()?;
        }
        let changed = now.differing(seen) > 0;
        if outside(&now, seen) > 40 {
            // It did run out: back, and by hand.
            hands.undo(1)?;
            *seen = hands.look()?;
            break;
        }
        poured += 1;
        steps += u32::from(changed);
        let hit = now.at(pour.at).is_some_and(|c| apart(c, look) < 40.0);
        *seen = now;
        if !hit {
            hands.again()?;
            if poured >= 2 {
                break;
            }
        }
    }
    if area.covered(seen, look) < 0.97 {
        let (more, what) = hatch_in(hands, ring, &area, fill, seen)?;
        steps += more;
        problem = problem.or(what);
    }
    // Twice at most: what still shows after that is too little to see.
    for _ in 0..2 {
        let (hairs, patches) = pixels::hairs(&area, &Area::within(ring, (rim / 2.0).round() as i32 + 1 + pixels::INSET), seen, look);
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
                let (more, what) = hatch_in(hands, &part, &Area::within(&part, (rim / 2.0).round() as i32 + 1), fill, seen)?;
                steps += more;
                problem = problem.or(what);
            }
        }
        *seen = hands.look()?;
    }
    if bare {
        // Once more along the rim: between pen and paint a hair of the ground shows.
        hands.stroke(ring, fill, rim + 4.0, false)?;
        *seen = hands.look()?;
        steps += 1;
    }
    Ok((steps, problem))
}

fn widened((left, top, right, bottom): (i32, i32, i32, i32), by: i32) -> Vec<Spot> {
    vec![(left - by, top - by), (right + by, top - by), (right + by, bottom + by), (left - by, bottom + by), (left - by, top - by)]
}

fn hatch_in(hands: &mut dyn Hands, ring: &[Spot], area: &Area, fill: Rgb, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let slim = (ring.iter().map(|p| p.0).max().unwrap_or(0) - ring.iter().map(|p| p.0).min().unwrap_or(0)).min(ring.iter().map(|p| p.1).max().unwrap_or(0) - ring.iter().map(|p| p.1).min().unwrap_or(0));
    let mut steps = 0;
    let before = seen.clone();
    // A pen whose width NOVA can't choose is taken for a thin one.
    let look = hands.mix(fill);
    let pen = if look.is_some() { (f64::from(slim) / 6.0).clamp(4.0, 22.0) } else { 4.0 };
    for stroke in hatch(ring, pen) {
        hands.stroke(&stroke, fill, pen, false)?;
        steps += 1;
    }
    *seen = hands.look()?;
    if let Some(look) = look {
        for stroke in gaps(area, seen, look, 4.0) {
            hands.stroke(&stroke, fill, 4.0, false)?;
            steps += 1;
        }
        *seen = hands.look()?;
    }
    let covered = match look {
        Some(look) => area.covered(seen, look),
        None => area.changed(&before, seen),
    };
    Ok((steps, (covered < 0.85).then(|| format!("only {:.0} % of a surface is filled", covered * 100.0))))
}

/// What NOVA drew last, to take it back.
struct Drawn {
    window: isize,
    /// For each shape: the canvas before it, and how many steps it took.
    shapes: Vec<(Picture, u32)>,
    after: Picture,
}

static LAST: Mutex<Option<Drawn>> = Mutex::new(None);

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
    window.process == "mspaint"
}

/// Reads what the AI wants, and where. Nothing is drawn yet.
pub fn read(input: &Value) -> Result<Job, String> {
    let mut job = head(input)?;
    // Now and then a model sends the list as text.
    let as_text = input["shapes"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
    let listed = as_text.as_ref().unwrap_or(&input["shapes"]).as_array().map_or(&[][..], Vec::as_slice);
    if listed.len() > MOST_SHAPES {
        return Err(format!("shapes: höchstens {MOST_SHAPES} auf einmal, den Rest mit dem nächsten Aufruf"));
    }
    if listed.is_empty() && job.undo == 0 && !job.clear {
        return Err("shapes ist leer: mindestens eine Form".into());
    }
    for (i, shape) in listed.iter().enumerate() {
        match read_shape(shape) {
            Ok(shape) => job.shapes.push(shape),
            Err(problem) => job.left_out.push(format!("Form {}: {problem}", i + 1)),
        }
    }
    if job.shapes.is_empty() && !listed.is_empty() {
        return Err(job.left_out.join("; "));
    }
    Ok(job)
}

/// All but the shapes.
fn head(input: &Value) -> Result<Job, String> {
    Ok(Job {
        what: input["what"].as_str().unwrap_or_default().trim().chars().take(60).collect(),
        place: place(input)?,
        undo: input["undo"].as_u64().unwrap_or(0).min(MOST_SHAPES as u64) as usize,
        clear: input["clear"].as_bool().unwrap_or(false),
        shapes: Vec::new(),
        left_out: Vec::new(),
    })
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
                        out.extend(serde_json::from_str(&raw[from..=i]).ok());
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
    result: mpsc::Receiver<Result<Done, String>>,
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);

/// Draws along while the AI writes: a picture of thirty shapes takes it many seconds, and nobody
/// wants to watch an empty canvas meanwhile.
#[derive(Default)]
pub struct Sketch {
    reader: Reader,
    shapes: Option<mpsc::Sender<Shape>>,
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
            let Some(job) = head.and_then(|value| head_in_paint(&value)) else {
                self.waits = true;
                return None;
            };
            started = Some(if job.what.is_empty() { "Zeichnet".to_string() } else { format!("Zeichnet: {}", job.what) });
            self.shapes = Some(begin(app, job));
        }
        for value in self.reader.next(raw) {
            // One that can't be read is named once the whole call is there.
            if let (Ok(shape), Some(shapes)) = (read_shape(&value), &self.shapes) {
                let _ = shapes.send(shape);
            }
        }
        started
    }
}

fn head_in_paint(value: &Value) -> Option<Job> {
    head(value).ok().filter(|job| matches!(job.place, Place::Paint(_)))
}

fn begin<R: Runtime>(app: &AppHandle<R>, job: Job) -> mpsc::Sender<Shape> {
    let (send, shapes) = mpsc::channel();
    let (tell, result) = mpsc::channel();
    *AHEAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ahead { undo: job.undo, clear: job.clear, result });
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("nova-draw".into()).spawn(move || {
        let _ = tell.send(run(&app, &job, &mut shapes.into_iter()));
    });
    if spawned.is_err() {
        abandon();
    }
    send
}

/// The AI's answer broke off: what was begun ends there.
pub fn abandon() {
    if AHEAD.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        input::stop("Die Antwort der KI ist abgebrochen.");
    }
}

/// Draws `job`, or waits for it where it began already.
pub fn finish<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<Done, String> {
    let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    // The test version's terminal: what was planned, to see later why a picture looks as it does.
    #[cfg(debug_assertions)]
    eprintln!("[NOVA] draw \"{}\" clear {} undo {}: {} shapes, left out {:?}", job.what, job.clear, job.undo, job.shapes.len(), job.left_out);
    let mut done = match ahead {
        Some(ahead) => {
            let mut done = ahead.result.recv().map_err(|_| "Das Zeichnen ist abgebrochen.")??;
            if (ahead.undo, ahead.clear) != (job.undo, job.clear) {
                done.text.push_str(" undo and clear were ignored: they have to come before shapes.");
            }
            done
        }
        None => run(app, job, &mut job.shapes.iter().cloned())?,
    };
    if !job.left_out.is_empty() {
        done.text = format!("Not drawn: {}. {}", job.left_out.join("; "), done.text);
    }
    Ok(done)
}

fn place(input: &Value) -> Result<Place, String> {
    let windows = pc::windows();
    let target = |w: &pc::WindowInfo| pc::Target { hwnd: w.hwnd, pid: w.pid, label: format!("{} ({})", w.title, w.process) };
    let wanted = match input["window"].as_str().map(str::trim).filter(|w| !w.is_empty()) {
        Some(name) => pc::pick_window(&windows, name).ok(),
        None => None,
    };
    let area: Vec<f64> = input["area"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let in_paint = wanted.as_ref().is_none_or(|w| windows.iter().any(|info| info.hwnd == w.hwnd && is_paint(info)));
    if area.len() < 4 || (in_paint && wanted.is_some()) {
        if let Some(other) = wanted.filter(|_| !in_paint) {
            return Err(format!("In {} findet NOVA die Zeichenfläche nicht selbst: Es braucht area, [x, y, width, height] der freien Fläche im letzten Screenshot. Stift und Farbe vorher mit mouse wählen.", other.label));
        }
        let front = windows.iter().find(|w| w.foreground && is_paint(w)).or_else(|| windows.iter().find(|w| is_paint(w)));
        return Ok(Place::Paint(front.map(target)));
    }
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

/// Draws it, shape by shape as they come, and shows how it turned out.
fn run<R: Runtime>(app: &AppHandle<R>, job: &Job, shapes: &mut dyn Iterator<Item = Shape>) -> Result<Done, String> {
    super::take_over(app);
    #[cfg(debug_assertions)]
    let since = std::time::Instant::now();
    // The island says what NOVA draws, right over Paint's colours: they were read off the island
    // then, grass came out gray, and strokes that were there counted as lost.
    let _unseen = crate::capture::without_nova();
    crate::shell::with_com(false, || {
        let mut hands: Box<dyn Hands> = match &job.place {
            Place::Paint(Some(target)) => Box::new(paint::Paint::open(target.clone())?),
            Place::Paint(None) => Box::new(paint::Paint::open(paint::start(app)?)?),
            Place::Area(target, area) => Box::new(paint::Pen::new(target.clone(), *area)?),
        };
        let (window, canvas) = hands.canvas();
        let sheet = Sheet::on(canvas);
        let mut seen = hands.look()?;
        let mut said = Vec::new();
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|drawn| drawn.window == window);
        if job.undo > 0 {
            match take_back(&mut *hands, &mut last, job.undo, &mut seen) {
                Ok(how) => said.push(how),
                Err(why) => {
                    // Stopped halfway: the rest can still be taken back.
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = last;
                    return Err(why);
                }
            }
        }
        // The window has another size now, and the canvas looks otherwise: nothing to compare with.
        let mut drawn = last.filter(|drawn| (drawn.after.width, drawn.after.height) == (seen.small().width, seen.small().height)).unwrap_or_else(|| Drawn { window, shapes: Vec::new(), after: seen.small() });
        if job.clear {
            let before = seen.small();
            let steps = match emptied(&mut *hands, &mut seen) {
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
                said.push(if seen.blank().is_some() { "The sheet was cleared.".into() } else { "The sheet couldn't be cleared.".to_string() });
                drawn.shapes.push((before, steps));
            }
        }
        let (done, problems, stopped) = one_by_one(&mut *hands, &sheet, shapes, &mut seen, &mut drawn);
        if stopped.is_none() {
            hands.aside()?;
            seen = watch::still(&mut *hands)?;
        } else if let Ok(now) = hands.glance() {
            seen = now;
        }
        drawn.after = seen.small();
        if drawn.shapes.len() > MOST_SHAPES {
            let too_many = drawn.shapes.len() - MOST_SHAPES;
            drawn.shapes.drain(..too_many);
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(drawn);
        if let Some(why) = stopped {
            // The user took the mouse back, or the window is gone: nobody goes on after that.
            return Err(if done == 0 { why } else { format!("Nach {done} Formen angehalten: {why}") });
        }
        if done > 0 {
            said.push(format!("{done} {} drawn{}.", if done == 1 { "shape" } else { "shapes" }, if problems.is_empty() { ", every stroke checked on the canvas".to_string() } else { format!("; not right: {}", problems.join("; ")) }));
        }
        #[cfg(debug_assertions)]
        eprintln!("[NOVA] drew {done} shapes in {:?}: {}", since.elapsed(), said.join(" "));
        let (x, y, width, height) = sheet.area();
        let image = crate::capture::capture_as(x, y, width, height, SHEET.0 as u32, SHEET.1 as u32, &job.what).ok();
        said.push("The picture shows the sheet as it is now, in the coordinates of the shapes. Compare it with what was asked: is everything there, in the right place, the right way up, and does it look like it? If not, call draw once more with undo (how many of the last shapes to take back) and better shapes. If it is right, say so in a few words.".into());
        Ok(Done { text: said.join(" "), image: image.map(|shot| (shot.mime.to_string(), shot.data)) })
    })
}

/// Draws the shapes as they come. How many, what isn't right about them, and why it ended early.
fn one_by_one(hands: &mut dyn Hands, sheet: &Sheet, shapes: &mut dyn Iterator<Item = Shape>, seen: &mut Picture, drawn: &mut Drawn) -> (usize, Vec<String>, Option<String>) {
    let (mut done, mut problems) = (0usize, Vec::new());
    let mut lost = false;
    for shape in shapes {
        let before = seen.small();
        let mut counted = Counted { hands: &mut *hands, steps: 0 };
        match put(&mut counted, sheet, &shape, seen) {
            Ok((_, problem)) => {
                done += 1;
                lost = false;
                // Everything NOVA did, also what this PC hadn't shown yet when it was looked at: one
                // step too many is noticed while taking back, many that are missing stay there.
                drawn.shapes.push((before, counted.steps));
                problems.extend(problem.map(|what| format!("shape {done}: {what}")));
            }
            // One shape that didn't work out is no reason to leave a cat without a tail. If the
            // next one doesn't either, or not even the first one did, nothing will.
            Err(why) if why.starts_with(LOST) && done > 0 && !lost => {
                done += 1;
                lost = true;
                drawn.shapes.push((before, counted.steps));
                problems.push(format!("shape {done}: it isn't there"));
            }
            Err(why) => {
                // What is there of it can be taken back as well.
                if counted.steps > 0 {
                    drawn.shapes.push((before, counted.steps));
                }
                return (done, problems, Some(why));
            }
        }
    }
    (done, problems, None)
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
    *seen = watch::watch(hands, seen, watch::CHANGE, &|picture| picture.small().same_as(&drawn.after))?;
    let now = seen.small();
    if (now.width, now.height) != (drawn.after.width, drawn.after.height) {
        *last = None;
        return Ok("Nothing was taken back: the canvas has another size on the screen now, so NOVA can't tell what is its own.".into());
    }
    if !now.same_as(&drawn.after) {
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
    }

    impl Fake {
        fn new(width: i32, height: i32) -> Fake {
            let now = Picture { left: AT.0, top: AT.1, width, height, rgba: vec![255; (width * height * 4) as usize] };
            Fake { now, before: Vec::new(), lost: Vec::new(), holed: Vec::new(), strokes: 0, pours: 0, bucket: true, blind: false, after: Vec::new(), late: 0, shown: Default::default(), dot: false, pointer: None, poured: Vec::new(), off: None, taught: Vec::new(), cut: None, held: None, stopped: None }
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

        fn draw(&mut self, shapes: Value) -> Vec<(u32, Option<String>)> {
            let sheet = Sheet::on(self.canvas().1);
            let mut seen = self.look().unwrap();
            shapes.as_array().unwrap().iter().map(|shape| put(self, &sheet, &read_shape(shape).unwrap(), &mut seen).unwrap()).collect()
        }
    }

    impl Hands for Fake {
        fn mix(&self, colour: Rgb) -> Option<Rgb> {
            let known = |colour: Rgb| self.taught.iter().find(|(of, _)| *of == colour).map_or(colour, |(_, comes)| *comes);
            (!self.blind).then(|| known(COLOURS.iter().map(|(_, c)| *c).min_by(|a, b| apart(*a, colour).total_cmp(&apart(*b, colour))).unwrap()))
        }

        fn comes_out(&mut self, colour: Rgb, like: Rgb) {
            self.taught.push((colour, like));
        }

        fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, _: bool) -> Result<(), String> {
            let number = self.strokes;
            self.strokes += 1;
            if self.stopped.is_some_and(|from| number >= from) {
                return Err("Du hast die Maus übernommen.".into());
            }
            self.pointer = path.last().copied();
            let mut path = path.to_vec();
            if self.cut == Some(number) {
                let short = |from: Spot, to: Spot| (to.0 + (from.0 - to.0) / 12, to.1 + (from.1 - to.1) / 12);
                path.splice(2..3, [short(path[1], path[2]), short(path[3], path[2])]);
            }
            let path = &path[..];
            if self.lost.contains(&number) {
                return Ok(());
            }
            if self.poured.contains(&number) {
                return self.pour(path[0], colour);
            }
            self.before.push(self.now.clone());
            let colour = if self.blind { [0, 0, 0] } else { self.mix(colour).unwrap() };
            let colour = self.off.filter(|(of, _)| *of == colour).map_or(colour, |(_, comes)| comes);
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

        fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String> {
            self.pours += 1;
            self.before.push(self.now.clone());
            let (from, colour) = (self.now.at(at).unwrap(), self.mix(colour).unwrap());
            if from == colour {
                return Ok(());
            }
            let mut open = vec![(at.0 - AT.0, at.1 - AT.1)];
            while let Some((x, y)) = open.pop() {
                if self.now.at((x + AT.0, y + AT.1)) == Some(from) {
                    self.set(x, y, colour);
                    open.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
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
            let mut picture = self.shown[0].clone();
            if let Some((x, y)) = self.pointer.filter(|_| self.dot) {
                std::mem::swap(&mut self.now, &mut picture);
                (-4..=4).for_each(|dy| (-4..=4).for_each(|dx| self.set(x - AT.0 + dx, y - AT.1 + dy, [120, 120, 120])));
                std::mem::swap(&mut self.now, &mut picture);
            }
            Ok(picture)
        }

        fn glance(&mut self) -> Result<Picture, String> {
            Ok(self.now.clone())
        }

        fn clear(&mut self) -> Result<u32, String> {
            self.before.push(self.now.clone());
            self.now.rgba.fill(255);
            Ok(1)
        }

        fn canvas(&self) -> (isize, (i32, i32, i32, i32)) {
            (1, (AT.0, AT.1, AT.0 + self.now.width, AT.1 + self.now.height))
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
        let sheet = Sheet::on(fake.canvas().1);
        let mut seen = fake.look().unwrap();
        let mut drawn = Drawn { window: 1, shapes: Vec::new(), after: seen.small() };
        let said = one_by_one(fake, &sheet, &mut shapes.as_array().unwrap().iter().map(|shape| read_shape(shape).unwrap()), &mut seen, &mut drawn);
        fake.aside().unwrap();
        seen = if said.2.is_none() { watch::still(fake).unwrap() } else { fake.glance().unwrap() };
        drawn.after = seen.small();
        (drawn, seen, said)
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
        let mut drawn = Drawn { window: 1, shapes: Vec::new(), after: seen.small() };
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
            let mut drawn = Drawn { window, shapes: Vec::new(), after: seen.small() };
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
    fn a_shape_nobody_can_draw_is_left_out() {
        let job = read(&json!({ "what": "Haus", "shapes": [{ "rect": [1, 2, 3, 4] }, { "star": 5 }] })).unwrap();
        assert_eq!((job.shapes.len(), job.left_out.len()), (1, 1));
        assert!(job.left_out[0].starts_with("Form 2"));
        assert_eq!(read(&json!({ "shapes": "[{\"rect\":[1,2,3,4]}]" })).unwrap().shapes.len(), 1);
        assert!(read(&json!({ "shapes": [{ "star": 5 }] })).is_err() && read(&json!({ "what": "Haus" })).is_err());
        assert!(read(&json!({ "undo": 2 })).is_ok());
    }

    #[test]
    fn the_sheet_fits_in_the_middle_of_the_canvas() {
        let sheet = Sheet::on((100, 50, 1300, 650));
        assert_eq!((sheet.place((500.0, 300.0)), sheet.scale), ((700, 350), 1.0));
        // Its edge runs on to the canvas' edge, what lies inside stays where it is.
        assert_eq!((sheet.place((0.0, 0.0)), sheet.place((1000.0, 600.0)), sheet.place((10.0, 300.0))), ((101, 51), (1298, 648), (210, 350)));
        assert_eq!(sheet.area(), (200, 50, 1000, 600));
    }
}
