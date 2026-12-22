//! The hands that draw: in Paint with its own pens, bucket and colours, found through UI
//! Automation in any language Windows speaks, or with the pen that is chosen in another app.

use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::pixels::{apart, Picture, Rgb, Spot};
use super::Hands;
use crate::agent::pc::{self, Control, Target};
use crate::control::input::{self, Pace};

type Rect = (i32, i32, i32, i32);

/// Straight on it is one jump after the other, between which Paint draws the line itself
/// (straighter than many small steps would be); slowly when that was too fast.
const QUICK: Pace = Pace { speed: 14.0, turn: Duration::from_millis(18) };
const CALM: Pace = Pace { speed: 0.9, turn: Duration::from_millis(48) };
/// In an app NOVA doesn't know: a web page takes in less at once.
const EVEN: Pace = Pace { speed: 2.4, turn: Duration::from_millis(18) };
/// Until the app has drawn what it was told.
const DRAWN: Duration = Duration::from_millis(34);
/// How long an app may take to say what is in its window.
const PATIENCE: Duration = Duration::from_millis(2500);
/// Smaller than this the canvas is no fun: Paint gets the whole screen.
const WIDE: i32 = 820;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Bucket,
}

/// Where things are in Paint's window, by their place in the list of its controls.
struct Found {
    canvas: Rect,
    /// The part of the window the canvas scrolls in.
    view: Option<Rect>,
    brush: usize,
    bucket: Option<usize>,
    size: Option<usize>,
    opacity: Option<usize>,
    undo: Option<usize>,
    fit: Option<usize>,
    /// "Colour 1", what pens and bucket draw with.
    first: Option<usize>,
    colours: Vec<usize>,
    /// The canvas in its own pixels ("1152 × 648px").
    own: Option<(i32, i32)>,
}

/// What the page tells NOVA about one control, without the way to press it.
struct Seen<'a> {
    kind: &'a str,
    name: &'a str,
    id: &'a str,
    rect: Rect,
}

/// Finds everything by ids, kinds and order, not by words: those change with the language.
fn find(controls: &[Seen]) -> Option<Found> {
    let by_id = |id: &str| controls.iter().position(|c| c.id == id);
    let canvas = by_id("image")?;
    let pencil = by_id("PencilTool");
    let brush = by_id("BrushesSplitButton").or(pencil)?;
    // Next to the pencil: the bucket. (Then text, eraser, picker, magnifier.)
    let bucket = pencil.and_then(|at| (at + 1..controls.len()).find(|i| controls[*i].kind == "button"));
    // Beside the canvas: how thick, below it how opaque.
    let sliders: Vec<usize> = (canvas + 1..controls.len()).filter(|i| controls[*i].kind == "slider" && controls[*i].id.is_empty()).collect();
    // The two radio buttons with the chosen colours, then the palette.
    let first = (0..canvas).filter(|i| controls[*i].kind == "radio" && controls[*i].id.is_empty() && controls[*i].rect.2 < 48 && controls[*i].rect.3 < 48).min_by_key(|i| (controls[*i].rect.1, *i));
    let colours: Vec<usize> = first.map(|first| (first..canvas).filter(|i| controls[*i].kind == "item").collect()).unwrap_or_default();
    // Menu, save, share, undo, redo: undo is the first of the last pair before the news.
    let undo = (0..canvas).find(|i| controls[*i].kind == "button" && ["rückgängig", "undo"].iter().any(|word| controls[*i].name.to_lowercase().starts_with(word)));
    let status = by_id("CanvasSizeTextBlock");
    let own = status.and_then(|at| {
        let numbers: Vec<i32> = controls[at].name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        (numbers.len() >= 2 && numbers[0] > 0 && numbers[1] > 0).then(|| (numbers[0], numbers[1]))
    });
    let fit = status.and_then(|at| (at + 1..controls.len()).take(3).find(|i| controls[*i].kind == "button"));
    let view = by_id("scrollViewer").map(|at| controls[at].rect);
    Some(Found { canvas: controls[canvas].rect, view, brush, bucket, size: sliders.first().copied(), opacity: sliders.get(1).copied(), undo, fit, first, colours, own })
}

/// What of the canvas can be drawn on: not below the sliders that float over its left edge.
fn free(canvas: Rect, view: Option<Rect>, sliders: &[Rect]) -> (i32, i32, i32, i32) {
    let (mut left, mut top, mut right, mut bottom) = (canvas.0, canvas.1, canvas.0 + canvas.2, canvas.1 + canvas.3);
    if let Some((x, y, w, h)) = view {
        (left, top, right, bottom) = (left.max(x), top.max(y), right.min(x + w), bottom.min(y + h));
    }
    for (x, y, w, h) in sliders {
        if x + w + 14 > left && *x < left + (right - left) / 4 && *y < bottom && y + h > top {
            left = x + w + 14;
        }
    }
    (left, top, right, bottom)
}

pub struct Paint {
    target: Target,
    controls: Vec<Control>,
    found: Found,
    canvas: (i32, i32, i32, i32),
    /// The colours of the palette, as they look on the screen.
    colours: Vec<(Rgb, usize)>,
    colour: Option<usize>,
    tool: Option<Tool>,
    width: Option<i32>,
    pace: Pace,
    /// Colours that come out otherwise than the palette shows them, and how.
    taught: Vec<(Rgb, Rgb)>,
}

impl Paint {
    /// Paint in front, its canvas as big as it fits, a round brush in hand.
    pub fn open(target: Target) -> Result<Paint, String> {
        pc::window_action(&target, pc::WindowVerb::Focus)?;
        let (mut controls, mut found) = look_around(&target)?;
        // Whatever tool was in hand: with the brush come the sliders for how thick and how opaque.
        if controls[found.brush].press().is_ok() && found.size.is_none() {
            input::pause(Duration::from_millis(150))?;
            (controls, found) = look_around(&target)?;
        }
        let small = |found: &Found| found.colours.is_empty() || found.view.is_some_and(|view| view.2 < WIDE);
        if small(&found) {
            pc::window_action(&target, pc::WindowVerb::Maximize)?;
            input::pause(Duration::from_millis(350))?;
            (controls, found) = look_around(&target)?;
        }
        // The whole canvas in view, or a line would run out of what is there to see.
        if let Some(fit) = found.fit {
            if controls[fit].press().is_ok() {
                input::pause(Duration::from_millis(140))?;
                (controls, found) = look_around(&target)?;
            }
        }
        let sliders: Vec<Rect> = [found.size, found.opacity].into_iter().flatten().map(|i| controls[i].rect).collect();
        let canvas = free(found.canvas, found.view, &sliders);
        if canvas.2 - canvas.0 < 80 || canvas.3 - canvas.1 < 60 {
            return Err("Die Zeichenfläche in Paint ist nicht zu sehen.".into());
        }
        let colours = palette(&controls, &found.colours);
        let mut paint = Paint { target, controls, found, canvas, colours, colour: None, tool: None, width: None, pace: QUICK, taught: Vec::new() };
        paint.ready();
        Ok(paint)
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
        if let Some((_, at)) = self.nearest(colour).filter(|(_, at)| self.colour != Some(*at)) {
            self.controls[at].press()?;
            self.colour = Some(at);
        }
        Ok(())
    }

    fn take(&mut self, tool: Tool) -> Result<(), String> {
        if self.tool == Some(tool) {
            return Ok(());
        }
        let at = match tool {
            Tool::Brush => self.found.brush,
            Tool::Bucket => self.found.bucket.ok_or("In Paint fehlt das Füllwerkzeug.")?,
        };
        // The brush says it is chosen while Paint still holds the selection frame or the bucket,
        // and choosing it changes nothing: only pressing it does.
        if self.controls[at].kind == "radio" { self.controls[at].press()? } else { self.controls[at].switch_on()? };
        self.tool = Some(tool);
        input::pause(Duration::from_millis(16))
    }

    /// As thick as so many pixels of the screen.
    fn thick(&mut self, width: f64) {
        let zoom = self.found.own.map_or(1.0, |(own, _)| f64::from(self.found.canvas.2) / f64::from(own.max(1)));
        let wanted = (width / zoom.max(0.05)).round().max(1.0) as i32;
        if self.width == Some(wanted) {
            return;
        }
        let set = |paint: &Paint| paint.found.size.is_some_and(|size| paint.controls[size].set(f64::from(wanted)).is_ok());
        // The slider belongs to the tool: a new tool may have brought a new one.
        if set(self) || (self.refresh().is_ok() && set(self)) {
            self.width = Some(wanted);
            // Paint takes the new width a picture or two later; a stroke begun before is drawn with
            // the old one, and a filled surface gets stripes.
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    fn refresh(&mut self) -> Result<(), String> {
        let (controls, found) = look_around(&self.target)?;
        // Somebody scrolled or zoomed: what NOVA knows about places is wrong now.
        if (found.canvas.0 - self.found.canvas.0).abs() > 3 || (found.canvas.1 - self.found.canvas.1).abs() > 3 || (found.canvas.2 - self.found.canvas.2).abs() > 6 {
            return Err("Die Zeichenfläche in Paint hat sich verschoben.".into());
        }
        (self.controls, self.found) = (controls, found);
        Ok(())
    }

    /// The mouse goes where Paint is, or nowhere.
    fn mine(&self, spot: Spot) -> Result<(), String> {
        on_top(&self.target, spot)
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
        let Some(from) = path.first() else { return Ok(()) };
        self.take(Tool::Brush)?;
        self.pick(colour)?;
        self.thick(width);
        self.mine(*from)?;
        if calm {
            // Not quite as fast any more from now on: a stroke that gets lost takes longer than ten.
            self.pace = Pace { speed: (self.pace.speed * 0.6).max(CALM.speed), turn: (self.pace.turn * 3 / 2).min(CALM.turn) };
        }
        input::trace(path, if calm { CALM } else { self.pace })
    }

    fn pours(&self) -> bool {
        self.found.bucket.is_some()
    }

    fn pour(&mut self, at: Spot, colour: Rgb) -> Result<(), String> {
        self.take(Tool::Bucket)?;
        self.pick(colour)?;
        self.mine(at)?;
        input::trace(&[at], QUICK)
    }

    fn undo(&mut self, steps: u32) -> Result<(), String> {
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

    fn again(&mut self) -> Result<(), String> {
        pc::window_action(&self.target, pc::WindowVerb::Focus)?;
        (self.tool, self.colour, self.width) = (None, None, None);
        self.refresh()?;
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
        on_top(&self.target, *from)?;
        input::trace(path, if calm { CALM } else { EVEN })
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
fn on_top(target: &Target, (x, y): Spot) -> Result<(), String> {
    const NOTIFIED: Duration = Duration::from_secs(6);
    let there = || input::window_at(x, y).is_some_and(|(window, _)| window == target.hwnd);
    if there() {
        return Ok(());
    }
    let until = Instant::now() + NOTIFIED;
    pc::window_action(target, pc::WindowVerb::Focus)?;
    while Instant::now() < until {
        input::pause(Duration::from_millis(120))?;
        if there() {
            return Ok(());
        }
    }
    Err(format!("Über der Zeichenfläche von {} liegt ein anderes Fenster.", target.label))
}

/// Paint's controls and what they are. A window that just opened isn't ready at once.
fn look_around(target: &Target) -> Result<(Vec<Control>, Found), String> {
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        input::check()?;
        let controls = pc::controls(target, PATIENCE)?;
        let seen: Vec<Seen> = controls.iter().map(|c| Seen { kind: c.kind, name: &c.name, id: &c.id, rect: c.rect }).collect();
        if let Some(found) = find(&seen).filter(|found| found.canvas.2 > 0 && found.canvas.3 > 0) {
            return Ok((controls, found));
        }
        if Instant::now() > until {
            return Err("In Paint ist keine Zeichenfläche zu finden. Vielleicht ist dort gerade ein Fenster offen, das erst geschlossen werden muss.".into());
        }
        input::pause(Duration::from_millis(120))?;
    }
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

/// Opens Paint and waits for its window.
pub fn start<R: Runtime>(app: &AppHandle<R>) -> Result<Target, String> {
    use crate::agent::tools;
    let opened = tools::prepare(app, "open_app", &serde_json::json!({ "name": "Paint" }))?;
    tools::execute(app, &opened.action)?;
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        input::pause(Duration::from_millis(100))?;
        if let Some(window) = pc::windows().into_iter().find(super::is_paint) {
            return Ok(Target { hwnd: window.hwnd, pid: window.pid, label: format!("{} ({})", window.title, window.process) });
        }
    }
    Err("Paint ist nicht aufgegangen.".into())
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

    #[test]
    fn everything_in_paint_is_found_without_its_german_names() {
        let lines: Vec<Vec<&str>> = PAINT.lines().map(|line| line.split('|').collect()).collect();
        let rect = |raw: &str| {
            let n: Vec<i32> = raw.split(',').map(|n| n.parse().unwrap()).collect();
            (n[0], n[1], n[2], n[3])
        };
        let controls: Vec<Seen> = lines.iter().map(|l| Seen { kind: l[0], name: l[1], id: l[2], rect: rect(l[3]) }).collect();
        let found = find(&controls).unwrap();
        let name = |at: Option<usize>| at.map_or("", |i| controls[i].name);
        assert_eq!((controls[found.brush].name, name(found.bucket), name(found.undo)), ("Pinsel", "Füllen", "Rückgängig"));
        assert_eq!((name(found.size), name(found.opacity), name(found.fit), name(found.first)), ("Strichstärke", "Deckkraft", "An Fenstergröße anpassen", "Farbe 1: Schwarz"));
        assert_eq!(found.colours.iter().map(|i| controls[*i].name).collect::<Vec<_>>(), ["Schwarz", "Grau", "Dunkelrot"]);
        assert_eq!((found.canvas, found.own), ((332, 331, 1152, 637), Some((1152, 648))));
        assert!(find(&controls[..5]).is_none(), "no canvas, no Paint");
        // The sliders lie left of the canvas here. Over it, what is below them stays free.
        let sliders = [(164, 394, 32, 239), (164, 693, 32, 240)];
        assert_eq!(free(found.canvas, found.view, &sliders), (332, 331, 1484, 968));
        assert_eq!(free((150, 331, 1500, 637), found.view, &sliders).0, 210);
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
