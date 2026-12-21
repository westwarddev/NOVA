//! The desktop layer's windows: built where widgets are, kept at the bottom, put to sleep and
//! woken, lifted with the desktop, and taken over for arranging.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use super::cover::Span;
use super::prefs::{self, MAIN};
use super::{free_of, label_of, spans, state, tell, Bounds, Display};
#[cfg(windows)]
use super::{cover, shell, wall, DockPosition};

/// To one display's page: whether anyone can see it.
const EVENT_AWAKE: &str = "desktop://awake";

/// One display's window.
pub(super) struct Pane {
    pub hwnd: isize,
    pub display: Display,
    /// Where its widgets are, as the page last drew them: in its pixels, and on the screen.
    pub bounds: Vec<Bounds>,
    pub widgets: Vec<Span>,
    /// The page has drawn: the window may be seen.
    pub drawn: bool,
    pub shown: bool,
    pub awake: bool,
    /// Looks in a row that found it covered: two, or a window gliding past would put it to sleep.
    pub covered: u8,
    /// Clicks go through (the pointer is on no widget).
    pub through: bool,
    /// Above the raised desktop, or being arranged: not at the bottom.
    pub lifted: bool,
    /// Something in it must go on while nobody looks (a timer that will ring).
    pub rings: bool,
}

fn window_of<R: Runtime>(app: &AppHandle<R>, key: &str) -> Option<WebviewWindow<R>> {
    app.get_webview_window(&label_of(key))
}

/// Something about one display's window, if it has one.
fn with_pane<R: Runtime, T>(app: &AppHandle<R>, key: &str, change: impl FnOnce(&mut Pane) -> T) -> Option<T> {
    state(app).lock().panes.get_mut(key).map(change)
}

// ---------------------------------------------------------------------------
// Displays and windows
// ---------------------------------------------------------------------------

pub(super) fn read_displays<R: Runtime>(app: &AppHandle<R>) -> Vec<Display> {
    let Ok(monitors) = app.available_monitors() else { return Vec::new() };
    let dock = crate::dock::for_desktop(app).bar;
    let first = app.primary_monitor().ok().flatten().map(|m| *m.position());
    let mut displays: Vec<Display> = monitors
        .iter()
        .map(|monitor| {
            let (position, size, work, scale) = (monitor.position(), monitor.size(), monitor.work_area(), monitor.scale_factor());
            let screen = (position.x, position.y, position.x + size.width as i32, position.y + size.height as i32);
            let free = (work.position.x, work.position.y, work.position.x + work.size.width as i32, work.position.y + work.size.height as i32);
            let primary = first == Some(*position);
            let bar = dock.filter(|_| primary).map(|(edge, thick)| (edge, (thick * scale).round() as i32));
            let device = device_of(monitor.name().cloned().unwrap_or_default());
            let key = if primary { MAIN.to_string() } else { prefs::key_of(&device) };
            Display { key, name: String::new(), device, primary, screen, free: free_of(screen, free, bar), scale }
        })
        .collect();
    // The main one first, the others from left to right.
    displays.sort_by_key(|d| (!d.primary, d.screen.0, d.screen.1));
    // Two that call themselves the same: the first has it.
    let mut seen = HashSet::new();
    displays.retain(|d| seen.insert(d.key.clone()));
    for (i, display) in displays.iter_mut().enumerate() {
        display.name = if display.primary { "Hauptbildschirm".into() } else { format!("Bildschirm {}", i + 1) };
    }
    displays
}

fn device_of(name: String) -> String {
    #[cfg(windows)]
    return shell::device_of(&name).unwrap_or(name);
    #[cfg(not(windows))]
    name
}

/// The windows as the widgets and the displays want them now, whatever was before. Not on the
/// main thread: it draws every window and must not wait for this.
pub(super) fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let layer = state(app);
    let _life = layer.life();
    if layer.closing.load(Ordering::SeqCst) {
        return;
    }
    let displays = read_displays(app);
    let (wanted, gone) = {
        let mut inner = layer.lock();
        inner.displays = displays;
        let wanted = inner.wanted();
        let gone: Vec<String> = inner.panes.keys().filter(|key| !wanted.iter().any(|d| d.key == **key)).cloned().collect();
        for key in &gone {
            inner.panes.remove(key);
        }
        (wanted, gone)
    };
    for key in gone {
        if let Some(window) = window_of(app, &key) {
            let _ = window.destroy();
        }
    }
    for display in wanted {
        match with_pane(app, &display.key, |pane| pane.display.clone()) {
            Some(now) if now == display => {}
            Some(_) => place(app, display),
            None => build(app, display),
        }
    }
    let any = !layer.lock().panes.is_empty();
    tell(app);
    if any {
        watch(app);
    }
}

/// A window that is there already goes where its display is now.
fn place<R: Runtime>(app: &AppHandle<R>, display: Display) {
    let free = display.free;
    if let Some(window) = window_of(app, &display.key) {
        // Twice: moved onto a display of another scale, Windows sizes it anew on the way.
        for _ in 0..2 {
            let _ = window.set_position(PhysicalPosition::new(free.0, free.1));
            let _ = window.set_size(PhysicalSize::new((free.2 - free.0).max(1) as u32, (free.3 - free.1).max(1) as u32));
        }
    }
    let key = display.key.clone();
    with_pane(app, &key, |pane| {
        pane.widgets = spans(&pane.bounds, &display);
        pane.display = display;
    });
}

fn build<R: Runtime>(app: &AppHandle<R>, display: Display) {
    let label = label_of(&display.key);
    // Its predecessor may still be on its way out.
    for _ in 0..50 {
        if app.get_webview_window(&label).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let (free, s) = (display.free, display.scale);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("desktop.html".into()))
        .title("NOVA Desktop")
        .inner_size(f64::from(free.2 - free.0) / s, f64::from(free.3 - free.1) / s)
        .position(f64::from(free.0) / s, f64::from(free.1) / s)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_bottom(true)
        .skip_taskbar(true)
        .focused(false)
        // A click on a widget leaves the keyboard where it was.
        .focusable(false)
        .visible(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(error) => {
            eprintln!("[NOVA] The desktop's widgets are unavailable: {error}");
            return;
        }
    };
    crate::assistant::disable_animations(&window);
    let _ = window.set_ignore_cursor_events(true);
    let handle = app.clone();
    window.on_window_event(move |event| {
        // Alt+F4 while arranging ends that, not the window.
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let app = handle.clone();
            std::thread::spawn(move || set_editing(&app, None));
        }
    });
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let pane = Pane { hwnd, display: display.clone(), bounds: Vec::new(), widgets: Vec::new(), drawn: false, shown: false, awake: true, covered: 0, through: true, lifted: false, rings: false };
    state(app).lock().panes.insert(display.key.clone(), pane);
    // Exactly where it belongs, whatever a plugin or Windows thought of it on the way.
    place(app, display);
    #[cfg(windows)]
    shell::tool_window(hwnd);
}

/// Above the raised desktop (or to be arranged), or back at the very bottom.
fn lift<R: Runtime>(app: &AppHandle<R>, key: &str, up: bool) {
    let Some(window) = window_of(app, key) else { return };
    let Some((hwnd, was)) = with_pane(app, key, |pane| (pane.hwnd, std::mem::replace(&mut pane.lifted, up))) else { return };
    if was != up {
        // With the flag the window library sends it back to the bottom whenever it moves.
        let _ = window.set_always_on_bottom(!up);
    }
    #[cfg(windows)]
    {
        shell::tool_window(hwnd);
        if up { shell::lift(hwnd) } else { shell::sink(hwnd) }
    }
    let _ = hwnd;
}

/// The page takes its widgets down (or puts them back up); asleep, WebView2 rests too, unless
/// a timer in it has to ring.
#[cfg(windows)]
fn wake<R: Runtime>(app: &AppHandle<R>, key: &str, awake: bool) {
    let Some(window) = window_of(app, key) else { return };
    if awake {
        crate::desktop::set_page_visible(&window, true);
        let _ = app.emit_to(window.label(), EVENT_AWAKE, true);
        show_if_drawn(app, key);
        return;
    }
    let _ = app.emit_to(window.label(), EVENT_AWAKE, false);
    let _ = window.hide();
    with_pane(app, key, |pane| pane.shown = false);
    rest(app, key);
}

/// Asleep, the page rests as well, unless something in it must ring. It may say so only now:
/// put to sleep before it had drawn (NOVA started behind a game or a locked screen), or a
/// timer came to it from the dock meanwhile.
pub(super) fn rest<R: Runtime>(app: &AppHandle<R>, key: &str) {
    let Some(window) = window_of(app, key) else { return };
    let asleep = || with_pane(app, key, |pane| (!pane.awake).then_some(pane.rings)).flatten();
    let mut done = None;
    // Once more if it changed while WebView2 was told.
    while let Some(rings) = asleep().filter(|rings| done != Some(*rings)) {
        crate::desktop::set_page_visible(&window, rings);
        done = Some(rings);
    }
}

/// Shown once the page has drawn and someone can see it; never with the focus (it was built
/// without), and always by the window library: it keeps its own record of what is shown.
pub(super) fn show_if_drawn<R: Runtime>(app: &AppHandle<R>, key: &str) {
    let turn = with_pane(app, key, |pane| {
        let now = pane.drawn && pane.awake && !pane.shown;
        pane.shown |= now;
        now.then_some((pane.hwnd, pane.lifted))
    });
    let (Some(Some(_)), Some(_)) = (turn, window_of(app, key)) else { return };
    // At NOVA's start together with the dock and the island (see reveal.rs).
    let (app, key) = (app.clone(), key.to_string());
    crate::reveal::show(move || show_now(&app, &key));
}

/// Shows a window `show_if_drawn` decided on, if it is still wanted (the start may have held it
/// a moment): in front or at the bottom, as it is now.
fn show_now<R: Runtime>(app: &AppHandle<R>, key: &str) {
    let turn = with_pane(app, key, |pane| (pane.shown && pane.awake).then_some((pane.hwnd, pane.lifted)));
    let (Some(Some((hwnd, lifted))), Some(window)) = (turn, window_of(app, key)) else { return };
    let _ = window.show();
    #[cfg(windows)]
    {
        shell::tool_window(hwnd);
        // A window shown for the first time lands in front of everything.
        if lifted { shell::lift(hwnd) } else { shell::sink(hwnd) }
    }
    let _ = (hwnd, lifted);
}

// ---------------------------------------------------------------------------
// The watch
// ---------------------------------------------------------------------------

/// The wallpaper changed: the glass must be cut anew.
#[cfg(windows)]
const EVENT_WALL: &str = "desktop://wall";
/// Where the pointer is, while widgets can be seen (ms); how often to look while they sleep.
#[cfg(windows)]
const TICK: u32 = 50;
#[cfg(windows)]
const SLOW_TICK: u32 = 250;
/// The windows and displays are looked at this often, and at once when another window comes to the front.
#[cfg(windows)]
const LOOK: Duration = Duration::from_millis(500);
/// Slideshows change the wallpaper without telling: looked at this often.
#[cfg(windows)]
const WALL_LOOK: Duration = Duration::from_secs(30);

/// While there are windows: clicks only over widgets, sleep while nobody looks, up with the
/// desktop and down again, and everything placed anew when the displays change.
#[cfg(windows)]
fn watch<R: Runtime>(app: &AppHandle<R>) {
    if state(app).watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let helper = shell::Helper::new();
        let mut eyes = Eyes::default();
        let layer = state(&app);
        loop {
            let awake = layer.lock().panes.values().any(|pane| pane.awake);
            let usual = if awake { TICK } else { SLOW_TICK };
            // Locked or dark: nobody can see any of it.
            let millis = if eyes.away { crate::dock::away::CALM.as_millis() as u32 } else { usual };
            match &helper {
                Some(helper) => helper.rest(millis),
                None => std::thread::sleep(Duration::from_millis(millis.into())),
            }
            if layer.closing.load(Ordering::SeqCst) {
                layer.watching.store(false, Ordering::SeqCst);
                return;
            }
            if layer.lock().panes.is_empty() {
                // Looked at again while nobody builds one: then this thread is done.
                let _life = layer.life();
                if layer.lock().panes.is_empty() {
                    layer.watching.store(false, Ordering::SeqCst);
                    return;
                }
            }
            look(&app, helper.as_ref(), &mut eyes);
            follow_pointer(&app);
        }
    });
}

#[cfg(not(windows))]
fn watch<R: Runtime>(_app: &AppHandle<R>) {}

/// The displays with what is free of them, and the dock's edge and thickness.
#[cfg(windows)]
type Surroundings = (Vec<(Span, Span)>, Option<(DockPosition, u32)>);

/// What the watch saw last.
#[cfg(windows)]
#[derive(Default)]
struct Eyes {
    front: isize,
    looked: Option<Instant>,
    walls_looked: Option<Instant>,
    walls: BTreeMap<String, String>,
    around: Option<Surroundings>,
    /// The displays are still changing (they take a while to come and go).
    unsettled: bool,
    /// The screen is locked or dark.
    away: bool,
}

#[cfg(windows)]
fn look<R: Runtime>(app: &AppHandle<R>, helper: Option<&shell::Helper>, eyes: &mut Eyes) {
    let heard = helper.map(shell::Helper::heard).unwrap_or_default();
    let front = shell::in_front();
    let due = eyes.looked.is_none_or(|at| at.elapsed() >= LOOK);
    if front == eyes.front && !due && heard == shell::Heard::default() {
        return;
    }
    eyes.front = front;
    eyes.looked = Some(Instant::now());
    eyes.away = crate::dock::away::is_away();
    let layer = state(app);

    if layer.lock().preview_until.is_some_and(|until| Instant::now() >= until) {
        end_preview(app);
        return;
    }

    // Placed anew once two looks in a row saw the same.
    let around = (shell::screens(), crate::dock::for_desktop(app).bar.map(|(edge, thick)| (edge, thick.round() as u32)));
    if heard.place || eyes.around.as_ref().is_some_and(|before| *before != around) {
        eyes.unsettled = true;
    } else if std::mem::take(&mut eyes.unsettled) {
        refresh(app);
    }
    eyes.around = Some(around);

    if heard.wallpaper || eyes.walls_looked.is_none_or(|at| at.elapsed() >= WALL_LOOK) {
        eyes.walls_looked = Some(Instant::now());
        look_at_walls(app, eyes, heard.wallpaper);
    }

    let windows = shell::windows(own_window(app));
    let icons = shell::icons();
    let raised = helper.is_some_and(|helper| helper.desktop_is_up(&windows));
    if let Some(helper) = helper.filter(|_| !raised) {
        helper.sink();
    }
    let full = crate::assistant::fullscreen_in_front().then(shell::screen_in_front).flatten();
    let locked = crate::wake::mic::session_locked();

    let (changes, moves) = {
        let mut inner = layer.lock();
        let preview = inner.preview_until.is_some();
        let editing = inner.editing.clone();
        let (mut changes, mut moves) = (Vec::new(), Vec::new());
        for (key, pane) in &mut inner.panes {
            let arranged = editing.as_ref() == Some(key);
            // Hidden, it is not in the list: every app counts as lying over it then.
            let at = windows.iter().position(|w| w.hwnd == pane.hwnd);
            let (over, under) = windows.split_at(at.unwrap_or(windows.len()));
            let covers: Vec<Span> = over.iter().filter(|w| w.covers).map(|w| w.rect).collect();
            let scene = cover::Scene { attended: preview || arranged, locked, fullscreen: full == Some(pane.display.screen), raised };
            let awake = cover::awake(scene, &pane.widgets, &covers);
            pane.covered = if awake { 0 } else { pane.covered.saturating_add(1) };
            if awake != pane.awake && (awake || pane.covered >= 2) {
                pane.awake = awake;
                changes.push((key.clone(), awake));
            }
            let up = raised || arranged;
            // Not where it should be: below the icons that were lifted, or above some app.
            let astray = if up { over.iter().any(|w| w.hwnd == icons) && at.is_some() } else { under.iter().any(|w| w.covers) };
            if up != pane.lifted || astray {
                moves.push((key.clone(), up));
            }
        }
        (changes, moves)
    };
    for (key, up) in moves {
        lift(app, &key, up);
    }
    for (key, awake) in changes {
        wake(app, &key, awake);
    }
}

/// NOVA's own main window: the only one of NOVA's that lies over the desktop as an app does.
#[cfg(windows)]
fn own_window<R: Runtime>(app: &AppHandle<R>) -> isize {
    app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map_or(0, |h| h.0 as isize)
}

/// The glass is a cut of the wallpaper: another picture, another cut.
#[cfg(windows)]
fn look_at_walls<R: Runtime>(app: &AppHandle<R>, eyes: &mut Eyes, told: bool) {
    let displays: Vec<(String, String)> = state(app).lock().displays.iter().map(|d| (d.key.clone(), d.device.clone())).collect();
    let walls: BTreeMap<String, String> = displays.into_iter().map(|(key, device)| (key, wall::read(&device).stamp())).collect();
    let changed = !eyes.walls.is_empty() && eyes.walls != walls;
    eyes.walls = walls;
    if changed || told {
        let _ = app.emit(EVENT_WALL, ());
    }
}

/// Clicks reach a widget, and go through everywhere else. A button held since elsewhere (icons
/// being dragged across) goes on as if the widget weren't there.
#[cfg(windows)]
fn follow_pointer<R: Runtime>(app: &AppHandle<R>) {
    let Some((at, held)) = shell::pointer() else { return };
    if held {
        return;
    }
    let turns: Vec<(String, isize, bool)> = {
        let mut inner = state(app).lock();
        let editing = inner.editing.clone();
        let mut turns = Vec::new();
        for (key, pane) in inner.panes.iter_mut().filter(|(key, pane)| pane.shown && editing.as_ref() != Some(key)) {
            let through = !cover::on_any(&pane.widgets, at);
            if std::mem::replace(&mut pane.through, through) != through {
                turns.push((key.clone(), pane.hwnd, through));
            }
        }
        turns
    };
    for (key, hwnd, through) in turns {
        if let Some(window) = window_of(app, &key) {
            let _ = window.set_ignore_cursor_events(through);
            shell::tool_window(hwnd);
        }
    }
}

// ---------------------------------------------------------------------------
// Arranging, showing, typing
// ---------------------------------------------------------------------------

/// Whether an app lies over the desktop's icons (then the desktop isn't up).
fn apps_in_the_way<R: Runtime>(app: &AppHandle<R>) -> bool {
    #[cfg(windows)]
    return !shell::icons_are_up(&shell::windows(own_window(app)), shell::icons());
    #[cfg(not(windows))]
    {
        let _ = app;
        false
    }
}

/// Windows' own "show the desktop" (as Win+D).
fn toggle_desktop() -> bool {
    // COM on a thread of its own: a pool thread may be set up for COM otherwise.
    #[cfg(windows)]
    return std::thread::spawn(crate::dock::toggle_desktop).join().is_ok_and(|done| done.is_ok());
    #[cfg(not(windows))]
    false
}

/// Windows steps its windows aside, unless the desktop is up already.
fn call_desktop<R: Runtime>(app: &AppHandle<R>) {
    if !state(app).lock().raised_by_us && apps_in_the_way(app) && toggle_desktop() {
        state(app).lock().raised_by_us = true;
    }
}

/// The windows come back, if it was NOVA that sent them away and no app was opened since.
pub(super) fn release_desktop<R: Runtime>(app: &AppHandle<R>) {
    let ours = std::mem::take(&mut state(app).lock().raised_by_us);
    if ours && !apps_in_the_way(app) {
        toggle_desktop();
    }
}

/// Arranging on the desktop itself: the display's window comes up over the desktop, takes
/// clicks everywhere and the keyboard. `None` ends it.
pub(super) fn set_editing<R: Runtime>(app: &AppHandle<R>, key: Option<String>) {
    let _turn = state(app).turn();
    let before = std::mem::replace(&mut state(app).lock().editing, key.clone());
    if before == key {
        return;
    }
    if let Some((before, window)) = before.as_ref().and_then(|key| Some((key, window_of(app, key)?))) {
        let _ = window.set_focusable(false);
        let _ = window.set_ignore_cursor_events(true);
        with_pane(app, before, |pane| pane.through = true);
    }
    let Some(key) = key else {
        if let Some(before) = &before {
            lift(app, before, false);
        }
        if state(app).lock().preview_until.is_none() {
            release_desktop(app);
        }
        refresh(app);
        return;
    };
    call_desktop(app);
    refresh(app);
    let Some(window) = window_of(app, &key) else {
        // The display is gone, or its window could not be built.
        state(app).lock().editing = None;
        release_desktop(app);
        tell(app);
        return;
    };
    with_pane(app, &key, |pane| pane.through = false);
    lift(app, &key, true);
    let _ = window.set_ignore_cursor_events(false);
    let _ = window.set_focusable(true);
    show_if_drawn(app, &key);
    let _ = window.set_focus();
}

pub(super) fn start_preview<R: Runtime>(app: &AppHandle<R>, time: Duration) {
    let _turn = state(app).turn();
    state(app).lock().preview_until = Some(Instant::now() + time);
    refresh(app);
    call_desktop(app);
}

#[cfg(windows)]
fn end_preview<R: Runtime>(app: &AppHandle<R>) {
    let _turn = state(app).turn();
    let editing = {
        let mut inner = state(app).lock();
        inner.preview_until = None;
        inner.editing.is_some()
    };
    if !editing {
        release_desktop(app);
    }
    refresh(app);
}

/// The layer is switched off: whatever was going on ends with it.
pub(super) fn end_editing_and_previews<R: Runtime>(app: &AppHandle<R>) {
    state(app).lock().preview_until = None;
    set_editing(app, None);
    release_desktop(app);
}

/// A widget's window takes the keyboard, or gives it back to the one that had it.
#[cfg(windows)]
pub(super) fn keyboard<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>, on: bool) {
    let own = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let front = shell::in_front();
    if on {
        if front != own {
            state(app).lock().keyboard_from = front;
        }
        let _ = window.set_focusable(true);
        let _ = window.set_focus();
    } else {
        let _ = window.set_focusable(false);
        let from = std::mem::take(&mut state(app).lock().keyboard_from);
        // Clicked into another window meanwhile: that one keeps it.
        if front == own {
            shell::bring_back(from);
        }
    }
    shell::tool_window(own);
}

#[cfg(not(windows))]
pub(super) fn keyboard<R: Runtime>(_app: &AppHandle<R>, _window: &WebviewWindow<R>, _on: bool) {}
