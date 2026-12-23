//! A window that behaves like Paint: it draws where the real mouse goes, one line for every move
//! that arrives, shows it later when it is told to be slow, and shows what the pen would draw under
//! the pointer. NOVA gets its buttons from here (`controls`), not through UI Automation.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GRAY_BRUSH, HBRUSH, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, SetTimer, MSG, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::agent::pc::Control;

/// The canvas, and where it is in the window (and on the screen).
pub const W: i32 = 1152;
pub const H: i32 = 648;
const AT: (i32, i32) = (200, 160);
const WHITE: u32 = 0xffffff;
/// "Colour 1".
const FIRST: (i32, i32, i32, i32) = (720, 90, 30, 30);

/// In what way it is slow.
#[derive(Clone, Copy, Default, Debug)]
pub struct Slow {
    /// Milliseconds until something drawn is shown.
    pub lag: u64,
    /// Milliseconds one move of the mouse takes.
    pub busy: u64,
    /// Milliseconds until a tool, colour or width is in hand.
    pub tools: u64,
    /// Every so many strokes one isn't noticed at all.
    pub lose: usize,
    /// The canvas is shown at so many percent, blended (0: as it is), and its pens have soft edges.
    pub zoom: i32,
}

impl Slow {
    fn scale(self) -> f64 {
        if self.zoom == 0 { 1.0 } else { f64::from(self.zoom) / 100.0 }
    }

    /// How big the canvas is on the screen.
    fn shown(self) -> (i32, i32) {
        ((f64::from(W) * self.scale()).round() as i32, (f64::from(H) * self.scale()).round() as i32)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pen {
    bucket: bool,
    colour: u32,
    width: i32,
}

struct State {
    slow: Slow,
    pixels: Vec<u32>,
    shown: Vec<u32>,
    dirty: Option<Instant>,
    undo: Vec<Vec<u32>>,
    redo: Vec<Vec<u32>>,
    pen: Pen,
    /// Chosen, but not in hand yet.
    next: Vec<(Instant, Pen)>,
    wanted: Pen,
    /// Where the stroke under way is.
    at: Option<(i32, i32)>,
    /// With soft edges: the canvas before this stroke, and how much of the ink each pixel has.
    below: Vec<u32>,
    ink: Vec<f32>,
    /// What isn't shown yet: left, top, right, bottom.
    fresh: Option<(i32, i32, i32, i32)>,
    pointer: Option<(i32, i32)>,
    strokes: usize,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

const COLOURS: [u32; 20] = [
    0x000000, 0x7f7f7f, 0x880015, 0xed1c24, 0xff7f27, 0xfff200, 0x22b14c, 0x00a2e8, 0x3f48cc, 0xa349a4, 0xffffff, 0xc3c3c3, 0xb97a57, 0xffaec9, 0xffc90e, 0xefe4b0, 0xb5e61d, 0x99d9ea, 0x7092be, 0xc8bfe7,
];

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    work(STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().expect("`start` comes first"))
}

fn log(what: String) {
    static SINCE: OnceLock<Instant> = OnceLock::new();
    LOG.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{:>6} {what}", SINCE.get_or_init(Instant::now).elapsed().as_millis()));
}

/// What happened in the window since the last call, with milliseconds.
pub fn take_log() -> String {
    std::mem::take(&mut *LOG.lock().unwrap_or_else(|e| e.into_inner())).join("\n")
}

fn on_sheet(x: i32, y: i32) -> Option<usize> {
    ((0..W).contains(&x) && (0..H).contains(&y)).then_some((y * W + x) as usize)
}

fn mixed(a: u32, b: u32, share: f32) -> u32 {
    let part = |shift: u32| {
        let (a, b) = ((a >> shift & 0xff) as f32, (b >> shift & 0xff) as f32);
        ((a + (b - a) * share).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

/// The canvas as it is shown at another size: only what changed, a box of its own pixels.
fn zoom(pixels: &[u32], out: &mut Vec<u32>, slow: Slow, (left, top, right, bottom): (i32, i32, i32, i32)) {
    let ((width, height), scale) = (slow.shown(), slow.scale());
    out.resize((width * height) as usize, WHITE);
    let (on, off) = (|at: i32| (f64::from(at) * scale) as i32 - 2, |at: i32| (f64::from(at) * scale) as i32 + 3);
    for (y, x) in (on(top).max(0)..off(bottom).min(height)).flat_map(|y| (on(left).max(0)..off(right).min(width)).map(move |x| (y, x))) {
        let own = |at: i32, most: i32| {
            let at = ((f64::from(at) + 0.5) / scale - 0.5).clamp(0.0, f64::from(most - 1));
            (at as i32, (at as i32 + 1).min(most - 1), at.fract() as f32)
        };
        let ((left, right, over), (top, bottom, down)) = (own(x, W), own(y, H));
        let at = |x: i32, y: i32| pixels[(y * W + x) as usize];
        out[(y * width + x) as usize] = mixed(mixed(at(left, top), at(right, top), over), mixed(at(left, bottom), at(right, bottom), over), down);
    }
}

const ALL: (i32, i32, i32, i32) = (0, 0, W, H);

fn dab(pixels: &mut [u32], (x, y): (i32, i32), pen: Pen) {
    let radius = f64::from(pen.width) / 2.0;
    let reach = radius.ceil() as i32;
    for (dx, dy) in (-reach..=reach).flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy))) {
        if let Some(i) = on_sheet(x + dx, y + dy).filter(|_| f64::from(dx * dx + dy * dy) <= radius * radius + 0.2) {
            pixels[i] = pen.colour;
        }
    }
}

impl State {
    fn touched(&mut self) {
        self.dirty.get_or_insert_with(Instant::now);
    }

    fn keep(&mut self) {
        self.undo.push(self.pixels.clone());
        self.redo.clear();
    }

    fn pen_now(&mut self) -> Pen {
        while self.next.first().is_some_and(|(when, _)| *when <= Instant::now()) {
            self.pen = self.next.remove(0).1;
        }
        self.pen
    }

    fn begin(&mut self, at: (i32, i32), pen: Pen) {
        if self.slow.zoom > 0 {
            (self.below, self.ink) = (self.pixels.clone(), vec![0.0; self.pixels.len()]);
        }
        self.line(at, at, pen);
    }

    /// `from` and `to` are pixels of the screen here.
    fn soft_line(&mut self, from: (i32, i32), to: (i32, i32), pen: Pen) {
        let scale = self.slow.scale();
        let own = |(x, y): (i32, i32)| ((f64::from(x) + 0.5) / scale - 0.5, (f64::from(y) + 0.5) / scale - 0.5);
        let (a, b, radius) = (own(from), own(to), f64::from(pen.width) / 2.0);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = dx * dx + dy * dy;
        let ends = |a: f64, b: f64, most: i32| ((a.min(b) - radius - 1.0).floor().max(0.0) as i32, (a.max(b) + radius + 2.0).ceil().min(f64::from(most)) as i32);
        let ((left, right), (top, bottom)) = (ends(a.0, b.0, W), ends(a.1, b.1, H));
        self.fresh = Some(self.fresh.map_or((left, top, right, bottom), |f| (f.0.min(left), f.1.min(top), f.2.max(right), f.3.max(bottom))));
        for (x, y) in (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y))) {
            let (px, py) = (f64::from(x) - a.0, f64::from(y) - a.1);
            let t = if long > 0.0 { ((px * dx + py * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
            let much = (radius + 0.5 - (px - dx * t).hypot(py - dy * t)).clamp(0.0, 1.0) as f32;
            let i = (y * W + x) as usize;
            if much > self.ink[i] {
                self.ink[i] = much;
                self.pixels[i] = mixed(self.below[i], pen.colour, much);
            }
        }
    }

    fn line(&mut self, from: (i32, i32), to: (i32, i32), pen: Pen) {
        if self.slow.zoom > 0 {
            return self.soft_line(from, to, pen);
        }
        let count = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
        for i in 0..=count {
            let part = f64::from(i) / f64::from(count);
            let between = |from: i32, to: i32| from + (f64::from(to - from) * part).round() as i32;
            dab(&mut self.pixels, (between(from.0, to.0), between(from.1, to.1)), pen);
        }
    }

    fn flood(&mut self, (x, y): (i32, i32), colour: u32) {
        let (x, y) = ((f64::from(x) / self.slow.scale()) as i32, (f64::from(y) / self.slow.scale()) as i32);
        let Some(ground) = on_sheet(x, y).map(|i| self.pixels[i]).filter(|ground| *ground != colour) else { return };
        let mut open = vec![(x, y)];
        while let Some((x, y)) = open.pop() {
            if let Some(i) = on_sheet(x, y).filter(|i| self.pixels[*i] == ground) {
                self.pixels[i] = colour;
                self.fresh = Some(ALL);
                open.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
            }
        }
    }

    fn step_back(&mut self) {
        self.fresh = Some(ALL);
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.pixels, before));
            self.touched();
        }
    }

    fn step_forward(&mut self) {
        self.fresh = Some(ALL);
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.pixels, after));
            self.touched();
        }
    }
}

const NOTHING: usize = 0;
const PEN: usize = 1;
const BUCKET: usize = 2;
const UNDO: usize = 3;
const SIZE: usize = 4;
/// And the twenty colours from here on.
const PALETTE: usize = 10;

/// A button was pressed, or a slider moved.
pub fn act(what: usize, to: f64) -> Result<(), String> {
    log(format!("act {what} {to}"));
    with(|state| {
        let mut pen = state.wanted;
        match what {
            PEN => pen.bucket = false,
            BUCKET => pen.bucket = true,
            SIZE => pen.width = (to.round() as i32).clamp(1, 100),
            UNDO => return state.step_back(),
            colour if colour >= PALETTE => pen.colour = COLOURS[colour - PALETTE],
            _ => return,
        }
        state.wanted = pen;
        state.next.push((Instant::now() + Duration::from_millis(state.slow.tools), pen));
        state.touched();
    });
    Ok(())
}

pub fn keys(combo: &str) {
    log(format!("keys {combo}"));
    with(|state| match combo {
        "ctrl+z" => state.step_back(),
        "ctrl+y" => state.step_forward(),
        "delete" => {
            state.keep();
            state.pixels.fill(WHITE);
            state.fresh = Some(ALL);
            state.touched();
        }
        _ => {}
    });
}

pub fn hwnd() -> isize {
    WINDOW.load(Ordering::SeqCst)
}

pub fn controls() -> Vec<Control> {
    let mut all = Vec::new();
    let mut add = |kind: &'static str, name: &str, id: &str, rect: (i32, i32, i32, i32), act: usize| all.push(Control { kind, name: name.into(), id: id.into(), rect, act });
    // Off while there is nothing to undo, and what is off isn't in the list: all that follows it
    // moves on by one.
    if with(|state| !state.undo.is_empty()) {
        add("button", "Rückgängig (Strg+Z)", "", (300, 10, 32, 32), UNDO);
    }
    add("button", "Bleistift", "PencilTool", (300, 80, 30, 30), PEN);
    add("button", "Füllung", "FillTool", (335, 80, 30, 30), BUCKET);
    add("button", "Pinsel", "BrushesSplitButton", (460, 80, 40, 60), PEN);
    add("radio", "Farbe 1", "", FIRST, NOTHING);
    for i in 0..COLOURS.len() {
        add("item", "Farbe", "", swatch(i), PALETTE + i);
    }
    add("", "", "scrollViewer", (190, 150, 1300, 705), NOTHING);
    let (width, height) = with(|state| state.slow.shown());
    add("", "", "image", (AT.0, AT.1, width, height), NOTHING);
    add("slider", "Größe", "", (100, 200, 30, 200), SIZE);
    add("slider", "Deckkraft", "", (100, 420, 30, 200), NOTHING);
    add("text", "1152 × 648px", "CanvasSizeTextBlock", (300, 860, 100, 20), NOTHING);
    add("button", "An Fenstergröße anpassen", "", (800, 860, 30, 20), NOTHING);
    all
}

fn swatch(i: usize) -> (i32, i32, i32, i32) {
    (770 + (i as i32 % 10) * 24, 84 + (i as i32 / 10) * 24, 20, 20)
}

/// An empty sheet in the window (which opens the first time), the bucket in hand.
pub fn start(slow: Slow) {
    let pen = Pen { bucket: true, colour: COLOURS[0], width: 5 };
    let blank = vec![WHITE; (W * H) as usize];
    let (width, height) = slow.shown();
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State { slow, pixels: blank.clone(), shown: vec![WHITE; (width * height) as usize], dirty: Some(Instant::now()), undo: Vec::new(), redo: Vec::new(), pen, next: Vec::new(), wanted: pen, at: None, below: Vec::new(), ink: Vec::new(), fresh: None, pointer: None, strokes: 0 });
    if hwnd() == 0 {
        std::thread::spawn(open);
        while hwnd() == 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    std::thread::sleep(Duration::from_millis(slow.lag + 400));
}

fn open() {
    // SAFETY: a window of this thread, which reads its messages until the program ends.
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), lpszClassName: w!("FakePaint"), hbrBackground: HBRUSH(GetStockObject(GRAY_BRUSH).0), ..Default::default() });
        let window = CreateWindowExW(WS_EX_TOPMOST, w!("FakePaint"), w!("Unbenannt - Paint"), WS_POPUP | WS_VISIBLE, 0, 0, 1500, 900, None, None, None, None).expect("a desktop to open a window on");
        SetTimer(Some(window), 1, 10, None);
        WINDOW.store(window.0 as isize, Ordering::SeqCst);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

/// The canvas, its steps to undo, and how many strokes there were.
pub fn result() -> (Vec<u32>, usize, usize) {
    with(|state| (state.pixels.clone(), state.undo.len(), state.strokes))
}

/// Shows what is due by now. Whether anything was.
fn show() -> bool {
    with(|state| {
        if state.dirty.is_none_or(|since| since.elapsed() < Duration::from_millis(state.slow.lag)) {
            return false;
        }
        state.dirty = None;
        if state.slow.zoom > 0 {
            if let Some(fresh) = state.fresh.take() {
                zoom(&state.pixels, &mut state.shown, state.slow, fresh);
            }
            return true;
        }
        state.shown.clone_from(&state.pixels);
        // What the pen would draw.
        if let Some(spot) = state.pointer.filter(|(x, y)| on_sheet(*x, *y).is_some()) {
            dab(&mut state.shown, spot, state.wanted);
        }
        true
    })
}

fn fill(dc: windows::Win32::Graphics::Gdi::HDC, (x, y, width, height): (i32, i32, i32, i32), colour: u32) {
    // SAFETY: the brush is deleted again.
    unsafe {
        let brush = CreateSolidBrush(COLORREF((colour & 0xff) << 16 | colour & 0xff00 | colour >> 16));
        FillRect(dc, &RECT { left: x, top: y, right: x + width, bottom: y + height }, brush);
        let _ = DeleteObject(brush.into());
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let spot = || (i32::from((l.0 & 0xffff) as i16) - AT.0, i32::from((l.0 >> 16 & 0xffff) as i16) - AT.1);
    let busy = |time: u64| std::thread::sleep(Duration::from_millis(time));
    match message {
        WM_LBUTTONDOWN => {
            // SAFETY: a window of this thread.
            unsafe { SetCapture(window) };
            busy(with(|state| {
                state.strokes += 1;
                let (at, pen) = (spot(), state.pen_now());
                log(format!("down {} at {at:?} {pen:?}", state.strokes));
                if state.slow.lose > 0 && state.strokes % state.slow.lose == 0 {
                    log("   lost".into());
                    return 0;
                }
                state.keep();
                if pen.bucket {
                    state.flood(at, pen.colour);
                } else {
                    state.begin(at, pen);
                    state.at = Some(at);
                }
                state.touched();
                state.slow.busy
            }));
        }
        WM_MOUSEMOVE => busy(with(|state| {
            let to = spot();
            state.pointer = Some(to);
            state.touched();
            let Some(from) = state.at else { return 0 };
            let pen = state.pen_now();
            state.line(from, to, pen);
            state.at = Some(to);
            state.slow.busy
        })),
        WM_LBUTTONUP => {
            log(format!("up at {:?}", spot()));
            with(|state| {
                if let Some(from) = state.at.take() {
                    let pen = state.pen_now();
                    state.line(from, spot(), pen);
                    state.touched();
                }
            });
            // SAFETY: nothing to go wrong.
            let _ = unsafe { ReleaseCapture() };
        }
        WM_TIMER => {
            if show() {
                log("shows".into());
                // SAFETY: a window of this thread.
                let _ = unsafe { InvalidateRect(Some(window), None, false) };
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        // SAFETY: the usual way to paint a window of this thread; the picture is as big as it says.
        WM_PAINT => unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let (shown, first, (width, height)) = with(|state| (state.shown.clone(), state.wanted.colour, state.slow.shown()));
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            SetDIBitsToDevice(dc, AT.0, AT.1, width as u32, height as u32, 0, 0, 0, height as u32, shown.as_ptr().cast(), &info, DIB_RGB_COLORS);
            COLOURS.iter().enumerate().for_each(|(i, colour)| fill(dc, swatch(i), *colour));
            fill(dc, FIRST, first);
            let _ = EndPaint(window, &paint);
        },
        // SAFETY: passes everything else on unchanged.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}
