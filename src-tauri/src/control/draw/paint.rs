//! The hands that draw: in Paint with its own pens, bucket and colours, found through UI
//! Automation in any language Windows speaks, or with the pen that is chosen in another app.

use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::pixels::{apart, Picture, Rgb, Spot};
use super::Hands;
use crate::agent::pc::{self, Control, Target};
use crate::control::input::{self, Pace};
use crate::faultlog;

type Rect = (i32, i32, i32, i32);

/// Straight on it is one jump after the other, between which Paint draws the line itself
/// (straighter than many small steps would be); slowly when that was too fast.
const QUICK: Pace = Pace { speed: 14.0, turn: Duration::from_millis(18), way: WAY };
const CALM: Pace = Pace { speed: 0.9, turn: Duration::from_millis(48), way: WAY };
/// The same in Paint: what gets lost there is a corner, and going round a whole sky at a snail's
/// pace took seconds.
const SLOW: Pace = Pace { speed: 2.4, ..CALM };
/// In an app NOVA doesn't know: a web page takes in less at once.
const EVEN: Pace = Pace { speed: 2.4, turn: Duration::from_millis(18), way: WAY };
/// To the beginning of a stroke: onto the canvas the pointer comes like a hand. From one stroke to
/// the next it needn't, there are a hundred of them in a picture.
const WAY: Duration = Duration::from_millis(60);
const NEXT: Duration = Duration::from_millis(12);
/// So long before a stroke Paint gets a tool or a colour (20 more pass until the pen goes down).
const TOOL: Duration = Duration::from_millis(16);
/// Paint takes a new width a picture or two later; a stroke begun before is drawn with the old one,
/// and a filled surface gets stripes.
const WIDTH: Duration = Duration::from_millis(40);
/// Until the app has drawn what it was told.
const DRAWN: Duration = Duration::from_millis(34);
/// How long an app may take to say what is in its window.
const PATIENCE: Duration = Duration::from_millis(2500);
/// Until a Paint that just opened shows its canvas: on a slow PC that takes a while.
const LOADED: Duration = Duration::from_secs(8);
/// How long a notification may hang over the canvas.
const NOTIFIED: Duration = Duration::from_secs(6);
/// Smaller than this the canvas is no fun: Paint gets the whole screen.
const WIDE: i32 = 820;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Bucket,
}

/// Where things are in Paint's window, by their place in the list of its controls. The places
/// belong to that one list: a button that is off isn't in it, so once there is something to undo
/// all that follows moves on by one. Whoever takes a new list takes new places with it.
struct Found {
    canvas: Rect,
    /// The canvas itself in the list. (The classic Paint's is a window of its own.)
    sheet: Option<usize>,
    /// The part of the window the canvas scrolls in.
    view: Option<Rect>,
    /// None: the tools are folded away or hidden, and what is in hand draws.
    brush: Option<usize>,
    pencil: Option<usize>,
    bucket: Option<usize>,
    size: Option<usize>,
    opacity: Option<usize>,
    undo: Option<usize>,
    fit: Option<usize>,
    /// Brings back tools that hide by themselves.
    reveal: Option<usize>,
    /// "Colour 1", what pens and bucket draw with.
    first: Option<usize>,
    colours: Vec<usize>,
    /// The canvas in its own pixels ("1152 × 648px").
    own: Option<(i32, i32)>,
}

impl Found {
    /// Tools or colours are missing: the window is too narrow for them, they are hidden, or Paint
    /// is still putting them there.
    fn lacking(&self) -> bool {
        self.brush.is_none() || self.bucket.is_none() || self.colours.is_empty()
    }

    /// Takes a tool in hand.
    fn hold(&self, controls: &[Control], at: usize) -> Result<(), String> {
        // The brush says it is chosen while Paint still holds the selection frame or the bucket,
        // and choosing it changes nothing: only pressing it does. Pencil and bucket are switches: a
        // second press would put them away.
        if controls[at].kind == "radio" || (Some(at) == self.brush && Some(at) != self.pencil) { controls[at].press() } else { controls[at].switch_on() }
    }
}

/// What the page tells NOVA about one control, without the way to press it.
struct Seen<'a> {
    kind: &'a str,
    name: &'a str,
    id: &'a str,
    rect: Rect,
}

impl Seen<'_> {
    fn named(&self, words: &[&str]) -> bool {
        let name = self.name.to_lowercase();
        words.iter().any(|word| name.starts_with(word))
    }
}

/// About the same size, whatever the screen's scaling makes of it.
fn alike(a: Rect, b: Rect) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() * 5 <= a.max(b);
    near(a.2, b.2) && near(a.3, b.3)
}

fn square((_, _, w, h): Rect) -> bool {
    w > 0 && h > 0 && (w - h).abs() * 5 <= w.max(h)
}

/// Finds everything by ids, kinds and order, not by words: those change with the language. Where an
/// id is missing (another version of Paint), by what is next to what.
fn find(controls: &[Seen]) -> Option<Found> {
    let by_id = |id: &str| controls.iter().position(|c| c.id == id);
    let area = |i: usize| i64::from(controls[i].rect.2) * i64::from(controls[i].rect.3);
    let scroller = by_id("scrollViewer");
    // An open menu or a hint comes first in the list and may have an "image" as well: the canvas
    // is the big one.
    let sheet = (0..controls.len()).filter(|i| controls[*i].id == "image").max_by_key(|i| area(*i)).or_else(|| {
        let scroller = scroller?;
        (scroller + 1..controls.len()).find(|i| controls[*i].kind.is_empty() && inside(controls[*i].rect, controls[scroller].rect) && area(*i) * 12 > area(scroller))
    })?;
    let view = scroller.map(|at| controls[at].rect);
    let mut found = tools(controls);
    if let Some(brush) = by_id("BrushesSplitButton") {
        found.brush = Some(brush);
    }
    // Upright beside the canvas: how thick, below it how opaque. (The zoom's lies in the bar below.)
    let mut sliders: Vec<usize> = (0..controls.len()).filter(|i| controls[*i].kind == "slider" && controls[*i].id != "ZoomSliderControl" && controls[*i].rect.3 > controls[*i].rect.2).collect();
    sliders.sort_by_key(|i| (controls[*i].rect.1, *i));
    let status = by_id("CanvasSizeTextBlock");
    let own = status.and_then(|at| own_pixels(controls[at].name));
    let fit = status.and_then(|at| (at + 1..controls.len()).take(3).find(|i| controls[*i].kind == "button")).or_else(|| controls.iter().position(|c| c.kind == "button" && c.named(&["an fenstergröße", "an fenster", "fit to window"])));
    (found.canvas, found.sheet, found.view) = (controls[sheet].rect, Some(sheet), view);
    (found.size, found.opacity, found.own, found.fit) = (sliders.first().copied(), sliders.get(1).copied(), own, fit);
    Some(found)
}

/// The classic Paint of Windows 10 has no ids at all, and its canvas is a window of its own.
fn find_classic(controls: &[Seen], (canvas, view): (Rect, Rect)) -> Found {
    let mut found = tools(controls);
    (found.canvas, found.view) = (canvas, Some(view));
    found.own = controls.iter().filter(|c| c.name.contains('×')).find_map(|c| own_pixels(c.name));
    found
}

/// The pens, the bucket and the colours, wherever they are.
fn tools(controls: &[Seen]) -> Found {
    let by_id = |id: &str| controls.iter().position(|c| c.id == id);
    let named = |words: &[&str]| controls.iter().position(|c| matches!(c.kind, "button" | "radio") && c.named(words));
    let pencil = by_id("PencilTool").or_else(|| six(controls)).or_else(|| named(&["bleistift", "stift", "pencil"]));
    // Right next to the pencil: the bucket. (Then text, eraser, picker, magnifier: where there is no
    // bucket, the next one isn't it.)
    let bucket = pencil.and_then(|at| {
        let (x, y, w, h) = controls[at].rect;
        (at + 1..controls.len()).find(|i| matches!(controls[*i].kind, "button" | "radio")).filter(|i| {
            let next = controls[*i].rect;
            alike(next, controls[at].rect) && (next.0 - x).abs() < w * 2 && (next.1 - y).abs() < h * 2
        })
    });
    let brush = named(&["pinsel", "brush"]).or(pencil);
    // "Colour 1" and "Colour 2", in whatever language; else the upper one of the round buttons
    // right of the brush.
    let title = |i: usize| controls[i].name.split(':').next().unwrap_or_default().trim();
    let other = |i: usize| title(i).replace('1', "2");
    let pair = |kind: &str| (0..controls.len()).find(|i| controls[*i].kind == kind && title(*i).contains('1') && (i + 1..controls.len().min(i + 12)).any(|j| controls[j].kind == kind && title(j) == other(*i)));
    let first = pair("radio").or_else(|| {
        let right = |rect: Rect| brush.is_none_or(|brush| rect.0 >= controls[brush].rect.0 + controls[brush].rect.2);
        (0..controls.len()).filter(|i| controls[*i].kind == "radio" && Some(*i) != brush && square(controls[*i].rect) && right(controls[*i].rect)).min_by_key(|i| (controls[*i].rect.1, *i))
    }).or_else(|| pair("button"));
    // The palette after them: small ones of the same size, the first such group. (Shapes come before,
    // layers later, and the button to edit colours stands alone.)
    let colours: Vec<usize> = first.map_or(Vec::new(), |first| {
        let second = (first + 1..controls.len()).find(|i| controls[*i].kind == controls[first].kind && title(*i) == other(first)).unwrap_or(first);
        let swatches = |kinds: &[&str]| -> Vec<usize> {
            let all: Vec<usize> = (second + 1..controls.len()).filter(|i| kinds.contains(&controls[*i].kind) && square(controls[*i].rect)).collect();
            let like = |one: usize| -> Vec<usize> {
                let (kind, size) = (controls[one].kind, controls[one].rect);
                all.iter().copied().filter(|i| controls[*i].kind == kind && alike(controls[*i].rect, size) && (controls[*i].rect.1 - size.1).abs() < size.3 * 5).collect()
            };
            all.iter().map(|one| like(*one)).find(|found| found.len() >= 3).unwrap_or_default()
        };
        let items = swatches(&["item"]);
        if items.is_empty() { swatches(&["button", "checkbox", "cell"]) } else { items }
    });
    // With the keyboard it goes in every language; the button is quicker.
    let undo = named(&["rückgängig", "undo", "annuler", "deshacer", "annulla", "desfazer", "ongedaan", "cofnij"]);
    let reveal = controls.iter().position(|c| c.kind == "button" && c.named(&["symbolleiste anzeigen", "symbolleiste einblenden", "show toolbar", "show the toolbar"]));
    Found { canvas: (0, 0, 0, 0), sheet: None, view: None, brush, pencil, bucket, size: None, opacity: None, undo, fit: None, reveal, first, colours, own: None }
}

/// The first of six buttons of the same size in two rows of three: pencil, bucket, text, then
/// eraser, picker, magnifier.
fn six(controls: &[Seen]) -> Option<usize> {
    let buttons: Vec<usize> = (0..controls.len()).filter(|i| matches!(controls[*i].kind, "button" | "radio")).collect();
    buttons.windows(6).find(|six| {
        let rect = |i: usize| controls[six[i]].rect;
        let (w, h) = (rect(0).2, rect(0).3);
        let hair = |a: i32, b: i32| (a - b).abs() * 4 <= w;
        w > 0 && h > 0
            && (1..6).all(|i| alike(rect(i), rect(0)))
            && (0..3).all(|i| hair(rect(i).1, rect(0).1) && hair(rect(i + 3).1, rect(3).1) && hair(rect(i + 3).0, rect(i).0))
            && (1..3).all(|i| rect(i).0 > rect(i - 1).0)
            && rect(3).1 > rect(0).1
    }).map(|six| six[0])
}

fn inside(a: Rect, b: Rect) -> bool {
    const HAIR: i32 = 2;
    a.2 > 0 && a.3 > 0 && a.0 >= b.0 - HAIR && a.1 >= b.1 - HAIR && a.0 + a.2 <= b.0 + b.2 + HAIR && a.1 + a.3 <= b.1 + b.3 + HAIR
}

/// "1152 × 648px" in pixels. Whoever told Paint to measure in centimetres or inches reads
/// "30,48 × 17,15cm" there.
fn own_pixels(text: &str) -> Option<(i32, i32)> {
    const DOTS_PER_INCH: f64 = 96.0;
    let text = text.to_lowercase();
    let whole = text.contains("px") || !text.contains([',', '.']);
    let number = |side: &str| -> Option<f64> {
        let digits: String = side.chars().filter_map(|c| match c {
            '0'..='9' => Some(c),
            ',' | '.' if !whole => Some('.'),
            _ => None,
        }).collect();
        digits.parse().ok()
    };
    let (width, height) = text.split_once(['×', 'x', '*']).or_else(|| text.trim().split_once(' '))?;
    let unit = if whole { 1.0 } else if text.contains("cm") { DOTS_PER_INCH / 2.54 } else { DOTS_PER_INCH };
    let size = ((number(width)? * unit).round() as i32, (number(height)? * unit).round() as i32);
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// The same colours in a new list of controls. None: they aren't the same any more.
fn renewed(colours: &[(Rgb, usize)], before: &[usize], now: &[usize]) -> Option<Vec<(Rgb, usize)>> {
    if before.len() != now.len() {
        return None;
    }
    colours.iter().map(|(look, at)| Some((*look, now[before.iter().position(|known| known == at)?]))).collect()
}

/// The buttons of a question Paint asks above its canvas ("Speichern", "Nicht speichern"): nothing
/// can be drawn then. The two halves of a tool with a menu have the same ids, but lie above.
fn question(controls: &[Seen], view: Option<Rect>) -> Option<String> {
    let view = view?;
    let answers: Vec<&Seen> = controls.iter().filter(|c| c.kind == "button" && matches!(c.id, "PrimaryButton" | "SecondaryButton" | "CloseButton") && !c.name.trim().is_empty() && inside(c.rect, view)).collect();
    let row: Vec<&str> = answers.iter().filter(|c| (c.rect.1 - answers[0].rect.1).abs() < 6).map(|c| c.name.trim()).collect();
    (row.len() >= 2).then(|| row.iter().map(|name| format!("„{name}“")).collect::<Vec<_>>().join(", "))
}

/// Paint has three handles to pull the canvas bigger: right, below and in the corner between. A
/// stroke that began there would change the picture's size, so it begins at its other end.
fn off_the_handles(path: &[Spot], (left, top, width, height): Rect) -> Vec<Spot> {
    const REACH: i32 = 12;
    let (right, bottom) = (left + width, top + height);
    let handles = [(right, top + height / 2), (left + width / 2, bottom), (right, bottom)];
    let held = |spot: Spot| handles.iter().any(|(x, y)| (spot.0 - x).abs() <= REACH && (spot.1 - y).abs() <= REACH);
    let mut path = path.to_vec();
    if path.len() < 2 || !held(path[0]) {
        return path;
    }
    if path.first() == path.last() {
        // An outline can begin at any of its corners.
        path.pop();
        if let Some(clear) = path.iter().position(|spot| !held(*spot)) {
            path.rotate_left(clear);
        }
        path.push(path[0]);
    } else if !held(path[path.len() - 1]) {
        path.reverse();
    }
    path
}

/// What of the canvas can be drawn on: not below the sliders that float over its left edge.
fn free(canvas: Rect, view: Option<Rect>, sliders: &[Rect]) -> (i32, i32, i32, i32) {
    let (mut left, mut top, mut right, mut bottom) = (canvas.0, canvas.1, canvas.0 + canvas.2, canvas.1 + canvas.3);
    if let Some((x, y, w, h)) = view {
        (left, top, right, bottom) = (left.max(x), top.max(y), right.min(x + w), bottom.min(y + h));
    }
    for (x, y, w, h) in sliders {
        // The bar they stand in is a little wider than they are.
        let room = (w * 7 / 16).max(14);
        if x + w + room > left && *x < left + (right - left) / 4 && *y < bottom && y + h > top {
            left = x + w + room;
        }
    }
    (left, top, right, bottom)
}

pub struct Paint {
    target: Target,
    controls: Vec<Control>,
    found: Found,
    canvas: (i32, i32, i32, i32),
    /// The colours of the palette, as they look on the screen, and where they are in `controls`.
    colours: Vec<(Rgb, usize)>,
    colour: Option<usize>,
    tool: Option<Tool>,
    width: Option<i32>,
    /// How often in a row something had to be looked up anew because a stroke didn't arrive.
    doubt: u32,
    /// The pencil draws: whatever brush was chosen last (airbrush, watercolour), it doesn't arrive.
    plain: bool,
    /// The width the keyboard has set, where there is no slider for it.
    keyed: Option<i32>,
    /// The undo button was looked for and isn't there: the keyboard does it.
    no_undo: bool,
    /// Paint tells nothing about itself: the canvas was found by looking, and there is nothing to
    /// look up.
    blind: bool,
    pace: Pace,
    /// How long this Paint takes until a new tool or colour is in hand, beyond the usual.
    settles: Duration,
    /// From then on Paint has in hand what was chosen last. The pointer is on its way meanwhile.
    due: Instant,
    /// The last stroke came too soon for its tool or colour; it needn't be slower for that.
    soon: bool,
    /// Colours that come out otherwise than the palette shows them, and how.
    taught: Vec<(Rgb, Rgb)>,
}

impl Paint {
    /// Paint in front, its canvas as big as it fits, a round brush in hand.
    pub fn open(target: Target) -> Result<Paint, String> {
        unasked(&target)?;
        pc::window_action(&target, pc::WindowVerb::Focus)?;
        let mut blind = false;
        let (mut controls, mut found) = match look_around(&target, LOADED) {
            Ok(all) => all,
            Err(problem) => {
                input::check()?;
                // It can still be drawn on, with what is in hand there.
                blind = true;
                (Vec::new(), by_eye(&target).ok_or(problem)?)
            }
        };
        if !blind && corners(&found).into_iter().any(|spot| menu_at(&target, spot)) {
            // Its controls came first in the list, too.
            shut(&target)?;
            (controls, found) = look_around(&target, LOADED)?;
        }
        let narrow = |found: &Found| found.view.unwrap_or(found.canvas).2 < WIDE;
        if found.lacking() && !narrow(&found) && !blind {
            // It just opened and isn't done yet, or the tools hide until they are asked for.
            (controls, found) = complete(&target, (controls, found), Duration::from_millis(900))?;
        }
        if (found.lacking() || narrow(&found) || !uncovered(&target, &found)) && !win::maximized(target.hwnd) && !blind {
            pc::window_action(&target, pc::WindowVerb::Maximize)?;
            input::pause(Duration::from_millis(350))?;
            (controls, found) = complete(&target, look_around(&target, LOADED)?, Duration::from_millis(1800))?;
        }
        // Whatever tool was in hand: with the brush come the sliders for how thick and how opaque.
        if let Some(brush) = found.brush {
            let _ = found.hold(&controls, brush);
        }
        // The whole canvas in view, or a line would run out of what is there to see.
        if let Some(fit) = found.fit {
            let _ = controls[fit].press();
        }
        if !blind {
            settled(&target, &controls, &found)?;
            // Every tool has its own sliders, and the canvas is somewhere else now. On a slow PC
            // both may still be on their way.
            let until = Instant::now() + Duration::from_millis(1000);
            loop {
                (controls, found) = look_around(&target, LOADED)?;
                let there = found.size.is_some() || found.brush.is_none() || found.sheet.is_none();
                if (there && sheet_now(&target, &controls, &found) == Some(found.canvas)) || Instant::now() > until {
                    break;
                }
                input::pause(Duration::from_millis(80))?;
            }
        }
        let sliders: Vec<Rect> = [found.size, found.opacity].into_iter().flatten().map(|i| controls[i].rect).collect();
        let mut canvas = free(found.canvas, found.view, &sliders);
        if found.sheet.is_none() && !blind {
            // The classic canvas has its handles inside its own window.
            const HANDLES: i32 = 7;
            canvas = (canvas.0 + HANDLES, canvas.1 + HANDLES, canvas.2 - HANDLES, canvas.3 - HANDLES);
        }
        if canvas.2 - canvas.0 < 80 || canvas.3 - canvas.1 < 60 {
            return Err("Die Zeichenfläche in Paint ist nicht zu sehen.".into());
        }
        let colours = palette(&controls, &found.colours);
        let mut paint = Paint { target, controls, found, canvas, colours, colour: None, tool: None, width: None, doubt: 0, plain: false, keyed: None, no_undo: false, blind, pace: QUICK, settles: Duration::ZERO, due: Instant::now(), soon: false, taught: Vec::new() };
        paint.ready();
        paint.report("Paint gefunden");
        Ok(paint)
    }

    /// What was found in this Paint, for the log: its versions differ, and so do its languages.
    fn report(&self, when: &str) {
        let found = &self.found;
        let named = |at: Option<usize>| at.map_or("fehlt".to_string(), |i| format!("„{}“", self.controls[i].name));
        faultlog::note("Paint", || {
            format!(
                "{when} ({}): Zeichenfläche {:?} von {:?} in {:?}, eigene Größe {:?}, {}Pinsel {}, Stift {}, Eimer {}, Größe {}, Deckkraft {}, Rückgängig {}, Einpassen {}, Farbe 1 {}, {} Farben",
                win::about(self.target.hwnd, self.target.pid),
                self.canvas,
                found.canvas,
                found.view,
                found.own,
                if self.blind { "nur mit den Augen gefunden, " } else { "" },
                named(found.brush),
                named(found.pencil),
                named(found.bucket),
                named(found.size),
                named(found.opacity),
                named(found.undo),
                named(found.fit),
                named(found.first),
                self.colours.len()
            )
        });
        faultlog::note("Paint", || self.colours.iter().map(|(look, at)| format!("#{:02x}{:02x}{:02x} „{}“", look[0], look[1], look[2], self.controls[*at].name)).collect::<Vec<_>>().join(", "));
        list(&self.controls);
    }

    /// Colour 1 is the one that is chosen, and it covers fully.
    fn ready(&mut self) {
        if let Some(first) = self.found.first {
            let _ = self.controls[first].switch_on();
        }
        if let Some(opacity) = self.found.opacity {
            let _ = self.controls[opacity].set(f64::MAX);
        }
    }

    /// The colour of the palette that comes closest.
    fn nearest(&self, colour: Rgb) -> Option<(Rgb, usize)> {
        self.colours.iter().copied().min_by(|a, b| apart(a.0, colour).total_cmp(&apart(b.0, colour)))
    }

    fn pick(&mut self, colour: Rgb) -> Result<(), String> {
        let Some((look, mut at)) = self.nearest(colour).filter(|(_, at)| self.colour != Some(*at)) else { return Ok(()) };
        if self.controls[at].press().is_err() {
            // Paint has put its colours there anew.
            self.refresh()?;
            let Some((_, there)) = self.nearest(colour) else { return Ok(()) };
            at = there;
            if self.controls[at].press().is_err() {
                self.click(at)?;
            }
        }
        if self.doubt > 0 && !self.shows(look)? {
            // Colour 2 may be the one that is chosen, and Paint said nothing: with the mouse then.
            // (Where that can't get there either, the stroke shows whether it matters.)
            if let Some(first) = self.found.first {
                let _ = self.click(first).and_then(|_| self.click(at));
                input::check()?;
            }
        }
        self.colour = Some(at);
        self.takes(TOOL + self.settles);
        Ok(())
    }

    /// Paint takes so long from now on until it has that in hand.
    fn takes(&mut self, long: Duration) {
        self.due = self.due.max(Instant::now() + long);
    }

    /// Goes where a stroke begins and waits there until Paint is ready for it. At which pace it
    /// goes on: `pace`, but the pointer is there already.
    fn go(&self, (x, y): Spot, pace: Pace) -> Result<Pace, String> {
        let (left, top, right, bottom) = self.canvas;
        let on = input::cursor().is_some_and(|at| (left..right).contains(&at.0) && (top..bottom).contains(&at.1));
        let far = input::cursor().map_or(0.0, |at| f64::from(at.0 - x).hypot(f64::from(at.1 - y)));
        input::move_to(x, y, Duration::from_millis((far / 9.0) as u64).min(if on { NEXT } else { WAY }))?;
        input::pause(self.due.saturating_duration_since(Instant::now()))?;
        Ok(Pace { way: Duration::ZERO, ..pace })
    }

    /// Whether "Colour 1" has that colour now.
    fn shows(&self, look: Rgb) -> Result<bool, String> {
        let Some(first) = self.found.first else { return Ok(true) };
        let (x, y, w, h) = self.controls[first].place().unwrap_or(self.controls[first].rect);
        let middle = (x + w / 2, y + h / 2);
        for _ in 0..4 {
            input::pause(Duration::from_millis(50))?;
            if grab((middle.0, middle.1, middle.0 + 1, middle.1 + 1))?.at(middle).is_some_and(|c| apart(c, look) < 30.0) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Where a tool is in the list as it is now. None: it isn't there.
    fn place_of(&self, tool: Tool) -> Option<usize> {
        match tool {
            Tool::Brush if self.plain => self.found.pencil.or(self.found.brush),
            Tool::Brush => self.found.brush,
            Tool::Bucket => self.found.bucket,
        }
    }

    fn take(&mut self, tool: Tool) -> Result<(), String> {
        if self.tool == Some(tool) {
            return Ok(());
        }
        let missing = || if tool == Tool::Bucket { Err("In Paint fehlt das Füllwerkzeug.".to_string()) } else { Ok(()) };
        let Some(at) = self.place_of(tool) else { return missing() };
        if self.found.hold(&self.controls, at).is_err() {
            self.refresh()?;
            let Some(at) = self.place_of(tool) else { return missing() };
            if self.found.hold(&self.controls, at).is_err() {
                self.click(at)?;
            }
        }
        self.tool = Some(tool);
        self.takes(TOOL + self.settles);
        Ok(())
    }

    /// With the mouse, as a person would: for what doesn't take an order from outside. In its upper
    /// half, because below there may be the arrow that opens a menu.
    fn click(&self, at: usize) -> Result<(), String> {
        let (x, y, w, h) = self.controls[at].place().unwrap_or(self.controls[at].rect);
        let spot = (x + w / 2, y + h * 2 / 5);
        // Not for long: over the buttons it is rather something that stays.
        self.mine(spot, Duration::from_millis(600))?;
        input::trace(&[spot], QUICK)
    }

    /// As thick as so many pixels of the screen.
    fn thick(&mut self, width: f64) -> Result<(), String> {
        let wanted = (width / self.grain().max(0.05)).round().max(1.0) as i32;
        if self.width == Some(wanted) {
            return Ok(());
        }
        let set = |paint: &Paint| paint.found.size.is_some_and(|size| paint.controls[size].set(f64::from(wanted)).is_ok());
        // The slider belongs to the tool: a new tool may have brought a new one.
        let mut done = set(self);
        if !done && self.keyed.is_none() {
            self.refresh()?;
            done = set(self);
        }
        if !done && self.found.sheet.is_none() && !self.blind {
            self.key_in(wanted)?;
        }
        self.width = Some(wanted);
        self.takes(WIDTH);
        Ok(())
    }

    /// The width by keyboard, a pixel a press: the classic Paint has no slider for it, only four
    /// widths in a menu.
    fn key_in(&mut self, wanted: i32) -> Result<(), String> {
        const MOST: i32 = 50;
        let wanted = wanted.clamp(1, MOST);
        // Nobody knows how thick it is at first: down to the thinnest, and count from there.
        let steps = self.keyed.map_or(vec![("ctrl+numminus", MOST + 10), ("ctrl+numplus", wanted - 1)], |is| vec![(if is > wanted { "ctrl+numminus" } else { "ctrl+numplus" }, (is - wanted).abs())]);
        for (keys, times) in steps {
            let combo = pc::parse_combo(keys)?;
            for _ in 0..times {
                input::check()?;
                if input::foreground() != Some(self.target.hwnd) {
                    pc::window_action(&self.target, pc::WindowVerb::Focus)?;
                    if input::foreground() != Some(self.target.hwnd) {
                        return Err(format!("{} kommt nicht nach vorn.", self.target.label));
                    }
                }
                pc::press_combo(&combo)?;
                std::thread::sleep(Duration::from_millis(4));
            }
        }
        self.keyed = Some(wanted);
        Ok(())
    }

    /// Looks everything up anew. All that points into the old list goes with it.
    fn refresh(&mut self) -> Result<(), String> {
        if self.blind {
            return Ok(());
        }
        let (mut controls, mut found) = look_around(&self.target, Duration::from_secs(4))?;
        if found.lacking() && !self.found.lacking() {
            (controls, found) = complete(&self.target, (controls, found), Duration::from_millis(900))?;
        }
        let there = |found: &Found| (found.canvas.0 - self.found.canvas.0).abs() <= 3 && (found.canvas.1 - self.found.canvas.1).abs() <= 3 && (found.canvas.2 - self.found.canvas.2).abs() <= 6;
        if !there(&found) {
            // Somebody scrolled or zoomed: as it was at the beginning, or what NOVA knows about
            // places is wrong now.
            if let Some(fit) = found.fit {
                let _ = controls[fit].press();
                settled(&self.target, &controls, &found)?;
                (controls, found) = look_around(&self.target, Duration::from_secs(4))?;
            }
            if !there(&found) {
                return Err("Die Zeichenfläche in Paint hat sich verschoben.".into());
            }
        }
        let colours = renewed(&self.colours, &self.found.colours, &found.colours).unwrap_or_else(|| palette(&controls, &found.colours));
        if colours.is_empty() && !self.colours.is_empty() {
            return Err("Die Farben in Paint sind gerade nicht zu erreichen. Ist die Symbolleiste ausgeblendet?".into());
        }
        if self.tool == Some(Tool::Bucket) {
            // These are the bucket's sliders (how far it goes), not the pen's.
            (found.size, found.opacity, self.width) = (None, None, None);
        }
        let covers = self.found.opacity.is_some();
        (self.controls, self.found, self.colours, self.colour) = (controls, found, colours, None);
        if let Some(opacity) = self.found.opacity.filter(|_| !covers) {
            let _ = self.controls[opacity].set(f64::MAX);
        }
        Ok(())
    }

    /// The mouse goes where Paint is, or nowhere.
    fn mine(&self, spot: Spot, patience: Duration) -> Result<(), String> {
        if menu_at(&self.target, spot) {
            shut(&self.target)?;
        }
        on_top(&self.target, spot, patience)
    }
}

impl Hands for Paint {
    fn mix(&self, colour: Rgb) -> Option<Rgb> {
        self.nearest(colour).map(|(look, _)| self.taught.iter().rev().find(|(of, _)| *of == look).map_or(look, |(_, comes)| *comes))
    }

    fn comes_out(&mut self, colour: Rgb, like: Rgb) {
        if let Some((look, _)) = self.nearest(colour) {
            self.taught.push((look, like));
        }
    }

    fn stroke(&mut self, path: &[Spot], colour: Rgb, width: f64, calm: bool) -> Result<(), String> {
        #[cfg(test)]
        let _clock = Clock(&super::tests::HAND, Instant::now());
        if !calm {
            self.doubt = 0;
        }
        let path = off_the_handles(path, self.found.canvas);
        let Some(from) = path.first() else { return Ok(()) };
        self.take(Tool::Brush)?;
        // The colour last: looking for a new slider forgets which one was chosen.
        self.thick(width)?;
        self.pick(colour)?;
        self.mine(*from, NOTIFIED)?;
        let calm = calm && !std::mem::take(&mut self.soon);
        if calm {
            // Not quite as fast any more from now on: a stroke that gets lost takes longer than ten.
            self.pace = Pace { speed: (self.pace.speed * 0.6).max(SLOW.speed), turn: (self.pace.turn * 3 / 2).min(SLOW.turn), ..self.pace };
        }
        let pace = self.go(*from, if calm { SLOW } else { self.pace })?;
        input::trace(&path, pace)
    }

    fn grain(&self) -> f64 {
        self.found.own.map_or(1.0, |(own, _)| f64::from(self.found.canvas.2) / f64::from(own.max(1)))
    }

    fn pours(&self) -> bool {
        // Without a brush to take again the bucket would stay in hand.
        self.found.bucket.is_some() && self.found.brush.is_some()
    }

    fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String> {
        self.take(Tool::Bucket)?;
        self.pick(colour)?;
        self.mine(at, NOTIFIED)?;
        let pace = self.go(at, QUICK)?;
        input::trace(&[at], pace)
    }

    fn undo(&mut self, steps: u32) -> Result<(), String> {
        if steps > 0 && self.found.undo.is_none() && !self.no_undo {
            // It was off while there was nothing to undo, and so it isn't in the list. (Where the
            // canvas has moved, undoing may be just what brings it back.)
            let _ = self.refresh();
            self.no_undo = self.found.undo.is_none();
        }
        for _ in 0..steps {
            input::check()?;
            match self.found.undo {
                Some(undo) if self.controls[undo].press().is_ok() => std::thread::sleep(Duration::from_millis(18)),
                _ => press(&self.target, "ctrl+z")?,
            }
        }
        Ok(())
    }

    fn redo(&mut self) -> Result<(), String> {
        press(&self.target, "ctrl+y")
    }

    fn too_soon(&mut self) {
        (self.settles, self.soon) = ((self.settles * 2).clamp(Duration::from_millis(80), Duration::from_millis(320)), true);
    }

    fn again(&mut self) -> Result<(), String> {
        unasked(&self.target)?;
        pc::window_action(&self.target, pc::WindowVerb::Focus)?;
        self.doubt += 1;
        // A quick stroke and a calm one got lost: the pencil always draws plainly.
        self.plain |= self.doubt >= 2 && self.found.pencil.is_some();
        (self.tool, self.colour, self.width, self.keyed) = (None, None, None, None);
        // First the pen, then the sliders: the bucket has one of its own, for something else.
        if let Some(at) = self.place_of(Tool::Brush) {
            let _ = self.found.hold(&self.controls, at);
            input::pause(Duration::from_millis(60))?;
        }
        self.refresh()?;
        if let Some(answers) = question(&seen(&self.controls), self.found.view) {
            return Err(format!("Paint fragt gerade etwas ({answers}). Erst wenn das beantwortet ist, kann NOVA zeichnen."));
        }
        self.ready();
        Ok(())
    }

    fn aside(&mut self) -> Result<(), String> {
        let (left, _, right, bottom) = self.canvas;
        input::move_to((left + right) / 2, bottom + 16, Duration::from_millis(12))
    }

    fn look(&mut self) -> Result<Picture, String> {
        #[cfg(test)]
        let _clock = Clock(&super::tests::EYES, Instant::now());
        input::pause(DRAWN)?;
        grab(self.canvas)
    }

    fn glance(&mut self) -> Result<Picture, String> {
        std::thread::sleep(DRAWN * 3);
        grab(self.canvas)
    }

    fn clear(&mut self) -> Result<u32, String> {
        if self.found.brush.is_none() {
            return Err("NOVA kommt in Paint gerade nicht an die Werkzeuge und kann das Blatt darum nicht leeren. Ist die Symbolleiste ausgeblendet?".into());
        }
        press(&self.target, "ctrl+a")?;
        press(&self.target, "delete")?;
        // Another tool lets go of the selection.
        self.tool = None;
        self.take(Tool::Brush)?;
        Ok(1)
    }

    fn canvas(&self) -> (isize, (i32, i32, i32, i32)) {
        (self.target.hwnd, self.canvas)
    }

    fn whole(&self) -> bool {
        let (left, top, width, height) = self.found.canvas;
        self.canvas == (left, top, left + width, top + height)
    }

    fn lacks(&self) -> Option<&'static str> {
        if self.found.brush.is_none() {
            Some("Paint's toolbar can't be reached (hidden, or the window is too small), so all of it was drawn with the tool and colour that were chosen there. Tell the user to show the toolbar if colours are needed; don't try again without it.")
        } else if self.colours.is_empty() {
            Some("Paint's colours can't be reached (the window is too small for them), so all of it has the colour that was chosen there. Tell the user; drawing it again changes nothing.")
        } else {
            None
        }
    }
}

/// Another app's pen: NOVA can't choose its colour or how thick it is, only where it goes.
pub struct Pen {
    target: Target,
    area: (i32, i32, i32, i32),
}

impl Pen {
    pub fn new(target: Target, area: (i32, i32, i32, i32)) -> Result<Pen, String> {
        pc::window_action(&target, pc::WindowVerb::Focus)?;
        Ok(Pen { target, area })
    }
}

impl Hands for Pen {
    fn mix(&self, _: Rgb) -> Option<Rgb> {
        None
    }

    fn stroke(&mut self, path: &[Spot], _: Rgb, _: f64, calm: bool) -> Result<(), String> {
        let Some(from) = path.first() else { return Ok(()) };
        on_top(&self.target, *from, NOTIFIED)?;
        input::trace(path, if calm { CALM } else { EVEN })
    }

    fn grain(&self) -> f64 {
        1.0
    }

    fn pours(&self) -> bool {
        false
    }

    fn pour(&mut self, _: Spot, _: Rgb) -> Result<(), String> {
        Err("Hier gibt es kein Füllwerkzeug, das NOVA kennt.".into())
    }

    fn undo(&mut self, steps: u32) -> Result<(), String> {
        (0..steps).try_for_each(|_| press(&self.target, "ctrl+z"))
    }

    fn redo(&mut self) -> Result<(), String> {
        press(&self.target, "ctrl+y")
    }

    fn again(&mut self) -> Result<(), String> {
        pc::window_action(&self.target, pc::WindowVerb::Focus)
    }

    fn look(&mut self) -> Result<Picture, String> {
        // A web page draws a little later than Paint.
        input::pause(DRAWN * 2)?;
        grab(self.area)
    }

    fn glance(&mut self) -> Result<Picture, String> {
        std::thread::sleep(DRAWN * 3);
        grab(self.area)
    }

    fn clear(&mut self) -> Result<u32, String> {
        Err("Leeren kann NOVA nur in Paint selbst. Hier geht es mit mouse oder send_input.".into())
    }

    fn canvas(&self) -> (isize, (i32, i32, i32, i32)) {
        (self.target.hwnd, self.area)
    }
}

fn press(target: &Target, keys: &str) -> Result<(), String> {
    pc::send_input(target, &[pc::parse_combo(keys)?], 1, None).map(|_| ())
}

fn grab((left, top, right, bottom): (i32, i32, i32, i32)) -> Result<Picture, String> {
    let (width, height) = (right - left, bottom - top);
    Ok(Picture { left, top, width, height, rgba: crate::capture::grab(left, top, width, height)? })
}

/// Another window may have come up over the canvas: it comes to the front again. A notification
/// stays on top of everything and goes by itself; what stays longer ends it.
fn on_top(target: &Target, (x, y): Spot, patience: Duration) -> Result<(), String> {
    let there = || input::window_at(x, y).is_some_and(|(window, _)| window == target.hwnd);
    if there() {
        return Ok(());
    }
    let until = Instant::now() + patience;
    pc::window_action(target, pc::WindowVerb::Focus)?;
    while Instant::now() < until {
        input::pause(Duration::from_millis(120))?;
        if there() {
            return Ok(());
        }
    }
    Err(format!("Über der Zeichenfläche von {} liegt ein anderes Fenster.", target.label))
}

/// Whether an open menu or a hint of the program itself lies there: a small window of its own.
fn menu_at(target: &Target, (x, y): Spot) -> bool {
    input::window_at(x, y).is_some_and(|(window, pid)| pid == target.pid && window != target.hwnd)
}

/// Closes an open menu.
fn shut(target: &Target) -> Result<(), String> {
    press(target, "esc")?;
    input::pause(Duration::from_millis(120))
}

fn seen(controls: &[Control]) -> Vec<Seen<'_>> {
    controls.iter().map(|c| Seen { kind: c.kind, name: &c.name, id: &c.id, rect: c.rect }).collect()
}

/// Paint waits for an answer in a window of its own ("Speichern unter"): it takes nothing until then.
fn unasked(target: &Target) -> Result<(), String> {
    let until = Instant::now() + Duration::from_millis(600);
    while let Some(title) = win::asks(target.hwnd) {
        if Instant::now() > until {
            return Err(format!("In Paint ist noch {} offen. Erst wenn das zu ist, kann NOVA dort zeichnen.", if title.is_empty() { "ein Fenster".into() } else { format!("„{title}“") }));
        }
        input::pause(Duration::from_millis(60))?;
    }
    Ok(())
}

/// What a control is called, for the log. Not the title: it has the name of the user's picture in it.
fn said_of(name: &str) -> String {
    let name = name.trim();
    if name.ends_with("Paint") && name != "Paint" { format!("{} Zeichen", name.chars().count()) } else { name.chars().take(28).collect() }
}

/// All that Paint says about itself, for the log, in lines that fit there.
fn list(controls: &[Control]) {
    if !faultlog::on() {
        return;
    }
    for (row, some) in controls.chunks(14).take(16).enumerate() {
        faultlog::note("Paint", || some.iter().enumerate().map(|(i, c)| format!("{}:{} „{}“ {} {:?}", row * 14 + i, c.kind, said_of(&c.name), c.id.chars().take(20).collect::<String>(), c.rect)).collect::<Vec<_>>().join(" | "));
    }
}

/// Paint's controls and what they are. A window that just opened isn't ready at once, and one that
/// is busy answers a little later.
fn look_around(target: &Target, patience: Duration) -> Result<(Vec<Control>, Found), String> {
    let until = Instant::now() + patience;
    loop {
        input::check()?;
        let classic = win::classic(target.hwnd);
        let controls = match pc::controls(target, PATIENCE) {
            Ok(controls) => Ok(controls),
            Err(why) if !win::alive(target.hwnd) => return Err(why),
            // Its canvas is known all the same.
            Err(_) if classic.is_some() => Ok(Vec::new()),
            Err(why) => Err(why),
        };
        let problem = match controls {
            Ok(controls) => {
                let found = match classic {
                    Some(place) => Some(find_classic(&seen(&controls), place)),
                    None => find(&seen(&controls)),
                };
                if let Some(found) = found.filter(|found| found.canvas.2 > 0 && found.canvas.3 > 0) {
                    return Ok((controls, found));
                }
                "In Paint ist keine Zeichenfläche zu finden. Vielleicht ist dort gerade ein Fenster offen, das erst geschlossen werden muss.".to_string()
            }
            Err(why) => why,
        };
        if Instant::now() > until {
            faultlog::note("Paint", || format!("In {} nichts gefunden, {}: {problem}", faultlog::nameless(&target.label), if classic.is_some() { "klassisch" } else { "neu" }));
            if faultlog::on() {
                list(&pc::controls(target, PATIENCE).unwrap_or_default());
            }
            return Err(problem);
        }
        input::pause(Duration::from_millis(120))?;
    }
}

/// Waits until tools and colours are there too, and asks for them where they hide. What there is
/// when the time is up has to do.
fn complete(target: &Target, (mut controls, mut found): (Vec<Control>, Found), patience: Duration) -> Result<(Vec<Control>, Found), String> {
    let until = Instant::now() + patience;
    let mut asked = false;
    while found.lacking() && Instant::now() < until {
        match found.reveal.filter(|_| !asked && found.brush.is_none()) {
            Some(reveal) => {
                asked = true;
                let _ = controls[reveal].press();
                input::pause(Duration::from_millis(250))?;
            }
            None => input::pause(Duration::from_millis(120))?,
        }
        (controls, found) = look_around(target, LOADED)?;
    }
    Ok((controls, found))
}

/// Where the canvas is at this moment.
fn sheet_now(target: &Target, controls: &[Control], found: &Found) -> Option<Rect> {
    match found.sheet {
        Some(sheet) => controls[sheet].place(),
        None => win::classic(target.hwnd).map(|(canvas, _)| canvas),
    }
}

/// Waits until the canvas stays where it is: Paint glides to a new zoom.
fn settled(target: &Target, controls: &[Control], found: &Found) -> Result<(), String> {
    let place = || sheet_now(target, controls, found);
    let until = Instant::now() + Duration::from_millis(1500);
    input::pause(Duration::from_millis(100))?;
    let mut last = place();
    loop {
        input::pause(Duration::from_millis(50))?;
        let now = place();
        if now == last || Instant::now() > until {
            return Ok(());
        }
        last = now;
    }
}

/// The empty sheet as anybody sees it, where Paint tells nothing about itself.
fn by_eye(target: &Target) -> Option<Found> {
    let (x, y, width, height) = input::client_rect(target.hwnd)?;
    let (left, top, right, bottom) = white(&grab((x, y, x + width, y + height)).ok()?)?;
    let mut found = tools(&[]);
    found.canvas = (left, top, right - left, bottom - top);
    Some(found)
}

/// The biggest all white rectangle, if it can be a canvas: left, top, right, bottom.
fn white(picture: &Picture) -> Option<(i32, i32, i32, i32)> {
    let (width, height) = (picture.width.max(0) as usize, picture.height.max(0) as usize);
    // For each column how far up it is white, and then the biggest rectangle that stands on this row.
    let mut tall = vec![0usize; width + 1];
    let (mut best, mut size) = (None, 0);
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 4;
            tall[x] = if picture.rgba[i..i + 3].iter().all(|c| *c >= 254) { tall[x] + 1 } else { 0 };
        }
        let mut open: Vec<(usize, usize)> = Vec::new();
        for x in 0..=width {
            let mut from = x;
            while let Some((start, high)) = open.last().copied().filter(|(_, high)| *high > tall[x]) {
                open.pop();
                from = start;
                if high * (x - start) > size {
                    size = high * (x - start);
                    best = Some((start as i32, (y + 1 - high) as i32, x as i32, (y + 1) as i32));
                }
            }
            if open.last().is_none_or(|(_, high)| *high < tall[x]) {
                open.push((from, tall[x]));
            }
        }
    }
    best.filter(|(left, top, right, bottom)| right - left >= 200 && bottom - top >= 150 && size * 8 > width * height).map(|(left, top, right, bottom)| (picture.left + left, picture.top + top, picture.left + right, picture.top + bottom))
}

/// Whether the canvas can be reached with the mouse: nothing over its corners, and none of it
/// beyond the edge of the screen. (NOVA's own windows stay where they are, however big Paint is.)
fn uncovered(target: &Target, found: &Found) -> bool {
    corners(found).into_iter().all(|(x, y)| input::window_at(x, y).is_some_and(|(window, pid)| window == target.hwnd || pid == std::process::id()))
}

/// The corners of what is to be seen of the canvas, and the middle of its upper edge, where menus
/// hang down.
fn corners(found: &Found) -> [Spot; 5] {
    let (left, top, right, bottom) = free(found.canvas, found.view, &[]);
    [(left + 6, top + 6), (right - 6, top + 6), (left + 6, bottom - 6), (right - 6, bottom - 6), ((left + right) / 2, top + 6)]
}

/// How the colours of the palette look, read off the screen: whatever theme or version it is.
fn palette(controls: &[Control], colours: &[usize]) -> Vec<(Rgb, usize)> {
    let rects: Vec<Rect> = colours.iter().map(|i| controls[*i].rect).collect();
    let (left, top) = (rects.iter().map(|r| r.0).min().unwrap_or(0), rects.iter().map(|r| r.1).min().unwrap_or(0));
    let (right, bottom) = (rects.iter().map(|r| r.0 + r.2).max().unwrap_or(0), rects.iter().map(|r| r.1 + r.3).max().unwrap_or(0));
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let mut looks = Vec::new();
    for again in 0..5 {
        // A window that just came up or grew is still fading in.
        if again > 0 {
            std::thread::sleep(Duration::from_millis(110));
        }
        let Ok(picture) = grab((left, top, right, bottom)) else { continue };
        looks = rects.iter().map(|(x, y, w, h)| picture.at((x + w / 2, y + h / 2))).collect();
        if standard(&looks) {
            break;
        }
    }
    plausible(looks).into_iter().zip(colours).filter_map(|(look, at)| Some((look?, *at))).collect()
}

/// Where a swatch shows one of Paint's own colours, in the order Paint has them.
fn is_standard(at: usize, look: &Option<Rgb>) -> bool {
    look.zip(super::COLOURS.get(at)).is_some_and(|(look, (_, colour))| apart(look, *colour) < 30.0)
}

/// Whether these are Paint's own colours, most of them in plain view.
fn standard(looks: &[Option<Rgb>]) -> bool {
    looks.iter().enumerate().filter(|(at, look)| is_standard(*at, look)).count() * 2 >= super::COLOURS.len()
}

/// What was read off the screen, made good where something lay over it (a tooltip, another
/// program's notification): one colour read wrong, and its strokes never seem to arrive.
fn plausible(looks: Vec<Option<Rgb>>) -> Vec<Option<Rgb>> {
    let known = super::COLOURS.len();
    let kinds: std::collections::HashSet<Rgb> = looks.iter().take(known).flatten().copied().collect();
    // Hardly any two alike, and not Paint's own: a palette NOVA doesn't know, it is as it looks.
    if looks.len() < known || (!standard(&looks) && kinds.len() * 2 > known) {
        return looks;
    }
    // The places after them are for the user's own colours; empty they look like a gray.
    looks.iter().enumerate().take(known).map(|(at, look)| if is_standard(at, look) { *look } else { Some(super::COLOURS[at].1) }).collect()
}

/// Waits for Paint's window, and opens Paint unless that was done a moment ago.
pub fn start<R: Runtime>(app: &AppHandle<R>) -> Result<Target, String> {
    for open in [false, true] {
        if open {
            launch(app)?;
        }
        loop {
            let coming = super::is_coming();
            if let Some(window) = super::paint_window() {
                return Ok(window);
            }
            if !coming {
                break;
            }
            input::pause(Duration::from_millis(100))?;
        }
    }
    Err("Paint ist nicht aufgegangen.".into())
}

/// What the AI gets where NOVA would have to wipe out something that isn't its own.
pub const TAKEN: &str = "In Paint ist ein Bild, das nicht von NOVA ist, und ein zweites Paint ist nicht aufgegangen. Es ist noch da, gezeichnet wurde nichts. Frag, ob es weg kann. Erst nach einem Ja: draw mit clear: true und shapes: [], danach das neue Bild.";

/// One more window of Paint, with a sheet of its own.
pub fn another<R: Runtime>(app: &AppHandle<R>) -> Result<Target, String> {
    let there = || crate::agent::pc::open_windows().into_iter().filter(super::is_paint);
    let known: Vec<isize> = there().map(|w| w.hwnd).collect();
    launch(app).map_err(|_| TAKEN)?;
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(window) = there().find(|w| !known.contains(&w.hwnd)) {
            return Ok(super::target(&window));
        }
        if Instant::now() > until {
            return Err(TAKEN.into());
        }
        input::pause(Duration::from_millis(100))?;
    }
}

fn launch<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    use crate::agent::tools;
    // Where Paint isn't in the Start menu, its name also finds paint.net or Paint 3D.
    let found = tools::prepare(app, "open_app", &serde_json::json!({ "name": "Paint" })).ok().map(|prepared| prepared.action);
    match found.filter(|action| matches!(action, tools::Action::OpenApp { name, .. } if super::is_paints_name(name))) {
        Some(action) => tools::execute(app, &action).map(|_| ()),
        None => super::opening("Paint", || std::process::Command::new("mspaint.exe").spawn().map(|_| ()).map_err(|_| "Paint ist auf diesem PC nicht zu finden.".to_string())),
    }
}

/// What Windows itself knows about Paint's window.
#[cfg(windows)]
mod win {
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, GetParent, GetTopWindow, GetWindow, GetWindowRect, GetWindowTextW, IsWindow, IsWindowVisible, IsZoomed, GW_HWNDNEXT, GW_OWNER};

    use super::Rect;

    fn handle(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    pub fn alive(hwnd: isize) -> bool {
        // SAFETY: a plain query.
        unsafe { IsWindow(Some(handle(hwnd))) }.as_bool()
    }

    pub fn maximized(hwnd: isize) -> bool {
        // SAFETY: a plain query.
        unsafe { IsZoomed(handle(hwnd)) }.as_bool()
    }

    /// The title of the dialog the window waits for. None: it waits for none.
    pub fn asks(hwnd: isize) -> Option<String> {
        let window = handle(hwnd);
        // SAFETY: plain queries; a window that has gone away just fails them.
        unsafe {
            if !IsWindow(Some(window)).as_bool() || IsWindowEnabled(window).as_bool() {
                return None;
            }
            let (mut title, mut length) = ([0u16; 256], 0);
            let mut next = GetTopWindow(None).ok();
            for _ in 0..400 {
                let Some(above) = next.filter(|above| !above.0.is_null()) else { break };
                if IsWindowVisible(above).as_bool() && IsWindowEnabled(above).as_bool() && GetWindow(above, GW_OWNER).is_ok_and(|owner| owner == window) {
                    length = GetWindowTextW(above, &mut title);
                    break;
                }
                next = GetWindow(above, GW_HWNDNEXT).ok();
            }
            Some(String::from_utf16_lossy(&title[..length.max(0) as usize]).trim().to_string())
        }
    }

    /// Which Paint it is, for the log: the folder of the new one has its version in its name.
    pub fn about(hwnd: isize, pid: u32) -> String {
        let (mut buffer, mut length) = ([0u16; 1024], 1024);
        // SAFETY: the buffer is as long as `length` says, and the handle is closed right after.
        let path = unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|process| {
                let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
                let _ = CloseHandle(process);
                named.ok()
            })
        }.map(|()| String::from_utf16_lossy(&buffer[..length as usize])).unwrap_or_default();
        let folder = path.split('\\').find(|part| part.contains("Paint_")).or(path.rsplit('\\').nth(1)).unwrap_or("unbekannt");
        format!("{folder}, Fenster {:?}{}", rect(handle(hwnd)), if maximized(hwnd) { " maximiert" } else { "" })
    }

    fn rect(window: HWND) -> Rect {
        let mut rect = RECT::default();
        // SAFETY: a valid out pointer; a window that has gone away leaves it empty.
        let _ = unsafe { GetWindowRect(window, &mut rect) };
        (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top)
    }

    /// The canvas of the classic Paint and what it scrolls in. None: it is the new one.
    pub fn classic(hwnd: isize) -> Option<(Rect, Rect)> {
        unsafe extern "system" fn collect(child: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the Vec below, alive for the whole EnumChildWindows call.
            unsafe { (*(list.0 as *mut Vec<isize>)).push(child.0 as isize) };
            BOOL(1)
        }
        let mut children: Vec<isize> = Vec::new();
        // SAFETY: the callback only pushes into `children`, which outlives the call; the rest are
        // plain queries on handles.
        unsafe {
            let _ = EnumChildWindows(Some(handle(hwnd)), Some(collect), LPARAM(&raw mut children as isize));
            let class = |raw: isize| {
                let mut name = [0u16; 64];
                let length = GetClassNameW(handle(raw), &mut name).max(0) as usize;
                String::from_utf16_lossy(&name[..length])
            };
            let view = *children.iter().find(|raw| class(**raw) == "MSPaintView" && IsWindowVisible(handle(**raw)).as_bool())?;
            let area = |r: Rect| i64::from(r.2) * i64::from(r.3);
            let canvas = children.iter().filter(|raw| GetParent(handle(**raw)).is_ok_and(|parent| parent.0 as isize == view) && IsWindowVisible(handle(**raw)).as_bool()).map(|raw| rect(handle(*raw))).max_by_key(|r| area(*r));
            let view = rect(handle(view));
            Some((canvas.unwrap_or(view), view))
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub fn alive(_: isize) -> bool { false }
    pub fn maximized(_: isize) -> bool { false }
    pub fn asks(_: isize) -> Option<String> { None }
    pub fn about(_: isize, _: u32) -> String { String::new() }
    pub fn classic(_: isize) -> Option<(super::Rect, super::Rect)> { None }
}

#[cfg(test)]
struct Clock(&'static std::sync::atomic::AtomicU64, Instant);

#[cfg(test)]
impl Drop for Clock {
    fn drop(&mut self) {
        self.0.fetch_add(self.1.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paint 11.2511 on 2026-12-21, in German: kind, name, id, place.
    const PAINT: &str = "button|Speichern||387,185,32,32
button|Teilen||432,185,32,32
button|Rückgängig||477,185,32,32
button|Wiederholen||517,185,32,32
button|Einstellungen öffnen|SettingsButton|1632,185,32,32
radio|Auswählen||163,239,40,54
button|Bleistift|PencilTool|390,230,32,32
|||398,238,16,16
button|Füllen||430,230,32,32
button|Text||470,230,32,32
button|Radierer|EraserTool|390,270,32,32
radio|Pinsel|BrushesSplitButton|527,239,40,54
item|Linie||593,231,22,22
button|Linie||594,232,20,20
radio|Farbe 1: Schwarz||879,229,36,36
radio|Farbe 2: Weiß||879,267,36,36
item|Schwarz||921,230,24,24
item|Grau||945,230,24,24
item|Dunkelrot||969,230,24,24
button|Palette bearbeiten||1169,246,40,40
|scroll|scrollViewer|148,331,1520,637
|Verwenden des Tools „Pinsel“ im Zeichenbereich|image|332,331,1152,637
slider|Strichstärke||164,394,32,239
slider|Deckkraft||164,693,32,240
text|1152 × 648px|CanvasSizeTextBlock|444,980,92,16
button|An Fenstergröße anpassen||1316,975,38,26
slider|Zoom|ZoomSliderControl|1498,972,130,32";

    type Line = (String, String, String, Rect);

    fn read(list: &str) -> Vec<Line> {
        list.lines().map(|line| {
            let part: Vec<&str> = line.split('|').collect();
            let n: Vec<i32> = part[3].split(',').map(|n| n.parse().unwrap()).collect();
            (part[0].into(), part[1].into(), part[2].into(), (n[0], n[1], n[2], n[3]))
        }).collect()
    }

    fn seen(lines: &[Line]) -> Vec<Seen<'_>> {
        lines.iter().map(|(kind, name, id, rect)| Seen { kind, name, id, rect: *rect }).collect()
    }

    /// What was found, by name.
    fn names<'a>(controls: &[Seen<'a>], found: &Found) -> ([&'a str; 7], Vec<&'a str>) {
        let name = |at: Option<usize>| at.map_or("", |i| controls[i].name);
        ([name(found.brush), name(found.bucket), name(found.first), name(found.size), name(found.opacity), name(found.fit), name(found.undo)], found.colours.iter().map(|i| controls[*i].name).collect())
    }

    #[test]
    fn everything_in_paint_is_found_without_its_german_names() {
        let lines = read(PAINT);
        let controls = seen(&lines);
        let found = find(&controls).unwrap();
        let (tools, colours) = names(&controls, &found);
        assert_eq!(tools, ["Pinsel", "Füllen", "Farbe 1: Schwarz", "Strichstärke", "Deckkraft", "An Fenstergröße anpassen", "Rückgängig"]);
        assert_eq!(colours, ["Schwarz", "Grau", "Dunkelrot"]);
        assert_eq!((found.canvas, found.own), ((332, 331, 1152, 637), Some((1152, 648))));
        assert!(!found.lacking());
        assert!(find(&controls[..5]).is_none(), "no canvas, no Paint");
        // The sliders lie left of the canvas here. Over it, what is below them stays free.
        let sliders = [(164, 394, 32, 239), (164, 693, 32, 240)];
        assert_eq!(free(found.canvas, found.view, &sliders), (332, 331, 1484, 968));
        assert_eq!(free((150, 331, 1500, 637), found.view, &sliders).0, 210);
    }

    #[test]
    fn the_log_doesnt_name_the_users_picture() {
        assert_eq!([said_of("Kontoauszug Mai.png \u{2013} Paint"), said_of("Farbe 1: Schwarz"), said_of("Paint")], ["27 Zeichen", "Farbe 1: Schwarz", "Paint"]);
    }

    #[test]
    fn a_bigger_scaling_changes_nothing() {
        let whole = read(PAINT);
        let expected = names(&seen(&whole), &find(&seen(&whole)).unwrap());
        for percent in [100, 125, 150, 175, 200, 250] {
            let scaled: Vec<Line> = whole.iter().cloned().map(|(kind, name, id, r)| (kind, name, id, (r.0 * percent / 100, r.1 * percent / 100, r.2 * percent / 100, r.3 * percent / 100))).collect();
            let controls = seen(&scaled);
            assert_eq!(names(&controls, &find(&controls).unwrap()), expected, "at {percent} %");
        }
    }

    #[test]
    fn a_new_list_moves_the_colours_along() {
        // Nothing drawn yet: undo and redo are off, and what is off isn't in the list.
        let after = read(PAINT);
        let before: Vec<Line> = after.iter().filter(|line| !["Rückgängig", "Wiederholen"].contains(&line.1.as_str())).cloned().collect();
        let (old, new) = (seen(&before), seen(&after));
        let (was, is) = (find(&old).unwrap(), find(&new).unwrap());
        assert!(was.undo.is_none() && is.undo.is_some());
        let looks = [[0, 0, 0], [127, 127, 127], [136, 0, 21]];
        let known: Vec<(Rgb, usize)> = looks.into_iter().zip(was.colours.iter().copied()).collect();
        let name = |controls: &[Seen], at: usize| controls[at].name.to_string();
        // The old place of black is one of the two chosen colours by now.
        assert_eq!((name(&old, known[0].1), name(&new, known[0].1)), ("Schwarz".into(), "Farbe 1: Schwarz".into()));
        let moved = renewed(&known, &was.colours, &is.colours).unwrap();
        assert_eq!(moved.iter().map(|(look, at)| (*look, name(&new, *at))).collect::<Vec<_>>(), [(looks[0], "Schwarz".into()), (looks[1], "Grau".into()), (looks[2], "Dunkelrot".into())]);
        // Everything else is where the new list has it, too.
        assert_eq!(names(&old, &was).0[..6], names(&new, &is).0[..6]);
        // A colour that couldn't be read is missing, the others keep their places.
        assert_eq!(renewed(&known[1..], &was.colours, &is.colours).unwrap(), moved[1..]);
        // Another palette has to be read anew.
        assert!(renewed(&known, &was.colours, &is.colours[..2]).is_none());
    }

    #[test]
    fn another_version_without_ids_is_understood_as_well() {
        let bare: Vec<Line> = read(PAINT).into_iter().map(|(kind, name, id, rect)| (kind, name, if matches!(id.as_str(), "image" | "scrollViewer") { id } else { String::new() }, rect)).collect();
        let mut lines = bare.clone();
        // Picker and magnifier complete the six tools.
        let at = lines.iter().position(|l| l.1 == "Radierer").unwrap();
        lines.insert(at + 1, ("button".into(), "Farbauswahl".into(), String::new(), (430, 270, 32, 32)));
        lines.insert(at + 2, ("button".into(), "Lupe".into(), String::new(), (470, 270, 32, 32)));
        let foreign = |lines: &[Line]| -> Vec<Line> { lines.iter().cloned().map(|(kind, name, id, rect)| (kind, if name.contains("Farbe ") { name.replace("Farbe", "Barva") } else { format!("Ž{name}") }, id, rect)).collect() };
        let controls = seen(&lines);
        let found = find(&controls).unwrap();
        let (tools, colours) = names(&controls, &found);
        assert_eq!((tools[0], tools[1], tools[2], colours.len()), ("Pinsel", "Füllen", "Farbe 1: Schwarz", 3));
        // In a language NOVA doesn't know the pencil draws.
        let lines = foreign(&lines);
        let controls = seen(&lines);
        let found = find(&controls).unwrap();
        let (tools, colours) = names(&controls, &found);
        assert_eq!((tools[0], tools[1], tools[2], colours.len()), ("ŽBleistift", "ŽFüllen", "Barva 1: Schwarz", 3));
        // The canvas without its id: the big thing in what scrolls.
        let lines: Vec<Line> = read(PAINT).into_iter().map(|(kind, name, id, rect)| (kind, name, if id == "image" { "surface".into() } else { id }, rect)).collect();
        assert_eq!(find(&seen(&lines)).unwrap().canvas, (332, 331, 1152, 637));
    }

    #[test]
    fn a_folded_or_hidden_toolbar_still_leaves_a_canvas() {
        let keep = |names: &[&str]| -> Vec<Line> { read(PAINT).into_iter().filter(|l| !names.iter().any(|name| l.1.starts_with(name)) && l.0 != "item").collect() };
        // Folded: the colours behind a button of their own.
        let mut lines = keep(&["Farbe"]);
        lines.insert(9, ("button".into(), "Farben".into(), String::new(), (879, 239, 60, 54)));
        let found = find(&seen(&lines)).unwrap();
        assert!(found.lacking() && found.brush.is_some() && found.first.is_none() && found.colours.is_empty());
        // Hidden: only the button that brings it back.
        let mut lines = keep(&["Farbe", "Pinsel", "Bleistift", "Füllen", "Text", "Radierer", "Auswählen", "Palette", "Linie"]);
        lines.insert(5, ("button".into(), "Symbolleiste anzeigen".into(), String::new(), (1640, 220, 32, 24)));
        let found = find(&seen(&lines)).unwrap();
        assert!(found.brush.is_none() && found.bucket.is_none() && found.canvas.2 == 1152);
        assert_eq!(found.reveal, Some(5));
        // Without a bucket the next tool isn't one.
        let lines: Vec<Line> = read(PAINT).into_iter().filter(|l| l.1 != "Füllen").collect();
        assert!(find(&seen(&lines)).unwrap().bucket.is_none());
    }

    #[test]
    fn menus_layers_and_panels_are_no_colours_and_no_canvas() {
        let mut lines = read(PAINT);
        // An open hint with a picture comes first, layers and another panel's slider last.
        lines.insert(0, (String::new(), "Neu in Paint".into(), "image".into(), (700, 300, 200, 120)));
        lines.extend((1..=4).map(|i| ("item".to_string(), format!("Ebene {i}"), String::new(), (1500, 300 + i * 110, 100, 100))));
        lines.push(("slider".into(), "Kreativität".into(), String::new(), (1400, 700, 200, 32)));
        let controls = seen(&lines);
        let found = find(&controls).unwrap();
        let (tools, colours) = names(&controls, &found);
        assert_eq!((found.canvas.2, tools[3], tools[4], colours), (1152, "Strichstärke", "Deckkraft", vec!["Schwarz", "Grau", "Dunkelrot"]));
    }

    /// Windows 10's Paint has no ids. Put together from its toolbar, not recorded from a real one.
    const CLASSIC: &str = "button|Speichern||60,8,22,22
button|Rückgängig||84,8,22,22
button|Wiederholen||108,8,22,22
button|Einfügen||10,60,44,66
button|Auswählen||90,60,44,66
button|Zuschneiden||140,60,90,22
button|Größe ändern||140,82,90,22
button|Drehen||140,104,90,22
button|Stift||240,62,23,22
button|Mit Farbe füllen||264,62,23,22
button|Text||288,62,23,22
button|Radierer||240,86,23,22
button|Farbauswahl||264,86,23,22
button|Bildschirmlupe||288,86,23,22
button|Pinsel||320,60,44,66
item|Linie||372,62,20,20
item|Kurve||392,62,20,20
item|Ellipse||412,62,20,20
button|Größe||560,60,44,66
button|Farbe 1||612,60,40,66
button|Farbe 2||654,60,40,66
item|Schwarz||700,62,22,22
item|Grau-50%||722,62,22,22
item|Dunkelrot||744,62,22,22
item|Rot||766,62,22,22
button|Palette bearbeiten||930,60,44,66
text|1152 × 648px||500,980,120,20";

    #[test]
    fn the_classic_paint_is_found_by_what_stands_where() {
        let lines = read(CLASSIC);
        let controls = seen(&lines);
        assert!(find(&controls).is_none());
        let found = find_classic(&controls, ((5, 150, 1152, 648), (5, 150, 1400, 800)));
        let (tools, colours) = names(&controls, &found);
        assert_eq!(tools, ["Pinsel", "Mit Farbe füllen", "Farbe 1", "", "", "", "Rückgängig"]);
        assert_eq!(colours, ["Schwarz", "Grau-50%", "Dunkelrot", "Rot"]);
        assert_eq!((found.canvas, found.own, found.sheet), ((5, 150, 1152, 648), Some((1152, 648)), None));
        // Its toolbar says nothing: the canvas is there all the same.
        let found = find_classic(&[], ((5, 150, 1152, 648), (5, 150, 1400, 800)));
        assert!(found.lacking() && found.canvas == (5, 150, 1152, 648));
    }

    #[test]
    fn the_size_of_the_picture_is_read_in_every_unit() {
        for (text, size) in [("1152 × 648px", Some((1152, 648))), ("1.152 × 648px", Some((1152, 648))), ("1\u{202f}152 × 648 px", Some((1152, 648))), ("30,48 × 17,15cm", Some((1152, 648))), ("12 × 6,75in", Some((1152, 648))), ("1152 x 648", Some((1152, 648))), ("", None), ("0 × 0px", None)] {
            assert_eq!(own_pixels(text), size, "{text}");
        }
    }

    #[test]
    fn a_question_over_the_canvas_is_noticed_but_a_split_button_is_none() {
        let view = Some((148, 331, 1520, 637));
        let button = |name: &str, id: &str, rect: Rect| ("button".to_string(), name.to_string(), id.to_string(), rect);
        let asked = [button("Speichern", "PrimaryButton", (700, 620, 130, 32)), button("Nicht speichern", "SecondaryButton", (838, 620, 130, 32)), button("Abbrechen", "CloseButton", (976, 620, 130, 32))];
        assert_eq!(question(&seen(&asked), view).unwrap(), "„Speichern“, „Nicht speichern“, „Abbrechen“");
        let halves = [button("Pinsel", "PrimaryButton", (527, 239, 40, 54)), button("Weitere", "SecondaryButton", (527, 293, 40, 20))];
        assert!(question(&seen(&halves), view).is_none());
        assert!(question(&seen(&read(PAINT)), view).is_none());
    }

    #[test]
    fn an_empty_sheet_is_found_by_looking() {
        let (width, height) = (900, 600);
        let mut picture = Picture { left: 50, top: 20, width, height, rgba: vec![240; (width * height * 4) as usize] };
        let mut paint = |(left, top, right, bottom): (i32, i32, i32, i32), shade: u8| {
            for y in top..bottom {
                let row = (y * width) as usize * 4;
                picture.rgba[row + left as usize * 4..row + right as usize * 4].fill(shade);
            }
            white(&picture)
        };
        // A white field in the toolbar is none.
        assert_eq!(paint((20, 10, 300, 40), 255), None);
        assert_eq!(paint((100, 150, 800, 560), 255), Some((150, 170, 850, 580)));
        // Something is drawn on it: what is left beside it, if that is enough.
        assert_eq!(paint((500, 150, 520, 560), 0), Some((150, 170, 550, 580)));
        assert_eq!(paint((100, 300, 800, 520), 0), None);
    }

    #[test]
    fn no_stroke_begins_on_a_handle_of_the_canvas() {
        let canvas = (100, 50, 1000, 600);
        // A trunk from the middle of the lower edge up: drawn from the top down.
        assert_eq!(off_the_handles(&[(600, 648), (600, 400)], canvas), [(600, 400), (600, 648)]);
        // An outline begins at another corner and stays closed.
        assert_eq!(off_the_handles(&[(1098, 648), (900, 648), (900, 500), (1098, 648)], canvas), [(900, 648), (900, 500), (1098, 648), (900, 648)]);
        // Anywhere else nothing changes.
        for path in [vec![(101, 51), (600, 400)], vec![(600, 648)], vec![(600, 648), (1098, 350)]] {
            assert_eq!(off_the_handles(&path, canvas), path);
        }
    }

    /// A window built like the classic Paint's: the canvas and what waits for an answer are found.
    #[test]
    #[cfg(windows)]
    fn the_classic_canvas_is_a_window_of_its_own() {
        use windows::core::w;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WINDOW_EX_STYLE, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE};
        unsafe extern "system" fn plain(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // SAFETY: passes everything on unchanged.
            unsafe { DefWindowProcW(window, message, w, l) }
        }
        // SAFETY: windows of this test's own, destroyed at its end.
        unsafe {
            for name in [w!("NovaTestPaint"), w!("MSPaintView"), w!("NovaTestCanvas")] {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: name, ..Default::default() });
            }
            let Ok(window) = CreateWindowExW(WS_EX_NOACTIVATE, w!("NovaTestPaint"), w!("Unbenannt - Paint"), WS_POPUP | WS_VISIBLE, 40, 30, 500, 400, None, None, None, None) else {
                return eprintln!("no desktop here, nothing was tested");
            };
            assert_eq!(win::classic(window.0 as isize), None);
            let view = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MSPaintView"), w!(""), WS_CHILD | WS_VISIBLE, 0, 100, 500, 280, Some(window), None, None, None).unwrap();
            assert_eq!(win::classic(window.0 as isize), Some(((40, 130, 500, 280), (40, 130, 500, 280))));
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("NovaTestCanvas"), w!(""), WS_CHILD | WS_VISIBLE, 5, 5, 320, 200, Some(view), None, None, None).unwrap();
            assert_eq!(win::classic(window.0 as isize), Some(((45, 135, 320, 200), (40, 130, 500, 280))));
            assert_eq!((win::asks(window.0 as isize), win::alive(window.0 as isize)), (None, true));
            let asks = CreateWindowExW(WS_EX_NOACTIVATE, w!("NovaTestPaint"), w!("Speichern unter"), WS_POPUP | WS_VISIBLE, 60, 60, 200, 100, Some(window), None, None, None).unwrap();
            let _ = EnableWindow(window, false);
            assert_eq!(win::asks(window.0 as isize).as_deref(), Some("Speichern unter"));
            // A window of the same program over the canvas counts as a menu, the canvas itself doesn't.
            let target = Target { hwnd: window.0 as isize, pid: std::process::id(), label: String::new() };
            assert!(menu_at(&target, (100, 140)) && !menu_at(&target, (400, 300)));
            let _ = DestroyWindow(asks);
            let _ = DestroyWindow(window);
            assert!(!win::alive(window.0 as isize));
        }
    }

    #[test]
    fn a_covered_colour_is_still_the_right_one() {
        let paints = || super::super::COLOURS.iter().map(|(_, colour)| Some(*colour)).collect::<Vec<_>>();
        let mut looks = paints();
        // As the screen shows them, a little off.
        looks[3] = Some([240, 30, 40]);
        // NOVA's own island hung over these, and there are empty places for the user's colours.
        for at in 5..10 {
            looks[at] = Some([195, 243, 250]);
        }
        looks.extend([Some([32, 32, 32]); 10]);
        let read = plausible(looks);
        assert_eq!(read.len(), 20);
        assert_eq!((read[3], read[6], read[9]), (Some([240, 30, 40]), Some([34, 177, 76]), Some([163, 73, 164])));
        // Something lies over all of it.
        assert_eq!(plausible(vec![Some([20, 20, 20]); 30]), paints());
        assert_eq!(plausible(vec![None; 20]), paints());
        // Other colours than NOVA knows are as they look, and so are a few.
        let other: Vec<Option<Rgb>> = (0..28).map(|i| Some([i * 9, 255 - i * 9, 120])).collect();
        assert_eq!(plausible(other.clone()), other);
        assert_eq!(plausible(other[..3].to_vec()), other[..3]);
    }
}
