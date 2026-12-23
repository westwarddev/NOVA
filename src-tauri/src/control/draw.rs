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

use std::sync::{mpsc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Runtime};

use super::{input, may_click_at, Done, MouseAction};
use crate::agent::pc;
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
    // Of letters, as they are written in the end.
    let mut high = 0.0;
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
        let (strokes, size) = letters::write(text, at, value["size"].as_f64().unwrap_or(60.0).clamp(10.0, 500.0), SHEET);
        high = size;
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
    // Letters that were made smaller to fit need a thinner pen, or they are only blots.
    let (usual, most) = if writing { ((high / 11.0).clamp(1.5, 14.0), (high / 5.0).max(1.5)) } else { (4.0, 80.0) };
    Ok(Shape { paths, closed, line, fill, width: value["width"].as_f64().unwrap_or(usual).clamp(1.0, most) })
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
    /// Looks up pens and colours anew: something didn't work as expected.
    fn again(&mut self) -> Result<(), String>;
    /// Takes the pointer off the canvas: apps show what the pen would draw under it.
    fn aside(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// The canvas now, once the app has drawn.
    fn look(&mut self) -> Result<Picture, String>;
    /// An empty sheet. How many steps that takes to undo.
    fn clear(&mut self) -> Result<u32, String>;
    /// Its window, and what can be drawn on: left, top, right, bottom, in screen pixels.
    fn canvas(&self) -> (isize, (i32, i32, i32, i32));
}

/// How much of a stroke has to be there.
const ENOUGH: f64 = 0.9;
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
            let (count, what) = fill_in(hands, &begun_inside(ring, sheet.canvas), fill, line, hides, seen)?;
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

/// One stroke, looked at afterwards: what didn't arrive is taken back and drawn again.
fn draw_line(hands: &mut dyn Hands, path: &[Spot], colour: Rgb, width: f64, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
    let look = hands.mix(colour);
    let mut tries = 0;
    loop {
        tries += 1;
        hands.stroke(path, colour, width, tries > 1)?;
        let mut now = hands.look()?;
        // Between two pixels of the picture a line is shared out, however big they are on the screen.
        let own = width / hands.grain().max(1.0);
        let mut share = arrived(path, look, own, seen, &now);
        if share < ENOUGH {
            // Maybe the app is only slow to show it.
            input::pause(Duration::from_millis(90))?;
            now = hands.look()?;
            share = arrived(path, look, own, seen, &now);
        }
        // White on white is a step to undo as well, though nobody sees it.
        let changed = share >= ENOUGH || now.differing(seen) > 0;
        if share >= ENOUGH || tries == 3 {
            *seen = now;
            if share < NOTHING {
                return Err(format!("Auf der Zeichenfläche kommt kein Strich an ({:.0} % nach {tries} Versuchen). Vielleicht liegt etwas darüber, oder dort ist gerade ein anderes Werkzeug aktiv.", share * 100.0));
            }
            return Ok((u32::from(changed), (share < ENOUGH).then(|| format!("only {:.0} % of a stroke is there", share * 100.0))));
        }
        // Undo only what is there to undo: the step before belongs to another shape.
        if changed {
            hands.undo(1)?;
        }
        hands.again()?;
        *seen = hands.look()?;
    }
}

/// Looks until the canvas is as it should be, or until nothing changes any more: a busy PC shows
/// what was drawn a good while later.
fn look_until(hands: &mut dyn Hands, good: &dyn Fn(&Picture) -> bool) -> Result<Picture, String> {
    let mut now = hands.look()?;
    let (mut looks, mut same) = (0, 0);
    while !good(&now) && looks < 25 && same < 7 {
        input::pause(Duration::from_millis(70))?;
        let next = hands.look()?;
        same = if next.differing(&now) > 0 { 0 } else { same + 1 };
        looks += 1;
        now = next;
    }
    Ok(now)
}

/// Fills a closed outline: its rim with the pen, the inside from the bucket, or with the pen where
/// the paint would run out. `outline`: how thick the one is that comes on top; `hides`: thick enough
/// to hide the soft edge between rim and paint.
fn fill_in(hands: &mut dyn Hands, ring: &[Spot], fill: Rgb, outline: Option<f64>, hides: bool, seen: &mut Picture) -> Result<(u32, Option<String>), String> {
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
                *seen = look_until(hands, &full)?;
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
    let rim = path.as_deref().unwrap_or(ring);
    let (more, what) = draw_line(hands, rim, fill, pen, seen)?;
    steps += more;
    problem = problem.or(what);
    // Some apps have a pen that stays as it is, whatever NOVA wants.
    let real = pixels::pen(rim, &before, seen);
    let fixed = real.map(|(_, real)| real).filter(|real| (real - pen).abs() > (pen * 0.35).max(2.5));
    // What the rim doesn't cover, and what of it will show under the outline that comes on top.
    let within = (fixed.unwrap_or(pen) / 2.0 + if path.is_some() { fine / 2.0 - over } else { 0.0 }).round() as i32 + 1;
    let area = Area::within(ring, within);
    let shows = Area::within(ring, within.max(line.map_or(0, |line| (line / 2.0).ceil() as i32)));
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
        let now = look_until(hands, &hit)?;
        let changed = now.differing(seen) > 0;
        let ran_out = |now: &Picture, before: &Picture| now.spilled(before, look, (left - 6, top - 6, right + 6, bottom + 6)) > 40;
        if ran_out(&now, seen) {
            // It did run out: back, and by hand.
            hands.undo(1)?;
            *seen = look_until(hands, &|now| !ran_out(now, seen))?;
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
    // A pen that stays as it is may have drawn a rim as thick as the outline: that hides nothing.
    if !line.is_some_and(|line| !fixed.is_some_and(|pen| pen + 1.0 >= line)) {
        // Once more along the rim: between pen and paint a hair of the ground shows.
        let whole = |pen: f64| inside.inset(pen / 2.0 - over).filter(|path| inside.has_tips(path, pen / 2.0)).map(|path| vec![(path, pen)]);
        // At the edge of the canvas half of the pen is outside: a thinner one doesn't get there.
        let mut paths = whole(fine * 2.0).or_else(|| whole(fine * 1.5).filter(|_| inside.at_the_edge(0.0).is_empty())).unwrap_or_else(|| inside.insets(fine));
        if paths.is_empty() {
            paths.push((ring.to_vec(), fine + 1.0));
        }
        for (path, pen) in paths {
            hands.stroke(&path, fill, pen, false)?;
            steps += 1;
        }
        *seen = hands.look()?;
    } else {
        // There the outline doesn't hide it.
        let wide = (pen + 4.0).max(fine * 2.0);
        for path in inside.at_the_edge(wide / 2.0) {
            hands.stroke(&path, fill, wide, false)?;
            steps += 1;
            *seen = hands.look()?;
        }
    }
    // Of a small star that last stroke filled the rest, or the outline hides it.
    Ok((steps, problem.or(bare.filter(|_| shows.covered(seen, look) < 0.85))))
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
    *seen = look_until(hands, &|now| area.covered(now, look) >= 0.9)?;
    for stroke in gaps(area, seen, look, fine) {
        hands.stroke(&stroke, fill, fine, false)?;
        steps += 1;
    }
    *seen = hands.look()?;
    let covered = area.covered(seen, look);
    // Of a hair there is no inside to speak of.
    Ok((steps, (covered < 0.85 && area.size() > 40).then(|| format!("only {:.0} % of a surface is filled", covered * 100.0))))
}

/// What NOVA drew last, to take it back.
struct Drawn {
    window: isize,
    canvas: (i32, i32, i32, i32),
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
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|drawn| drawn.window == window && drawn.canvas == canvas);
        if job.undo > 0 {
            said.push(take_back(&mut *hands, &mut last, job.undo, &mut seen)?);
        }
        let mut drawn = last.unwrap_or_else(|| Drawn { window, canvas, shapes: Vec::new(), after: seen.small() });
        if job.clear && seen.blank().is_none() {
            let before = seen.small();
            let steps = hands.clear()?;
            hands.aside()?;
            seen = hands.look()?;
            // Paint takes a moment to let go of the selection's frame.
            for _ in 0..8 {
                if seen.blank().is_some() {
                    break;
                }
                input::pause(Duration::from_millis(80))?;
                seen = hands.look()?;
            }
            said.push(if seen.blank().is_some() { "The sheet was cleared.".into() } else { "The sheet couldn't be cleared.".to_string() });
            drawn.shapes.push((before, steps));
        }
        let (mut done, mut problems) = (0usize, Vec::new());
        let mut stopped = None;
        for shape in shapes {
            let before = seen.small();
            match put(&mut *hands, &sheet, &shape, &mut seen) {
                Ok((steps, problem)) => {
                    done += 1;
                    drawn.shapes.push((before, steps));
                    problems.extend(problem.map(|what| format!("shape {done}: {what}")));
                }
                Err(why) => {
                    stopped = Some(why);
                    break;
                }
            }
        }
        if stopped.is_none() {
            hands.aside()?;
            seen = hands.look()?;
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
        if done > 0 && matches!(job.place, Place::Area(..)) {
            said.push("The pen in hand here keeps its colour and width, so only surfaces of its own colour were filled; of all others there is the outline. That is as intended: don't draw them again because of it.".into());
        }
        #[cfg(debug_assertions)]
        eprintln!("[NOVA] drew {done} shapes in {:?}: {}", since.elapsed(), said.join(" "));
        let (x, y, width, height) = sheet.area();
        let image = crate::capture::capture_as(x, y, width, height, SHEET.0 as u32, SHEET.1 as u32, &job.what).ok();
        said.push("The picture shows the sheet as it is now, in the coordinates of the shapes. Compare it with what was asked: is everything there, in the right place, the right way up, and does it look like it? If not, call draw once more with undo (how many of the last shapes to take back) and better shapes. If it is right, say so in a few words.".into());
        Ok(Done { text: said.join(" "), image: image.map(|shot| (shot.mime.to_string(), shot.data)) })
    })
}

/// Takes back the last `count` shapes, but nothing the user did since.
fn take_back(hands: &mut dyn Hands, last: &mut Option<Drawn>, count: usize, seen: &mut Picture) -> Result<String, String> {
    let Some(drawn) = last.as_mut().filter(|drawn| !drawn.shapes.is_empty()) else {
        return Ok("There is nothing of NOVA's to take back here.".into());
    };
    hands.aside()?;
    *seen = hands.look()?;
    if !seen.small().same_as(&drawn.after) {
        *last = None;
        return Ok("Nothing was taken back: the canvas was changed since, and undo would take back the user's own work.".into());
    }
    let from = drawn.shapes.len().saturating_sub(count);
    let gone = drawn.shapes.split_off(from);
    let steps: u32 = gone.iter().map(|(_, steps)| steps).sum();
    let goal = &gone[0].0;
    // The last ones singly: a step that nobody sees may not have been one, and apps count
    // otherwise now and then.
    let quick = steps.saturating_sub(3);
    hands.undo(quick)?;
    *seen = hands.look()?;
    let mut undone = quick;
    while !seen.small().same_as(goal) && undone < steps + 5 {
        hands.undo(1)?;
        *seen = hands.look()?;
        undone += 1;
    }
    drawn.after = seen.small();
    let back = seen.small().same_as(goal);
    if let Some((_, before)) = drawn.shapes.last_mut() {
        *before += steps.saturating_sub(undone);
    }
    Ok(if back { format!("The last {} taken back, the sheet is as it was before.", if gone.len() == 1 { "shape was".to_string() } else { format!("{} shapes were", gone.len()) }) } else { "Undo didn't bring the sheet back to how it was; look at the picture.".into() })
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
        /// After pouring the canvas looks as before this many times.
        late: usize,
        shown: Option<(usize, Picture)>,
    }

    impl Fake {
        fn new(width: i32, height: i32) -> Fake {
            let now = Picture { left: AT.0, top: AT.1, width, height, rgba: vec![255; (width * height * 4) as usize] };
            Fake { now, before: Vec::new(), lost: Vec::new(), holed: Vec::new(), strokes: 0, pours: 0, bucket: true, blind: false, soft: false, fixed: None, late: 0, shown: None }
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
            (!self.blind).then(|| COLOURS.iter().map(|(_, c)| *c).min_by(|a, b| apart(*a, colour).total_cmp(&apart(*b, colour))).unwrap())
        }

        fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, _: bool) -> Result<(), String> {
            let number = self.strokes;
            self.strokes += 1;
            assert!(width >= 1.0, "a pen {width} pixels wide");
            let width = self.fixed.unwrap_or(width);
            if self.lost.contains(&number) {
                return Ok(());
            }
            self.before.push(self.now.clone());
            let colour = if self.blind { [0, 0, 0] } else { self.mix(colour).unwrap() };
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
            self.shown = Some((self.late, self.now.clone()));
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
                if let Some(before) = self.before.pop() {
                    self.now = before;
                }
            }
            Ok(())
        }

        fn again(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn look(&mut self) -> Result<Picture, String> {
            if let Some((left, old)) = self.shown.take().filter(|(left, _)| *left > 0) {
                self.shown = Some((left - 1, old.clone()));
                return Ok(old);
            }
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
                let mut fake = Fake::new((1000.0 * scale) as i32, (600.0 * scale) as i32);
                fake.soft = true;
                let drawn = fake.draw(json!([shape]));
                assert!(drawn[0].1.is_none() && drawn[0].0 <= most && drawn[0].0 as usize == fake.before.len(), "{shape} at {scale}: {drawn:?}");
                let ring = Sheet::on(fake.canvas().1).path(&read_shape(&shape).unwrap().paths[0]);
                let area = Area::within(&ring, 0);
                assert!(Area::within(&ring, 1).bare(&fake.now, named("red")) <= 2, "{shape} at {scale}: {} bare", Area::within(&ring, 1).bare(&fake.now, named("red")));
                // And it is no bigger than it was meant to be.
                let red = (0..fake.now.width * fake.now.height).map(|i| (AT.0 + i % fake.now.width, AT.1 + i / fake.now.width)).filter(|spot| fake.now.at(*spot).is_some_and(|c| apart(c, named("red")) < 60.0));
                let far = red.filter(|spot| !area.has(*spot)).map(|spot| ring.windows(2).map(|p| pixels::aside(spot, p[0], p[1])).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
                assert!(far <= 3.0, "{shape} at {scale}: {far} beyond its outline");
            }
        }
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
            let bare: Vec<_> = middle.filter(|spot| fake.now.at(*spot).is_some_and(|c| apart(c, named("red")) > 60.0)).collect();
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
            let mut fake = Fake::new(1000, 600);
            fake.soft = true;
            let mut shape = shape.clone();
            (shape["fill"], shape["color"], shape["width"]) = (json!("red"), json!("blue"), json!(width));
            let drawn = fake.draw(json!([shape]));
            assert!(drawn[0].1.is_none(), "{shape}: {drawn:?}");
            let ring = Sheet::on(fake.canvas().1).path(&read_shape(&shape).unwrap().paths[0]);
            let inside = Inside::of(&ring, fake.canvas().1);
            for spot in (0..600_000).map(|i| (AT.0 + i % 1000, AT.1 + i / 1000)) {
                let (now, far) = (fake.now.at(spot).unwrap(), ring.windows(2).map(|p| pixels::aside(spot, p[0], p[1])).fold(f64::MAX, f64::min));
                if far > width.max(2.0) / 2.0 + 1.0 {
                    if inside.has(spot) {
                        assert!(apart(now, named("red")) < 40.0 || far < width / 2.0 + 1.5, "{shape}: {now:?} at {spot:?}");
                    } else {
                        assert!(apart(now, named("white")) < 40.0, "{shape}: {now:?} at {spot:?}");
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
        let mut drawn = Drawn { window: 1, canvas: fake.canvas().1, shapes: Vec::new(), after: seen.small() };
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
            let mut drawn = Drawn { window, canvas, shapes: Vec::new(), after: seen.small() };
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
            { "rect": [1200, 100, 50, 50], "fill": "red", "color": "black" },
        ]));
        assert!(drawn.iter().all(|(_, problem)| problem.is_none()) && drawn[3].0 == 0, "{drawn:?}");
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
